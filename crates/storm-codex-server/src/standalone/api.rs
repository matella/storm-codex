//! `/api/standalone/*` routes, registered only in standalone mode (loopback-only server), and
//! the request filter that standalone mode applies to the whole app.
//!
//! Unauthenticated, like the rest of a single-user local install, but every request to any
//! route (API, pages, images, WebSocket) must come from this PC (403 otherwise):
//! - the `Host` must name the loopback server exactly (`127.0.0.1`, `localhost` or `[::1]`,
//!   with no port or the bound port): a DNS-rebound page (`evil.example` resolving to
//!   127.0.0.1) cannot read the stats or the status, mint an upload token or delete data;
//! - a request carrying an `Origin` other than the app's own (`http://` + a Host that passes
//!   the rule above), whatever its method, is refused: a page on another site posting to the
//!   local server, reading it with a CORS fetch, or opening `ws://127.0.0.1:<port>/ws` (a
//!   WebSocket upgrade is a GET and is not bound by the same-origin policy). Requests without
//!   `Origin` (navigations, `<img>`, OBS browser sources, the shell, the in-process uploader)
//!   are unaffected.

use std::path::PathBuf;

use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;

use super::{resolve_folders, save_extra_folders, Command};
use crate::{
    api_error::{self, Code},
    AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/standalone/status", get(status))
        .route("/api/standalone/identity", get(identity))
        .route(
            "/api/standalone/folders",
            put(put_folders).layer(DefaultBodyLimit::max(FOLDERS_BODY_LIMIT)),
        )
        .route("/api/standalone/rescan", post(rescan))
        .route("/api/standalone/shutdown", post(shutdown))
        .route("/api/admin/identity/confirm", post(confirm_identity))
        .route(
            "/api/admin/identity/confirm/{toon}",
            axum::routing::delete(unconfirm_identity),
        )
}

pub(crate) fn error(status: StatusCode, code: Code) -> Response {
    (status, api_error::body(code)).into_response()
}

/// The routes only exist when `standalone` is set; this is a defensive 404 otherwise.
fn not_found() -> Response {
    StatusCode::NOT_FOUND.into_response()
}

/// True for the `Origin` of the app's own pages: `http://` + loopback host + exact bound port
/// (port-less loopback origins represent default port 80 and are only accepted when bound to 80 or
/// unbound in tests). Another local web app on another port, `null` and any other site are refused.
fn is_app_origin(origin: &str, bound: Option<u16>) -> bool {
    let Some(authority) = origin.strip_prefix("http://") else {
        return false;
    };
    let (name, port) = split_host_port(authority);
    if !matches!(name, "127.0.0.1" | "localhost" | "[::1]") {
        return false;
    }
    match port.strip_prefix(':') {
        None => port.is_empty() && matches!(bound, None | Some(80)),
        Some(digits) => {
            !digits.is_empty()
                && digits.bytes().all(|b| b.is_ascii_digit())
                && digits.parse::<u16>().ok().is_some_and(|p| Some(p) == bound)
        }
    }
}

fn split_host_port(host: &str) -> (&str, &str) {
    if let Some(rest) = host.strip_prefix('[') {
        match rest.split_once(']') {
            Some((inner, after)) => (&host[..inner.len() + 2], after),
            None => (host, ""),
        }
    } else {
        host.split_at(host.find(':').unwrap_or(host.len()))
    }
}

/// True for a `Host` (or HTTP/2 authority) naming the loopback server: exactly `127.0.0.1`,
/// `localhost` or `[::1]` (case-sensitive, no suffix), with no port or exactly `bound`.
fn is_local_host(host: &str, bound: Option<u16>) -> bool {
    let (name, port) = split_host_port(host);
    if !matches!(name, "127.0.0.1" | "localhost" | "[::1]") {
        return false;
    }
    match port.strip_prefix(':') {
        None => port.is_empty(),
        Some(digits) => {
            !digits.is_empty()
                && digits.bytes().all(|b| b.is_ascii_digit())
                && digits.parse::<u16>().ok().is_some_and(|p| Some(p) == bound)
        }
    }
}

