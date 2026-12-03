//! REST routes of the cast control room. Each mutation takes the write-lock only once (on a
//! copy: an error never changes the state), then persists and broadcasts `cast.updated` on the WS
//! (the clients refetch `GET /api/cast`). Open mode like `/api/draft`, no auth.
use super::{lineup, CastError, LineupMode, MapStatus, Scene, Series, Team};
use crate::api_error::{self, Code};
use crate::draft::{Format, Side};
use crate::AppState;
use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value as J};

type Resp = (StatusCode, Json<J>);

/// Bounds of the slideshow interval (ms).
const INTERVAL_RANGE: std::ops::RangeInclusive<u32> = 500..=3_600_000;

/// Next version of the in-memory state — called under the write-lock of the mutation that produces it.
fn next_version(s: &AppState) -> u64 {
    s.cast_version
        .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        + 1
}

/// Writes `snapshot` (the state produced by the mutation of version `v`), unless a more
/// recent version is already in the database: two concurrent persistences can never end on the old
/// state. Ordering is enforced by `AppState.cast_save_tx`'s single saver task (one write to
/// `cast_live` in flight at a time, processed in arrival order — see `store::spawn_saver`), not by
/// holding a lock across the write's `.await` here: `cast_saved` is only a non-blocking "already
/// known stale" hint, safe to read without any guard spanning the DB round trip.
async fn save_versioned(s: &AppState, snapshot: &Series, v: u64) -> Result<(), sqlx::Error> {
    if v <= s.cast_saved.load(std::sync::atomic::Ordering::SeqCst) {
        return Ok(());
    }
    let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
    if s.cast_save_tx
        .send((snapshot.clone(), v, reply_tx))
        .await
        .is_err()
    {
        // Saver task gone (shutdown): nothing left to persist to. Treat the same as any other
        // write failure (R24) rather than silently reporting success for an unpersisted write.
        return Err(sqlx::Error::Protocol("cast saver task ended".into()));
    }
    reply_rx
        .await
        .unwrap_or_else(|_| Err(sqlx::Error::Protocol("cast saver task ended".into())))
}

/// Persists the mutation's snapshot then broadcasts `cast.updated` (always, even if the write
/// fails: the in-memory state has changed). Write error → `Err` (the route answers 500, R24).
pub(super) async fn persist(s: &AppState, snapshot: &Series, v: u64) -> Result<(), sqlx::Error> {
    let res = save_versioned(s, snapshot, v).await;
    if let Err(e) = &res {
        tracing::error!("cast save: {e}");
    }
    let _ = s.events.send(json!({ "type": "cast.updated" }));
    res
}

/// R24: the database write failed — state applied in memory and broadcast, but not persisted.
fn persist_failed() -> Resp {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        api_error::body(code!("persist_failed")),
    )
}

pub(super) fn conflict(e: CastError) -> Resp {
    (StatusCode::CONFLICT, api_error::body(e.code()))
}

/// Series → draft sync after a mutation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum DraftSync {
    No,
    /// Teams, nicknames, score, Bo.
    Sync,
    /// `Sync` + alignment of the engine on the series format (R20, `POST /api/cast/series`).
    Align,
}

/// Copies the **current** cast state (re-read under read-lock while the draft's write-lock is
/// held) into the draft, then persists the draft: a more recent concurrent mutation cannot
/// be overwritten by the snapshot of an older one. Never both write-locks together. Draft write
/// failure → `Err` (the cast route answers `500 persist_failed`, R24).
pub(super) async fn sync_draft(s: &AppState, align: bool) -> Result<(), sqlx::Error> {
    {
        let mut d = s.draft.write().await;
        let c = s.cast.read().await;
        super::sync::sync_into_draft(&c, &mut d);
        if align {
            d.align_to_series(c.format);
        }
    }
    crate::draft::api::persist(s).await
}

fn series_json(s: &Series) -> Resp {
    (
        StatusCode::OK,
        Json(serde_json::to_value(s).unwrap_or(J::Null)),
    )
}

/// Applies `f` under a single write-lock, on a copy (failure → state unchanged, no persist).
/// `gated`: refuses (409 `series_inactive`) as long as the series is not active.
async fn mutate<T>(
    s: &AppState,
    gated: bool,
    f: impl FnOnce(&mut Series) -> Result<T, CastError>,
) -> Result<(T, Series), Resp> {
    mutate_ex(s, gated, DraftSync::No, f).await
}

/// Like `mutate`; `sync`: then copies the current state into the draft (one-way series →
/// draft, `sync_draft`) and persists/broadcasts both states. The cast and draft write-locks are
/// never held at the same time. Series write failure → `500 persist_failed` (R24: the state
/// stays applied in memory and `cast.updated` is broadcast).
pub(super) async fn mutate_ex<T>(
    s: &AppState,
    gated: bool,
    sync: DraftSync,
    f: impl FnOnce(&mut Series) -> Result<T, CastError>,
) -> Result<(T, Series), Resp> {
    let (out, version) = {
        let mut g = s.cast.write().await;
        if gated && !g.active {
            return Err(conflict(CastError::SeriesInactive));
        }
        let mut next = g.clone();
        let v = f(&mut next).map_err(conflict)?;
        *g = next.clone();
        ((v, next), next_version(s))
    };
    let draft_saved = if sync == DraftSync::No {
        Ok(())
    } else {
        sync_draft(s, sync == DraftSync::Align).await
    };
    // the series save is attempted even if the draft write failed; either failure answers 500 (R24)
    persist(s, &out.1, version)
        .await
        .map_err(|_| persist_failed())?;
    draft_saved.map_err(|_| persist_failed())?;
    Ok(out)
}

/// Mutation that answers with the complete series.
async fn mutate_series(
    s: &AppState,
    gated: bool,
    f: impl FnOnce(&mut Series) -> Result<(), CastError>,
) -> Resp {
    mutate_series_ex(s, gated, DraftSync::No, f).await
}

async fn mutate_series_ex(
    s: &AppState,
    gated: bool,
    sync: DraftSync,
    f: impl FnOnce(&mut Series) -> Result<(), CastError>,
) -> Resp {
    match mutate_ex(s, gated, sync, f).await {
        Ok(((), series)) => series_json(&series),
        Err(r) => r,
    }
}

/// GET /api/cast — current state.
pub async fn get_cast(State(s): State<AppState>) -> Json<Series> {
    Json(s.cast.read().await.clone())
}

/// JSON body of the control room routes: 64 KiB is enough (complete series ≈ a few KB); the API is
/// in open mode, so we bound what a client can make the server swallow.
pub const JSON_BODY_LIMIT: usize = 64 * 1024;
/// Input bounds (characters): map pool, names/records/nicknames, free line, logo URL.
const MAX_POOL: usize = 32;
const MAX_TEXT: usize = 64;
const MAX_TAGLINE: usize = 120;
const MAX_URL: usize = 512;

fn bad_input(code: Code) -> Resp {
    (StatusCode::BAD_REQUEST, api_error::body(code))
}

/// A team respects the input bounds (name, record, logo, nicknames, free lines, toons).
fn team_within_limits(t: &Team) -> bool {
    let len = |x: &str| x.chars().count();
    len(&t.name) <= MAX_TEXT
        && len(&t.record) <= MAX_TEXT
        && t.logo.as_deref().is_none_or(|l| len(l) <= MAX_URL)
        && t.players.iter().all(|p| {
            len(&p.name) <= MAX_TEXT
                && len(&p.tagline) <= MAX_TAGLINE
                && p.toon.as_deref().is_none_or(|x| len(x) <= MAX_TEXT)
        })
}

