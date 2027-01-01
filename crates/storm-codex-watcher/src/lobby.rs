//! Live battlelobby & event-stream watcher for standalone mode.
//!
//! Heroes of the Storm writes `TempWriteReplayP1/replay.server.battlelobby` while a game is
//! loading and appends to `replay.tracker.events` and `replay.game.events` while the match runs,
//! then writes `replay.details` when the game ends. Polling skips any directory containing
//! `replay.details` for lobby detection, settles partial lobby writes, posts changes to
//! `POST {base}/api/lobby`, tails tracker/game chunks to `POST {base}/api/live/chunk` (handling
//! `409 gap` offset resyncs), and sends `POST {base}/api/live/end` once `replay.details` appears.

use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::upload::{LiveChunkReply, Uploader};

/// Battlelobby file written by Heroes of the Storm during the loading screen.
pub const BATTLELOBBY_FILE: &str = "replay.server.battlelobby";
/// Tracker event stream appended during a game.
pub const TRACKER_FILE: &str = "replay.tracker.events";
/// Game event stream appended during a game.
pub const GAME_FILE: &str = "replay.game.events";
/// Companion file written once a game finishes; its presence marks the lobby as stale.
pub const DETAILS_FILE: &str = "replay.details";
/// Upper bound on battlelobby file size (matches the server's protection against bogus files).
pub const MAX_LOBBY_BYTES: u64 = 8 << 20;
/// Maximum bytes read per live stream chunk request.
pub const MAX_CHUNK_BYTES: usize = 512 * 1024;
/// Maximum chunks drained per stream per poll tick so shutdown stays responsive.
const MAX_CHUNKS_PER_TICK: usize = 16;
/// Default active poll interval for checking `TempWriteReplayP1` while a battlelobby or live game
/// is present (1 s). Idle polling (when no battlelobby exists) uses `2×` this interval (2 s).
pub const DEFAULT_POLL_INTERVAL: Duration = Duration::from_secs(1);
/// Default settle delay before re-reading to avoid posting a half-written file.
pub const DEFAULT_SETTLE_DELAY: Duration = Duration::from_millis(350);
/// Racily-clean window for skipping redundant battlelobby reads when `(dir, len, mtime)` matches
/// the last posted snapshot. Writes whose mtime is newer than this window are always re-read so
/// back-to-back updates within coarse filesystem timestamp granularity are never missed.
const RACILY_CLEAN_WINDOW: Duration = Duration::from_secs(2);

type PostedMeta = (PathBuf, u64, std::time::SystemTime);
type FileMeta = (u64, std::time::SystemTime);

/// Returns `true` only when `dir`, file length, and modification time all match `last` AND the
/// file's mtime is at least [`RACILY_CLEAN_WINDOW`] older than `now` (racily-clean guard).
fn should_skip_lobby_read(
    dir: &Path,
    meta: &std::fs::Metadata,
    last: Option<&PostedMeta>,
    now: std::time::SystemTime,
) -> bool {
    let Some((last_dir, last_len, last_mtime)) = last else {
        return false;
    };
    if last_dir != dir || *last_len != meta.len() {
        return false;
    }
    let Ok(mtime) = meta.modified() else {
        return false;
    };
    if mtime != *last_mtime {
        return false;
    }
    now.duration_since(mtime)
        .is_ok_and(|age| age >= RACILY_CLEAN_WINDOW)
}

/// Directories polled for `replay.server.battlelobby` and live event streams.
///
/// Honors `STORM_CODEX_LOBBY_DIR` when set to a non-empty path (useful for custom setups and
/// isolated end-to-end verification).
pub fn default_temp_replay_dirs() -> Vec<PathBuf> {
    if let Some(dir) = std::env::var_os("STORM_CODEX_LOBBY_DIR").filter(|s| !s.is_empty()) {
        return vec![PathBuf::from(dir)];
    }
    let mut dirs = Vec::new();
    #[cfg(target_os = "macos")]
    if let Some(app_support) = dirs::data_dir() {
        dirs.push(
            app_support
                .join("Blizzard")
                .join("Heroes of the Storm")
                .join("TempWriteReplayP1"),
        );
    }
    dirs.push(
        std::env::temp_dir()
            .join("Heroes of the Storm")
            .join("TempWriteReplayP1"),
    );
    dirs.sort();
    dirs.dedup();
    dirs
}

