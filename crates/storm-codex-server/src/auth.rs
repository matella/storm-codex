//! Shared admin auth (`admin.rs` + `manage.rs`): Bearer against `ADMIN_TOKEN`.
//! `ADMIN_TOKEN` missing/empty = **open mode** (local self-hosting, LAN/Tailscale).

use axum::http::HeaderMap;
use sha2::{Digest, Sha256};

/// `true` if the request is allowed to write: open mode (no token configured)
/// or exact `Authorization: Bearer <token>` (spaces tolerated around the token).
pub fn is_admin(headers: &HeaderMap, configured: Option<&str>) -> bool {
    let Some(token) = configured else { return true };
    let Some(given) = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(str::trim)
    else {
        return false;
    };
    // We compare the SHA-256 digests byte by byte without early exit: the duration of the
    // comparison does not reveal the length of the token's correct prefix.
    let (a, b) = (
        Sha256::digest(given.as_bytes()),
        Sha256::digest(token.as_bytes()),
    );
    a.iter()
        .zip(b.iter())
        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

/// Prefixes whose write methods require the admin Bearer when `ADMIN_TOKEN` is set.
/// Reads (GET/HEAD) stay free except under `/api/admin` (which is always admin-protected).
const GUARDED_WRITE_PREFIXES: [&str; 8] = [
    "/api/cast",
    "/api/draft",
    "/api/lobby",
    "/api/sessions",
    "/api/teams",
    "/api/collections",
    "/api/builds",
    "/api/scouting",
];

pub fn is_guarded_write(method: &axum::http::Method, path: &str) -> bool {
    use axum::http::Method;
    if *method == Method::OPTIONS {
        return false;
    }
    if path == "/api/admin" || path.starts_with("/api/admin/") {
        return true;
    }
    let read = matches!(*method, Method::GET | Method::HEAD);
    if read {
        return false;
    }
    // `POST /api/lobby` = companion ingestion, authenticated by an upload token (not admin).
    if *method == Method::POST && path == "/api/lobby" {
        return false;
    }
    // `PUT /api/players/{toon}/links/{other}` = operator link decision (admin).
    if path.starts_with("/api/players/") && path.contains("/links/") {
        return true;
    }
    GUARDED_WRITE_PREFIXES
        .iter()
        .any(|p| path == *p || path.starts_with(&format!("{p}/")))
}

/// Middleware: `401 {error}` on admin-protected routes BEFORE extracting request bodies.
pub async fn guard_writes(
    axum::extract::State(state): axum::extract::State<crate::AppState>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    if is_guarded_write(request.method(), request.uri().path())
        && !is_admin(request.headers(), state.cfg.admin_token.as_deref())
    {
        return (
            axum::http::StatusCode::UNAUTHORIZED,
            crate::api_error::body(code!("admin_required")),
        )
            .into_response();
    }
    next.run(request).await
}

/// Middleware: rejects upload-token routes BEFORE Axum buffers up to 64 MiB of request body.
pub async fn guard_upload_token(
    axum::extract::State(state): axum::extract::State<crate::AppState>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let method = request.method();
    let path = request.uri().path();
    let needs_token = *method == axum::http::Method::POST
        && matches!(
            path,
            "/api/upload" | "/api/upload-raw" | "/api/lobby" | "/api/live/chunk" | "/api/live/end"
        );
    if needs_token && !crate::upload::token_valide(&state.db, request.headers()).await {
        if path == "/api/upload" || path == "/api/upload-raw" {
            return (
                axum::http::StatusCode::UNAUTHORIZED,
                axum::Json(serde_json::json!({
                    "status": "unauthorized",
                    "match_id": null,
                    "error_class": null,
                })),
            )
                .into_response();
        }
        return (
            axum::http::StatusCode::UNAUTHORIZED,
            axum::Json(serde_json::json!({ "status": "unauthorized" })),
        )
            .into_response();
    }
    next.run(request).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn headers(auth: Option<&str>) -> HeaderMap {
        let mut h = HeaderMap::new();
        if let Some(v) = auth {
            h.insert(
                axum::http::header::AUTHORIZATION,
                HeaderValue::from_str(v).unwrap(),
            );
        }
        h
    }

    #[test]
    fn mode_ouvert_sans_token_configure() {
        assert!(is_admin(&headers(None), None));
        assert!(is_admin(&headers(Some("Bearer nimporte")), None));
    }

    #[test]
    fn bon_token_accepte_espaces_toleres() {
        assert!(is_admin(&headers(Some("Bearer s3cret")), Some("s3cret")));
        assert!(is_admin(&headers(Some("Bearer  s3cret ")), Some("s3cret")));
    }

    #[test]
    fn mauvais_ou_absent_refuse() {
        assert!(!is_admin(&headers(Some("Bearer faux")), Some("s3cret")));
        assert!(!is_admin(&headers(None), Some("s3cret")));
        // non-Bearer scheme refused
        assert!(!is_admin(&headers(Some("Basic s3cret")), Some("s3cret")));
        // the token alone, without the Bearer prefix, is refused
        assert!(!is_admin(&headers(Some("s3cret")), Some("s3cret")));
    }

    #[test]
    fn ecritures_cast_et_draft_gardees_lectures_libres() {
        use axum::http::Method;
        assert!(is_guarded_write(&Method::POST, "/api/cast/scene"));
        assert!(is_guarded_write(&Method::DELETE, "/api/cast/games/2"));
        assert!(is_guarded_write(&Method::PUT, "/api/cast/teams"));
        assert!(is_guarded_write(&Method::POST, "/api/draft/action"));
        assert!(is_guarded_write(&Method::POST, "/api/draft"));
        assert!(!is_guarded_write(&Method::GET, "/api/cast"));
        assert!(!is_guarded_write(&Method::GET, "/api/cast/logo/blue"));
        assert!(!is_guarded_write(&Method::GET, "/api/draft/replay"));
        // neighbouring prefix not concerned
        assert!(!is_guarded_write(&Method::POST, "/api/castle"));
        assert!(!is_guarded_write(&Method::POST, "/api/upload"));
        // lobby: manual corrections guarded, ingestion (upload token) not
        assert!(is_guarded_write(&Method::POST, "/api/lobby/hero"));
        assert!(is_guarded_write(&Method::DELETE, "/api/lobby"));
        assert!(!is_guarded_write(&Method::POST, "/api/lobby"));
    }
}
