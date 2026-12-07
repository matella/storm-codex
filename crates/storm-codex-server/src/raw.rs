//! Dump decoded on demand (`GET /api/matches/{id}/raw?stream=…`): decodes the archived file
//! on the fly (storm-replay) with a **bounded LRU** disk cache (RAW_CACHE_MAX_BYTES). Never
//! any mass pre-decoding — the spec's 3rd data tier.

use crate::api_error::{self, Code};
use crate::AppState;
use axum::{
    extract::{Path, Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::Value as J;
use storm_replay::{Replay, Value};

#[derive(Deserialize)]
pub struct RawQuery {
    #[serde(default = "default_stream")]
    stream: String,
}
fn default_stream() -> String {
    "tracker".into()
}

const STREAMS: [&str; 7] = [
    "header",
    "details",
    "initdata",
    "attributes",
    "tracker",
    "game",
    "message",
];

/// 400 for a `stream` outside the allow-list.
fn unknown_stream(stream: &str) -> (StatusCode, axum::Json<J>) {
    (
        StatusCode::BAD_REQUEST,
        api_error::body_with(
            code!("unknown_stream"),
            &[("stream", serde_json::json!(stream))],
        ),
    )
}

fn failure(status: StatusCode, code: Code) -> Response {
    (status, api_error::body(code)).into_response()
}

/// 404 shared with `replay2d.rs`: no parsed upload with an archived file for this match.
pub(crate) fn archive_not_found() -> Response {
    failure(StatusCode::NOT_FOUND, code!("archive_not_found"))
}

/// 500 shared with `replay2d.rs`: the decoder's text is untranslated `detail`.
pub(crate) fn decode_failed(e: &str) -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        api_error::body_with_detail(code!("decode_failed"), e),
    )
        .into_response()
}

pub(crate) fn decode_panicked() -> Response {
    failure(StatusCode::INTERNAL_SERVER_ERROR, code!("decode_panicked"))
}

pub async fn get_raw(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    Query(q): Query<RawQuery>,
) -> Response {
    // The cache file name only ever embeds the allow-listed constant, never the query string.
    let Some(stream) = STREAMS.iter().copied().find(|s| *s == q.stream) else {
        return unknown_stream(&q.stream).into_response();
    };
    if id <= 0 {
        return archive_not_found();
    }
    // archived file of an upload that produced this match; select match_id too so the cache
    // file name derives from the DB-verified row rather than the raw path parameter.
    let row: Option<(i64, String)> = match sqlx::query_as(
        "SELECT match_id, archived_path FROM uploads WHERE match_id = $1 AND status = 'parsed'
         AND archived_path IS NOT NULL LIMIT 1",
    )
    .bind(id)
    .fetch_optional(&s.db)
    .await
    {
        Ok(v) => v,
        Err(e) => {
            tracing::error!("raw: db lookup failed: {e}");
            return failure(StatusCode::INTERNAL_SERVER_ERROR, code!("db"));
        }
    };
    let Some((match_id, archived)) = row else {
        return archive_not_found();
    };
    let file = s.cfg.archived_file(&archived);

    let cache = s
        .cfg
        .raw_cache_dir
        .join(format!("{match_id}-{stream}.json"));
    // hit: we touch the file (LRU by access mtime) and serve it
    if let Ok(bytes) = tokio::fs::read(&cache).await {
        touch_mtime_bg(cache);
        return json_response(bytes);
    }

    // miss: throttle concurrent cold decodes via parse_sem, then decode + serialise off-runtime
    let Ok(_permit) = s.parse_sem.acquire().await else {
        return decode_panicked();
    };
    // Re-check cache after acquiring permit in case another request just populated it.
    if let Ok(bytes) = tokio::fs::read(&cache).await {
        touch_mtime_bg(cache);
        return json_response(bytes);
    }
    let decoded = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, String> {
        let json = decode_stream(&file, stream)?;
        serde_json::to_vec(&json).map_err(|e| format!("serialisation: {e}"))
    })
    .await;
    let bytes = match decoded {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => return decode_failed(&e),
        Err(_) => return decode_panicked(),
    };
    if let Err(err) = crate::upload::write_atomic(&cache, &bytes).await {
        tracing::warn!("raw cache: could not write {}: {err}", cache.display());
    }
    enforce_lru(&s.cfg.raw_cache_dir, s.cfg.raw_cache_max_bytes).await;
    json_response(bytes)
}

