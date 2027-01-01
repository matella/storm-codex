//! Upload client for `POST {base}/api/upload` (protocol of `client-rs`).
//!
//! The request body is the raw replay (`Content-Type: application/octet-stream`); the file
//! name travels percent-encoded in `X-Filename`. Answers map to [`UploadResult`]:
//! 2xx → `Uploaded` (except a body `{"status":"parse_failed", "error_class": c}`, the server's
//! answer for a stored replay that gave no match → `Rejected("not_imported_c")`), 409 →
//! `Duplicate`, content errors (400, 413, 415, 422) → `Rejected(code)`, the `error` code of the
//! server's `{"error": code}` body, else `http_<status>` (never retried); network error, 5xx and any other 4xx (auth, config,
//! rate limit) → retried with a `2^n` backoff, `Retryable` once [`MAX_ATTEMPTS`] are spent.
//! A `Retryable` file must not be recorded in the ledger. An optional bearer token
//! ([`Uploader::with_token`]) is sent as `Authorization: Bearer <token>`.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tokio::time::sleep;

/// Attempts per file before giving up with [`UploadResult::Retryable`].
pub const MAX_ATTEMPTS: u32 = 5;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
/// Rejection reasons are codes stored in the ledger: guard their length.
const MAX_REASON_CHARS: usize = 500;
/// Maximum replay file size accepted before reading into memory (matches the server's 64 MiB upload cap).
pub const MAX_REPLAY_BYTES: u64 = 64 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UploadResult {
    Uploaded,
    Duplicate,
    /// Refused by the server, with a code (`<server code>`, `not_imported_<class>` or
    /// `http_<status>`), never prose.
    Rejected(String),
    /// Network error or 5xx still failing after every attempt (or the file was unreadable).
    Retryable(String),
}

impl std::fmt::Debug for Uploader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print the token.
        f.debug_struct("Uploader")
            .field("url", &self.url)
            .field("lobby_url", &self.lobby_url)
            .field("live_chunk_url", &self.live_chunk_url)
            .field("live_end_url", &self.live_end_url)
            .field("backoff_unit", &self.backoff_unit)
            .field("token", &self.token.as_ref().map(|_| "<redacted>"))
            .finish_non_exhaustive()
    }
}

/// Reply of `POST /api/live/chunk`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveChunkReply {
    Ok,
    /// Server is missing bytes starting at `expected_offset` (HTTP 409).
    Gap(u64),
    Rejected(u16),
}

#[derive(Clone)]
pub struct Uploader {
    url: String,
    lobby_url: String,
    live_chunk_url: String,
    live_end_url: String,
    agent: Arc<ureq::Agent>,
    backoff_unit: Duration,
    token: Option<Arc<str>>,
}

