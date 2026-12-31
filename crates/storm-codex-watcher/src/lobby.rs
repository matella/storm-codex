//! Live battlelobby watcher for standalone mode.
//!
//! Heroes of the Storm writes `TempWriteReplayP1/replay.server.battlelobby` while a game is
//! loading and keeps that file on disk after the game ends, alongside `replay.details`.
//! Polling skips any directory containing `replay.details`, waits for a short settle delay so
//! partial multi-pass writes are ignored, deduplicates identical bytes in memory, and posts
//! changes to `POST {base}/api/lobby`.

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::upload::Uploader;

/// Battlelobby file written by Heroes of the Storm during the loading screen.
pub const BATTLELOBBY_FILE: &str = "replay.server.battlelobby";
/// Companion file written once a game finishes; its presence marks the lobby as stale.
pub const DETAILS_FILE: &str = "replay.details";
/// Upper bound on battlelobby file size (matches the server's protection against bogus files).
pub const MAX_LOBBY_BYTES: u64 = 8 << 20;
/// Default poll interval for checking `TempWriteReplayP1`.
pub const DEFAULT_POLL_INTERVAL: Duration = Duration::from_millis(1500);
/// Default settle delay before re-reading to avoid posting a half-written file.
pub const DEFAULT_SETTLE_DELAY: Duration = Duration::from_millis(350);

/// Directories polled for `replay.server.battlelobby`.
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
    if dir.join(DETAILS_FILE).exists() {
        return Ok(None);
    }
    let path = dir.join(BATTLELOBBY_FILE);
    let file = match open_shared(&path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let len = file.metadata()?.len();
    if len == 0 || len > MAX_LOBBY_BYTES {
        return Ok(None);
    }
    let mut bytes = Vec::with_capacity(len as usize);
    file.take(MAX_LOBBY_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() as u64 > MAX_LOBBY_BYTES {
        return Ok(None);
    }
    Ok(Some(bytes))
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

/// Spawns a background poller that watches `dirs` and posts settled lobby bytes to `/api/lobby`.
pub fn spawn_poller(
    dirs: Vec<PathBuf>,
    uploader: Uploader,
    poll_interval: Duration,
    settle_delay: Duration,
    mut stop: watch::Receiver<bool>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut last_posted: Option<Vec<u8>> = None;
        loop {
            if *stop.borrow() {
                return;
            }
            let found = {
                let dirs = dirs.clone();
                tokio::task::spawn_blocking(move || {
                    for dir in dirs {
                        match read_active_lobby(&dir) {
                            Ok(Some(bytes)) => return Some((dir, bytes)),
                            Ok(None) => {}
                            Err(e) => {
                                tracing::debug!(dir = %dir.display(), error = %e, "lobby read skipped");
                            }
                        }
                    }
                    None
                })
                .await
                .ok()
                .flatten()
            };

            if let Some((dir, first)) = found {
                if last_posted.as_deref() != Some(first.as_slice()) {
                    tokio::select! {
                        () = tokio::time::sleep(settle_delay) => {}
                        _ = stop.wait_for(|s| *s) => return,
                    }
                    let second = {
                        let dir = dir.clone();
                        tokio::task::spawn_blocking(move || read_active_lobby(&dir))
                            .await
                            .ok()
                            .and_then(Result::ok)
                            .flatten()
                    };
                    if let Some(bytes) = second.filter(|b| b == &first) {
                        match uploader.post_lobby(bytes).await {
                            Ok(status @ 200..=299) => {
                                tracing::debug!(
                                    dir = %dir.display(),
                                    status,
                                    "live lobby posted"
                                );
                                last_posted = Some(first);
                            }
                            Ok(status) => {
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

            tokio::select! {
                () = tokio::time::sleep(poll_interval) => {}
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
        use std::io::{Read, Write};

        let tmp = tempfile::tempdir().expect("tempdir");
        let received: Arc<Mutex<Vec<Vec<u8>>>> = Arc::new(Mutex::new(Vec::new()));
        let rec_clone = received.clone();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        listener.set_nonblocking(true).expect("nonblocking");
        let stop_http = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_http_clone = stop_http.clone();

        let server = std::thread::spawn(move || {
            while !stop_http_clone.load(std::sync::atomic::Ordering::Relaxed) {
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
                                    for line in head.lines() {
                                        if let Some(v) = line
                                            .to_ascii_lowercase()
                                            .strip_prefix("content-length:")
                                        {
                                            content_len = v.trim().parse().unwrap_or(0);
                                        }
                                    }
                                }
                            }
                            if let Some(end) = header_end {
                                if buf.len() >= end + content_len {
                                    rec_clone
                                        .lock()
                                        .expect("lock")
                                        .push(buf[end..end + content_len].to_vec());
                                    break;
                                }
                            }
                        }
                        let _ = stream.write_all(
                            b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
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

        std::fs::write(tmp.path().join(BATTLELOBBY_FILE), b"game-1").expect("write game 1");
        tokio::time::sleep(Duration::from_millis(180)).await;
        assert_eq!(*received.lock().expect("lock"), vec![b"game-1".to_vec()]);

        std::fs::write(tmp.path().join(BATTLELOBBY_FILE), b"game-2").expect("write game 2");
        tokio::time::sleep(Duration::from_millis(180)).await;
        assert_eq!(
            *received.lock().expect("lock"),
            vec![b"game-1".to_vec(), b"game-2".to_vec()]
        );

        let _ = stop_tx.send(true);
        let _ = poller.await;
        stop_http.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = server.join();
    }
}
