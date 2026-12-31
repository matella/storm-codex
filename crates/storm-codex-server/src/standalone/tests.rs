//! Standalone mode: router tests (`tower::ServiceExt`, no listener) and DB-backed tests
//! (skipped without `DATABASE_URL`, like `api_tests`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::{config::Config, AppState};
use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use storm_codex_watcher::backfill::{self, Progress};
use storm_codex_watcher::ledger::Ledger;
use storm_codex_watcher::upload::{UploadResult, Uploader};
use tower::util::ServiceExt;

pub(crate) fn test_config(dir: &Path) -> Config {
    Config {
        database_url: String::new(),
        bind_addr: "127.0.0.1:0".into(),
        archive_dir: dir.join("archive"),
        raw_cache_dir: dir.join("raw-cache"),
        raw_cache_max_bytes: 64 * 1024 * 1024,
        admin_token: None,
        web_dir: None,
        azure_push_url: None,
        azure_push_token: None,
        refdata_url: None,
        standalone: true,
        referential_file: None,
        ledger_file: None,
        images_dir: dir.join("images"),
        patch_image_max_file_bytes: 8 * 1024 * 1024,
        patch_image_cache_max_bytes: 200 * 1024 * 1024,
        minimaps_bundle_dir: dir.join("minimaps"),
        patch_webhook_url: None,
    }
}

/// App state whose pool never reaches a database (unroutable port, 1 s acquire timeout):
/// enough for the routes and orchestrator steps that do not need Postgres.
pub(super) fn lazy_state(dir: &Path, standalone: Option<StandaloneState>) -> AppState {
    let cfg = test_config(dir);
    std::fs::create_dir_all(&cfg.archive_dir).unwrap();
    let db = sqlx::postgres::PgPoolOptions::new()
        .acquire_timeout(Duration::from_secs(1))
        .connect_lazy("postgres://nobody:nothing@127.0.0.1:1/none")
        .unwrap();
    let mut state = crate::test_app_state(cfg, db);
    state.standalone = standalone.map(Arc::new);
    state
}

fn app(state: &AppState) -> Router {
    crate::app_router(state.clone())
}

/// Sends `req` (with `Host: 127.0.0.1` unless the test set one).
async fn send(app: &Router, mut req: Request<Body>) -> (StatusCode, serde_json::Value) {
    if !req.headers().contains_key(header::HOST) {
        req.headers_mut()
            .insert(header::HOST, "127.0.0.1".parse().unwrap());
    }
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (status, json)
}

async fn get_status(app: &Router) -> serde_json::Value {
    let (code, v) = send(
        app,
        Request::get("/api/standalone/status")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    v
}

#[tokio::test]
async fn reference_status_is_standalone_only_and_has_an_opaque_string_revision() {
    let tmp = tempfile::tempdir().unwrap();
    let req = || {
        Request::get("/api/standalone/reference")
            .body(Body::empty())
            .unwrap()
    };
    assert_eq!(
        send(&app(&lazy_state(tmp.path(), None)), req()).await.0,
        StatusCode::NOT_FOUND
    );
    let state = lazy_state(
        tmp.path(),
        Some(StandaloneState::new(&test_config(tmp.path()))),
    );
    let (code, status) = send(&app(&state), req()).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(
        status,
        serde_json::json!({
            "enabled": true, "phase": "waiting", "version": null, "revision": status["revision"],
            "artwork": false, "locale": "en", "locales": []
        })
    );
    assert!(status["revision"].as_str().is_some_and(|s| !s.is_empty()));
}

/// Polls the status until `ok` holds (panics after `secs`).
async fn wait_status(
    app: &Router,
    secs: u64,
    ok: impl Fn(&serde_json::Value) -> bool,
) -> serde_json::Value {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
    loop {
        let v = get_status(app).await;
        if ok(&v) {
            return v;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "status never matched: {v}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn put_folders(folders: &[&str]) -> Request<Body> {
    Request::put("/api/standalone/folders")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            serde_json::json!({ "folders": folders }).to_string(),
        ))
        .unwrap()
}

#[cfg(windows)]
#[test]
fn only_plain_local_folders_are_accepted() {
    use super::is_plain_local_folder as ok;

    assert!(ok(Path::new(r"C:\Users\me\Replays")));
    assert!(!ok(Path::new(r"\\server\share\Replays")));
    assert!(!ok(Path::new(r"\\?\UNC\server\share")));
    assert!(!ok(Path::new(r"\\?\C:\Users\me\Replays")));
    assert!(!ok(Path::new(r"\\.\pipe\x")));
    assert!(!ok(Path::new(r"relative\dir")));
}

/// A replay file whose mtime is old enough for the backfill (> 2 s).
pub(crate) fn old_replay(dir: &Path, name: &str, content: &[u8]) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, content).unwrap();
    let f = std::fs::File::options().write(true).open(&path).unwrap();
    f.set_modified(SystemTime::now() - Duration::from_secs(60))
        .unwrap();
    path
}

#[tokio::test]
async fn status_is_404_when_not_standalone() {
    let tmp = tempfile::tempdir().unwrap();
    let app = app(&lazy_state(tmp.path(), None));
    for req in [
        Request::get("/api/standalone/status")
            .body(Body::empty())
            .unwrap(),
        put_folders(&[]),
        Request::post("/api/standalone/rescan")
            .body(Body::empty())
            .unwrap(),
        Request::post("/api/standalone/shutdown")
            .body(Body::empty())
            .unwrap(),
    ] {
        let path = req.uri().path().to_string();
        assert_eq!(send(&app, req).await.0, StatusCode::NOT_FOUND, "{path}");
    }
}

#[tokio::test]
async fn status_reports_no_folders_phase_when_none_found() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = test_config(tmp.path());
    let st = StandaloneState::new(&cfg).with_detector(Vec::new);
    let state = lazy_state(tmp.path(), Some(st));
    let app = app(&state);
    let _task = spawn(state.clone(), "http://127.0.0.1:1".into());
    let v = wait_status(&app, 10, |v| v["phase"] == "no-folders").await;
    assert_eq!(v["folders"], serde_json::json!([]));
    // no saved extra folder: an empty list, never missing
    assert_eq!(v["extraFolders"], serde_json::json!([]));
    assert_eq!(v["total"], 0);
    assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(v["dataDir"], tmp.path().to_string_lossy().as_ref());
    for key in [
        "done",
        "duplicates",
        "rejected",
        "failed",
        "freeBytes",
        "neededBytes",
    ] {
        assert!(v.get(key).is_some(), "missing {key}: {v}");
    }
}

#[test]
fn status_carries_the_saved_extra_folders() {
    let tmp = tempfile::tempdir().unwrap();
    let st = StandaloneState::new(&test_config(tmp.path()));
    assert_eq!(st.status().extra_folders, Vec::<String>::new());
    st.set_folders(&[tmp.path().join("found")]);
    st.set_extra_folders(&["D:/Backup".to_string()]);
    let v = serde_json::to_value(st.status()).unwrap();
    assert_eq!(v["extraFolders"], serde_json::json!(["D:/Backup"]));
    // the effective list is separate: the saved extras are not mixed into it
    assert_eq!(
        v["folders"],
        serde_json::json!([tmp.path().join("found").to_string_lossy()])
    );
}