impl Uploader {
    /// `base_url` is the server root (e.g. `http://127.0.0.1:8080`); a trailing `/` is ignored.
    pub fn new(base_url: String) -> Self {
        let base = base_url.trim_end_matches('/');
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(REQUEST_TIMEOUT))
            .http_status_as_error(false)
            .build();
        Uploader {
            url: format!("{base}/api/upload"),
            lobby_url: format!("{base}/api/lobby"),
            live_chunk_url: format!("{base}/api/live/chunk"),
            live_end_url: format!("{base}/api/live/end"),
            agent: Arc::new(config.into()),
            backoff_unit: Duration::from_secs(1),
            token: None,
        }
    }

    /// Sends `Authorization: Bearer <token>` with every upload.
    pub fn with_token(mut self, token: String) -> Self {
        self.token = Some(token.into());
        self
    }

    /// Scales the retry backoff (`unit * 2^n`, default unit 1 s). Meant for tests.
    pub fn with_backoff_unit(mut self, unit: Duration) -> Self {
        self.backoff_unit = unit;
        self
    }

    /// Reads and uploads one replay, with retries.
    pub async fn upload(&self, path: &Path) -> UploadResult {
        let name = file_name(path);
        match tokio::fs::metadata(path).await {
            Ok(meta) if meta.len() > MAX_REPLAY_BYTES => {
                return UploadResult::Rejected("http_413".into());
            }
            Ok(_) => {}
            Err(e) => return UploadResult::Retryable(format!("read error: {e}")),
        }
        match tokio::fs::read(path).await {
            Ok(bytes) => self.upload_bytes(&name, bytes).await,
            Err(e) => UploadResult::Retryable(format!("read error: {e}")),
        }
    }

    /// Uploads bytes already read from disk under `file_name`, with retries.
    pub async fn upload_bytes(&self, file_name: &str, bytes: Vec<u8>) -> UploadResult {
        let bytes: Arc<[u8]> = bytes.into();
        let header = encode_filename(file_name);
        let mut last_error = String::new();

        for attempt in 1..=MAX_ATTEMPTS {
            match self.attempt(&header, bytes.clone()).await {
                Attempt::Done(result) => return result,
                Attempt::Retry(error) => {
                    tracing::warn!(file = file_name, attempt, %error, "upload attempt failed");
                    last_error = error;
                }
            }
            if attempt < MAX_ATTEMPTS {
                sleep(self.backoff_unit * 2u32.pow(attempt)).await;
            }
        }
        UploadResult::Retryable(format!("after {MAX_ATTEMPTS} attempts: {last_error}"))
    }

    async fn attempt(&self, header: &str, bytes: Arc<[u8]>) -> Attempt {
        let agent = self.agent.clone();
        let url = self.url.clone();
        let header = header.to_string();
        let token = self.token.clone();
        let sent = tokio::task::spawn_blocking(move || -> Result<(u16, String), String> {
            let mut request = agent
                .post(&url)
                .header("Content-Type", "application/octet-stream")
                .header("X-Filename", &header);
            if let Some(token) = token {
                request = request.header("Authorization", &format!("Bearer {token}"));
            }
            let mut response = request
                .send(&bytes[..])
                .map_err(|e| format!("network error: {e}"))?;
            let status = response.status().as_u16();
            let body = response
                .body_mut()
                .read_to_string()
                .map_err(|e| format!("reading response body: {e}"))?;
            Ok((status, body))
        })
        .await;

        match sent {
            Ok(Ok((status, body))) => classify(status, body),
            Ok(Err(error)) => Attempt::Retry(error),
            Err(join) => Attempt::Retry(format!("upload task failed: {join}")),
        }
    }

    /// Posts raw `replay.server.battlelobby` bytes to `POST {base}/api/lobby` (single attempt).
    /// Returns `(status_code, optional_session_hash)` parsed from JSON `{"session": ...}`.
    pub async fn post_lobby(&self, bytes: Vec<u8>) -> Result<(u16, Option<String>), String> {
        let agent = self.agent.clone();
        let url = self.lobby_url.clone();
        let token = self.token.clone();
        tokio::task::spawn_blocking(move || -> Result<(u16, Option<String>), String> {
            let mut request = agent
                .post(&url)
                .header("Content-Type", "application/octet-stream");
            if let Some(token) = token {
                request = request.header("Authorization", &format!("Bearer {token}"));
            }
            let mut response = request
                .send(&bytes[..])
                .map_err(|e| format!("network error: {e}"))?;
            let status = response.status().as_u16();
            let body = response.body_mut().read_to_string().unwrap_or_default();
            let session = serde_json::from_str::<serde_json::Value>(&body)
                .ok()
                .and_then(|v| v.get("session").and_then(|s| s.as_str()).map(str::to_owned))
                .filter(|s| !s.is_empty());
            Ok((status, session))
        })
        .await
        .map_err(|e| format!("lobby upload task failed: {e}"))?
    }

    /// Posts one appended byte chunk of `replay.tracker.events` (`"tracker"`) or
    /// `replay.game.events` (`"game"`) to `POST {base}/api/live/chunk`.
    pub async fn post_live_chunk(
        &self,
        session: &str,
        stream: &str,
        offset: u64,
        bytes: Vec<u8>,
    ) -> Result<LiveChunkReply, String> {
        let agent = self.agent.clone();
        let url = self.live_chunk_url.clone();
        let token = self.token.clone();
        let session = session.to_owned();
        let stream = stream.to_owned();
        let offset_str = offset.to_string();
        tokio::task::spawn_blocking(move || -> Result<LiveChunkReply, String> {
            let mut request = agent
                .post(&url)
                .header("Content-Type", "application/octet-stream")
                .header("X-Session", &session)
                .header("X-Stream", &stream)
                .header("X-Offset", &offset_str);
            if let Some(token) = token {
                request = request.header("Authorization", &format!("Bearer {token}"));
            }
            let mut response = request
                .send(&bytes[..])
                .map_err(|e| format!("network error: {e}"))?;
            let status = response.status().as_u16();
            if (200..=299).contains(&status) {
                return Ok(LiveChunkReply::Ok);
            }
            if status == 409 {
                let body = response.body_mut().read_to_string().unwrap_or_default();
                if let Some(expected) = serde_json::from_str::<serde_json::Value>(&body)
                    .ok()
                    .and_then(|v| v.get("expected_offset").and_then(|n| n.as_u64()))
                {
                    return Ok(LiveChunkReply::Gap(expected));
                }
            }
            Ok(LiveChunkReply::Rejected(status))
        })
        .await
        .map_err(|e| format!("live chunk task failed: {e}"))?
    }

    /// Signals end of a live game session (`POST {base}/api/live/end`).
    pub async fn post_live_end(&self, session: &str) -> Result<u16, String> {
        let agent = self.agent.clone();
        let url = self.live_end_url.clone();
        let token = self.token.clone();
        let payload = serde_json::json!({ "session": session }).to_string();
        tokio::task::spawn_blocking(move || -> Result<u16, String> {
            let mut request = agent.post(&url).header("Content-Type", "application/json");
            if let Some(token) = token {
                request = request.header("Authorization", &format!("Bearer {token}"));
            }
            let response = request
                .send(payload.as_bytes())
                .map_err(|e| format!("network error: {e}"))?;
            Ok(response.status().as_u16())
        })
        .await
        .map_err(|e| format!("live end task failed: {e}"))?
    }
}