/// Middleware applied to the whole app in standalone mode (`app_router`): API, pages, images,
/// WebSocket. OBS browser sources send GETs without `Origin` and are unaffected.
pub(crate) async fn local_requests_only(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let bound = state.standalone.as_ref().and_then(|st| st.port());
    let host = match request.headers().get(header::HOST) {
        Some(value) => value.to_str().ok().map(str::to_owned),
        None => request.uri().authority().map(|a| a.as_str().to_owned()),
    };
    if !host.is_some_and(|h| is_local_host(&h, bound)) {
        return error(StatusCode::FORBIDDEN, code!("bad_host"));
    }
    let foreign = request
        .headers()
        .get(header::ORIGIN)
        .is_some_and(|o| !o.to_str().is_ok_and(|o| is_app_origin(o, bound)));
    if foreign {
        return error(StatusCode::FORBIDDEN, code!("cross_origin"));
    }
    next.run(request).await
}

/// GET /api/standalone/status
async fn status(State(state): State<AppState>) -> Response {
    match state.standalone {
        Some(st) => Json(st.status()).into_response(),
        None => not_found(),
    }
}

/// GET /api/standalone/identity — current projection for the effective replay folders.
async fn identity(State(state): State<AppState>) -> Response {
    let Some(st) = &state.standalone else {
        return not_found();
    };
    match super::identity::folder_identities(&state.db, st).await {
        Ok(owners) => Json(owners).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "reading replay folder identity");
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                code!("identity_read_failed"),
            )
        }
    }
}

#[derive(Deserialize)]
struct ConfirmBody {
    toon: String,
}

/// `POST /api/admin/identity/confirm` (admin) — adds `toon` to the persisted confirmed set
/// (idempotent). `404` if `toon` is empty; no other validation (the server only ever sees toons
/// it itself produced and displayed).
async fn confirm_identity(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ConfirmBody>,
) -> Response {
    if state.standalone.is_none() {
        return not_found();
    }
    if !crate::manage::is_admin(&headers, &state) {
        return error(StatusCode::UNAUTHORIZED, code!("admin_required"));
    }
    let toon = body.toon.trim();
    if toon.is_empty() {
        return not_found();
    }
    match super::identity::confirm(&state.db, toon).await {
        Ok(()) => StatusCode::OK.into_response(),
        Err(e) => {
            tracing::error!(error = %e, "confirming an identity");
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                code!("identity_confirm_failed"),
            )
        }
    }
}

/// `DELETE /api/admin/identity/confirm/{toon}` (admin) — removes `toon` from the persisted
/// confirmed set (idempotent: removing an unconfirmed toon stays a success). `404` if `toon` is
/// empty.
async fn unconfirm_identity(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(toon): Path<String>,
) -> Response {
    if state.standalone.is_none() {
        return not_found();
    }
    if !crate::manage::is_admin(&headers, &state) {
        return error(StatusCode::UNAUTHORIZED, code!("admin_required"));
    }
    let toon = toon.trim();
    if toon.is_empty() {
        return not_found();
    }
    match super::identity::unconfirm(&state.db, toon).await {
        Ok(()) => StatusCode::OK.into_response(),
        Err(e) => {
            tracing::error!(error = %e, "unconfirming an identity");
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                code!("identity_unconfirm_failed"),
            )
        }
    }
}

/// Body limit of `PUT /api/standalone/folders` (the app-wide 64 MB limit is sized for replays).
const FOLDERS_BODY_LIMIT: usize = 64 * 1024;
/// Most extra replay folders a player can save; a real install has a handful.
const MAX_EXTRA_FOLDERS: usize = 64;

#[derive(Deserialize)]
struct FoldersBody {
    folders: Vec<String>,
}