/// Stub `/api/upload`: `a*` uploaded, `b*` duplicate, `c*` rejected (400 `{"error":"corrupt"}`).
async fn stub_upload_server() -> String {
    use axum::http::HeaderMap;
    let route = axum::routing::post(|headers: HeaderMap| async move {
        let name = headers
            .get("x-filename")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        match name.chars().next() {
            Some('a') => (StatusCode::OK, "{}".to_string()),
            Some('b') => (StatusCode::CONFLICT, "{}".to_string()),
            _ => (
                StatusCode::BAD_REQUEST,
                r#"{"error":"corrupt"}"#.to_string(),
            ),
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, Router::new().route("/api/upload", route)).await;
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn status_counts_follow_progress() {
    let tmp = tempfile::tempdir().unwrap();
    let replays = tmp.path().join("replays");
    std::fs::create_dir_all(&replays).unwrap();
    for name in [
        "a1.StormReplay",
        "a2.StormReplay",
        "b1.StormReplay",
        "c1.StormReplay",
    ] {
        old_replay(&replays, name, name.as_bytes());
    }
    let base = stub_upload_server().await;
    let uploader = Uploader::new(base).with_backoff_unit(Duration::from_millis(1));
    let mut ledger = Ledger::open(&tmp.path().join("uploaded.json")).unwrap();
    let candidates = backfill::pending_files(&[replays], &ledger);
    let progress = Arc::new(Progress::new(candidates.len()));

    let cfg = test_config(tmp.path());
    let st = StandaloneState::new(&cfg);
    st.start_run(progress.clone());
    let state = lazy_state(tmp.path(), Some(st));
    let app = app(&state);

    let initial = get_status(&app).await;
    assert_eq!(initial["phase"], "importing");
    assert_eq!(initial["total"], 4);
    assert_eq!(initial["done"], 0);
    backfill::run_pending(candidates, &uploader, &mut ledger, &progress).await;
    let v = get_status(&app).await;
    assert_eq!(v["total"], 4);
    assert_eq!(v["done"], 4);
    assert_eq!(v["duplicates"], 1);
    assert_eq!(
        v["rejected"],
        serde_json::json!([{ "file": "c1.StormReplay", "reason": "corrupt" }])
    );
    assert_eq!(v["failed"], serde_json::json!([]));

    // live watcher outcomes add up with the backfill run
    let st = state.standalone.as_ref().unwrap();
    st.record_live("d1.StormReplay", &UploadResult::Duplicate);
    st.record_live("e1.StormReplay", &UploadResult::Retryable("down".into()));
    let v = get_status(&app).await;
    assert_eq!(v["total"], 6);
    assert_eq!(v["done"], 6);
    assert_eq!(v["duplicates"], 2);
    assert_eq!(v["failed"], serde_json::json!(["e1.StormReplay"]));
}

#[tokio::test]
async fn put_folders_rejects_what_is_not_a_directory() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("file.txt");
    std::fs::write(&file, "x").unwrap();
    let cfg = test_config(tmp.path());
    let state = lazy_state(tmp.path(), Some(StandaloneState::new(&cfg)));
    let app = app(&state);
    let missing = tmp.path().join("missing");
    for bad in [file.to_string_lossy(), missing.to_string_lossy(), "".into()] {
        let (code, v) = send(&app, put_folders(&[bad.as_ref()])).await;
        assert_eq!(code, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(
            v,
            serde_json::json!({"error": "not_a_folder", "folder": bad.as_ref()})
        );
    }
}

#[tokio::test]
async fn put_folders_bounds_the_list_and_the_body() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = test_config(tmp.path());
    let state = lazy_state(tmp.path(), Some(StandaloneState::new(&cfg)));
    let app = app(&state);
    let dir = tmp.path().to_string_lossy().into_owned();
    let many = vec![dir.as_str(); 65];
    let (code, v) = send(&app, put_folders(&many)).await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    assert_eq!(
        v,
        serde_json::json!({"error": "too_many_folders", "max": 64})
    );
    let huge = "x".repeat(65 * 1024);
    let (code, _) = send(&app, put_folders(&[&huge])).await;
    assert_eq!(code, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn rescan_is_accepted_and_queued() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = test_config(tmp.path());
    let state = lazy_state(tmp.path(), Some(StandaloneState::new(&cfg)));
    let mut commands = state.standalone.as_ref().unwrap().take_commands().unwrap();
    let app = app(&state);
    let (code, _) = send(
        &app,
        Request::post("/api/standalone/rescan")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(code, StatusCode::ACCEPTED);
    assert!(matches!(commands.try_recv(), Ok(Command::Rescan)));
}

#[tokio::test]
async fn rescan_fails_when_the_worker_queue_is_closed() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = test_config(tmp.path());
    let state = lazy_state(tmp.path(), Some(StandaloneState::new(&cfg)));
    drop(state.standalone.as_ref().unwrap().take_commands().unwrap());
    let app = app(&state);
    let (code, v) = send(
        &app,
        Request::post("/api/standalone/rescan")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(code, StatusCode::SERVICE_UNAVAILABLE, "{v}");
}

#[tokio::test]
async fn shutdown_triggers_the_graceful_stop() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = test_config(tmp.path());
    let state = lazy_state(tmp.path(), Some(StandaloneState::new(&cfg)));
    let st = state.standalone.clone().unwrap();
    let app = app(&state);
    let (code, _) = send(
        &app,
        Request::post("/api/standalone/shutdown")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(code, StatusCode::ACCEPTED);
    tokio::time::timeout(Duration::from_secs(1), st.shutdown_requested())
        .await
        .expect("shutdown notified");
}

#[tokio::test]
async fn foreign_host_headers_are_refused_on_every_route() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = test_config(tmp.path());
    let state = lazy_state(tmp.path(), Some(StandaloneState::new(&cfg)));
    let st = state.standalone.clone().unwrap();
    st.set_port(8088);
    let app = app(&state);
    let routes = || {
        [
            (Method::GET, "/api/standalone/status"),
            (Method::HEAD, "/api/standalone/status"),
            (Method::PUT, "/api/standalone/folders"),
            (Method::POST, "/api/standalone/rescan"),
            (Method::POST, "/api/standalone/shutdown"),
        ]
    };
    for host in [
        "evil.com",
        "127.0.0.1.evil.com",
        "localhost.evil.com:8088",
        "LOCALHOST:8088",
        "127.0.0.1:9999",
    ] {
        for (method, path) in routes() {
            let req = Request::builder()
                .method(method.clone())
                .uri(path)
                .header(header::HOST, host)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"folders":[]}"#))
                .unwrap();
            assert_eq!(
                send(&app, req).await.0,
                StatusCode::FORBIDDEN,
                "{method} {path} Host {host}"
            );
        }
    }
    // no request reached a handler
    assert!(
        tokio::time::timeout(Duration::from_millis(50), st.shutdown_requested())
            .await
            .is_err()
    );
    for host in [
        "127.0.0.1:8088",
        "localhost:8088",
        "[::1]:8088",
        "127.0.0.1",
    ] {
        let req = Request::get("/api/standalone/status")
            .header(header::HOST, host)
            .body(Body::empty())
            .unwrap();
        assert_eq!(send(&app, req).await.0, StatusCode::OK, "Host {host}");
    }
}

#[tokio::test]
async fn cross_origin_writes_are_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let cfg = test_config(tmp.path());
    let state = lazy_state(tmp.path(), Some(StandaloneState::new(&cfg)));
    let st = state.standalone.clone().unwrap();
    // the app's pages are served from the bound port: their Origin carries it
    st.set_port(8088);
    let app = app(&state);
    let (code, _) = send(
        &app,
        Request::post("/api/standalone/shutdown")
            .header(header::ORIGIN, "https://evil.example")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(code, StatusCode::FORBIDDEN);
    assert!(
        tokio::time::timeout(Duration::from_millis(100), st.shutdown_requested())
            .await
            .is_err(),
        "a cross-origin request must not stop the server"
    );
    // the app's own pages (loopback origin) may write
    let (code, _) = send(
        &app,
        Request::post("/api/standalone/rescan")
            .header(header::ORIGIN, "http://127.0.0.1:8088")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(code, StatusCode::ACCEPTED);
}

/// The served app as `run` builds it, with a front-end folder holding the app page.
fn full_app(dir: &Path, standalone: bool) -> (AppState, Router) {
    let web = dir.join("web");
    std::fs::create_dir_all(web.join("app")).unwrap();
    std::fs::create_dir_all(web.join("overlay")).unwrap();
    std::fs::write(web.join("app/index.html"), "<html>app</html>").unwrap();
    std::fs::write(web.join("overlay/index.html"), "<html>overlay</html>").unwrap();
    let cfg = test_config(dir);
    let st = standalone.then(|| StandaloneState::new(&cfg));
    let mut state = lazy_state(dir, st);
    let mut cfg = (*state.cfg).clone();
    cfg.web_dir = Some(web);
    cfg.standalone = standalone;
    state.cfg = Arc::new(cfg);
    if let Some(st) = &state.standalone {
        st.set_port(8088);
    }
    let app = crate::app_router(state.clone());
    (state, app)
}

/// A DNS-rebound page (`evil.example` resolving to 127.0.0.1) cannot use any route of the
/// open-mode API, the pages or the images: not only `/api/standalone/*`.
#[tokio::test]
async fn standalone_refuses_a_rebound_host_on_the_whole_app() {
    let tmp = tempfile::tempdir().unwrap();
    let (_state, app) = full_app(tmp.path(), true);
    for (method, path) in [
        (Method::GET, "/api/health"),
        (Method::GET, "/api/matches"),
        (Method::POST, "/api/admin/tokens"),
        (Method::POST, "/api/admin/reprocess"),
        (Method::POST, "/api/draft/reset"),
        (Method::GET, "/"),
        (Method::GET, "/cast/overlay"),
    ] {
        let req = Request::builder()
            .method(method.clone())
            .uri(path)
            .header(header::HOST, "evil.example:8088")
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            send(&app, req).await.0,
            StatusCode::FORBIDDEN,
            "{method} {path}"
        );
    }
}

/// Any site can fire a body-less cross-origin POST (`fetch(…, {mode: 'no-cors'})`): with a
/// loopback Host but a foreign Origin, it is refused before the handler runs.
#[tokio::test]
async fn standalone_refuses_a_cross_site_post_on_the_whole_app() {
    let tmp = tempfile::tempdir().unwrap();
    let (_state, app) = full_app(tmp.path(), true);
    for path in [
        "/api/admin/reprocess",
        "/api/draft/reset",
        "/api/draft/undo",
        "/api/admin/tokens",
    ] {
        let req = Request::post(path)
            .header(header::HOST, "127.0.0.1:8088")
            .header(header::ORIGIN, "https://evil.example")
            .body(Body::empty())
            .unwrap();
        assert_eq!(send(&app, req).await.0, StatusCode::FORBIDDEN, "{path}");
    }
}

fn ws_upgrade(origin: Option<&str>) -> Request<Body> {
    let mut req = Request::get("/ws")
        .header(header::HOST, "127.0.0.1:8088")
        .header(header::CONNECTION, "upgrade")
        .header(header::UPGRADE, "websocket")
        .header(header::SEC_WEBSOCKET_VERSION, "13")
        .header(header::SEC_WEBSOCKET_KEY, "dGhlIHNhbXBsZSBub25jZQ==");
    if let Some(o) = origin {
        req = req.header(header::ORIGIN, o);
    }
    req.body(Body::empty()).unwrap()
}

/// A WebSocket is not bound by the same-origin policy and its upgrade is a GET: a page on
/// another site opening `ws://127.0.0.1:<port>/ws` (loopback Host, foreign Origin) must be
/// refused, as must a cross-origin GET reading the API. No Origin (OBS, the shell) and the
/// app's own origin pass.
#[tokio::test]
async fn standalone_refuses_a_foreign_origin_on_reads_and_websocket_upgrades() {
    let tmp = tempfile::tempdir().unwrap();
    let (_state, app) = full_app(tmp.path(), true);
    for origin in [
        "https://evil.example",
        "null",
        "http://127.0.0.1:9999",
        "http://localhost.evil.example:8088",
    ] {
        let (code, _) = send(&app, ws_upgrade(Some(origin))).await;
        assert_eq!(code, StatusCode::FORBIDDEN, "ws upgrade, Origin {origin}");
        let req = Request::get("/api/standalone/status")
            .header(header::HOST, "127.0.0.1:8088")
            .header(header::ORIGIN, origin)
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            send(&app, req).await.0,
            StatusCode::FORBIDDEN,
            "GET, Origin {origin}"
        );
    }
    for origin in [
        None,
        Some("http://127.0.0.1:8088"),
        Some("http://localhost:8088"),
    ] {
        let (code, _) = send(&app, ws_upgrade(origin)).await;
        assert_ne!(code, StatusCode::FORBIDDEN, "ws upgrade, Origin {origin:?}");
    }
    // OBS-style GET: no Origin
    let req = Request::get("/cast/overlay")
        .header(header::HOST, "localhost:8088")
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&app, req).await.0, StatusCode::OK);
}