#[derive(Deserialize)]
pub struct SeriesBody {
    /// Complete team (name, record, players, captain, logo); `{name}` alone stays accepted.
    #[serde(default)]
    blue: Team,
    #[serde(default)]
    red: Team,
    bo: u8,
    format: Format,
    #[serde(default)]
    pool: Vec<String>,
}

/// POST /api/cast/series — creates/restarts: games, score and slideshow reset to zero (the current
/// scene is kept), `active = true`.
pub async fn start_series(State(s): State<AppState>, Json(b): Json<SeriesBody>) -> Resp {
    if !matches!(b.bo, 1 | 3 | 5 | 7) {
        return bad_input(code!("bad_bo"));
    }
    if b.pool.len() > MAX_POOL || b.pool.iter().any(|n| n.chars().count() > MAX_TEXT) {
        return bad_input(code!("bad_pool"));
    }
    if !team_within_limits(&b.blue) || !team_within_limits(&b.red) {
        return bad_input(code!("bad_team"));
    }
    // R20: starting a series also resets the draft engine to its format/steps (new game + new
    // series), in the same pass as the sync (`DraftSync::Align`).
    mutate_series_ex(&s, false, DraftSync::Align, |c| {
        let mut n = Series::new();
        n.series_id = uuid::Uuid::new_v4().to_string();
        n.active = true;
        // logo missing from the body → we keep the one in place (stored in the database)
        let (old_blue, old_red) = (c.blue.logo.take(), c.red.logo.take());
        n.blue = Team {
            logo: b.blue.logo.or(old_blue),
            ..b.blue
        };
        n.red = Team {
            logo: b.red.logo.or(old_red),
            ..b.red
        };
        n.bo = b.bo;
        n.format = b.format;
        n.scene = c.scene;
        n.set_pool(&b.pool);
        *c = n;
        Ok(())
    })
    .await
}

#[derive(Deserialize)]
pub struct TeamsBody {
    blue: Team,
    red: Team,
}

/// PUT /api/cast/teams — replaces both teams (name, logo, record, players, captain).
pub async fn put_teams(State(s): State<AppState>, Json(b): Json<TeamsBody>) -> Resp {
    if !team_within_limits(&b.blue) || !team_within_limits(&b.red) {
        return bad_input(code!("bad_team"));
    }
    mutate_series_ex(&s, true, DraftSync::Sync, |c| {
        c.blue = b.blue;
        c.red = b.red;
        Ok(())
    })
    .await
}

#[derive(Deserialize)]
pub struct MapBody {
    name: String,
    #[serde(flatten)]
    status: MapStatus,
}

/// POST /api/cast/pool/map `{name, status, by?}` — ban / pick / decider / available.
pub async fn mark_map(State(s): State<AppState>, Json(b): Json<MapBody>) -> Resp {
    mutate_series(&s, true, |c| c.mark_map(&b.name, b.status)).await
}

#[derive(Deserialize)]
pub struct StartGameBody {
    map: String,
}

/// POST /api/cast/games/start `{map}` → `{number}`.
pub async fn start_game(State(s): State<AppState>, Json(b): Json<StartGameBody>) -> Resp {
    match mutate(&s, true, |c| c.start_game(&b.map)).await {
        Ok((number, _)) => (StatusCode::OK, Json(json!({ "number": number }))),
        Err(r) => r,
    }
}

#[derive(Deserialize)]
pub struct WinnerBody {
    side: Side,
    #[serde(default)]
    takedowns: Option<[u32; 2]>,
    #[serde(default)]
    duration_secs: Option<u32>,
}

/// POST /api/cast/games/{n}/winner `{side, takedowns?, duration_secs?}`.
pub async fn set_winner(
    State(s): State<AppState>,
    Path(n): Path<u8>,
    Json(b): Json<WinnerBody>,
) -> Resp {
    mutate_series_ex(&s, true, DraftSync::Sync, |c| {
        c.set_winner(n, b.side)?;
        if let Some(g) = c.games.iter_mut().find(|g| g.number == n) {
            if let Some(t) = b.takedowns {
                g.takedowns = t;
            }
            if b.duration_secs.is_some() {
                g.duration_secs = b.duration_secs;
            }
        }
        Ok(())
    })
    .await
}

/// DELETE /api/cast/games/{n} — removes the last game launched by mistake (R21): without a winner
/// or summary (otherwise 409 `GameHasResult`), the last one only (409 `NotLastGame`). The map keeps
/// its status and becomes launchable again; draft sync like `/winner`.
pub async fn remove_game(State(s): State<AppState>, Path(n): Path<u8>) -> Resp {
    mutate_series_ex(&s, true, DraftSync::Sync, |c| c.remove_game(n)).await
}

#[derive(Deserialize)]
pub struct ScoreBody {
    blue: u8,
    red: u8,
}

/// POST /api/cast/score `{blue, red}` (override) or `null` (back to the computed score).
pub async fn set_score(State(s): State<AppState>, Json(b): Json<Option<ScoreBody>>) -> Resp {
    mutate_series_ex(&s, true, DraftSync::Sync, |c| {
        c.score_override = b.map(|b| [b.blue, b.red]);
        Ok(())
    })
    .await
}

#[derive(Deserialize)]
pub struct SceneBody {
    scene: Scene,
}

/// POST /api/cast/scene `{scene}` — allowed even when the series is inactive.
pub async fn set_scene(State(s): State<AppState>, Json(b): Json<SceneBody>) -> Resp {
    mutate_series(&s, false, |c| {
        c.scene = b.scene;
        Ok(())
    })
    .await
}

#[derive(Deserialize)]
pub struct LineupModeBody {
    mode: LineupMode,
}

/// POST /api/cast/lineup-mode `{mode}` — `auto` | `a` | `b`.
pub async fn set_lineup_mode(State(s): State<AppState>, Json(b): Json<LineupModeBody>) -> Resp {
    mutate_series(&s, true, |c| {
        c.lineup_mode = b.mode;
        Ok(())
    })
    .await
}

#[derive(Deserialize)]
pub struct SlideBody {
    #[serde(default)]
    game: Option<u8>,
    #[serde(default)]
    index: Option<u8>,
    #[serde(default)]
    auto: Option<bool>,
    #[serde(default)]
    interval_ms: Option<u32>,
}

/// Maximum accepted slide index (R25); the overlay takes it modulo the number of slides.
const SLIDE_INDEX_MAX: u8 = 99;