enum Attempt {
    Done(UploadResult),
    Retry(String),
}

/// 4xx statuses that mean "this file's content is refused" (bad request, too large,
/// unsupported media type, unprocessable replay). Every other 4xx (401, 403, 404, 408,
/// 429, ...) is an auth/config/transient problem: retried, never recorded as rejected, so a
/// misconfigured server cannot poison the whole archive.
const CONTENT_REJECTIONS: [u16; 4] = [400, 413, 415, 422];

fn classify(status: u16, body: String) -> Attempt {
    match status {
        200..=299 => Attempt::Done(match parse_failed_class(&body) {
            Some(class) => UploadResult::Rejected(not_imported_reason(&class)),
            None => UploadResult::Uploaded,
        }),
        409 => Attempt::Done(UploadResult::Duplicate),
        s if CONTENT_REJECTIONS.contains(&s) => Attempt::Done(UploadResult::Rejected(
            error_code(&body).unwrap_or_else(|| format!("http_{status}")),
        )),
        _ => {
            let snippet: String = body.trim().chars().take(MAX_REASON_CHARS).collect();
            Attempt::Retry(format!("HTTP {status}: {snippet}"))
        }
    }
}

/// `not_imported_<class>`, or `not_imported` alone when the class is not code-shaped.
fn not_imported_reason(class: &str) -> String {
    if is_code(class) {
        format!("not_imported_{class}")
    } else {
        "not_imported".into()
    }
}

/// The `error` code of a `{"error": code}` body, when it is code-shaped and within
/// [`MAX_REASON_CHARS`]; `None` for any other body (HTML, prose, other JSON).
fn error_code(body: &str) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Answer {
        error: Option<String>,
    }
    let code = serde_json::from_str::<Answer>(body).ok()?.error?;
    (is_code(&code) && code.len() <= MAX_REASON_CHARS).then_some(code)
}

/// Non-empty, every byte in `[a-z0-9_]`. Private twin of
/// `crates/storm-codex-server/src/api_error.rs::is_code`: the watcher does not depend on the
/// server crate, so keep the two in step.
fn is_code(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// The error class of a storm-codex-server `200 {"status":"parse_failed", "error_class": ...}`
/// answer (`"parse_failed"` when the class is missing): the file was stored but no match came
/// out of it (too old, unsupported mode, stats failure...). Any other body is a success.
fn parse_failed_class(body: &str) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Answer {
        status: Option<String>,
        error_class: Option<String>,
    }
    let answer: Answer = serde_json::from_str(body).ok()?;
    if answer.status.as_deref() != Some("parse_failed") {
        return None;
    }
    let class: String = answer
        .error_class
        .unwrap_or_else(|| "parse_failed".into())
        .chars()
        .take(MAX_REASON_CHARS)
        .collect();
    Some(class)
}

