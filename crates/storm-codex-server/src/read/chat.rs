//! `GET /api/chat` — cross-match chat search over the `match_messages` read table (migration
//! 0025, filled by `project::index_messages`). Contract: `docs/spec/05-api.md`; design
//! `docs/specs/2026-11-30-chat-visibility-design.md` (tier 3).

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use serde::Deserialize;
use serde_json::Value as J;
use sqlx::{Postgres, QueryBuilder};

use super::{db_err, TOTAL_COUNT};
use crate::{api_error::Code, AppState};

/// Shortest search accepted. Below three characters pg_trgm cannot use the index, and one or two
/// characters match most of the archive anyway; two is the floor the design settled on.
const MIN_Q: usize = 2;
/// Same page size and cap as `/api/matches`, so the two archive searches behave alike.
const DEFAULT_LIMIT: i64 = 50;
const MAX_LIMIT: i64 = 200;

#[derive(Deserialize)]
pub struct ChatQuery {
    q: Option<String>,
    /// Author's toon handle.
    player: Option<String>,
    mode: Option<i32>,
    /// Date range (ISO) on `played_at`: `from` included, `to` excluded.
    from: Option<String>,
    to: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}

fn bad(error: Code, param: &str) -> (StatusCode, Json<J>) {
    (
        StatusCode::BAD_REQUEST,
        crate::api_error::body_with(error, &[("param", serde_json::json!(param))]),
    )
}

/// The two forms the archive filters accept: an RFC 3339 instant, or a bare `YYYY-MM-DD`.
/// Validated here so a typo is a 400 naming the parameter rather than a 500 from the cast.
fn is_timestamp(v: &str) -> bool {
    chrono::DateTime::parse_from_rfc3339(v).is_ok()
        || chrono::NaiveDate::parse_from_str(v, "%Y-%m-%d").is_ok()
}

/// GET /api/chat — every chat message of the archive whose text contains `q`, newest game first.
///
/// Filters: `player` (author's toon), `mode`, `from`/`to`, `limit`/`offset`. The body is a bare
/// array; `X-Total-Count` carries the number of matching messages ignoring `limit`/`offset`, like
/// `/api/matches`. Each row carries its match (id, map, mode, date), the resolved author name and
/// the message before and after it in the same game, which is what makes a one-line hit readable.
pub async fn search(
    State(s): State<AppState>,
    Query(f): Query<ChatQuery>,
) -> Result<axum::response::Response, (StatusCode, Json<J>)> {
    let q = f.q.unwrap_or_default().trim().to_string();
    if q.chars().count() < MIN_Q {
        return Err(bad(code!("q_too_short"), "q"));
    }
    for (name, value) in [("from", &f.from), ("to", &f.to)] {
        if value.as_deref().is_some_and(|v| !is_timestamp(v)) {
            return Err(bad(code!("bad_filter"), name));
        }
    }
    let limit = f.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let offset = f.offset.unwrap_or(0).max(0);
    let cache_key = serde_json::json!([
        "chat",
        &q,
        f.player.as_deref(),
        f.mode,
        f.from.as_deref(),
        f.to.as_deref(),
        limit,
        offset,
    ])
    .to_string();

    let (total, body) = crate::analytics::cached_raw_response(&s, cache_key, || async {
        // One statement gives the count and the page the same snapshot. `hit` is materialised with
        // only the narrow key/sort columns so large result sets stay compact; wide message/match/player
        // columns and neighbor lookups run only for the paginated rows. The search reads `text_fold`,
        // the stored fold of migration 0025: folding `text` per row instead measured 14x slower.
        let mut qb = QueryBuilder::<Postgres>::new(
            "WITH hit AS MATERIALIZED (
               SELECT mm.match_id, mm.seq, m.played_at
               FROM match_messages mm JOIN matches m ON m.id = mm.match_id
               WHERE strpos(mm.text_fold, chat_fold(",
        );
        qb.push_bind(q).push(")) > 0");
        if let Some(p) = f.player {
            qb.push(" AND mm.toon_handle = ").push_bind(p);
        }
        if let Some(mode) = f.mode {
            qb.push(" AND m.mode = ").push_bind(mode);
        }
        if let Some(from) = f.from {
            qb.push(" AND m.played_at >= ")
                .push_bind(from)
                .push("::timestamptz");
        }
        if let Some(to) = f.to {
            qb.push(" AND m.played_at < ")
                .push_bind(to)
                .push("::timestamptz");
        }
        qb.push(
            "), page AS (
               SELECT match_id, seq, played_at FROM hit
               ORDER BY played_at DESC NULLS LAST, match_id DESC, seq LIMIT ",
        )
        .push_bind(limit)
        .push(" OFFSET ")
        .push_bind(offset)
        .push(
            ")
             SELECT (SELECT count(*) FROM hit),
                    COALESCE(json_agg(r ORDER BY r.played_at DESC NULLS LAST, r.match_id DESC, r.seq),
                             '[]')::text
             FROM (
               SELECT h.match_id, h.seq, mm.loop, mm.time_s, mm.team, mm.recipient, mm.text,
                      h.played_at, m.map, m.mode,
                      mm.toon_handle AS toon, mp.name,
                      prev.line AS prev, nxt.line AS next
               FROM page h
               JOIN match_messages mm ON mm.match_id = h.match_id AND mm.seq = h.seq
               JOIN matches m ON m.id = h.match_id
               LEFT JOIN match_players mp
                 ON mp.match_id = h.match_id AND mp.toon_handle = mm.toon_handle
               LEFT JOIN LATERAL (
                 SELECT json_build_object('toon', p.toon_handle, 'time_s', p.time_s, 'text', p.text)
                        AS line
                 FROM match_messages p
                 WHERE p.match_id = h.match_id AND p.seq < h.seq
                 ORDER BY p.seq DESC LIMIT 1) prev ON true
               LEFT JOIN LATERAL (
                 SELECT json_build_object('toon', n.toon_handle, 'time_s', n.time_s, 'text', n.text)
                        AS line
                 FROM match_messages n
                 WHERE n.match_id = h.match_id AND n.seq > h.seq
                 ORDER BY n.seq LIMIT 1) nxt ON true
             ) r",
        );
        // The database already serialized the JSON; relay it without rebuilding a serde_json::Value.
        qb.build_query_as()
            .fetch_one(&s.db)
            .await
            .map_err(db_err)
    })
    .await?;
    Ok((
        [
            (TOTAL_COUNT, total.to_string()),
            ("content-type", "application/json".to_string()),
        ],
        body,
    )
        .into_response())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn only_the_two_archive_date_forms_are_accepted() {
        assert!(is_timestamp("2026-09-14"));
        assert!(is_timestamp("2026-09-14T21:59:58Z"));
        assert!(is_timestamp("2026-09-14T21:59:58+02:00"));
        assert!(!is_timestamp("14/09/2026"));
        assert!(!is_timestamp("yesterday"));
        assert!(!is_timestamp(""));
    }
}