/// OBS browser sources (GET, no `Origin`) and the app's pages keep working on every loopback
/// name the user may have typed.
#[tokio::test]
async fn standalone_serves_obs_sources_and_pages_on_loopback_hosts() {
    let tmp = tempfile::tempdir().unwrap();
    let (_state, app) = full_app(tmp.path(), true);
    for host in ["127.0.0.1:8088", "localhost:8088", "[::1]:8088"] {
        for path in ["/api/standalone/status", "/cast/overlay", "/"] {
            let req = Request::get(path)
                .header(header::HOST, host)
                .body(Body::empty())
                .unwrap();
            assert_eq!(send(&app, req).await.0, StatusCode::OK, "{host} {path}");
        }
    }
}

/// The box (behind its reverse proxy, public Host names) is unaffected.
#[tokio::test]
async fn server_mode_keeps_accepting_any_host() {
    let tmp = tempfile::tempdir().unwrap();
    let (_state, app) = full_app(tmp.path(), false);
    let req = Request::get("/cast/overlay")
        .header(header::HOST, "stats.example.org")
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&app, req).await.0, StatusCode::OK);
}

// ── DB-backed (skipped without DATABASE_URL) ─────────────────────────────────

/// Serialises the DB-backed standalone tests: `app_settings.standalone_extra_folders` is a
/// single global row, read by every import task and written by the folders test.
static SETTINGS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn db_state(
    dir: &Path,
    st: impl FnOnce(&Config) -> StandaloneState,
) -> Option<(AppState, tokio::sync::MutexGuard<'static, ()>)> {
    let mut state = crate::api_tests::test_state(None).await?;
    let guard = SETTINGS.lock().await;
    let mut cfg = (*state.cfg).clone();
    cfg.standalone = true;
    cfg.archive_dir = dir.join("archive");
    std::fs::create_dir_all(&cfg.archive_dir).unwrap();
    let name = format!("test-standalone-{}", uuid::Uuid::new_v4());
    state.standalone = Some(Arc::new(st(&cfg).with_token_name(name).without_upkeep()));
    state.cfg = Arc::new(cfg);
    Some((state, guard))
}

#[tokio::test]
async fn put_folders_persists_and_returns_status() {
    let tmp = tempfile::tempdir().unwrap();
    let extra = tmp.path().join("backup");
    std::fs::create_dir_all(extra.join("old")).unwrap();
    old_replay(&extra.join("old"), "x.StormReplay", b"x");
    let Some((state, _settings)) = db_state(tmp.path(), |c| {
        StandaloneState::new(c).with_detector(Vec::new)
    })
    .await
    else {
        return;
    };
    let mut commands = state.standalone.as_ref().unwrap().take_commands().unwrap();
    let app = app(&state);
    let before = get_status(&app).await;
    assert_eq!(before["extraFolders"], serde_json::json!([]), "{before}");
    let extra_str = extra.to_string_lossy().to_string();
    let (code, v) = send(&app, put_folders(&[&extra_str])).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_eq!(v["phase"], "seeding", "the worker has not started: {v}");
    // The save publishes the raw list, not a new worker state.
    assert_eq!(v["extraFolders"], serde_json::json!([extra_str]));
    let after = get_status(&app).await;
    assert_eq!(after["extraFolders"], serde_json::json!([extra_str]));
    // the parent is resolved to the folder that holds replays
    assert_eq!(v["folders"], serde_json::json!([]));
    let Ok(Command::SetFolders(folders)) = commands.try_recv() else {
        panic!("no folder command queued");
    };
    assert_eq!(folders, [extra.join("old")]);
    let saved: serde_json::Value =
        sqlx::query_scalar("SELECT value FROM app_settings WHERE key = 'standalone_extra_folders'")
            .fetch_one(&state.db)
            .await
            .unwrap();
    assert_eq!(saved, serde_json::json!([extra_str]));
    drop(commands);
    let (code, unavailable) = send(&app, put_folders(&[])).await;
    assert_eq!(code, StatusCode::SERVICE_UNAVAILABLE, "{unavailable}");
    assert_eq!(get_status(&app).await["phase"], "seeding");
    assert_eq!(saved_extras(&state.db).await, Some(serde_json::json!([])));
    sqlx::query("DELETE FROM app_settings WHERE key = 'standalone_extra_folders'")
        .execute(&state.db)
        .await
        .unwrap();
}

#[tokio::test]
async fn overlapping_folder_saves_queue_the_last_persisted_list_last() {
    let tmp = tempfile::tempdir().unwrap();
    let first = tmp.path().join("first");
    std::fs::create_dir(&first).unwrap();
    let first_str = first.to_str().unwrap();
    let (resolving, started) = tokio::sync::oneshot::channel();
    let (release, blocked) = std::sync::mpsc::channel();
    let first_scan = Mutex::new(Some((resolving, blocked)));

    let Some((state, _settings)) = db_state(tmp.path(), move |c| {
        StandaloneState::new(c).with_detector(move || {
            let gate = first_scan.lock().unwrap().take();
            if let Some((resolving, blocked)) = gate {
                resolving.send(()).unwrap();
                blocked.recv_timeout(Duration::from_secs(20)).unwrap();
            }
            Vec::new()
        })
    })
    .await
    else {
        return;
    };
    let mut commands = state.standalone.as_ref().unwrap().take_commands().unwrap();
    let app = app(&state);
    let slow = tokio::spawn({
        let app = app.clone();
        let req = put_folders(&[first_str]);
        async move { send(&app, req).await }
    });
    tokio::time::timeout(Duration::from_secs(10), started)
        .await
        .unwrap()
        .unwrap();
    // The second request clears the folders while the first one's scan is held.
    let fast = tokio::time::timeout(Duration::from_secs(10), send(&app, put_folders(&[]))).await;
    release.send(()).unwrap();
    let (slow_code, _) = slow.await.unwrap();
    let (fast_code, fast_status) = fast.unwrap();
    let saved = saved_extras(&state.db).await.unwrap();
    clear_saved_extras(&state.db).await;
    assert_eq!(slow_code, StatusCode::OK);
    assert_eq!(fast_code, StatusCode::OK);
    assert_eq!(fast_status["extraFolders"], serde_json::json!([]));
    assert_eq!(get_status(&app).await["extraFolders"], saved);
    let queued: Vec<_> = std::iter::from_fn(|| match commands.try_recv() {
        Ok(Command::SetFolders(folders)) => Some(folders),
        Ok(other) => panic!("unexpected command: {other:?}"),
        Err(_) => None,
    })
    .collect();
    assert_eq!(queued.len(), 2);
    assert_eq!(serde_json::json!(queued.last().unwrap()), saved);
}