/// Percent-encodes a file name for the `X-Filename` header: ASCII alphanumerics and
/// `.-_ ()` are kept, every other byte of the UTF-8 name becomes `%XX`.
pub fn encode_filename(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || b".-_ ()".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub(crate) fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reason(status: u16, body: &str) -> String {
        match classify(status, body.to_string()) {
            Attempt::Done(UploadResult::Rejected(reason)) => reason,
            _ => panic!("expected a rejection"),
        }
    }

    #[test]
    fn rejection_uses_the_server_code() {
        assert_eq!(reason(400, r#"{"error":"bad_json"}"#), "bad_json");
    }

    #[test]
    fn rejection_without_a_code_is_http_status() {
        assert_eq!(reason(413, "<html>Payload Too Large</html>"), "http_413");
        assert_eq!(reason(415, ""), "http_415");
    }

    #[test]
    fn rejection_with_a_prose_error_is_http_status() {
        assert_eq!(reason(400, r#"{"error":"some prose"}"#), "http_400");
        assert_eq!(reason(422, r#"{"error":7}"#), "http_422");
    }

    #[test]
    fn parse_failed_is_not_imported_class() {
        assert_eq!(
            reason(
                200,
                r#"{"status":"parse_failed","error_class":"incomplete"}"#
            ),
            "not_imported_incomplete"
        );
        assert_eq!(
            reason(200, r#"{"status":"parse_failed"}"#),
            "not_imported_parse_failed"
        );
    }

    #[test]
    fn parse_failed_with_a_non_code_class_is_not_imported() {
        assert_eq!(
            reason(200, r#"{"status":"parse_failed","error_class":"Too Old!"}"#),
            "not_imported"
        );
    }

    #[tokio::test]
    #[allow(clippy::expect_used)]
    async fn post_lobby_sends_raw_bytes_and_bearer_token() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            let mut header_end = None;
            let mut content_len = 0usize;
            loop {
                let n = stream.read(&mut chunk).expect("read");
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                if header_end.is_none() {
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = Some(pos + 4);
                        let head = String::from_utf8_lossy(&buf[..pos]);
                        for line in head.lines() {
                            if let Some(v) =
                                line.to_ascii_lowercase().strip_prefix("content-length:")
                            {
                                content_len = v.trim().parse().unwrap_or(0);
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
            let req = String::from_utf8_lossy(&buf).into_owned();
            let body = r#"{"status":"ok","session":"abc123"}"#;
            let resp = format!(
                "HTTP/1.1 202 Accepted\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
            req
        });
        let uploader = Uploader::new(format!("http://{addr}")).with_token("secret-tok".into());
        let (status, session) = uploader
            .post_lobby(b"lobby-bytes".to_vec())
            .await
            .expect("post_lobby");
        assert_eq!(status, 202);
        assert_eq!(session.as_deref(), Some("abc123"));
        let req = server.join().expect("join");
        assert!(req.starts_with("POST /api/lobby HTTP/1.1"));
        assert!(req
            .to_ascii_lowercase()
            .contains("authorization: bearer secret-tok"));
        assert!(req.ends_with("lobby-bytes"));
    }

    #[tokio::test]
    #[allow(clippy::expect_used)]
    async fn post_live_chunk_and_end_handle_ok_gap_and_json() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = std::thread::spawn(move || {
            let mut seen = Vec::new();
            let responses = [
                ("200 OK", r#"{"status":"applied"}"#),
                ("409 Conflict", r#"{"status":"gap","expected_offset":42}"#),
                ("200 OK", r#"{"status":"ended"}"#),
            ];
            for (st, body) in responses {
                let (mut stream, _) = listener.accept().expect("accept");
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let mut header_end = None;
                let mut content_len = 0usize;
                loop {
                    let n = stream.read(&mut chunk).expect("read");
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if header_end.is_none() {
                        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            header_end = Some(pos + 4);
                            let head = String::from_utf8_lossy(&buf[..pos]);
                            for line in head.lines() {
                                if let Some(v) =
                                    line.to_ascii_lowercase().strip_prefix("content-length:")
                                {
                                    content_len = v.trim().parse().unwrap_or(0);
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
                seen.push(String::from_utf8_lossy(&buf).into_owned());
                let resp = format!(
                    "HTTP/1.1 {st}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
            }
            seen
        });
        let uploader = Uploader::new(format!("http://{addr}")).with_token("tok".into());
        assert_eq!(
            uploader
                .post_live_chunk("sess1", "tracker", 0, b"ev1".to_vec())
                .await
                .expect("chunk ok"),
            LiveChunkReply::Ok
        );
        assert_eq!(
            uploader
                .post_live_chunk("sess1", "game", 100, b"ev2".to_vec())
                .await
                .expect("chunk gap"),
            LiveChunkReply::Gap(42)
        );
        assert_eq!(uploader.post_live_end("sess1").await.expect("end"), 200);
        let seen = server.join().expect("join");
        assert!(seen[0].starts_with("POST /api/live/chunk HTTP/1.1"));
        assert!(seen[0].to_ascii_lowercase().contains("x-session: sess1"));
        assert!(seen[0].to_ascii_lowercase().contains("x-stream: tracker"));
        assert!(seen[0].to_ascii_lowercase().contains("x-offset: 0"));
        assert!(seen[1].to_ascii_lowercase().contains("x-stream: game"));
        assert!(seen[2].starts_with("POST /api/live/end HTTP/1.1"));
        assert!(seen[2].contains(r#""session":"sess1""#));
    }
}