/// PUT /api/standalone/folders — replaces the extra folders, then restarts the watcher and
/// rescans. Every entry must be an existing directory (400 otherwise); only directory listings
/// are read, never file contents.
async fn put_folders(State(state): State<AppState>, Json(body): Json<FoldersBody>) -> Response {
    let Some(st) = state.standalone.clone() else {
        return not_found();
    };
    if body.folders.len() > MAX_EXTRA_FOLDERS {
        return (
            StatusCode::BAD_REQUEST,
            api_error::body_with(
                code!("too_many_folders"),
                &[("max", serde_json::json!(MAX_EXTRA_FOLDERS))],
            ),
        )
            .into_response();
    }
    let mut extras = Vec::new(); // at most MAX_EXTRA_FOLDERS entries (checked above)
    for folder in &body.folders {
        let path = PathBuf::from(folder.trim());
        if folder.trim().is_empty() || !super::is_plain_local_folder(&path) || !path.is_dir() {
            return (
                StatusCode::BAD_REQUEST,
                api_error::body_with(
                    code!("not_a_folder"),
                    &[("folder", serde_json::json!(folder))],
                ),
            )
                .into_response();
        }
        extras.push(path);
    }
    let saved: Vec<String> = extras
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let resolver = st.clone();
    let folders = match tokio::task::spawn_blocking(move || {
        resolve_folders(resolver.detect(), &extras)
    })
    .await
    {
        Ok(folders) => folders,
        Err(e) => {
            tracing::error!(error = %e, "resolving the replay folders");
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                code!("folders_read_failed"),
            );
        }
    };
    // Resolve before saving so a slow scan cannot enqueue an older save after a newer one.
    // Keep persistence, status publication and command ordering under the same lock.
    let _save = st.folder_save.lock().await;
    if let Err(e) = save_extra_folders(&state.db, &saved).await {
        tracing::error!(error = %e, "saving the replay folders");
        return error(
            StatusCode::INTERNAL_SERVER_ERROR,
            code!("folders_save_failed"),
        );
    }
    st.set_extra_folders(&saved);
    st.set_folders(&folders);
    st.set_phase(if folders.is_empty() {
        super::Phase::NoFolders
    } else {
        super::Phase::Importing
    });
    if !st.send(Command::SetFolders(folders)) {
        tracing::warn!("folders saved, but the import task is not running");
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            code!("folders_saved_worker_stopped"),
        );
    }
    Json(st.status()).into_response()
}

/// POST /api/standalone/rescan — re-runs the disk gate and the backfill.
async fn rescan(State(state): State<AppState>) -> Response {
    match state.standalone {
        Some(st) => {
            if !st.send(Command::Rescan) {
                tracing::warn!("rescan requested, but the import task is not running");
                return error(StatusCode::SERVICE_UNAVAILABLE, code!("worker_stopped"));
            }
            StatusCode::ACCEPTED.into_response()
        }
        None => not_found(),
    }
}

/// POST /api/standalone/shutdown — graceful stop, same path as Ctrl-C (used by the desktop
/// shell before it stops Postgres).
async fn shutdown(State(state): State<AppState>) -> Response {
    match state.standalone {
        Some(st) => {
            tracing::info!("shutdown requested over HTTP");
            st.request_shutdown();
            StatusCode::ACCEPTED.into_response()
        }
        None => not_found(),
    }
}

#[cfg(test)]
mod tests {
    use super::{is_app_origin, is_local_host};

    #[test]
    fn local_hosts() {
        let bound = Some(8088);
        for ok in [
            "127.0.0.1",
            "localhost",
            "[::1]",
            "127.0.0.1:8088",
            "localhost:8088",
            "[::1]:8088",
        ] {
            assert!(is_local_host(ok, bound), "{ok}");
        }
        for bad in [
            "evil.com",
            "evil.com:8088",
            "127.0.0.1.evil.com",
            "localhost.evil.com",
            "localhost.evil.com:8088",
            "LOCALHOST:8088",
            "LocalHost",
            "127.0.0.1:9999",
            "localhost:",
            "localhost:+8088",
            "localhost:8088:1",
            "[::1]:9999",
            "[::1]x",
            "[::2]:8088",
            "[::1",
            "",
        ] {
            assert!(!is_local_host(bad, bound), "{bad}");
        }
        // port unknown (not bound yet): only a port-less Host passes
        assert!(is_local_host("127.0.0.1", None));
        assert!(!is_local_host("127.0.0.1:8088", None));
    }

    #[test]
    fn app_origins() {
        let bound = Some(8088);
        assert!(is_app_origin("http://127.0.0.1:8088", bound));
        assert!(is_app_origin("http://localhost:8088", bound));
        assert!(is_app_origin("http://[::1]:8088", bound));
        // another local web app (including port 80), another site, opaque origins
        assert!(!is_app_origin("http://localhost", bound));
        assert!(!is_app_origin("http://127.0.0.1", bound));
        assert!(!is_app_origin("http://[::1]", bound));
        assert!(is_app_origin("http://localhost", Some(80)));
        assert!(!is_app_origin("http://localhost:3000", bound));
        assert!(!is_app_origin("https://127.0.0.1:8088", bound));
        assert!(!is_app_origin("https://evil.example", bound));
        assert!(!is_app_origin("http://127.0.0.1.evil.example", bound));
        assert!(!is_app_origin("http://127.0.0.1:8088/", bound));
        assert!(!is_app_origin("null", bound));
    }
}