async fn saved_extras(db: &sqlx::PgPool) -> Option<serde_json::Value> {
    sqlx::query_scalar("SELECT value FROM app_settings WHERE key = 'standalone_extra_folders'")
        .fetch_optional(db)
        .await
        .unwrap()
}

async fn clear_saved_extras(db: &sqlx::PgPool) {
    sqlx::query("DELETE FROM app_settings WHERE key = 'standalone_extra_folders'")
        .execute(db)
        .await
        .unwrap();
}

/// Only the folders the user sent are saved: the detected folders (shown in `folders`) never
/// become saved extras, and a parent stays a parent (not its expansion).
#[tokio::test]
async fn put_folders_saves_only_the_sent_extras_not_the_detected_folders() {
    let tmp = tempfile::tempdir().unwrap();
    let detected = tmp.path().join("Documents").join("Multiplayer");
    std::fs::create_dir_all(&detected).unwrap();
    let extra = tmp.path().join("backup");
    std::fs::create_dir_all(extra.join("old")).unwrap();
    old_replay(&extra.join("old"), "x.StormReplay", b"x");
    let found = detected.clone();
    let Some((state, _settings)) = db_state(tmp.path(), move |c| {
        StandaloneState::new(c).with_detector(move || vec![found.clone()])
    })
    .await
    else {
        return;
    };
    clear_saved_extras(&state.db).await;
    let mut commands = state.standalone.as_ref().unwrap().take_commands().unwrap();
    let app = app(&state);
    let extra_str = extra.to_string_lossy().to_string();
    let (code, v) = send(&app, put_folders(&[&extra_str])).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    let Ok(Command::SetFolders(folders)) = commands.try_recv() else {
        panic!("no folder command queued");
    };
    assert_eq!(folders, [detected, extra.join("old")]);
    assert_eq!(v["extraFolders"], serde_json::json!([extra_str]));
    assert_eq!(
        saved_extras(&state.db).await,
        Some(serde_json::json!([extra_str]))
    );
    clear_saved_extras(&state.db).await;
}

/// A refused folder list (400) changes neither the saved extras nor the status.
#[tokio::test]
async fn put_folders_400_leaves_the_saved_extras_unchanged() {
    let tmp = tempfile::tempdir().unwrap();
    let kept = tmp.path().join("kept");
    std::fs::create_dir_all(&kept).unwrap();
    let Some((state, _settings)) = db_state(tmp.path(), |c| {
        StandaloneState::new(c).with_detector(Vec::new)
    })
    .await
    else {
        return;
    };
    let _commands = state.standalone.as_ref().unwrap().take_commands().unwrap();
    let app = app(&state);
    let kept_str = kept.to_string_lossy().to_string();
    let (code, _) = send(&app, put_folders(&[&kept_str])).await;
    assert_eq!(code, StatusCode::OK);
    let missing = tmp.path().join("missing").to_string_lossy().to_string();
    let (code, v) = send(&app, put_folders(&[&kept_str, &missing])).await;
    assert_eq!(code, StatusCode::BAD_REQUEST, "{v}");
    assert_eq!(
        saved_extras(&state.db).await,
        Some(serde_json::json!([kept_str]))
    );
    assert_eq!(
        get_status(&app).await["extraFolders"],
        serde_json::json!([kept_str])
    );
    clear_saved_extras(&state.db).await;
}

/// The saved extras are in the status from the first request, while the import task is still
/// seeding: the settings page builds its `PUT` from `extraFolders`, so an empty list there
/// would make "add a folder" save over the user's extras.
#[tokio::test]
async fn saved_extras_are_in_the_status_while_seeding() {
    let tmp = tempfile::tempdir().unwrap();
    let Some((state, _settings)) = db_state(tmp.path(), |c| {
        StandaloneState::new(c).with_detector(Vec::new)
    })
    .await
    else {
        return;
    };
    let backup = tmp.path().join("Backup").to_string_lossy().into_owned();
    save_extra_folders(&state.db, std::slice::from_ref(&backup))
        .await
        .unwrap();
    // what `main` builds at startup, before the import task runs
    let fresh = StandaloneState::new(&state.cfg);
    fresh.load_saved_extras(&state.db).await;
    let status = fresh.status();
    assert_eq!(status.phase, Phase::Seeding);
    assert_eq!(status.extra_folders, vec![backup]);
    clear_saved_extras(&state.db).await;
}

#[tokio::test]
async fn token_provisioning_is_idempotent() {
    let Some(state) = crate::api_tests::test_state(None).await else {
        return;
    };
    let db = &state.db;
    let name = format!("test-standalone-{}", uuid::Uuid::new_v4());
    let valid = |token: String| async move {
        let mut h = axum::http::HeaderMap::new();
        h.insert(
            header::AUTHORIZATION,
            format!("Bearer {token}").parse().unwrap(),
        );
        crate::upload::token_valide(db, &h).await
    };
    let rows = || async {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM upload_tokens WHERE name = $1")
            .bind(&name)
            .fetch_one(db)
            .await
            .unwrap()
    };
    let first = token::provision(db, &name).await.unwrap();
    assert!(valid(first.clone()).await);
    let second = token::provision(db, &name).await.unwrap();
    assert_eq!(rows().await, 1, "no duplicate row across restarts");
    assert!(valid(second.clone()).await);
    assert!(
        !valid(first).await,
        "the previous session's token is retired"
    );
    // a revoked token is restored at the next start, never stuck
    sqlx::query("UPDATE upload_tokens SET revoked_at = now() WHERE name = $1")
        .bind(&name)
        .execute(db)
        .await
        .unwrap();
    assert!(!valid(second).await);
    let third = token::provision(db, &name).await.unwrap();
    assert!(valid(third).await);
    assert_eq!(rows().await, 1);
    sqlx::query("DELETE FROM upload_tokens WHERE name = $1")
        .bind(&name)
        .execute(db)
        .await
        .unwrap();
}

/// Full chain on a real listener: the orchestrator imports a folder through the server's own
/// `/api/upload` (token provisioned at startup), then the live watcher picks up a new file.
#[tokio::test]
async fn end_to_end_import_then_live_watch() {
    let tmp = tempfile::tempdir().unwrap();
    let replays = tmp.path().join("replays");
    std::fs::create_dir_all(&replays).unwrap();
    // unique content: never a duplicate of another test's upload
    let content = format!("not a replay {}", uuid::Uuid::new_v4());
    old_replay(&replays, "first.StormReplay", content.as_bytes());
    let dirs = vec![replays.clone()];
    let Some((state, _settings)) = db_state(tmp.path(), move |c| {
        StandaloneState::new(c)
            .with_detector(move || dirs.clone())
            .with_free_space(|_| Ok(u64::MAX))
    })
    .await
    else {
        return;
    };
    let app = app(&state);
    let _server = start_server(&state).await;

    let v = wait_status(&app, 30, |v| v["phase"] == "ready").await;
    assert_eq!(v["total"], 1, "{v}");
    assert_eq!(v["done"], 1, "{v}");
    assert_eq!(v["failed"], serde_json::json!([]), "{v}");
    assert!(state.cfg.ledger_path().is_file(), "ledger written");

    let content = format!("not a replay either {}", uuid::Uuid::new_v4());
    std::fs::write(replays.join("second.StormReplay"), content).unwrap();
    let v = wait_status(&app, 30, |v| v["done"] == 2).await;
    assert_eq!(v["phase"], "ready");
    assert_eq!(v["failed"], serde_json::json!([]), "{v}");
}

#[tokio::test]
async fn empty_rescan_keeps_settled_progress() {
    let tmp = tempfile::tempdir().unwrap();
    let replays = tmp.path().join("replays");
    fake_replays(&replays, 1);
    let (detected, mut detections) = tokio::sync::mpsc::unbounded_channel();
    let Some((state, _settings)) = db_state(tmp.path(), move |c| {
        StandaloneState::new(c)
            .with_detector(move || {
                detected.send(()).unwrap();
                vec![replays.clone()]
            })
            .with_free_space(|_| Ok(u64::MAX))
    })
    .await
    else {
        return;
    };
    let app = app(&state);
    let _server = start_server(&state).await;
    let before = wait_status(&app, 30, |v| v["phase"] == "ready").await;
    assert_eq!(before["total"], 1);
    assert_eq!(before["done"], 1);
    assert_eq!(detections.try_recv(), Ok(())); // startup
                                               // When the second rescan starts detecting, the first one has finished on the worker.
    for _ in 0..2 {
        let rescan = Request::post("/api/standalone/rescan")
            .body(Body::empty())
            .unwrap();
        assert_eq!(send(&app, rescan).await.0, StatusCode::ACCEPTED);
        tokio::time::timeout(Duration::from_secs(10), detections.recv())
            .await
            .unwrap()
            .unwrap();
    }
    assert_eq!(get_status(&app).await, before);
}

/// Serves the app (standalone import task included) on an ephemeral port until shutdown.
async fn start_server(state: &AppState) -> tokio::task::JoinHandle<Result<(), String>> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let router = app(state);
    let state = state.clone();
    tokio::spawn(
        async move { crate::serve(listener, router, &state, std::future::pending()).await },
    )
}