/// Server wall clock (ms since the epoch): anchor of the slideshow's auto rotation.
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// POST /api/cast/slide — partial update of the slideshow (missing fields unchanged).
/// R25: `index` ≤ 99 otherwise `400 bad_index`; `game` = 0 (unpin) or an existing game
/// number, otherwise `409 unknown_game` (state unchanged). The `series_inactive` guard (409) comes before the
/// validation of `index` (400).
pub async fn set_slide(State(s): State<AppState>, Json(b): Json<SlideBody>) -> Resp {
    if !s.cast.read().await.active {
        return conflict(CastError::SeriesInactive);
    }
    if b.index.is_some_and(|i| i > SLIDE_INDEX_MAX) {
        return err(StatusCode::BAD_REQUEST, code!("bad_index"));
    }
    mutate_series(&s, true, |c| {
        // game: 0 = unpin ("last game"); game numbers start at 1.
        if let Some(g) = b.game {
            if g != 0 && !c.games.iter().any(|x| x.number == g) {
                return Err(CastError::UnknownGame);
            }
            c.slide.game = if g == 0 { None } else { Some(g) };
        }
        if let Some(i) = b.index {
            c.slide.index = i;
        }
        if let Some(a) = b.auto {
            c.slide.auto = a;
        }
        if let Some(ms) = b.interval_ms {
            c.slide.interval_ms = ms.clamp(*INTERVAL_RANGE.start(), *INTERVAL_RANGE.end());
        }
        // any change restarts from the slide shown at that moment (auto rotation restarted)
        c.slide.since_ms = now_ms();
        Ok(())
    })
    .await
}

/// Maximum size of a logo (bytes).
const LOGO_MAX: usize = 512 * 1024;
/// Body limit of the upload route: a bit above `LOGO_MAX` so that the handler
/// answers 413 cleanly itself (beyond it, the extractor answers 413).
pub const LOGO_BODY_LIMIT: usize = LOGO_MAX + 1024;
const LOGO_MIMES: [&str; 3] = ["image/png", "image/jpeg", "image/webp"];

/// The bytes really start with the signature of the declared type (PNG `89 50 4E 47`, JPEG `FF D8 FF`,
/// WebP `RIFF....WEBP`): a lying `Content-Type` is refused.
fn magic_matches(mime: &str, b: &[u8]) -> bool {
    match mime {
        "image/png" => b.starts_with(&[0x89, b'P', b'N', b'G']),
        "image/jpeg" => b.starts_with(&[0xFF, 0xD8, 0xFF]),
        "image/webp" => b.len() >= 12 && b.starts_with(b"RIFF") && &b[8..12] == b"WEBP",
        _ => false,
    }
}

fn side_str(side: &str) -> Option<&'static str> {
    match side {
        "blue" => Some("blue"),
        "red" => Some("red"),
        _ => None,
    }
}

fn err(status: StatusCode, code: Code) -> Resp {
    (status, api_error::body(code))
}

/// POST /api/cast/logo/{side} — body = image bytes, `Content-Type` png/jpeg/webp, 1..=512 KB.
/// Stores in the database and sets `Team.logo = /api/cast/logo/{side}?v={updated_at_ms}`. Allowed when the series is inactive.
pub async fn upload_logo(
    State(s): State<AppState>,
    Path(side): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Resp {
    let Some(side) = side_str(&side) else {
        return err(StatusCode::NOT_FOUND, code!("bad_side"));
    };
    let mime = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| {
            v.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
        })
        .unwrap_or_default();
    if !LOGO_MIMES.contains(&mime.as_str()) {
        return err(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            code!("unsupported_mime"),
        );
    }
    if body.is_empty() {
        return err(StatusCode::BAD_REQUEST, code!("empty_body"));
    }
    if body.len() > LOGO_MAX {
        return err(StatusCode::PAYLOAD_TOO_LARGE, code!("logo_too_large"));
    }
    if !magic_matches(&mime, &body) {
        return err(StatusCode::UNSUPPORTED_MEDIA_TYPE, code!("mime_mismatch"));
    }
    let version: Result<i64, sqlx::Error> = sqlx::query_scalar(
        "INSERT INTO cast_logo (side, mime, bytes, updated_at) VALUES ($1, $2, $3, now())
         ON CONFLICT (side) DO UPDATE SET mime = EXCLUDED.mime, bytes = EXCLUDED.bytes, updated_at = now()
         RETURNING (floor(extract(epoch from updated_at) * 1000))::bigint",
    )
    .bind(side)
    .bind(&mime)
    .bind(body.as_ref())
    .fetch_one(&s.db)
    .await;
    let version = match version {
        Ok(v) => v,
        Err(e) => {
            tracing::error!("cast logo save: {e}");
            return err(StatusCode::INTERNAL_SERVER_ERROR, code!("db"));
        }
    };
    let url = format!("/api/cast/logo/{side}?v={version}");
    mutate_series(&s, false, |c| {
        let team = if side == "blue" {
            &mut c.blue
        } else {
            &mut c.red
        };
        team.logo = Some(url);
        Ok(())
    })
    .await
}

/// GET /api/cast/logo/{side} — logo bytes (404 if none), `X-Content-Type-Options: nosniff`.
/// The stored row is re-checked like an upload (image type + magic bytes): a row that did not
/// come through `upload_logo` (e.g. restored from an imported backup) is never served as
/// another type, such as HTML on the app's own origin. `Content-Security-Policy: sandbox`
/// as a second barrier.
pub async fn get_logo(State(s): State<AppState>, Path(side): Path<String>) -> Response {
    let Some(side) = side_str(&side) else {
        return err(StatusCode::NOT_FOUND, code!("bad_side")).into_response();
    };
    let row: Result<Option<(String, Vec<u8>)>, sqlx::Error> =
        sqlx::query_as("SELECT mime, bytes FROM cast_logo WHERE side = $1")
            .bind(side)
            .fetch_optional(&s.db)
            .await;
    match row {
        Ok(Some((mime, _))) if !LOGO_MIMES.contains(&mime.as_str()) => {
            tracing::warn!("cast logo {side}: stored type {mime:?} is not an image, not served");
            err(StatusCode::NOT_FOUND, code!("no_logo")).into_response()
        }
        Ok(Some((mime, bytes))) if !magic_matches(&mime, &bytes) => {
            tracing::warn!("cast logo {side}: stored bytes do not match {mime:?}, not served");
            err(StatusCode::NOT_FOUND, code!("no_logo")).into_response()
        }
        Ok(Some((mime, bytes))) => (
            [
                (header::CONTENT_TYPE, mime),
                (header::CACHE_CONTROL, "public, max-age=86400".to_string()),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
                (
                    header::CONTENT_SECURITY_POLICY,
                    "sandbox; default-src 'none'".to_string(),
                ),
            ],
            bytes,
        )
            .into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, code!("no_logo")).into_response(),
        Err(e) => {
            tracing::error!("cast logo load: {e}");
            err(StatusCode::INTERNAL_SERVER_ERROR, code!("db")).into_response()
        }
    }
}

#[derive(Deserialize, Default)]
pub struct LineupQuery {
    #[serde(default)]
    blue: String,
    #[serde(default)]
    red: String,
}

/// Maximum length of a toon received by the lineup route (bytes).
const TOON_MAX: usize = 64;

/// One team: comma-separated toons, position kept (empty field = unlinked player).
/// `None` if an entry exceeds `TOON_MAX`.
fn split_toons(s: &str) -> Option<Vec<String>> {
    if s.is_empty() {
        return Some(Vec::new());
    }
    s.split(',')
        .map(str::trim)
        .map(|t| (t.len() <= TOON_MAX).then(|| t.to_owned()))
        .collect()
}