/// Reads an active `replay.server.battlelobby` from `dir`, or `Ok(None)` when absent, empty,
/// oversized, or stale (`replay.details` exists in the same folder).
pub fn read_active_lobby(dir: &Path) -> io::Result<Option<Vec<u8>>> {
    read_active_lobby_with_meta(dir).map(|opt| opt.map(|(bytes, _)| bytes))
}

fn read_active_lobby_with_meta(dir: &Path) -> io::Result<Option<(Vec<u8>, Option<FileMeta>)>> {
    if dir.join(DETAILS_FILE).exists() {
        return Ok(None);
    }
    let path = dir.join(BATTLELOBBY_FILE);
    let file = match open_shared(&path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    // Capture metadata before reading bytes so we never pair an older read with a newer mtime.
    let meta = file.metadata()?;
    let len = meta.len();
    let mtime = meta.modified().ok();
    if len == 0 || len > MAX_LOBBY_BYTES {
        return Ok(None);
    }
    let mut bytes = Vec::with_capacity(len as usize);
    file.take(MAX_LOBBY_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_LOBBY_BYTES {
        return Ok(None);
    }
    Ok(Some((bytes, mtime.map(|m| (len, m)))))
}

/// Reads up to [`MAX_CHUNK_BYTES`] appended to `dir/file` starting at `offset`.
/// Returns `Ok(None)` when the file is absent or has not grown past `offset`.
pub fn read_stream_chunk(dir: &Path, file: &str, offset: u64) -> io::Result<Option<Vec<u8>>> {
    let path = dir.join(file);
    let mut f = match open_shared(&path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let len = f.metadata()?.len();
    if len <= offset {
        return Ok(None);
    }
    f.seek(SeekFrom::Start(offset))?;
    let to_read = (len - offset).min(MAX_CHUNK_BYTES as u64);
    let mut buf = Vec::with_capacity(to_read as usize);
    f.take(to_read).read_to_end(&mut buf)?;
    Ok((!buf.is_empty()).then_some(buf))
}

#[cfg(windows)]
fn open_shared(path: &Path) -> io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    // FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE so HotS can keep writing/deleting.
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(7)
        .open(path)
}

#[cfg(not(windows))]
fn open_shared(path: &Path) -> io::Result<std::fs::File> {
    std::fs::File::open(path)
}

struct ActiveLive {
    dir: PathBuf,
    session: String,
    tracker_offset: u64,
    game_offset: u64,
}

async fn drain_stream(
    uploader: &Uploader,
    dir: &Path,
    file: &'static str,
    stream: &'static str,
    session: &str,
    offset: &mut u64,
    stop: &mut watch::Receiver<bool>,
) {
    for _ in 0..MAX_CHUNKS_PER_TICK {
        if *stop.borrow() {
            return;
        }
        let dir_owned = dir.to_path_buf();
        let cur = *offset;
        let chunk = match tokio::task::spawn_blocking(move || {
            read_stream_chunk(&dir_owned, file, cur)
        })
        .await
        {
            Ok(Ok(Some(bytes))) => bytes,
            Ok(Ok(None)) => return,
            Ok(Err(e)) => {
                tracing::debug!(dir = %dir.display(), file, error = %e, "live chunk read skipped");
                return;
            }
            Err(_) => return,
        };
        let len = chunk.len() as u64;
        match uploader.post_live_chunk(session, stream, cur, chunk).await {
            Ok(LiveChunkReply::Ok) => {
                *offset = cur.saturating_add(len);
            }
            Ok(LiveChunkReply::Gap(expected)) => {
                tracing::debug!(session, stream, cur, expected, "live chunk gap resync");
                *offset = expected;
            }
            Ok(LiveChunkReply::Rejected(status)) => {
                tracing::warn!(session, stream, cur, status, "live chunk rejected");
                return;
            }
            Err(e) => {
                tracing::debug!(session, stream, cur, error = %e, "live chunk post failed");
                return;
            }
        }
    }
}

/// Spawns a background poller that watches `dirs`, posts settled lobby bytes to `/api/lobby`,
/// streams `replay.tracker.events` / `replay.game.events` to `/api/live/chunk`, and posts
/// `/api/live/end` when `replay.details` appears or the battlelobby disappears.
///
/// While idle (no active live session and no pending `replay.server.battlelobby`), the poller
/// performs only a single `exists()` check per configured directory on precomputed paths (zero
/// allocations or file reads) and sleeps `2 × poll_interval` (2 s with [`DEFAULT_POLL_INTERVAL`]).
/// Once a battlelobby or live game is active, it switches to `poll_interval` (1 s).
pub fn spawn_poller(
    dirs: Vec<PathBuf>,
    uploader: Uploader,
    poll_interval: Duration,
    settle_delay: Duration,
    mut stop: watch::Receiver<bool>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let lobby_paths: Vec<PathBuf> = dirs.iter().map(|d| d.join(BATTLELOBBY_FILE)).collect();
        let details_paths: Vec<PathBuf> = dirs.iter().map(|d| d.join(DETAILS_FILE)).collect();
        let idle_interval = poll_interval.saturating_mul(2);
        let mut last_posted: Option<Vec<u8>> = None;
        let mut last_posted_meta: Option<PostedMeta> = None;
        let mut active: Option<ActiveLive> = None;
        loop {
            if *stop.borrow() {
                return;
            }
            let has_candidate = lobby_paths
                .iter()
                .zip(&details_paths)
                .any(|(lobby, details)| lobby.exists() && !details.exists());

            if active.is_none() && !has_candidate {
                tokio::select! {
                    () = tokio::time::sleep(idle_interval) => {}
                    _ = stop.wait_for(|s| *s) => return,
                }
                continue;
            }

            enum LobbyScan {
                Found(PathBuf, Vec<u8>, Option<FileMeta>),
                SkippedUnchanged,
                None,
            }

            let scan = if has_candidate {
                let dirs = dirs.clone();
                let last_meta = last_posted_meta.clone();
                tokio::task::spawn_blocking(move || {
                    let now = std::time::SystemTime::now();
                    for dir in dirs {
                        if dir.join(DETAILS_FILE).exists() {
                            continue;
                        }
                        match std::fs::metadata(dir.join(BATTLELOBBY_FILE)) {
                            Ok(meta) => {
                                if should_skip_lobby_read(&dir, &meta, last_meta.as_ref(), now) {
                                    return LobbyScan::SkippedUnchanged;
                                }
                            }
                            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                            Err(e) => {
                                tracing::debug!(dir = %dir.display(), error = %e, "lobby stat skipped");
                                continue;
                            }
                        }
                        match read_active_lobby_with_meta(&dir) {
                            Ok(Some((bytes, file_meta))) => {
                                return LobbyScan::Found(dir, bytes, file_meta);
                            }
                            Ok(None) => {}
                            Err(e) => {
                                tracing::debug!(dir = %dir.display(), error = %e, "lobby read skipped");
                            }
                        }
                    }
                    LobbyScan::None
                })
                .await
                .unwrap_or(LobbyScan::None)
            } else {
                LobbyScan::None
            };

            let had_lobby = !matches!(scan, LobbyScan::None);
            if let LobbyScan::Found(dir, first, first_meta) = scan {
                if last_posted.as_deref() != Some(first.as_slice()) {
                    tokio::select! {
                        () = tokio::time::sleep(settle_delay) => {}
                        _ = stop.wait_for(|s| *s) => return,
                    }
                    let second = {
                        let dir = dir.clone();
                        tokio::task::spawn_blocking(move || read_active_lobby_with_meta(&dir))
                            .await
                            .ok()
                            .and_then(Result::ok)
                            .flatten()
                    };
                    if let Some((bytes, second_meta)) = second.filter(|(b, _)| b == &first) {
                        match uploader.post_lobby(bytes).await {
                            Ok((status @ 200..=299, session_opt)) => {
                                tracing::debug!(
                                    dir = %dir.display(),
                                    status,
                                    "live lobby posted"
                                );
                                last_posted = Some(first);
                                // Only cache metadata when both reads observed the same snapshot.
                                last_posted_meta = match (first_meta, second_meta) {
                                    (Some((l1, m1)), Some((l2, m2))) if l1 == l2 && m1 == m2 => {
                                        Some((dir.clone(), l1, m1))
                                    }
                                    _ => None,
                                };
                                if let Some(session) = session_opt {
                                    if active.as_ref().is_none_or(|a| a.session != session) {
                                        if let Some(old) = active.take() {
                                            if let Err(e) =
                                                uploader.post_live_end(&old.session).await
                                            {
                                                tracing::debug!(
                                                    session = %old.session,
                                                    error = %e,
                                                    "live end post failed on game switch"
                                                );
                                            }
                                        }
                                        active = Some(ActiveLive {
                                            dir,
                                            session,
                                            tracker_offset: 0,
                                            game_offset: 0,
                                        });
                                    }
                                }
                            }
                            Ok((status, _)) => {
                                tracing::warn!(
                                    dir = %dir.display(),
                                    status,
                                    "live lobby post rejected"
                                );
                            }
                            Err(e) => {
                                tracing::debug!(
                                    dir = %dir.display(),
                                    error = %e,
                                    "live lobby post failed"
                                );
                            }
                        }
                    }
                }
            }

            if let Some(ref mut st) = active {
                drain_stream(
                    &uploader,
                    &st.dir,
                    TRACKER_FILE,
                    "tracker",
                    &st.session,
                    &mut st.tracker_offset,
                    &mut stop,
                )
                .await;
                drain_stream(
                    &uploader,
                    &st.dir,
                    GAME_FILE,
                    "game",
                    &st.session,
                    &mut st.game_offset,
                    &mut stop,
                )
                .await;
                let ended =
                    st.dir.join(DETAILS_FILE).exists() || !st.dir.join(BATTLELOBBY_FILE).exists();
                if ended {
                    let session = st.session.clone();
                    active = None;
                    last_posted = None;
                    last_posted_meta = None;
                    if let Err(e) = uploader.post_live_end(&session).await {
                        tracing::debug!(
                            session = %session,
                            error = %e,
                            "live end post failed"
                        );
                    }
                }
            }

            let sleep_for = if active.is_some() || had_lobby {
                poll_interval
            } else {
                idle_interval
            };
            tokio::select! {
                () = tokio::time::sleep(sleep_for) => {}
                _ = stop.wait_for(|s| *s) => return,
            }
        }
    })
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Debug, Clone)]
    struct Req {
        path: String,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    }

    impl Req {
        fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str())
        }
    }

    type TestServer = (
        std::net::SocketAddr,
        Arc<Mutex<Vec<Req>>>,
        Arc<std::sync::atomic::AtomicBool>,
        std::thread::JoinHandle<()>,
    );

    fn spawn_test_server(
        handler: impl Fn(&Req) -> (&'static str, String) + Send + 'static,
    ) -> TestServer {
        use std::io::{Read, Write};
        let received: Arc<Mutex<Vec<Req>>> = Arc::new(Mutex::new(Vec::new()));
        let rec_clone = received.clone();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        listener.set_nonblocking(true).expect("nonblocking");
        let stop_http = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_clone = stop_http.clone();

        let thread = std::thread::spawn(move || {
            while !stop_clone.load(std::sync::atomic::Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let mut buf = Vec::new();
                        let mut tmp_buf = [0u8; 4096];
                        let mut header_end = None;
                        let mut content_len = 0usize;
                        loop {
                            let n = stream.read(&mut tmp_buf).unwrap_or(0);
                            if n == 0 {
                                break;
                            }
                            buf.extend_from_slice(&tmp_buf[..n]);
                            if header_end.is_none() {
                                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                                    header_end = Some(pos + 4);
                                    let head = String::from_utf8_lossy(&buf[..pos]);
                                    for line in head.lines().skip(1) {
                                        if let Some((k, v)) = line.split_once(':') {
                                            if k.eq_ignore_ascii_case("content-length") {
                                                content_len = v.trim().parse().unwrap_or(0);
                                            }
                                        }
                                    }
                                }
                            }
                            if let Some(end) = header_end {
                                if buf.len() >= end + content_len {
                                    break;
                                }
                            }
                        }
                        if let Some(end) = header_end {
                            let head = String::from_utf8_lossy(&buf[..end - 4]);
                            let mut lines = head.lines();
                            let path = lines
                                .next()
                                .and_then(|l| l.split_whitespace().nth(1))
                                .unwrap_or_default()
                                .to_owned();
                            let headers = lines
                                .filter_map(|l| {
                                    l.split_once(':')
                                        .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
                                })
                                .collect();
                            let req = Req {
                                path,
                                headers,
                                body: buf[end..buf.len().min(end + content_len)].to_vec(),
                            };
                            let (status, body) = handler(&req);
                            rec_clone.lock().expect("lock").push(req);
                            let resp = format!(
                                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            );
                            let _ = stream.write_all(resp.as_bytes());
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });
        (addr, received, stop_http, thread)
    }

    #[test]
    fn skips_stale_lobby_when_details_file_exists() {
        let tmp = tempfile::tempdir().expect("tempdir");
        std::fs::write(tmp.path().join(BATTLELOBBY_FILE), b"lobby").expect("write lobby");
        assert_eq!(
            read_active_lobby(tmp.path()).expect("read active"),
            Some(b"lobby".to_vec())
        );

        std::fs::write(tmp.path().join(DETAILS_FILE), b"details").expect("write details");
        assert_eq!(read_active_lobby(tmp.path()).expect("read stale"), None);
    }

    #[tokio::test]
    async fn posts_once_skips_identical_and_reposts_new_lobby() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (addr, received, stop_http, server) =
            spawn_test_server(|_| ("202 Accepted", r#"{"status":"ok"}"#.to_owned()));

        let (stop_tx, stop_rx) = watch::channel(false);
        let uploader = Uploader::new(format!("http://{addr}"));
        let poller = spawn_poller(
            vec![tmp.path().to_path_buf()],
            uploader,
            Duration::from_millis(30),
            Duration::from_millis(20),
            stop_rx,
        );

        std::fs::write(tmp.path().join(BATTLELOBBY_FILE), b"game-1").expect("write game 1");
        tokio::time::sleep(Duration::from_millis(180)).await;
        let bodies: Vec<Vec<u8>> = received
            .lock()
            .expect("lock")
            .iter()
            .map(|r| r.body.clone())
            .collect();
        assert_eq!(bodies, vec![b"game-1".to_vec()]);

        std::fs::write(tmp.path().join(BATTLELOBBY_FILE), b"game-2").expect("write game 2");
        tokio::time::sleep(Duration::from_millis(180)).await;
        let bodies: Vec<Vec<u8>> = received
            .lock()
            .expect("lock")
            .iter()
            .map(|r| r.body.clone())
            .collect();
        assert_eq!(bodies, vec![b"game-1".to_vec(), b"game-2".to_vec()]);

        let _ = stop_tx.send(true);
        let _ = poller.await;
        stop_http.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = server.join();
    }

    #[tokio::test]
    async fn tails_tracker_and_game_chunks_resyncs_gap_and_ends_on_details() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let gap_sent = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let gap_flag = gap_sent.clone();
        let (addr, received, stop_http, server) =
            spawn_test_server(move |req| match req.path.as_str() {
                "/api/lobby" => (
                    "202 Accepted",
                    r#"{"status":"ok","session":"sess-abc"}"#.to_owned(),
                ),
                "/api/live/chunk" => {
                    if req.header("x-stream") == Some("tracker")
                        && !gap_flag.swap(true, std::sync::atomic::Ordering::Relaxed)
                    {
                        (
                            "409 Conflict",
                            r#"{"status":"gap","expected_offset":2}"#.to_owned(),
                        )
                    } else {
                        ("200 OK", r#"{"status":"applied"}"#.to_owned())
                    }
                }
                "/api/live/end" => ("200 OK", r#"{"status":"ended"}"#.to_owned()),
                _ => ("404 Not Found", "{}".to_owned()),
            });

        let (stop_tx, stop_rx) = watch::channel(false);
        let uploader = Uploader::new(format!("http://{addr}"));
        let poller = spawn_poller(
            vec![tmp.path().to_path_buf()],
            uploader,
            Duration::from_millis(30),
            Duration::from_millis(20),
            stop_rx,
        );

        std::fs::write(tmp.path().join(BATTLELOBBY_FILE), b"lobby-1").expect("write lobby");
        std::fs::write(tmp.path().join(TRACKER_FILE), b"012345").expect("write tracker");
        std::fs::write(tmp.path().join(GAME_FILE), b"abcd").expect("write game");
        tokio::time::sleep(Duration::from_millis(220)).await;

        std::fs::write(tmp.path().join(DETAILS_FILE), b"done").expect("write details");
        tokio::time::sleep(Duration::from_millis(160)).await;

        let _ = stop_tx.send(true);
        let _ = poller.await;
        stop_http.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = server.join();

        let reqs = received.lock().expect("lock");
        assert!(reqs.iter().any(|r| r.path == "/api/lobby"));
        let tracker_resync = reqs.iter().find(|r| {
            r.path == "/api/live/chunk"
                && r.header("x-session") == Some("sess-abc")
                && r.header("x-stream") == Some("tracker")
                && r.header("x-offset") == Some("2")
        });
        assert!(
            tracker_resync.is_some(),
            "expected gap resync at offset 2: {reqs:?}"
        );
        assert_eq!(tracker_resync.expect("resync").body, b"2345");
        assert!(reqs.iter().any(|r| {
            r.path == "/api/live/chunk"
                && r.header("x-stream") == Some("game")
                && r.header("x-offset") == Some("0")
                && r.body == b"abcd"
        }));
        assert!(reqs.iter().any(|r| {
            r.path == "/api/live/end"
                && String::from_utf8_lossy(&r.body).contains(r#""session":"sess-abc""#)
        }));
    }

    #[test]
    fn read_stream_chunk_handles_truncation_and_missing_files() {
        let tmp = tempfile::tempdir().expect("tempdir");
        assert_eq!(
            read_stream_chunk(tmp.path(), TRACKER_FILE, 0).expect("missing"),
            None
        );

        let path = tmp.path().join(TRACKER_FILE);
        std::fs::write(&path, b"0123456789").expect("write");
        assert_eq!(
            read_stream_chunk(tmp.path(), TRACKER_FILE, 4).expect("tail"),
            Some(b"456789".to_vec())
        );

        // Mid-game truncation (`file_len < offset`): returns None cleanly without panicking.
        std::fs::write(&path, b"01").expect("truncate");
        assert_eq!(
            read_stream_chunk(tmp.path(), TRACKER_FILE, 10).expect("truncated"),
            None
        );
        // Same length as offset: returns None cleanly.
        assert_eq!(
            read_stream_chunk(tmp.path(), TRACKER_FILE, 2).expect("exact eof"),
            None
        );
    }

    #[test]
    fn read_active_lobby_skips_empty_and_oversized_files() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let lobby_path = tmp.path().join(BATTLELOBBY_FILE);

        std::fs::write(&lobby_path, b"").expect("write empty");
        assert_eq!(read_active_lobby(tmp.path()).expect("empty"), None);

        // Sparse file > MAX_LOBBY_BYTES avoids allocating gigabytes while triggering the cap.
        let f = std::fs::File::create(&lobby_path).expect("create oversized");
        f.set_len(MAX_LOBBY_BYTES + 1).expect("set_len");
        drop(f);
        assert_eq!(read_active_lobby(tmp.path()).expect("oversized"), None);
    }

    #[tokio::test]
    async fn rapid_game_switch_ends_old_session_and_resets_offsets() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (addr, received, stop_http, server) =
            spawn_test_server(|req| match req.path.as_str() {
                "/api/lobby" => {
                    let sess = if req.body == b"game-2" {
                        "sess-2"
                    } else {
                        "sess-1"
                    };
                    (
                        "202 Accepted",
                        format!(r#"{{"status":"ok","session":"{sess}"}}"#),
                    )
                }
                "/api/live/chunk" => ("200 OK", r#"{"status":"applied"}"#.to_owned()),
                "/api/live/end" => ("200 OK", r#"{"status":"ended"}"#.to_owned()),
                _ => ("404 Not Found", "{}".to_owned()),
            });

        let (stop_tx, stop_rx) = watch::channel(false);
        let uploader = Uploader::new(format!("http://{addr}"));
        let poller = spawn_poller(
            vec![tmp.path().to_path_buf()],
            uploader,
            Duration::from_millis(25),
            Duration::from_millis(15),
            stop_rx,
        );

        std::fs::write(tmp.path().join(BATTLELOBBY_FILE), b"game-1").expect("write game 1");
        std::fs::write(tmp.path().join(TRACKER_FILE), b"aaaaaa").expect("write tracker 1");
        tokio::time::sleep(Duration::from_millis(180)).await;

        // Back-to-back game switch without waiting for replay.details: smaller truncated stream.
        std::fs::write(tmp.path().join(BATTLELOBBY_FILE), b"game-2").expect("write game 2");
        std::fs::write(tmp.path().join(TRACKER_FILE), b"bb").expect("write tracker 2");
        tokio::time::sleep(Duration::from_millis(200)).await;

        // Remove details/lobby and start a third game reusing game-1 bytes (tests last_posted reset).
        std::fs::remove_file(tmp.path().join(BATTLELOBBY_FILE)).expect("remove lobby");
        tokio::time::sleep(Duration::from_millis(120)).await;
        std::fs::write(tmp.path().join(BATTLELOBBY_FILE), b"game-1").expect("write game 3");
        tokio::time::sleep(Duration::from_millis(180)).await;

        let _ = stop_tx.send(true);
        let _ = poller.await;
        stop_http.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = server.join();

        let reqs = received.lock().expect("lock");
        assert!(
            reqs.iter().any(|r| {
                r.path == "/api/live/end"
                    && String::from_utf8_lossy(&r.body).contains(r#""session":"sess-1""#)
            }),
            "expected /api/live/end for sess-1 on game switch: {reqs:?}"
        );
        assert!(
            reqs.iter().any(|r| {
                r.path == "/api/live/chunk"
                    && r.header("x-session") == Some("sess-2")
                    && r.header("x-stream") == Some("tracker")
                    && r.header("x-offset") == Some("0")
                    && r.body == b"bb"
            }),
            "expected sess-2 tracker offset reset to 0: {reqs:?}"
        );
        let lobby_bodies: Vec<&[u8]> = reqs
            .iter()
            .filter(|r| r.path == "/api/lobby")
            .map(|r| r.body.as_slice())
            .collect();
        assert_eq!(
            lobby_bodies,
            vec![
                b"game-1".as_slice(),
                b"game-2".as_slice(),
                b"game-1".as_slice()
            ],
            "expected game-1 bytes to re-post after session ended and cleared last_posted"
        );
    }

    #[test]
    fn should_skip_lobby_read_enforces_meta_match_and_racily_clean_window() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let path = tmp.path().join(BATTLELOBBY_FILE);
        std::fs::write(&path, b"abcdef").expect("write");
        let meta = std::fs::metadata(&path).expect("metadata");
        let mtime = meta.modified().expect("modified");
        let dir = tmp.path().to_path_buf();
        let last = (dir.clone(), meta.len(), mtime);

        // No previous snapshot -> always read.
        assert!(!should_skip_lobby_read(
            tmp.path(),
            &meta,
            None,
            mtime + Duration::from_secs(10),
        ));
        // Same dir/len/mtime and age >= 2s -> skip read.
        assert!(should_skip_lobby_read(
            tmp.path(),
            &meta,
            Some(&last),
            mtime + Duration::from_secs(2),
        ));
        assert!(should_skip_lobby_read(
            tmp.path(),
            &meta,
            Some(&last),
            mtime + Duration::from_secs(60),
        ));
        // Same dir/len/mtime but age < 2s (racily-clean) -> read.
        assert!(!should_skip_lobby_read(
            tmp.path(),
            &meta,
            Some(&last),
            mtime + Duration::from_millis(1999),
        ));
        // Future mtime (mtime > now) -> read.
        assert!(!should_skip_lobby_read(
            tmp.path(),
            &meta,
            Some(&last),
            mtime - Duration::from_secs(1),
        ));
        // Changed len -> read.
        let diff_len = (dir.clone(), meta.len() + 1, mtime);
        assert!(!should_skip_lobby_read(
            tmp.path(),
            &meta,
            Some(&diff_len),
            mtime + Duration::from_secs(10),
        ));
        // Changed mtime -> read.
        let diff_mtime = (dir.clone(), meta.len(), mtime - Duration::from_secs(1));
        assert!(!should_skip_lobby_read(
            tmp.path(),
            &meta,
            Some(&diff_mtime),
            mtime + Duration::from_secs(10),
        ));
        // Changed dir -> read.
        let diff_dir = (dir.join("other"), meta.len(), mtime);
        assert!(!should_skip_lobby_read(
            tmp.path(),
            &meta,
            Some(&diff_dir),
            mtime + Duration::from_secs(10),
        ));
    }
}