/// Entries of the ledger file on disk (panics if it is not valid JSON).
fn ledger_entries(path: &Path) -> usize {
    let text = std::fs::read_to_string(path).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).expect("ledger is valid JSON");
    v["entries"].as_object().unwrap().len()
}

/// `n` fake replays with unique content (never a duplicate of another test's upload).
fn fake_replays(dir: &Path, n: usize) {
    std::fs::create_dir_all(dir).unwrap();
    let run = uuid::Uuid::new_v4();
    for i in 0..n {
        old_replay(
            dir,
            &format!("f{i:03}.StormReplay"),
            format!("{run}-{i}").as_bytes(),
        );
    }
}

#[tokio::test]
async fn disk_full_blocks_the_backfill_but_keeps_the_live_watcher() {
    let tmp = tempfile::tempdir().unwrap();
    let replays = tmp.path().join("replays");
    std::fs::create_dir_all(&replays).unwrap();
    old_replay(&replays, "a.StormReplay", &[7u8; 1000]);
    let dirs = vec![replays.clone()];
    let Some((state, _settings)) = db_state(tmp.path(), move |c| {
        StandaloneState::new(c)
            .with_detector(move || dirs.clone())
            .with_free_space(|_| Ok(10))
    })
    .await
    else {
        return;
    };
    let app = app(&state);
    let _server = start_server(&state).await;
    let v = wait_status(&app, 20, |v| v["phase"] == "disk-full").await;
    assert_eq!(v["freeBytes"], 10);
    assert_eq!(
        v["neededBytes"],
        storm_codex_supervisor::required_free_bytes(1000)
    );
    assert_eq!(v["total"], 0, "the backfill never started: {v}");
    // a new game is still imported by the live watcher
    let content = format!("live game {}", uuid::Uuid::new_v4());
    std::fs::write(replays.join("live.StormReplay"), content).unwrap();
    let v = wait_status(&app, 30, |v| v["done"] == 1).await;
    assert_eq!(v["phase"], "disk-full");
    assert_eq!(v["failed"], serde_json::json!([]), "{v}");
}

#[tokio::test]
async fn disk_gate_sizes_only_the_replays_not_in_the_ledger() {
    let tmp = tempfile::tempdir().unwrap();
    let replays = tmp.path().join("replays");
    std::fs::create_dir_all(&replays).unwrap();
    for name in ["a.StormReplay", "b.StormReplay"] {
        old_replay(&replays, name, &[1u8; 5000]);
    }
    let dirs = vec![replays.clone()];
    let one_gib = storm_codex_supervisor::required_free_bytes(0);
    let Some((state, _settings)) = db_state(tmp.path(), move |c| {
        StandaloneState::new(c)
            .with_detector(move || dirs.clone())
            // exactly enough when nothing is pending, not enough for the two files
            .with_free_space(move |_| Ok(one_gib))
    })
    .await
    else {
        return;
    };
    let mut ledger = Ledger::open(&state.cfg.ledger_path()).unwrap();
    for name in ["a.StormReplay", "b.StormReplay"] {
        ledger
            .record(name, storm_codex_watcher::ledger::Outcome::Uploaded)
            .unwrap();
    }
    drop(ledger);
    let app = app(&state);
    let _server = start_server(&state).await;
    let v = wait_status(&app, 20, |v| v["phase"] == "ready").await;
    assert_eq!(v["neededBytes"], one_gib, "{v}");
    assert_eq!(v["total"], 0, "{v}");
}

#[tokio::test]
async fn rescan_during_a_backfill_leaves_a_valid_ledger() {
    let tmp = tempfile::tempdir().unwrap();
    let replays = tmp.path().join("replays");
    fake_replays(&replays, 120);
    let dirs = vec![replays.clone()];
    let Some((state, _settings)) = db_state(tmp.path(), move |c| {
        StandaloneState::new(c)
            .with_detector(move || dirs.clone())
            .with_free_space(|_| Ok(u64::MAX))
    })
    .await
    else {
        return;
    };
    let app = app(&state);
    let _server = start_server(&state).await;
    let v = wait_status(&app, 30, |v| v["done"].as_u64().unwrap_or(0) >= 1).await;
    let rescan = Request::post("/api/standalone/rescan")
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&app, rescan).await.0, StatusCode::ACCEPTED);
    eprintln!("rescan sent at {}/{}", v["done"], v["total"]);
    let v = wait_status(&app, 60, |v| v["phase"] == "ready").await;
    assert_eq!(v["failed"], serde_json::json!([]), "{v}");
    assert_eq!(ledger_entries(&state.cfg.ledger_path()), 120);
}

#[tokio::test]
async fn shutdown_flushes_the_ledger_and_serve_returns() {
    let tmp = tempfile::tempdir().unwrap();
    let replays = tmp.path().join("replays");
    fake_replays(&replays, 120);
    let dirs = vec![replays.clone()];
    let Some((state, _settings)) = db_state(tmp.path(), move |c| {
        StandaloneState::new(c)
            .with_detector(move || dirs.clone())
            .with_free_space(|_| Ok(u64::MAX))
    })
    .await
    else {
        return;
    };
    let st = state.standalone.clone().unwrap();
    let app = app(&state);
    let server = start_server(&state).await;
    wait_status(&app, 30, |v| v["done"].as_u64().unwrap_or(0) >= 5).await;
    st.request_shutdown();
    let served = tokio::time::timeout(Duration::from_secs(20), server)
        .await
        .expect("serve returns after the shutdown request")
        .unwrap();
    assert!(served.is_ok(), "{served:?}");
    let status = st.status();
    eprintln!("stopped at {}/{}", status.done, status.total);
    assert!(status.done >= 5);
    assert_eq!(
        ledger_entries(&state.cfg.ledger_path()),
        status.done - status.failed.len(),
        "every outcome recorded before the stop is on disk"
    );
}

/// An update raised `PARSER_VERSION`: the stored replays parsed by the older parser are
/// re-processed in the background, with the progress in the status.
#[tokio::test]
async fn outdated_replays_are_reprocessed_with_progress() {
    let tmp = tempfile::tempdir().unwrap();
    let Some((state, _settings)) = db_state(tmp.path(), |c| {
        StandaloneState::new(c).with_detector(Vec::new)
    })
    .await
    else {
        return;
    };
    let replay = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../storm-replay/tests/data/2026-05-27 22.37.45 Industrial District.StormReplay");
    // a fingerprint of its own: other tests upload the same fixture
    let key = format!("reprocess-{}", uuid::Uuid::new_v4().simple());
    std::fs::copy(
        &replay,
        state.cfg.archive_dir.join(Config::archive_entry(&key)),
    )
    .unwrap();
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO uploads (filename, fingerprint, archived_path, status, parser_version)
         VALUES ('old.StormReplay', $1, $2, 'parsed', $3) RETURNING id",
    )
    .bind(&key)
    .bind(Config::archive_entry(&key))
    .bind(crate::PARSER_VERSION - 1)
    .fetch_one(&state.db)
    .await
    .unwrap();

    orchestrator::reprocess_outdated(&state).await;

    let version: i32 = sqlx::query_scalar("SELECT parser_version FROM uploads WHERE id = $1")
        .bind(id)
        .fetch_one(&state.db)
        .await
        .unwrap();
    let status = state.standalone.as_ref().unwrap().status();
    sqlx::query("DELETE FROM uploads WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await
        .unwrap();
    assert_eq!(version, crate::PARSER_VERSION, "re-processed");
    assert!(status.reprocess_total >= 1, "{status:?}");
    assert_eq!(status.reprocess_done, status.reprocess_total, "{status:?}");
}

#[tokio::test]
async fn reprocessing_preserves_explicit_session_overrides() {
    let Some((db, db_name)) = crate::refdata::tests::isolated_db().await else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let cfg = test_config(tmp.path());
    let path = Config::archive_entry("override-reprocess");
    std::fs::create_dir_all(&cfg.archive_dir).unwrap();
    let replay = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../storm-replay/tests/data/2026-05-27 22.37.45 Industrial District.StormReplay");
    std::fs::copy(replay, cfg.archived_file(&path)).unwrap();
    let state = crate::test_app_state(cfg, db.clone());
    let upload_id: i64 = sqlx::query_scalar(
        "INSERT INTO uploads (filename, fingerprint, archived_path, status)
         VALUES ('old.StormReplay', 'override-reprocess', $1, 'pending') RETURNING id",
    )
    .bind(&path)
    .fetch_one(&db)
    .await
    .unwrap();
    let match_id = || {
        sqlx::query_scalar::<_, i64>("SELECT match_id FROM uploads WHERE id = $1")
            .bind(upload_id)
            .fetch_one(&db)
    };
    assert!(crate::admin::reprocess_one(&state, upload_id, &path).await);
    let mut id = match_id().await.unwrap();
    let session_id: i64 =
        sqlx::query_scalar("INSERT INTO manual_sessions (started_at) VALUES (now()) RETURNING id")
            .fetch_one(&db)
            .await
            .unwrap();

    for target in [Some(session_id), None] {
        sqlx::query(
            "INSERT INTO match_session_overrides (match_id, manual_session_id) VALUES ($1, $2)
             ON CONFLICT (match_id) DO UPDATE SET manual_session_id = excluded.manual_session_id",
        )
        .bind(id)
        .bind(target)
        .execute(&db)
        .await
        .unwrap();

        assert!(crate::admin::reprocess_one(&state, upload_id, &path).await);
        let replacement_id = match_id().await.unwrap();
        assert_ne!(id, replacement_id, "the committed match must be replaced");
        let overrides: Vec<(i64, Option<i64>)> =
            sqlx::query_as("SELECT match_id, manual_session_id FROM match_session_overrides")
                .fetch_all(&db)
                .await
                .unwrap();
        assert_eq!(overrides, [(replacement_id, target)]);
        id = replacement_id;
    }
    crate::refdata::tests::drop_db(db, &db_name).await;
}