/// GET /api/cast/lineup?blue=toon,...&red=toon,... : `{ blue: [[HeroCount]], red: [[HeroCount]] }`,
/// one list per player in the order received (empty if unlinked or < 5 games). A single SQL query.
pub async fn get_lineup(State(s): State<AppState>, Query(q): Query<LineupQuery>) -> Resp {
    let (Some(blue), Some(red)) = (split_toons(&q.blue), split_toons(&q.red)) else {
        return err(StatusCode::BAD_REQUEST, code!("bad_toon"));
    };
    if blue.len() > lineup::MAX_PER_SIDE || red.len() > lineup::MAX_PER_SIDE {
        return bad_input(code!("too_many_players"));
    }
    let all: Vec<String> = blue.iter().chain(red.iter()).cloned().collect();
    match lineup::recent_heroes_many(&s.db, &all).await {
        Ok(mut v) => {
            let red_part = v.split_off(blue.len());
            (StatusCode::OK, Json(json!({ "blue": v, "red": red_part })))
        }
        Err(e) => {
            tracing::error!("cast lineup: {e}");
            err(StatusCode::INTERNAL_SERVER_ERROR, code!("db"))
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::api_tests::{call, call_raw, test_state};
    use crate::cast::store;
    use serde_json::json;
    use std::time::{Duration, Instant};

    use crate::cast::TEST_DB_LOCK as DB_LOCK;

    fn start_body() -> J {
        json!({"blue":{"name":"Blue Co"},"red":{"name":"Red Co"},"bo":5,"format":"fearless","pool":["A","B","C"]})
    }

    #[tokio::test]
    async fn post_series_rejects_oversized_pool_and_long_names_without_changing_state() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        call(&state, "POST", "/api/cast/series", Some(start_body())).await;
        let before = call(&state, "GET", "/api/cast", None).await.1;
        let too_many: Vec<String> = (0..33).map(|i| format!("Map{i}")).collect();
        let mut body = start_body();
        body["pool"] = json!(too_many);
        let (st, v) = call(&state, "POST", "/api/cast/series", Some(body)).await;
        assert_eq!(
            (st, v["error"].as_str()),
            (StatusCode::BAD_REQUEST, Some("bad_pool"))
        );
        let mut body = start_body();
        body["pool"] = json!(["x".repeat(65)]);
        let (st, v) = call(&state, "POST", "/api/cast/series", Some(body)).await;
        assert_eq!(
            (st, v["error"].as_str()),
            (StatusCode::BAD_REQUEST, Some("bad_pool"))
        );
        let after = call(&state, "GET", "/api/cast", None).await.1;
        assert_eq!(before, after, "a refusal changes nothing");
        // 32 maps of 64 characters: at the bound, accepted
        let mut body = start_body();
        body["pool"] = json!((0..32).map(|i| format!("{i:0>64}")).collect::<Vec<_>>());
        let (st, _) = call(&state, "POST", "/api/cast/series", Some(body)).await;
        assert_eq!(st, StatusCode::OK);
    }

    #[tokio::test]
    async fn teams_with_overlong_text_are_400_bad_team() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        let mut body = start_body();
        body["blue"] = json!({"name": "n".repeat(65)});
        let (st, v) = call(&state, "POST", "/api/cast/series", Some(body)).await;
        assert_eq!(
            (st, v["error"].as_str()),
            (StatusCode::BAD_REQUEST, Some("bad_team"))
        );
        call(&state, "POST", "/api/cast/series", Some(start_body())).await;
        let long_tag =
            json!({"name":"B","players":[{"name":"p","tagline":"t".repeat(121)},{},{},{},{}]});
        let ok_team = json!({"name":"R"});
        let (st, v) = call(
            &state,
            "PUT",
            "/api/cast/teams",
            Some(json!({"blue": long_tag, "red": ok_team})),
        )
        .await;
        assert_eq!(
            (st, v["error"].as_str()),
            (StatusCode::BAD_REQUEST, Some("bad_team"))
        );
    }

    #[tokio::test]
    async fn json_body_over_64_kib_is_413() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        let mut body = start_body();
        body["pool"] = json!(["z".repeat(70 * 1024)]);
        let (st, _) = call(&state, "POST", "/api/cast/series", Some(body)).await;
        assert_eq!(st, StatusCode::PAYLOAD_TOO_LARGE);
    }

    #[tokio::test]
    async fn get_cast_returns_default_inactive_series() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        let (st, v) = call(&state, "GET", "/api/cast", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["active"], false);
        assert_eq!(v["scene"], "hide");
        assert_eq!(v["pool"], json!([]));
    }

    #[tokio::test]
    async fn start_series_aligns_draft_format_and_steps() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        {
            let mut d = state.draft.write().await;
            *d = crate::draft::DraftState::new(
                Format::Standard,
                crate::draft::Side::Red,
                "Sky Temple".into(),
            );
            d.apply("Muradin").unwrap();
            d.series_bans.insert("Valla".into());
            d.set_unavailable("Jaina", true);
        }
        let (st, _) = call(&state, "POST", "/api/cast/series", Some(start_body())).await;
        assert_eq!(st, StatusCode::OK);
        let d = state.draft.read().await;
        assert_eq!(d.format, Format::Fearless);
        assert_eq!(d.steps, crate::draft::steps_for(Format::Fearless));
        assert_eq!(d.cursor, 0);
        assert!(d.assignments.iter().all(|a| a.is_none()) && d.assignments.len() == d.steps.len());
        assert!(d.series_bans.is_empty());
        assert_eq!(d.map, "Sky Temple");
        assert_eq!(d.first_pick, crate::draft::Side::Red);
        assert!(d.manual_unavailable.contains("Jaina"));
        assert_eq!(d.blue.name, "Blue Co");
    }

    #[tokio::test]
    async fn start_series_deselects_replay_game_and_stops_autoplay() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        {
            let mut d = state.draft.write().await;
            d.replay.current = Some(0);
            d.replay.playing = true;
            d.replay.next_at_ms = Some(1);
            d.replay.interval_ms = 9_000;
        }
        call(&state, "POST", "/api/cast/series", Some(start_body())).await;
        let d = state.draft.read().await;
        assert_eq!(d.replay.current, None);
        assert!(!d.replay.playing);
        assert_eq!(d.replay.next_at_ms, None);
        assert_eq!(d.replay.interval_ms, 9_000);
    }

    #[tokio::test]
    async fn start_series_with_same_format_still_resets_game() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        {
            let mut d = state.draft.write().await;
            *d = crate::draft::DraftState::new(
                Format::Fearless,
                crate::draft::Side::Blue,
                "Sky Temple".into(),
            );
            d.apply("Muradin").unwrap();
            d.start_next_game();
            d.apply("Jaina").unwrap();
        }
        call(&state, "POST", "/api/cast/series", Some(start_body())).await;
        let d = state.draft.read().await;
        assert_eq!(d.format, Format::Fearless);
        assert_eq!(d.cursor, 0);
        assert!(d.series_bans.is_empty() && d.series_games.is_empty());
    }

    #[tokio::test]
    async fn post_series_activates_and_resets_games() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        call(&state, "POST", "/api/cast/series", Some(start_body())).await;
        call(
            &state,
            "POST",
            "/api/cast/pool/map",
            Some(json!({"name":"A","status":"picked","by":"blue"})),
        )
        .await;
        let (_, g) = call(
            &state,
            "POST",
            "/api/cast/games/start",
            Some(json!({"map":"A"})),
        )
        .await;
        assert_eq!(g["number"], 1);
        call(
            &state,
            "POST",
            "/api/cast/games/1/winner",
            Some(json!({"side":"red","takedowns":[3,7],"duration_secs":600})),
        )
        .await;
        let (_, v) = call(&state, "GET", "/api/cast", None).await;
        assert_eq!(v["games"][0]["winner"], "red");
        assert_eq!(v["games"][0]["takedowns"], json!([3, 7]));
        assert_eq!(v["games"][0]["duration_secs"], 600);

        let (st, v) = call(&state, "POST", "/api/cast/series", Some(start_body())).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["active"], true);
        assert_eq!(v["games"], json!([]));
        assert_eq!(v["score_override"], J::Null);
        assert_eq!(v["blue"]["name"], "Blue Co");
        assert_eq!(v["pool"].as_array().unwrap().len(), 3);
        assert_eq!(v["pool"][0]["status"], "available");
    }

    #[tokio::test]
    async fn post_series_accepts_full_teams_and_players() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        let body = json!({
            "blue":{"name":"Blue Co","record":"4-1","captain":2,
                    "players":[{"name":"P1","tagline":"t1"},{"name":"P2"},{"name":"P3"},{"name":"P4"},{"name":"P5"}]},
            "red":{"name":"Red Co"},"bo":3,"format":"standard","pool":["A","B"]});
        let (st, v) = call(&state, "POST", "/api/cast/series", Some(body)).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["blue"]["record"], "4-1");
        assert_eq!(v["blue"]["captain"], 2);
        assert_eq!(v["blue"]["players"][0]["name"], "P1");
        assert_eq!(v["blue"]["players"][0]["tagline"], "t1");
        assert_eq!(v["blue"]["players"][4]["name"], "P5");
        assert_eq!(v["red"]["name"], "Red Co");
        assert_eq!(v["red"]["players"].as_array().unwrap().len(), 5);
    }

    #[tokio::test]
    async fn post_series_with_name_only_still_works_and_keeps_logos() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        {
            let mut c = state.cast.write().await;
            c.blue.logo = Some("/api/cast/logo/blue?v=1".into());
        }
        let (st, v) = call(&state, "POST", "/api/cast/series", Some(start_body())).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["blue"]["name"], "Blue Co");
        assert_eq!(v["blue"]["logo"], "/api/cast/logo/blue?v=1");
        assert_eq!(v["red"]["logo"], J::Null);
    }

    #[tokio::test]
    async fn invalid_map_marking_returns_409_and_leaves_state() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        call(&state, "POST", "/api/cast/series", Some(start_body())).await;
        let before = state.cast.read().await.clone();
        let (st, v) = call(
            &state,
            "POST",
            "/api/cast/pool/map",
            Some(json!({"name":"Z","status":"decider"})),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(v["error"], "not_in_pool");
        assert_eq!(*state.cast.read().await, before);
    }

    #[tokio::test]
    async fn marking_a_played_map_returns_409() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        call(&state, "POST", "/api/cast/series", Some(start_body())).await;
        call(
            &state,
            "POST",
            "/api/cast/pool/map",
            Some(json!({"name":"A","status":"picked","by":"blue"})),
        )
        .await;
        call(
            &state,
            "POST",
            "/api/cast/games/start",
            Some(json!({"map":"A"})),
        )
        .await;
        let (st, v) = call(
            &state,
            "POST",
            "/api/cast/pool/map",
            Some(json!({"name":"A","status":"banned","by":"red"})),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(v["error"], "map_already_played");
    }

    #[tokio::test]
    async fn mutations_on_inactive_series_return_409_except_series_and_scene() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        *state.cast.write().await = Series::new();
        let team = json!({"name":"x","players":[{},{},{},{},{}]});
        let cases = [
            ("PUT", "/api/cast/teams", json!({"blue":team,"red":team})),
            (
                "POST",
                "/api/cast/pool/map",
                json!({"name":"A","status":"banned","by":"red"}),
            ),
            ("POST", "/api/cast/games/start", json!({"map":"A"})),
            ("POST", "/api/cast/games/1/winner", json!({"side":"blue"})),
            ("DELETE", "/api/cast/games/1", J::Null),
            ("POST", "/api/cast/score", json!({"blue":1,"red":0})),
            ("POST", "/api/cast/lineup-mode", json!({"mode":"a"})),
            ("POST", "/api/cast/slide", json!({"index":2})),
        ];
        for (m, p, b) in cases {
            let (st, v) = call(&state, m, p, Some(b)).await;
            assert_eq!(st, StatusCode::CONFLICT, "{p}");
            assert_eq!(v["error"], "series_inactive", "{p}");
        }
        assert!(!state.cast.read().await.active);
        let (st, _) = call(
            &state,
            "POST",
            "/api/cast/scene",
            Some(json!({"scene":"lineups"})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let (st, _) = call(&state, "POST", "/api/cast/series", Some(start_body())).await;
        assert_eq!(st, StatusCode::OK);
        let (st, v) = call(
            &state,
            "POST",
            "/api/cast/score",
            Some(json!({"blue":1,"red":0})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["score_override"], json!([1, 0]));
        let (_, v) = call(&state, "POST", "/api/cast/score", Some(J::Null)).await;
        assert_eq!(v["score_override"], J::Null);
        // the scene survives the series restart
        assert_eq!(v["scene"], "lineups");
    }

    #[tokio::test]
    async fn teams_lineup_mode_and_slide_update_state() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        call(&state, "POST", "/api/cast/series", Some(start_body())).await;
        let team =
            json!({"name":"T","record":"3-1","captain":2,"players":[{"name":"p1"},{},{},{},{}]});
        let (st, v) = call(
            &state,
            "PUT",
            "/api/cast/teams",
            Some(json!({"blue":team,"red":{"name":"R"}})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["blue"]["players"][0]["name"], "p1");
        assert_eq!(v["blue"]["captain"], 2);
        let (_, v) = call(
            &state,
            "POST",
            "/api/cast/lineup-mode",
            Some(json!({"mode":"b"})),
        )
        .await;
        assert_eq!(v["lineup_mode"], "b");
        call(
            &state,
            "POST",
            "/api/cast/pool/map",
            Some(json!({"name":"A","status":"picked","by":"blue"})),
        )
        .await;
        call(
            &state,
            "POST",
            "/api/cast/games/start",
            Some(json!({"map":"A"})),
        )
        .await;
        let (_, v) = call(
            &state,
            "POST",
            "/api/cast/slide",
            Some(json!({"game":1,"auto":true,"interval_ms":1})),
        )
        .await;
        assert_eq!(v["slide"]["game"], 1);
        assert_eq!(v["slide"]["auto"], true);
        assert_eq!(v["slide"]["interval_ms"], 500);
        assert_eq!(v["slide"]["index"], 0);
        assert!(
            v["slide"]["since_ms"].as_i64().is_some_and(|t| t > 0),
            "rotation anchor set"
        );
    }

    #[tokio::test]
    async fn slide_game_zero_clears_pinned_game() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        call(&state, "POST", "/api/cast/series", Some(start_body())).await;
        for m in ["A", "B"] {
            call(
                &state,
                "POST",
                "/api/cast/pool/map",
                Some(json!({"name":m,"status":"picked","by":"blue"})),
            )
            .await;
            call(
                &state,
                "POST",
                "/api/cast/games/start",
                Some(json!({"map":m})),
            )
            .await;
        }
        let (_, v) = call(&state, "POST", "/api/cast/slide", Some(json!({"game":2}))).await;
        assert_eq!(v["slide"]["game"], 2);
        let (st, v) = call(
            &state,
            "POST",
            "/api/cast/slide",
            Some(json!({"game":0,"auto":true})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert!(v["slide"]["game"].is_null());
        assert_eq!(v["slide"]["auto"], true);
    }

    #[tokio::test]
    async fn scene_change_broadcasts_cast_updated() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        let mut rx = state.events.subscribe();
        let (st, v) = call(
            &state,
            "POST",
            "/api/cast/scene",
            Some(json!({"scene":"draft"})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["scene"], "draft");
        assert_eq!(rx.recv().await.unwrap(), json!({"type":"cast.updated"}));
    }

    #[tokio::test]
    async fn state_survives_restart() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        call(&state, "POST", "/api/cast/series", Some(start_body())).await;
        call(
            &state,
            "POST",
            "/api/cast/scene",
            Some(json!({"scene":"ingame"})),
        )
        .await;
        let saved = state.cast.read().await.clone();
        assert_eq!(store::load(&state.db).await, Some(saved));
    }

    #[test]
    fn load_of_garbage_json_returns_none() {
        assert!(store::decode(json!([1, 2])).is_none());
        assert!(store::decode(json!("x")).is_none());
        assert!(store::decode(json!(null)).is_none());
        // partial object: defaults
        assert_eq!(store::decode(json!({})), Some(Series::new()));
        assert_eq!(store::decode(json!({"x": 1})), Some(Series::new()));
        // `players` array of the wrong length
        assert!(store::decode(json!({"blue": {"players": [{}, {}, {}]}})).is_none());
        // unknown enum values
        assert!(store::decode(json!({"scene": "nope"})).is_none());
        assert!(store::decode(json!({"format": "nope"})).is_none());
        assert!(
            store::decode(json!({"pool": [{"name":"A","status":"banned","by":"green"}]})).is_none()
        );
        // unreadable game summary (old `{}`): ignored, the series stays loadable
        let s =
            store::decode(json!({"games": [{"number": 1, "map": "A", "summary": {}}]})).unwrap();
        assert_eq!((s.games.len(), s.games[0].summary.is_none()), (1, true));
    }

    #[tokio::test]
    async fn load_of_unreadable_row_returns_none() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        sqlx::query("INSERT INTO cast_live (id, state) VALUES (1, $1) ON CONFLICT (id) DO UPDATE SET state = EXCLUDED.state")
            .bind(json!({"scene": "nope", "blue": {"players": [{}, {}, {}]}}))
            .execute(&state.db)
            .await
            .unwrap();
        assert!(store::load(&state.db).await.is_none());
        sqlx::query("UPDATE cast_live SET state = '[1]'::jsonb WHERE id = 1")
            .execute(&state.db)
            .await
            .unwrap();
        assert!(store::load(&state.db).await.is_none());
    }

    const PNG: [u8; 12] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 1];

    async fn logo_rows(state: &AppState) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM cast_logo")
            .fetch_one(&state.db)
            .await
            .unwrap()
    }

    async fn clear_logos(state: &AppState) {
        sqlx::query("DELETE FROM cast_logo")
            .execute(&state.db)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn logo_upload_stores_and_serves_same_bytes() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        clear_logos(&state).await;
        let (st, bytes) = call_raw(
            &state,
            "POST",
            "/api/cast/logo/blue",
            Some("image/png"),
            PNG.to_vec(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let v: J = serde_json::from_slice(&bytes).unwrap();
        let url = v["blue"]["logo"].as_str().unwrap().to_string();
        assert!(url.starts_with("/api/cast/logo/blue?v="), "{url}");
        assert_eq!(
            state.cast.read().await.blue.logo.as_deref(),
            Some(url.as_str())
        );
        let (st, got) = call_raw(&state, "GET", &url, None, vec![]).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(got, PNG.to_vec());
        {
            use tower::util::ServiceExt;
            let req = axum::http::Request::get(&url)
                .body(axum::body::Body::empty())
                .unwrap();
            let resp = crate::api_tests::app(&state).oneshot(req).await.unwrap();
            assert_eq!(resp.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
            assert_eq!(resp.headers()[header::CONTENT_TYPE], "image/png");
        }
        let (st, _) = call_raw(&state, "GET", "/api/cast/logo/red", None, vec![]).await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        // the logo survives the series restart
        let (_, v) = call(&state, "POST", "/api/cast/series", Some(start_body())).await;
        assert_eq!(v["blue"]["logo"].as_str(), Some(url.as_str()));
        clear_logos(&state).await;
    }

    #[tokio::test]
    async fn logo_over_512kb_is_413() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        clear_logos(&state).await;
        let (st, _) = call_raw(
            &state,
            "POST",
            "/api/cast/logo/red",
            Some("image/png"),
            vec![1; 512 * 1024 + 1],
        )
        .await;
        assert_eq!(st, StatusCode::PAYLOAD_TOO_LARGE);
        let (st, _) = call_raw(
            &state,
            "POST",
            "/api/cast/logo/red",
            Some("image/png"),
            vec![1; 700 * 1024],
        )
        .await;
        assert_eq!(st, StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(logo_rows(&state).await, 0);
        let mut max = PNG.to_vec();
        max.resize(512 * 1024, 1);
        let (st, _) = call_raw(&state, "POST", "/api/cast/logo/red", Some("image/png"), max).await;
        assert_eq!(st, StatusCode::OK);
        clear_logos(&state).await;
    }

    #[tokio::test]
    async fn logo_wrong_mime_is_415() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        clear_logos(&state).await;
        let (st, _) = call_raw(
            &state,
            "POST",
            "/api/cast/logo/blue",
            Some("image/gif"),
            PNG.to_vec(),
        )
        .await;
        assert_eq!(st, StatusCode::UNSUPPORTED_MEDIA_TYPE);
        let (st, _) = call_raw(&state, "POST", "/api/cast/logo/blue", None, PNG.to_vec()).await;
        assert_eq!(st, StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert_eq!(logo_rows(&state).await, 0);
    }

    /// Item 5: byte signature ≠ declared type → 415 `mime_mismatch`, nothing is stored.
    #[tokio::test]
    async fn logo_magic_bytes_must_match_declared_mime() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        clear_logos(&state).await;
        let jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10];
        let mut webp = b"RIFF".to_vec();
        webp.extend([0x10, 0, 0, 0]);
        webp.extend(b"WEBPVP8 ");
        let svg = b"<svg onload=x>".to_vec();
        for (mime, bytes) in [
            ("image/png", jpeg.clone()),
            ("image/jpeg", PNG.to_vec()),
            ("image/webp", PNG.to_vec()),
            ("image/png", svg),
        ] {
            let (st, b) = call_raw(&state, "POST", "/api/cast/logo/blue", Some(mime), bytes).await;
            assert_eq!(st, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{mime}");
            assert_eq!(
                serde_json::from_slice::<J>(&b).unwrap()["error"],
                "mime_mismatch"
            );
        }
        assert_eq!(logo_rows(&state).await, 0);
        for (mime, bytes) in [
            ("image/jpeg", jpeg),
            ("image/webp", webp),
            ("image/png", PNG.to_vec()),
        ] {
            let (st, _) = call_raw(&state, "POST", "/api/cast/logo/blue", Some(mime), bytes).await;
            assert_eq!(st, StatusCode::OK, "{mime}");
        }
        clear_logos(&state).await;
    }

    /// Item 6: a toon entry > 64 bytes → 400 `bad_toon`.
    #[tokio::test]
    async fn lineup_rejects_overlong_toon() {
        let Some(state) = test_state(None).await else {
            return;
        };
        let long = "x".repeat(65);
        let (st, v) = call(
            &state,
            "GET",
            &format!("/api/cast/lineup?blue=a,{long}&red="),
            None,
        )
        .await;
        assert_eq!(
            (st, v["error"].as_str()),
            (StatusCode::BAD_REQUEST, Some("bad_toon"))
        );
        let ok = "x".repeat(64);
        let (st, _) = call(
            &state,
            "GET",
            &format!("/api/cast/lineup?blue={ok}&red="),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(split_toons(""), Some(vec![]));
        assert_eq!(
            split_toons(" a , ,b"),
            Some(vec!["a".to_owned(), String::new(), "b".to_owned()])
        );
    }

    /// R25: `game` must exist (0 = unpin), `index` ≤ 99; refusal → state unchanged.
    #[tokio::test]
    async fn slide_on_inactive_series_is_409_even_with_bad_index() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        *state.cast.write().await = crate::cast::Series::new();
        let (st, v) = call(
            &state,
            "POST",
            "/api/cast/slide",
            Some(json!({"index":100})),
        )
        .await;
        assert_eq!(
            (st, v["error"].as_str()),
            (StatusCode::CONFLICT, Some("series_inactive"))
        );
    }

    #[tokio::test]
    async fn slide_rejects_unknown_game_and_index_over_99() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        call(&state, "POST", "/api/cast/series", Some(start_body())).await;
        let before = state.cast.read().await.clone();
        let (st, v) = call(&state, "POST", "/api/cast/slide", Some(json!({"game":1}))).await;
        assert_eq!(
            (st, v["error"].as_str()),
            (StatusCode::CONFLICT, Some("unknown_game"))
        );
        let (st, v) = call(
            &state,
            "POST",
            "/api/cast/slide",
            Some(json!({"index":100})),
        )
        .await;
        assert_eq!(
            (st, v["error"].as_str()),
            (StatusCode::BAD_REQUEST, Some("bad_index"))
        );
        assert_eq!(*state.cast.read().await, before);
        let (st, v) = call(
            &state,
            "POST",
            "/api/cast/slide",
            Some(json!({"index":99,"game":0})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["slide"]["index"], 99);
    }

    #[tokio::test]
    async fn logo_empty_body_is_400() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        clear_logos(&state).await;
        let (st, _) = call_raw(
            &state,
            "POST",
            "/api/cast/logo/blue",
            Some("image/png"),
            vec![],
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
        let (st, _) = call_raw(
            &state,
            "POST",
            "/api/cast/logo/green",
            Some("image/png"),
            PNG.to_vec(),
        )
        .await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        assert_eq!(logo_rows(&state).await, 0);
    }

    #[tokio::test]
    async fn post_series_with_bad_bo_is_400_and_leaves_state() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        let before = state.cast.read().await.clone();
        for bo in [0, 2, 4, 9] {
            let mut b = start_body();
            b["bo"] = json!(bo);
            let (st, v) = call(&state, "POST", "/api/cast/series", Some(b)).await;
            assert_eq!(st, StatusCode::BAD_REQUEST, "bo={bo}");
            assert_eq!(v["error"], "bad_bo");
        }
        assert_eq!(*state.cast.read().await, before);
        let mut b = start_body();
        b["bo"] = json!(7);
        assert_eq!(
            call(&state, "POST", "/api/cast/series", Some(b)).await.0,
            StatusCode::OK
        );
    }

    #[tokio::test]
    async fn mutations_sync_into_draft_and_broadcast() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        call(&state, "POST", "/api/cast/series", Some(start_body())).await;
        {
            let d = state.draft.read().await;
            assert_eq!(
                (d.blue.name.as_str(), d.red.name.as_str(), d.bo, d.score),
                ("Blue Co", "Red Co", 5, [0, 0])
            );
        }
        let team = json!({"name":"T","players":[{"name":"p1"},{"name":"p2"},{},{},{}]});
        call(
            &state,
            "PUT",
            "/api/cast/teams",
            Some(json!({"blue":team,"red":{"name":"R"}})),
        )
        .await;
        call(
            &state,
            "POST",
            "/api/cast/pool/map",
            Some(json!({"name":"A","status":"picked","by":"blue"})),
        )
        .await;
        call(
            &state,
            "POST",
            "/api/cast/games/start",
            Some(json!({"map":"A"})),
        )
        .await;
        let mut rx = state.events.subscribe();
        call(
            &state,
            "POST",
            "/api/cast/games/1/winner",
            Some(json!({"side":"red"})),
        )
        .await;
        {
            let d = state.draft.read().await;
            assert_eq!(d.blue.name, "T");
            assert_eq!(d.blue.players[1], "p2");
            assert_eq!(d.score, [0, 1]);
        }
        let mut seen = vec![];
        while let Ok(e) = rx.try_recv() {
            seen.push(e["type"].as_str().unwrap_or("").to_string());
        }
        assert!(
            seen.contains(&"draft.updated".to_string())
                && seen.contains(&"cast.updated".to_string()),
            "{seen:?}"
        );
        call(
            &state,
            "POST",
            "/api/cast/score",
            Some(json!({"blue":3,"red":2})),
        )
        .await;
        assert_eq!(state.draft.read().await.score, [3, 2]);
    }

    /// R21: correct a winner (score, lineup B, draft sync follow) and remove the last
    /// game launched by mistake (the map becomes launchable again); typed refusals, state unchanged.
    #[tokio::test]
    async fn change_winner_and_remove_last_game() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        call(&state, "POST", "/api/cast/series", Some(start_body())).await;
        for (m, by) in [("A", "blue"), ("B", "red")] {
            call(
                &state,
                "POST",
                "/api/cast/pool/map",
                Some(json!({"name":m,"status":"picked","by":by})),
            )
            .await;
        }
        call(
            &state,
            "POST",
            "/api/cast/games/start",
            Some(json!({"map":"A"})),
        )
        .await;
        call(
            &state,
            "POST",
            "/api/cast/games/1/winner",
            Some(json!({"side":"blue"})),
        )
        .await;
        assert_eq!(state.draft.read().await.score, [1, 0]);
        let (st, v) = call(
            &state,
            "POST",
            "/api/cast/games/1/winner",
            Some(json!({"side":"red"})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["games"][0]["winner"], "red");
        assert_eq!(state.draft.read().await.score, [0, 1]);
        assert_eq!(
            state.cast.read().await.lineup_mode_effective(),
            LineupMode::B
        );

        call(
            &state,
            "POST",
            "/api/cast/games/start",
            Some(json!({"map":"B"})),
        )
        .await;
        // game 1: not the last one; game 2 unknown after removal
        let (st, v) = call(&state, "DELETE", "/api/cast/games/1", None).await;
        assert_eq!(
            (st, v["error"].as_str()),
            (StatusCode::CONFLICT, Some("not_last_game"))
        );
        let mut rx = state.events.subscribe();
        let (st, v) = call(&state, "DELETE", "/api/cast/games/2", None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v["games"].as_array().map(Vec::len), Some(1));
        assert_eq!(v["pool"][1]["status"], "picked");
        assert_eq!(state.cast.read().await.next_map(), Some("B"));
        assert_eq!(state.draft.read().await.score, [0, 1]);
        let mut seen = vec![];
        while let Ok(e) = rx.try_recv() {
            seen.push(e["type"].as_str().unwrap_or("").to_string());
        }
        assert!(seen.contains(&"cast.updated".to_string()), "{seen:?}");
        let (st, v) = call(&state, "DELETE", "/api/cast/games/2", None).await;
        assert_eq!(
            (st, v["error"].as_str()),
            (StatusCode::CONFLICT, Some("unknown_game"))
        );
        // game 1 has a winner: not removable
        let before = state.cast.read().await.clone();
        let (st, v) = call(&state, "DELETE", "/api/cast/games/1", None).await;
        assert_eq!(
            (st, v["error"].as_str()),
            (StatusCode::CONFLICT, Some("game_has_result"))
        );
        assert_eq!(*state.cast.read().await, before);
        // map B relaunches with the same number
        let (_, g) = call(
            &state,
            "POST",
            "/api/cast/games/start",
            Some(json!({"map":"B"})),
        )
        .await;
        assert_eq!(g["number"], 2);
    }

    /// Item 1: an older snapshot (lower version) written after a more recent one is ignored.
    /// This exercises `save_versioned`'s `cast_saved` fast-path short-circuit (never reaches the
    /// saver task at all for the stale writes below) — it is NOT a test of the saver task's own
    /// `v <= last` ordering guard under real concurrency; `interleaved_mutations_persist_and_sync_latest_state`
    /// below is the one that proves the saver stays correct when two sends race past this
    /// short-circuit at nearly the same version.
    #[tokio::test]
    async fn older_snapshot_never_overwrites_newer_one() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        let (mut old, mut new) = (Series::new(), Series::new());
        old.scene = Scene::Series;
        new.scene = Scene::Draft;
        persist(&state, &new, 2).await.unwrap();
        persist(&state, &old, 1).await.unwrap();
        assert_eq!(store::load(&state.db).await, Some(new.clone()));
        // same version replayed: ignored too
        persist(&state, &old, 2).await.unwrap();
        assert_eq!(store::load(&state.db).await, Some(new));
    }

    /// Items 1 + 4: two concurrent mutations (with draft sync) — the database and the draft end
    /// on the most recent in-memory state, whatever the order of the persistences.
    #[tokio::test]
    async fn interleaved_mutations_persist_and_sync_latest_state() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        call(&state, "POST", "/api/cast/series", Some(start_body())).await;
        for round in 0..20u8 {
            let (a, b) = (state.clone(), state.clone());
            let ta = tokio::spawn(async move {
                call(
                    &a,
                    "POST",
                    "/api/cast/score",
                    Some(json!({"blue": round, "red": 0})),
                )
                .await
            });
            let tb = tokio::spawn(async move {
                call(
                    &b,
                    "POST",
                    "/api/cast/score",
                    Some(json!({"blue": 0, "red": round})),
                )
                .await
            });
            assert_eq!(ta.await.unwrap().0, StatusCode::OK);
            assert_eq!(tb.await.unwrap().0, StatusCode::OK);
            let mem = state.cast.read().await.clone();
            assert_eq!(
                store::load(&state.db).await.as_ref(),
                Some(&mem),
                "round {round}"
            );
            assert_eq!(state.draft.read().await.score, mem.score(), "round {round}");
        }
    }

    /// Item 4: the sync re-reads the CURRENT cast state (not the snapshot of an earlier mutation).
    #[tokio::test]
    async fn sync_draft_copies_current_cast_state() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        call(&state, "POST", "/api/cast/series", Some(start_body())).await;
        {
            let mut c = state.cast.write().await;
            c.score_override = Some([3, 1]);
            c.blue.name = "Newer".into();
        }
        sync_draft(&state, false).await.unwrap();
        let d = state.draft.read().await;
        assert_eq!((d.score, d.blue.name.as_str()), ([3, 1], "Newer"));
    }

    /// R24: database write impossible → 500 `persist_failed`, state applied in memory, broadcast.
    #[tokio::test]
    async fn failed_save_answers_500_persist_failed_but_applies_and_broadcasts() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        state.db.close().await;
        let mut rx = state.events.subscribe();
        let (st, v) = call(
            &state,
            "POST",
            "/api/cast/scene",
            Some(json!({"scene":"lineups"})),
        )
        .await;
        assert_eq!(
            (st, v["error"].as_str()),
            (StatusCode::INTERNAL_SERVER_ERROR, Some("persist_failed"))
        );
        assert_eq!(state.cast.read().await.scene, Scene::Lineups);
        assert_eq!(rx.recv().await.unwrap(), json!({"type":"cast.updated"}));
    }

    /// Item 2: stable error codes (05-api contract), independent of the Rust name.
    #[test]
    fn cast_error_codes_are_stable() {
        let all = [
            (CastError::UnknownMap, "unknown_map"),
            (CastError::NotInPool, "not_in_pool"),
            (CastError::DuplicateDecider, "duplicate_decider"),
            (CastError::MapNotChosen, "map_not_chosen"),
            (CastError::UnknownGame, "unknown_game"),
            (CastError::WinnerAlreadySet, "winner_already_set"),
            (CastError::NotLastGame, "not_last_game"),
            (CastError::GameHasResult, "game_has_result"),
            (CastError::MapAlreadyPlayed, "map_already_played"),
            (CastError::SeriesInactive, "series_inactive"),
            (CastError::SideMismatch, "side_mismatch"),
            (CastError::SeriesChanged, "series_changed"),
        ];
        for (e, code) in all {
            assert_eq!(e.code().as_str(), code);
            let (st, body) = conflict(e);
            assert_eq!(st, StatusCode::CONFLICT);
            assert_eq!(body.0, json!({"error": code}));
        }
    }

    /// Item 3: a more recent `schema_version` is reported but the state stays loadable.
    #[test]
    fn newer_schema_is_detected_and_still_loads() {
        assert_eq!(
            store::newer_schema(&json!({"schema_version": 99})),
            Some(99)
        );
        assert_eq!(
            store::newer_schema(&json!({"schema_version": crate::cast::SCHEMA_VERSION})),
            None
        );
        assert_eq!(store::newer_schema(&json!({})), None);
        let s = store::decode(json!({"schema_version": 99, "bo": 3})).unwrap();
        assert_eq!((s.schema_version, s.bo), (99, 3));
    }

    #[tokio::test]
    async fn scene_switch_to_overlay_poll_under_500ms() {
        let _g = DB_LOCK.lock().await;
        let Some(state) = test_state(None).await else {
            return;
        };
        let t0 = Instant::now();
        call(
            &state,
            "POST",
            "/api/cast/scene",
            Some(json!({"scene":"series"})),
        )
        .await;
        let (_, v) = call(&state, "GET", "/api/cast", None).await;
        assert_eq!(v["scene"], "series");
        assert!(
            t0.elapsed() < Duration::from_millis(500),
            "{:?}",
            t0.elapsed()
        );
    }
}