pub(crate) fn touch_mtime_bg(path: std::path::PathBuf) {
    tokio::task::spawn_blocking(move || {
        let _ = filetime_now(&path);
    });
}

/// Reused by `replay2d.rs` (same LRU disk-cache pattern + JSON response).
pub(crate) fn json_response(bytes: Vec<u8>) -> Response {
    ([(header::CONTENT_TYPE, "application/json")], bytes).into_response()
}

pub(crate) fn filetime_now(path: &std::path::Path) -> std::io::Result<()> {
    // "touch": rewrites the access/modification time for the LRU ranking
    let f = std::fs::OpenOptions::new().append(true).open(path)?;
    f.set_modified(std::time::SystemTime::now())
}

/// LRU eviction: as long as the sum of the sizes exceeds `max`, deletes the oldest (mtime).
pub(crate) async fn enforce_lru(dir: &std::path::Path, max: u64) {
    let dir = dir.to_path_buf();
    let _ = tokio::task::spawn_blocking(move || {
        let mut files: Vec<(std::path::PathBuf, u64, std::time::SystemTime)> =
            std::fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .filter_map(|e| e.ok())
                .filter_map(|e| {
                    let m = e.metadata().ok()?;
                    if m.is_file() {
                        Some((e.path(), m.len(), m.modified().ok()?))
                    } else {
                        None
                    }
                })
                .collect();
        let mut total: u64 = files.iter().map(|(_, n, _)| *n).sum();
        if total <= max {
            return;
        }
        files.sort_by_key(|(_, _, t)| *t); // oldest first
        for (path, size, _) in files {
            if total <= max {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total = total.saturating_sub(size);
            }
        }
    })
    .await;
}

fn decode_stream(path: &std::path::Path, stream: &str) -> Result<J, String> {
    let replay = Replay::open(path).map_err(|e| e.to_string())?;
    let to_err = |e: storm_replay::Error| e.to_string();
    Ok(match stream {
        "header" => value_to_json(&replay.header_raw),
        "details" => value_to_json(&replay.details_raw().map_err(to_err)?),
        "initdata" => value_to_json(&replay.initdata_raw().map_err(to_err)?),
        "attributes" => {
            let a = replay.attributes().map_err(to_err)?;
            // light structure (the attributes are small)
            serde_json::json!({"source": a.source, "mapNamespace": a.map_namespace})
        }
        "tracker" => events_to_json(replay.tracker_events().map_err(to_err)?),
        "game" => events_to_json(replay.game_events().map_err(to_err)?),
        "message" => events_to_json(replay.message_events().map_err(to_err)?),
        _ => return Err(format!("unknown stream {stream}")),
    })
}

fn events_to_json(events: Vec<Value>) -> J {
    J::Array(events.iter().map(value_to_json).collect())
}

/// `storm_replay::Value` → JSON (blobs as lossy UTF-8, bitarrays neutralised).
fn value_to_json(v: &Value) -> J {
    match v {
        Value::Null => J::Null,
        Value::Int(i) => J::from(*i),
        Value::Bool(b) => J::from(*b),
        Value::Real(f) => serde_json::Number::from_f64(*f).map_or(J::Null, J::Number),
        Value::Blob(b) => J::from(String::from_utf8_lossy(b).into_owned()),
        Value::Str(s) => J::from(s.as_ref()),
        Value::Fourcc(b) => J::from(String::from_utf8_lossy(b).into_owned()),
        Value::Array(items) => J::Array(items.iter().map(value_to_json).collect()),
        Value::BitArrayBytes { bits, .. } => serde_json::json!([bits, null]),
        Value::BitArrayInt { bits, .. } => serde_json::json!([bits, null]),
        Value::Struct(fields) => J::Object(
            fields
                .iter()
                .map(|(n, v)| (n.to_string(), value_to_json(v)))
                .collect(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_stream_is_a_code_naming_the_stream() {
        let (status, body) = unknown_stream("bogus");
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            body.0,
            serde_json::json!({"error": "unknown_stream", "stream": "bogus"})
        );
    }
}