#[tokio::test]
async fn window_clear_rejects_match_replaced_during_reprocessing() {
    let Some((db, db_name)) = crate::refdata::tests::isolated_db().await else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let state = crate::test_app_state(test_config(tmp.path()), db.clone());
    let fingerprint = "clear-override-race";
    let output = storm_stats::Output {
        status: 1,
        match_: Some(
            serde_json::from_value(serde_json::json!({"date": "2026-05-27T22:37:45Z"})).unwrap(),
        ),
        players: Some(
            serde_json::from_value(serde_json::json!({"1-Hero-1-1": {"name": "Me"}})).unwrap(),
        ),
        hotkey_profiles: Default::default(),
        actions: Default::default(),
    };
    let old_id =
        crate::project::project_match(&db, fingerprint, crate::PARSER_VERSION - 1, &output)
            .await
            .unwrap();
    sqlx::query("INSERT INTO confirmed_identity (toon) VALUES ('1-Hero-1-1')")
        .execute(&db)
        .await
        .unwrap();
    let session_id: i64 = sqlx::query_scalar(
        "WITH session AS (INSERT INTO manual_sessions (started_at) VALUES (now()) RETURNING id)
         INSERT INTO match_session_overrides (match_id, manual_session_id)
         SELECT $1, id FROM session RETURNING manual_session_id",
    )
    .bind(old_id)
    .fetch_one(&db)
    .await
    .unwrap();

    // Stop real projection after it has locked the match and deleted the override, but
    // before it commits the replacement. The advisory lock is only a test barrier.
    sqlx::raw_sql(
        "CREATE FUNCTION pause_match_delete() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN PERFORM pg_advisory_xact_lock(31415); RETURN OLD; END; $$;
         CREATE TRIGGER pause_match_delete BEFORE DELETE ON matches
         FOR EACH ROW EXECUTE FUNCTION pause_match_delete();",
    )
    .execute(&db)
    .await
    .unwrap();
    let mut gate = db.begin().await.unwrap();
    let gate_pid: i32 =
        sqlx::query_scalar("SELECT pg_backend_pid() FROM pg_advisory_xact_lock(31415)")
            .fetch_one(&mut *gate)
            .await
            .unwrap();
    let wait_for_blocked = |blocker| {
        let db = &db;
        async move {
            tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    let pid: Option<i32> = sqlx::query_scalar(
                        "SELECT pid FROM pg_stat_activity
                     WHERE datname = current_database() AND $1 = ANY(pg_blocking_pids(pid))",
                    )
                    .bind(blocker)
                    .fetch_optional(db)
                    .await
                    .unwrap();
                    if let Some(pid) = pid {
                        return pid;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("expected a backend to wait on the given blocker")
        }
    };
    let projection_db = db.clone();
    let reprocess = tokio::spawn(async move {
        crate::project::project_match(&projection_db, fingerprint, crate::PARSER_VERSION, &output)
            .await
            .unwrap()
    });
    let projection_pid = wait_for_blocked(gate_pid).await;
    let clear = |id| {
        let router = app(&state);
        async move {
            send(
                &router,
                Request::put(format!("/api/sessions/assignments/{id}"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"kind":"window"}"#))
                    .unwrap(),
            )
            .await
        }
    };
    let clearing = tokio::spawn(clear(old_id));
    wait_for_blocked(projection_pid).await;
    gate.commit().await.unwrap();

    let replacement_id = reprocess.await.unwrap();
    assert_ne!(old_id, replacement_id);
    let replacement_override = || {
        sqlx::query_scalar::<_, i64>(
            "SELECT manual_session_id FROM match_session_overrides WHERE match_id = $1",
        )
        .bind(replacement_id)
        .fetch_optional(&db)
    };
    assert_eq!(replacement_override().await.unwrap(), Some(session_id));
    assert_eq!(
        clearing.await.unwrap(),
        (
            StatusCode::NOT_FOUND,
            serde_json::json!({"error": "eligible_match_not_found"})
        ),
        "the stale clear must not acknowledge an override still on the replacement"
    );
    assert_eq!(clear(replacement_id).await.0, StatusCode::OK);
    assert_eq!(replacement_override().await.unwrap(), None);
    assert_eq!(clear(replacement_id).await.0, StatusCode::OK);
    crate::refdata::tests::drop_db(db, &db_name).await;
}

async fn setting(state: &AppState, key: &str) -> Option<serde_json::Value> {
    sqlx::query_scalar("SELECT value FROM app_settings WHERE key = $1")
        .bind(key)
        .fetch_optional(&state.db)
        .await
        .unwrap()
}

async fn put_setting(state: &AppState, key: &str, value: Option<serde_json::Value>) {
    match value {
        Some(v) => sqlx::query(
            "INSERT INTO app_settings (key, value) VALUES ($1, $2)
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
        )
        .bind(key)
        .bind(v)
        .execute(&state.db)
        .await
        .unwrap(),
        None => sqlx::query("DELETE FROM app_settings WHERE key = $1")
            .bind(key)
            .execute(&state.db)
            .await
            .unwrap(),
    };
}

/// A completed game arrives after Ready in an actual HotS directory. The fixture is
/// decoded here only to identify the owner and expected fingerprint, not projected by the test.
#[tokio::test]
async fn folder_identity_follows_completed_live_replay_and_restart() {
    use crate::players::testutil::{insert_match, row};
    use chrono::{TimeZone, Utc};
    use serde_json::json;

    let Some((db, db_name)) = crate::refdata::tests::isolated_db().await else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../storm-replay/tests/data/2026-05-27 22.37.45 Industrial District.StormReplay");
    let out = storm_stats::process_replay(&fixture, "live.StormReplay");
    let fingerprint = crate::upload::game_fingerprint(&out).unwrap();
    let (owner, player) = out.players.as_ref().unwrap().iter().next().unwrap();
    let latest = player["name"].as_str().unwrap();
    let second = "2-Hero-1-999999999";
    let docs = tmp.path().join("Documents");
    let folder = |toon: &str| {
        docs.join("Heroes of the Storm")
            .join("Accounts")
            .join("123")
            .join(toon)
            .join("Replays")
            .join("Multiplayer")
    };
    let live_folder = folder(owner);
    let second_folder = folder(second);
    let flat = tmp.path().join("flat");
    for dir in [&live_folder, &second_folder, &flat] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let mut cfg = test_config(tmp.path());
    cfg.archive_dir = tmp.path().join("archive");
    std::fs::create_dir_all(&cfg.archive_dir).unwrap();
    let make_state = || {
        let docs = docs.clone();
        let mut state = crate::test_app_state(cfg.clone(), db.clone());
        state.standalone = Some(Arc::new(
            StandaloneState::new(&cfg)
                .with_detector(move || storm_codex_watcher::detector::detect_replay_dirs_in(&docs))
                .with_free_space(|_| Ok(u64::MAX)),
        ));
        state
    };
    let state = make_state();
    let t = |year| Some(Utc.with_ymd_and_hms(year, 1, 1, 0, 0, 0).unwrap());
    let teammate = "2-Hero-1-999999998";
    insert_match(
        &db,
        t(2020),
        &[
            row(owner, "OldAlias", 0, "OldHero"),
            row(teammate, "Frequent", 0, "Tank"),
        ],
    )
    .await;
    insert_match(
        &db,
        t(2022),
        &[
            row(second, "Second", 0, "SecondHero"),
            row(teammate, "Frequent", 0, "Tank"),
        ],
    )
    .await;
    insert_match(
        &db,
        t(2021),
        &[
            row(second, "PreviousSecond", 0, "SecondHero"),
            row(teammate, "Frequent", 0, "Tank"),
        ],
    )
    .await;
    insert_match(&db, t(2030), &[row(second, " \t", 0, "SecondHero")]).await;
    insert_match(&db, t(2022), &[row(second, "Z-Tie", 0, "SecondHero")]).await;
    insert_match(&db, t(2021), &[row(teammate, "OldAlias", 0, "WrongHero")]).await;
    put_setting(&state, "operator_names", Some(json!(["Manual"]))).await;
    put_setting(&state, "standalone_extra_folders", Some(json!([flat]))).await;
    let router = app(&state);
    let server = start_server(&state).await;
    wait_status(&router, 30, |v| v["phase"] == "ready").await;

    async fn identities(router: &Router) -> serde_json::Value {
        let (code, value) = send(
            router,
            Request::get("/api/standalone/identity")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(code, StatusCode::OK);
        value
    }
    let lookup = |value: serde_json::Value, dir: &Path| -> serde_json::Value {
        value
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["folder"] == dir.to_string_lossy().as_ref())
            .unwrap()
            .clone()
    };
    let before = identities(&router).await;
    assert_eq!(lookup(before.clone(), &live_folder)["name"], "OldAlias");
    assert_eq!(lookup(before.clone(), &second_folder)["name"], "Second");
    assert_eq!(
        lookup(before, &flat),
        json!({"folder": flat, "toon": null, "name": null, "aliases": [], "confirmed": false})
    );

    std::fs::copy(&fixture, live_folder.join("live.StormReplay")).unwrap();
    wait_status(&router, 30, |v| v["done"] == 1).await;
    let visible = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let owner = lookup(identities(&router).await, &live_folder);
            if owner["name"] == latest {
                break owner;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("the live replay changes visible identity");
    assert_eq!(visible["aliases"], json!([latest, "OldAlias"]));
    assert_eq!(visible["toon"], owner.as_str());
    let match_id: i64 = sqlx::query_scalar("SELECT id FROM matches WHERE fingerprint = $1")
        .bind(&fingerprint)
        .fetch_one(&db)
        .await
        .unwrap();
    let (code, projected) = send(
        &router,
        Request::get(format!("/api/matches/{match_id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(projected["players"][owner]["name"], latest);
    assert_eq!(
        setting(&state, "operator_names").await,
        Some(json!(["Manual"]))
    );
    for query in ["mine=true".to_string(), format!("account=toon:{owner}")] {
        let (code, heroes) = send(
            &router,
            Request::get(format!("/api/heroes?{query}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(code, StatusCode::OK, "{heroes}");
        let heroes = heroes.as_array().unwrap();
        assert!(heroes.iter().any(|v| v["hero"] == "OldHero"));
        assert!(!heroes.iter().any(|v| v["hero"] == "WrongHero"));
    }

    {
        let (code, _) = send(
            &router,
            Request::post("/api/standalone/shutdown")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(code, StatusCode::ACCEPTED);
        server.await.unwrap().unwrap();
    }
    let restarted = make_state();
    let router = app(&restarted);
    let server = start_server(&restarted).await;
    let settled = wait_status(&router, 30, |v| v["phase"] == "ready").await;
    assert_eq!(settled["total"], 0, "ledger already contains the replay");
    assert_eq!(lookup(identities(&router).await, &live_folder), visible);
    send(
        &router,
        Request::post("/api/standalone/shutdown")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    server.await.unwrap().unwrap();
    crate::refdata::tests::drop_db(db, &db_name).await;
}

// ── Confirmed identity (docs/specs/2026-11-21-standalone-confirmed-identity.md) ─────────────

/// Confirm → survives the folder being dropped from the effective list → unconfirm removes it;
/// both endpoints are admin-gated like `PUT /api/admin/settings`; an empty toon is rejected.
#[tokio::test]
async fn confirmed_identity_persists_is_admin_gated_and_rejects_an_empty_toon() {
    let tmp = tempfile::tempdir().unwrap();
    let Some(mut state) = crate::api_tests::test_state(Some("secret")).await else {
        return;
    };
    let mut cfg = (*state.cfg).clone();
    cfg.standalone = true;
    cfg.archive_dir = tmp.path().join("archive");
    std::fs::create_dir_all(&cfg.archive_dir).unwrap();
    let name = format!("test-standalone-{}", uuid::Uuid::new_v4());
    state.standalone = Some(Arc::new(
        StandaloneState::new(&cfg)
            .with_detector(Vec::new)
            .with_token_name(name)
            .without_upkeep(),
    ));
    state.cfg = Arc::new(cfg);

    // A numeric id unique to this run: `confirmed_identity.toon` is a table shared by every test
    // run against the same database.
    let id = SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos()
        % 1_000_000_000;
    let toon = format!("1-Hero-1-{id}");
    let folder = tmp
        .path()
        .join("Heroes of the Storm")
        .join("Accounts")
        .join("1")
        .join(&toon)
        .join("Replays")
        .join("Multiplayer");
    state.standalone.as_ref().unwrap().set_folders(&[folder]);
    let router = app(&state);
    let body = serde_json::json!({ "toon": toon }).to_string();

    // unauthenticated confirm is rejected
    let req = Request::post("/api/admin/identity/confirm")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.clone()))
        .unwrap();
    assert_eq!(send(&router, req).await.0, StatusCode::UNAUTHORIZED);

    // an empty toon is rejected (404), even with a valid token
    let req = Request::post("/api/admin/identity/confirm")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer secret")
        .body(Body::from(serde_json::json!({ "toon": "  " }).to_string()))
        .unwrap();
    assert_eq!(send(&router, req).await.0, StatusCode::NOT_FOUND);

    // confirm, authenticated
    let req = Request::post("/api/admin/identity/confirm")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, "Bearer secret")
        .body(Body::from(body))
        .unwrap();
    assert_eq!(send(&router, req).await.0, StatusCode::OK);
    assert!(crate::standalone::operator_toons(&state)
        .await
        .contains(&toon));

    // dropping the folder from the effective list does not drop the confirmed toon
    state.standalone.as_ref().unwrap().set_folders(&[]);
    assert!(crate::standalone::operator_toons(&state)
        .await
        .contains(&toon));

    // unconfirm, unauthenticated is rejected
    let path = format!("/api/admin/identity/confirm/{toon}");
    let req = Request::delete(&path).body(Body::empty()).unwrap();
    assert_eq!(send(&router, req).await.0, StatusCode::UNAUTHORIZED);

    // unconfirm, authenticated
    let req = Request::delete(&path)
        .header(header::AUTHORIZATION, "Bearer secret")
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&router, req).await.0, StatusCode::OK);
    assert!(!crate::standalone::operator_toons(&state)
        .await
        .contains(&toon));

    sqlx::query("DELETE FROM confirmed_identity WHERE toon = $1")
        .bind(&toon)
        .execute(&state.db)
        .await
        .unwrap();
}

#[tokio::test]
async fn clear_legacy_seed_only_runs_once_on_fresh_standalone_installs() {
    use serde_json::json;

    let Some((db, db_name)) = crate::refdata::tests::isolated_db().await else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let state = crate::test_app_state(test_config(tmp.path()), db.clone());

    // Fresh DB from migrations has operator_names = ["matella"] and no data.
    assert_eq!(
        setting(&state, "operator_names").await,
        Some(json!(["matella"]))
    );
    super::clear_legacy_seed_if_fresh_install(&db).await;
    assert_eq!(setting(&state, "operator_names").await, Some(json!([])));
    assert_eq!(
        setting(&state, super::IDENTITY_SEED_CHECKED_KEY).await,
        Some(json!(true))
    );

    // If the user explicitly saves "matella" later and restarts, it must stay.
    put_setting(&state, "operator_names", Some(json!(["matella"]))).await;
    super::clear_legacy_seed_if_fresh_install(&db).await;
    assert_eq!(
        setting(&state, "operator_names").await,
        Some(json!(["matella"]))
    );

    // Existing DB with confirmed identity (marker absent) must keep ["matella"].
    put_setting(&state, super::IDENTITY_SEED_CHECKED_KEY, None).await;
    sqlx::query("INSERT INTO confirmed_identity (toon) VALUES ('2-Hero-1-12345')")
        .execute(&db)
        .await
        .unwrap();
    super::clear_legacy_seed_if_fresh_install(&db).await;
    assert_eq!(
        setting(&state, "operator_names").await,
        Some(json!(["matella"]))
    );

    crate::refdata::tests::drop_db(db, &db_name).await;
}

#[tokio::test]
async fn unprojected_standard_hots_folder_exposes_toon_immediately() {
    use serde_json::json;

    let Some((db, db_name)) = crate::refdata::tests::isolated_db().await else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let docs = tmp.path().join("Documents");
    let toon = "2-Hero-1-777777";
    let std_dir = docs
        .join("Heroes of the Storm")
        .join("Accounts")
        .join("12345")
        .join(toon)
        .join("Replays")
        .join("Multiplayer");
    let flat = tmp.path().join("flat");
    std::fs::create_dir_all(&std_dir).unwrap();
    std::fs::create_dir_all(&flat).unwrap();

    let cfg = test_config(tmp.path());
    let mut state = crate::test_app_state(cfg.clone(), db.clone());
    let st = Arc::new(StandaloneState::new(&cfg));
    st.set_folders(&[std_dir.clone(), flat.clone()]);
    state.standalone = Some(st);
    let router = app(&state);

    let (code, body) = send(
        &router,
        Request::get("/api/standalone/identity")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    let rows = body.as_array().unwrap();
    let std_row = rows
        .iter()
        .find(|v| v["folder"] == std_dir.to_string_lossy().as_ref())
        .unwrap();
    assert_eq!(
        std_row,
        &json!({
            "folder": std_dir,
            "toon": toon,
            "name": null,
            "aliases": [],
            "confirmed": false
        })
    );
    let flat_row = rows
        .iter()
        .find(|v| v["folder"] == flat.to_string_lossy().as_ref())
        .unwrap();
    assert_eq!(flat_row["toon"], json!(null));

    crate::refdata::tests::drop_db(db, &db_name).await;
}

#[tokio::test]
async fn rejected_replay_persists_across_restart_until_deleted() {
    let Some((db, db_name)) = crate::refdata::tests::isolated_db().await else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let replays = tmp.path().join("replays");
    std::fs::create_dir_all(&replays).unwrap();
    let bad = old_replay(
        &replays,
        "bad.StormReplay",
        format!("not a replay {}", uuid::Uuid::new_v4()).as_bytes(),
    );

    let mut cfg = test_config(tmp.path());
    cfg.archive_dir = tmp.path().join("archive");
    std::fs::create_dir_all(&cfg.archive_dir).unwrap();
    let make_state = || {
        let replays = replays.clone();
        let mut state = crate::test_app_state(cfg.clone(), db.clone());
        state.standalone = Some(Arc::new(
            StandaloneState::new(&cfg)
                .with_detector(move || vec![replays.clone()])
                .with_free_space(|_| Ok(u64::MAX))
                .without_upkeep(),
        ));
        state
    };

    // Launch 1: rejects bad.StormReplay and records it in uploaded.json.
    let s1 = make_state();
    let r1 = app(&s1);
    let h1 = start_server(&s1).await;
    let settled1 = wait_status(&r1, 30, |v| v["phase"] == "ready").await;
    assert_eq!(
        settled1["rejected"].as_array().unwrap().len(),
        1,
        "{settled1}"
    );
    assert_eq!(settled1["rejected"][0]["file"], "bad.StormReplay");
    send(
        &r1,
        Request::post("/api/standalone/shutdown")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    h1.await.unwrap().unwrap();

    // Launch 2: file is still on disk -> rejected entry stays visible and deduplicated.
    let s2 = make_state();
    let r2 = app(&s2);
    let h2 = start_server(&s2).await;
    let settled2 = wait_status(&r2, 30, |v| v["phase"] == "ready").await;
    let rejected2 = settled2["rejected"].as_array().unwrap();
    assert_eq!(rejected2.len(), 1, "{settled2}");
    assert_eq!(rejected2[0]["file"], "bad.StormReplay");

    // Deleting the bad file and rescanning removes it from the reported rejected list.
    std::fs::remove_file(&bad).unwrap();
    assert_eq!(
        send(
            &r2,
            Request::post("/api/standalone/rescan")
                .body(Body::empty())
                .unwrap()
        )
        .await
        .0,
        StatusCode::ACCEPTED
    );
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let st = get_status(&r2).await;
            if st["rejected"].as_array().unwrap().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("deleted rejected replay should disappear after rescan");

    send(
        &r2,
        Request::post("/api/standalone/shutdown")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    h2.await.unwrap().unwrap();
    crate::refdata::tests::drop_db(db, &db_name).await;
}

#[tokio::test]
async fn companion_map_heroes_scout_and_history_build_endpoints() {
    let Some((db, db_name)) = crate::refdata::tests::isolated_db().await else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let cfg = test_config(tmp.path());
    let state = crate::test_app_state(cfg, db.clone());
    let router = app(&state);

    // Configure operator identity and seed two matches on distinct maps.
    sqlx::query(
        "INSERT INTO app_settings (key, value) VALUES ('operator_names', '[\"MePlayer\"]'::jsonb)
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
    )
    .execute(&db)
    .await
    .unwrap();

    let m1: i64 = sqlx::query_scalar(
        "INSERT INTO matches (fingerprint, map, mode, played_at, parser_version, data)
         VALUES ('fp-cmp-1', 'Cursed Hollow', 50021, '2026-12-01T12:00:00Z', 0, '{}'::jsonb) RETURNING id",
    )
    .fetch_one(&db)
    .await
    .unwrap();
    let m2: i64 = sqlx::query_scalar(
        "INSERT INTO matches (fingerprint, map, mode, played_at, parser_version, data)
         VALUES ('fp-cmp-2', 'Sky Temple', 50021, '2026-12-02T12:00:00Z', 0, '{}'::jsonb) RETURNING id",
    )
    .fetch_one(&db)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO players (toon_handle, names) VALUES
         ('2-Hero-1-100', '[\"MePlayer\"]'::jsonb),
         ('2-Hero-1-200', '[\"FoeScout\"]'::jsonb)
         ON CONFLICT (toon_handle) DO NOTHING",
    )
    .execute(&db)
    .await
    .unwrap();

    let talents =
        serde_json::json!({ "Tier1Choice": "VallaHotPursuit", "Tier2Choice": "VallaStrafe" });
    sqlx::query(
        "INSERT INTO match_players (match_id, toon_handle, name, team, win, hero, data) VALUES
         ($1, '2-Hero-1-100', 'MePlayer', 0, true, 'Valla', jsonb_build_object('tag', '1234', 'talents', $3::jsonb)),
         ($1, '2-Hero-1-200', 'FoeScout', 1, false, 'Muradin', '{\"tag\":\"5678\"}'::jsonb),
         ($2, '2-Hero-1-100', 'MePlayer', 0, true, 'Jaina', '{\"tag\":\"1234\"}'::jsonb),
         ($2, '2-Hero-1-200', 'FoeScout', 1, false, 'Muradin', '{\"tag\":\"5678\"}'::jsonb)",
    )
    .bind(m1)
    .bind(m2)
    .bind(&talents)
    .execute(&db)
    .await
    .unwrap();

    // 1. GET /api/heroes?mine=true&map= filters strictly to the requested map.
    let (code, heroes_ch) = send(
        &router,
        Request::get("/api/heroes?mine=true&map=Cursed%20Hollow")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    let arr = heroes_ch.as_array().unwrap();
    assert_eq!(arr.len(), 1, "{heroes_ch}");
    assert_eq!(arr[0]["hero"], "Valla");

    // 2. GET /api/lobby/scout?q= returns matching player with operator history and top_heroes.
    let (code, scout) = send(
        &router,
        Request::get("/api/lobby/scout?q=FoeScout")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    let ps = scout["players"].as_array().unwrap();
    assert_eq!(ps.len(), 1, "{scout}");
    assert_eq!(ps[0]["history"]["games_against"], 2);
    assert_eq!(ps[0]["history"]["wins_against"], 2);
    assert_eq!(ps[0]["history"]["top_heroes"][0]["hero"], "Muradin");

    // 3. GET /api/lobby/hero-build/{hero} falls back to history_build when no build is pinned.
    let (code, hb) = send(
        &router,
        Request::get("/api/lobby/hero-build/Valla")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    assert!(hb["default"].is_null(), "{hb}");
    assert_eq!(hb["history_build"]["games"], 1, "{hb}");
    assert_eq!(hb["history_build"]["mine"], true, "{hb}");
    assert_eq!(
        hb["history_build"]["picks"]["Tier1Choice"],
        "VallaHotPursuit"
    );

    // 4. Short scout query returns empty list.
    let (code, empty_scout) = send(
        &router,
        Request::get("/api/lobby/scout?q=x")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(empty_scout["players"].as_array().unwrap().len(), 0);

    // 5. Enrich populates map_heroes and top_heroes on active lobby.
    let mut lobby = crate::lobby::LobbyState {
        schema_version: crate::lobby::LOBBY_SCHEMA_VERSION,
        detected_at: chrono::Utc::now().to_rfc3339(),
        players: vec![
            crate::lobby::LobbyPlayerState {
                name: "MePlayer".into(),
                discriminant: "1234".into(),
                battletag: "MePlayer#1234".into(),
                team: Some(0),
                team_manual: false,
                toon_handle: None,
                history: None,
            },
            crate::lobby::LobbyPlayerState {
                name: "FoeScout".into(),
                discriminant: "5678".into(),
                battletag: "FoeScout#5678".into(),
                team: Some(1),
                team_manual: false,
                toon_handle: None,
                history: None,
            },
        ],
        map: Some("Cursed Hollow".into()),
        map_manual: false,
        hero: Some("Valla".into()),
        me: None,
        build: None,
        me_stats: None,
        match_id: None,
        status: None,
        content_hash: "cmp-hash".into(),
    };
    crate::lobby::enrich::enrich(&db, &mut lobby, &[]).await;
    assert_eq!(lobby.me, Some(0));
    assert_eq!(
        lobby.players[1].history.as_ref().unwrap()["top_heroes"][0]["hero"],
        "Muradin"
    );
    assert_eq!(
        lobby.me_stats.as_ref().unwrap()["map_heroes"][0]["hero"],
        "Valla"
    );
    assert_eq!(lobby.build.as_ref().unwrap()["history_build"]["games"], 1);

    crate::refdata::tests::drop_db(db, &db_name).await;
}
