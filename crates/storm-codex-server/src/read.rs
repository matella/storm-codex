//! Read REST endpoints (the API the front will consume at milestone 4). Postgres builds
//! the JSON (jsonb_agg / jsonb_build_object); the handler only relays it.

use crate::{standalone::operator_toons, AppState};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use serde::Deserialize;
use serde_json::Value as J;
use sqlx::{Postgres, QueryBuilder};

type Resp = Result<Json<J>, (StatusCode, Json<J>)>;

pub mod chat;
mod filter;
#[cfg(test)]
mod tests;

fn db_err(e: sqlx::Error) -> (StatusCode, Json<J>) {
    tracing::error!("read: {e}");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        crate::api_error::body(code!("db")),
    )
}

#[derive(Deserialize)]
pub struct MatchFilter {
    map: Option<String>,
    mode: Option<i32>,
    hero: Option<String>,
    player: Option<String>,
    /// specific operator account (otherwise: any of the operator_names)
    account: Option<String>,
    /// "win" | "loss" — operator perspective
    result: Option<String>,
    /// true = only the games where the operator was MVP
    #[serde(default)]
    mvp: bool,
    /// true = restricted to the operator's rows/games (operator_names) — Heroes/Maps aggregates
    #[serde(default)]
    mine: bool,
    /// date range (ISO) on played_at: `from` included, `to` excluded
    from: Option<String>,
    to: Option<String>,
    #[serde(default)]
    limit: Option<i64>,
    #[serde(default)]
    offset: Option<i64>,
}

fn non_empty(v: &Option<String>) -> Option<&str> {
    v.as_deref().filter(|s| !s.is_empty())
}

/// GET /api/matches — filterable, paginated list, most recent first. Filters: map, mode, hero (any
/// player), player (toon), + operator perspective (account, W/L result, MVP, date range) and the replay
/// search filters (`read/filter.rs`). The body is a bare array; `X-Total-Count` carries the number of
/// games matching the filters (ignoring `limit`/`offset`).
pub async fn list_matches(
    State(s): State<AppState>,
    Query(f): Query<MatchFilter>,
    Query(raw): Query<Vec<(String, String)>>,
) -> Result<axum::response::Response, (StatusCode, Json<J>)> {
    let toons = operator_toons(&s).await;
    let search = archive_search(&s, &f, &raw, &toons).await?;
    let limit = f.limit.unwrap_or(50).clamp(1, 5000);
    let offset = f.offset.unwrap_or(0).max(0);
    let mut raw_sorted = raw.clone();
    raw_sorted.sort();
    let cache_key =
        serde_json::json!(["list_matches", &raw_sorted, limit, offset, &toons]).to_string();
    let (total, body) = crate::analytics::cached_raw_response(&s, cache_key, || async {
        // One statement gives the count and page the same snapshot, including for an empty page.
        // Materialize only the matching IDs and sort keys; expand players in a single lateral
        // lookup per page row (serving both `perspective_toon` and `players`).
        let mut list = QueryBuilder::<Postgres>::new(
            "WITH ops AS (
                SELECT lower(jsonb_array_elements_text(value)) AS name
                FROM app_settings WHERE key = 'operator_names'
             ), matched AS MATERIALIZED (SELECT m.id, m.played_at",
        );
        push_archive_from(&mut list, &f, &search, &toons);
        list.push(
            "), page AS (
               SELECT id FROM matched ORDER BY played_at DESC NULLS LAST, id DESC LIMIT ",
        )
        .push_bind(limit)
        .push(" OFFSET ")
        .push_bind(offset)
        .push(
            ")
             SELECT (SELECT count(*) FROM matched),
                    COALESCE(json_agg(t ORDER BY t.played_at DESC NULLS LAST, t.id DESC), '[]')::text
             FROM (
               SELECT m.id, m.map, m.mode, m.played_at, m.length, m.winner, m.build,
                 pl.perspective_toon,
                 pl.players
               FROM page JOIN matches m ON m.id = page.id
               LEFT JOIN LATERAL (
                 SELECT (array_agg(mp.toon_handle ORDER BY (mp.toon_handle = ANY(",
        )
        .push_bind(toons.clone())
        .push(")) DESC, mp.team, mp.id) FILTER (WHERE ");
        match non_empty(&f.account) {
            None => {
                list.push("(lower(mp.name) IN (SELECT name FROM ops) OR mp.toon_handle = ANY(")
                    .push_bind(toons.clone())
                    .push("))");
            }
            Some(a) if a.starts_with("toon:") => {
                list.push("mp.toon_handle = ANY(")
                    .push_bind(toons.clone())
                    .push(") AND 'toon:' || mp.toon_handle = ")
                    .push_bind(a.to_string());
            }
            Some(a) => {
                list.push("lower(mp.name) = lower(")
                    .push_bind(a.to_string())
                    .push(")");
            }
        }
        list.push(
            "))[1] AS perspective_toon,
                   json_agg(json_build_object(
                     'toon', mp.toon_handle, 'name', mp.name, 'hero', mp.hero, 'team', mp.team,
                     'win', mp.win, 'kills', mp.kills, 'deaths', mp.deaths, 'takedowns', mp.takedowns,
                     'award', mp.first_award
                   ) ORDER BY mp.team, mp.id) AS players
                 FROM match_players mp WHERE mp.match_id = m.id
               ) pl ON true
             ) t",
        );
        // The database already serialized the JSON; relay it without rebuilding a serde_json::Value.
        list.build_query_as()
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

/// Response header of `/api/matches` with the number of games matching the filters.
const TOTAL_COUNT: &str = "x-total-count";

fn validate_dates(f: &MatchFilter) -> Result<(), (StatusCode, Json<J>)> {
    crate::analytics::validate_dates(&f.from, &f.to)
}

fn validate_match_filter(f: &MatchFilter) -> Result<(), (StatusCode, Json<J>)> {
    for (name, value) in [
        ("map", &f.map),
        ("hero", &f.hero),
        ("player", &f.player),
        ("account", &f.account),
    ] {
        if let Some(v) = non_empty(value) {
            crate::analytics::reject_nul(name, v)?;
        }
    }
    validate_dates(f)
}

/// Parses the replay search filters and checks they have a perspective to apply to.
/// `toons` is the caller's already-fetched `operator_toons(s)` result, reused here instead of a
/// second query: every caller needs it again right after for the archive WHERE/join anyway.
async fn archive_search(
    s: &AppState,
    f: &MatchFilter,
    raw: &[(String, String)],
    toons: &[String],
) -> Result<filter::Search, (StatusCode, Json<J>)> {
    validate_match_filter(f)?;
    if let Some(res) = f.result.as_deref().filter(|s| !s.is_empty()) {
        if !matches!(res, "win" | "loss") {
            return Err((
                StatusCode::BAD_REQUEST,
                crate::api_error::body_with(
                    code!("bad_filter"),
                    &[("param", serde_json::json!("result"))],
                ),
            ));
        }
    }
    let search = filter::parse(raw).map_err(|filter::BadFilter(param)| {
        (
            StatusCode::BAD_REQUEST,
            crate::api_error::body_with(
                code!("bad_filter"),
                &[("param", serde_json::json!(param))],
            ),
        )
    })?;
    if search.needs_perspective() && non_empty(&f.account).is_none() && toons.is_empty() {
        let names: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM app_settings
               WHERE key = 'operator_names' AND jsonb_typeof(value) = 'array'
                 AND jsonb_array_length(value) > 0)",
        )
        .fetch_one(&s.db)
        .await
        .map_err(db_err)?;
        if !names {
            return Err((
                StatusCode::BAD_REQUEST,
                crate::api_error::body(code!("perspective_required")),
            ));
        }
    }
    Ok(search)
}

/// The operator perspective row `me` of game `m`: verified toons first, then manual `operator_names`;
/// an explicit `account` restricts it (`toon:` accounts only match verified toons). One definition for the
/// archive, its filters, its count and the CSV export. `per_game` = a lateral lookup per row of `m`
/// (cheap for one page); otherwise one pass over all perspective rows, joined on `match_id` (cheaper
/// than thousands of lookups when a filter reads `me` on every game).
fn push_me_join(
    qb: &mut QueryBuilder<Postgres>,
    account: Option<&str>,
    toons: &[String],
    per_game: bool,
) {
    qb.push(if per_game {
        " LEFT JOIN LATERAL (SELECT"
    } else {
        " LEFT JOIN (SELECT DISTINCT ON (p.match_id) p.match_id,"
    });
    qb.push(
        // No JSON here: reading `data` would detoast it for every game.
        " p.win, p.toon_handle, p.team, p.hero, p.kills, p.deaths, p.takedowns,
                  p.hero_damage, p.healing, p.experience, p.apm
           FROM match_players p WHERE ",
    );
    if per_game {
        qb.push("p.match_id = m.id AND ");
    }
    match account {
        None => {
            qb.push("(lower(p.name) IN (SELECT name FROM ops) OR p.toon_handle = ANY(")
                .push_bind(toons.to_vec())
                .push("))");
        }
        Some(a) if a.starts_with("toon:") => {
            qb.push("p.toon_handle = ANY(")
                .push_bind(toons.to_vec())
                .push(") AND 'toon:' || p.toon_handle = ")
                .push_bind(a.to_string());
        }
        Some(a) => {
            qb.push("lower(p.name) = lower(")
                .push_bind(a.to_string())
                .push(")");
        }
    }
    qb.push(if per_game {
        " ORDER BY (p.toon_handle = ANY("
    } else {
        " ORDER BY p.match_id, (p.toon_handle = ANY("
    })
    .push_bind(toons.to_vec())
    .push(if per_game {
        ")) DESC, p.team, p.id LIMIT 1) me ON true"
    } else {
        ")) DESC, p.team, p.id) me ON me.match_id = m.id"
    });
}

/// `FROM matches m` and the WHERE clause shared by the archive list, its count and the CSV export. The
/// perspective row is only joined when a filter reads it.
fn push_archive_from(
    qb: &mut QueryBuilder<Postgres>,
    f: &MatchFilter,
    search: &filter::Search,
    toons: &[String],
) {
    let account = non_empty(&f.account);
    let result = f.result.as_deref().filter(|s| !s.is_empty());
    let needs_me = account.is_some() || result.is_some() || f.mvp || search.needs_perspective();
    qb.push(" FROM matches m");
    if needs_me {
        push_me_join(qb, account, toons, false);
    }
    qb.push(" WHERE true");
    if let Some(map) = &f.map {
        qb.push(" AND m.map = ").push_bind(map.clone());
    }
    if let Some(mode) = f.mode {
        qb.push(" AND m.mode = ").push_bind(mode);
    }
    if let Some(hero) = &f.hero {
        qb.push(" AND EXISTS (SELECT 1 FROM match_players h WHERE h.match_id = m.id AND h.hero = ")
            .push_bind(hero.clone())
            .push(")");
    }
    if let Some(player) = &f.player {
        qb.push(
            " AND EXISTS (SELECT 1 FROM match_players pl WHERE pl.match_id = m.id AND pl.toon_handle = ",
        )
        .push_bind(player.clone())
        .push(")");
    }
    if account.is_some() {
        qb.push(" AND me.toon_handle IS NOT NULL");
    }
    if let Some(result) = result {
        qb.push(" AND me.win = (")
            .push_bind(result.to_string())
            .push(" = 'win')");
    }
    if f.mvp {
        // Same row as `me` (UNIQUE (match_id, toon_handle)); served by the partial index of migration 0018.
        qb.push(
            " AND EXISTS (SELECT 1 FROM match_players a WHERE a.match_id = m.id
               AND a.toon_handle = me.toon_handle
               AND (a.data #>> '{gameStats,awards,0}') = 'EndOfMatchAwardMVPBoolean')",
        );
    }
    if let Some(from) = non_empty(&f.from) {
        qb.push(" AND m.played_at >= ")
            .push_bind(from.to_string())
            .push("::timestamptz");
    }
    if let Some(to) = non_empty(&f.to) {
        qb.push(" AND m.played_at < ")
            .push_bind(to.to_string())
            .push("::timestamptz");
    }
    search.push_where(qb);
}

/// GET /api/matches/{id} — complete detail (storm-stats `{match, players}` shape), plus
/// `perspective_toon` when the operator played in the match (verified/confirmed toons first, then
/// manual `operator_names`), and additive analytics enrichments (`xp_breakdown`, `vitals`,
/// `party_sizes`, `performance_scores`). Only `200 OK` responses are cached in
/// [`crate::analytics::ResponseCache`] (never `404`).
pub async fn get_match(
    State(s): State<AppState>,
    Path(id): Path<i64>,
) -> Result<axum::response::Response, (StatusCode, Json<J>)> {
    let toons = operator_toons(&s).await;
    let cache_key = serde_json::json!(["match", id, &toons]).to_string();
    let db = &s.db;
    let cache = &s.analytics_cache;
    let toons_ref = &toons;
    let (_, body) =
        crate::analytics::cached_raw_response_with_ver(&s, cache_key, |ver| async move {
            let v: Option<J> = sqlx::query_scalar(
                "WITH ops AS (
                    SELECT lower(jsonb_array_elements_text(value)) AS name
                    FROM app_settings WHERE key = 'operator_names'
                 )
                 SELECT jsonb_build_object(
                    'id', m.id, 'fingerprint', m.fingerprint, 'parser_version', m.parser_version,
                    'perspective_toon', (
                        SELECT p.toon_handle
                        FROM match_players p
                        WHERE p.match_id = m.id
                          AND (lower(p.name) IN (SELECT name FROM ops) OR p.toon_handle = ANY($2::text[]))
                        ORDER BY (p.toon_handle = ANY($2::text[])) DESC, p.team, p.id
                        LIMIT 1
                    ),
                    'match', m.data,
                    'rank', (
                        SELECT jsonb_build_object(
                            'rank_name', r.rank_name,
                            'total_points', r.total_points,
                            'promotion_required', r.promotion_required,
                            'points_delta', r.points_delta,
                            'read_at', r.read_at
                        )
                        FROM ranked_results r
                        WHERE r.status = 'valide' AND (r.match_id = m.id OR r.match_fingerprint = m.fingerprint)
                        ORDER BY (r.match_id = m.id) DESC, r.read_at DESC
                        LIMIT 1
                    ),
                    'party_sizes', COALESCE(
                        (SELECT jsonb_object_agg(mp.toon_handle, mp.party_size)
                         FROM match_players mp
                         WHERE mp.match_id = m.id AND mp.party_size IS NOT NULL),
                        '{}'::jsonb
                    ),
                    'players', (SELECT jsonb_object_agg(mp.toon_handle,
                                    mp.data || jsonb_build_object('apm', round(mp.apm::numeric, 1)))
                                FROM match_players mp WHERE mp.match_id = m.id))
                 FROM matches m WHERE m.id = $1",
            )
            .bind(id)
            .bind(toons_ref)
            .fetch_optional(db)
            .await
            .map_err(db_err)?;
            let Some(mut v) = v else {
                return Err((
                    StatusCode::NOT_FOUND,
                    crate::api_error::body(code!("unknown_match")),
                ));
            };
            let extras = crate::analytics::extract_match_extras(&v["match"], &v["players"]);
            let scores = crate::analytics::performance_scores_for_match_with_ver(
                db,
                cache,
                ver,
                &v["match"],
                &v["players"],
            )
            .await
            .map_err(db_err)?;
            if let Some(obj) = v.as_object_mut() {
                obj.insert(
                    "xp_breakdown".into(),
                    serde_json::json!(extras.xp_breakdown),
                );
                obj.insert("vitals".into(), serde_json::json!(extras.vitals));
                obj.insert("performance_scores".into(), serde_json::json!(scores));
            }
            let raw = serde_json::to_string(&v).map_err(|e| {
                tracing::error!("read: serialize match {id}: {e}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    crate::api_error::body(code!("db")),
                )
            })?;
            Ok((1, raw))
        })
        .await?;
    Ok(([("content-type", "application/json")], body).into_response())
}

/// GET /api/players/{toon} — player summary + hero pool. `404 unknown_player` when unknown.
/// Only `200 OK` responses are cached in [`crate::analytics::ResponseCache`].
pub async fn get_player(State(s): State<AppState>, Path(toon): Path<String>) -> Resp {
    crate::analytics::reject_nul("toon", &toon)?;
    let cache_key = serde_json::json!(["player", &toon]).to_string();
    crate::analytics::cached_response(&s, cache_key, || async {
        // Single round-trip: materialize the player's lightweight match rows once (zero `mp.data`
        // TOAST detoasts thanks to migration 0029's typed `first_award` column).
        let (found, v): (bool, J) = sqlx::query_as(
            "WITH my_rows AS MATERIALIZED (
                SELECT mp.match_id, mp.name, mp.hero, mp.win,
                       mp.kills, mp.deaths, mp.takedowns, mp.apm, mp.first_award,
                       m.map, m.mode, m.played_at
                FROM match_players mp
                JOIN matches m ON m.id = mp.match_id
                WHERE mp.toon_handle = $1
             ),
             agg AS (
                SELECT count(*) AS matches,
                       count(*) FILTER (WHERE win) AS wins,
                       round(avg(kills)::numeric, 1) AS avg_kills,
                       round(avg(deaths)::numeric, 1) AS avg_deaths,
                       round(avg(takedowns)::numeric, 1) AS avg_takedowns,
                       round(avg(apm)::numeric, 0) AS avg_apm,
                       count(apm) AS apm_games
                FROM my_rows
             ),
             hist AS (
                SELECT name, max(played_at) AS last_seen
                FROM my_rows
                WHERE name IS NOT NULL
                GROUP BY name
             ),
             recent_ids AS (
                SELECT match_id, hero, map, mode, win, kills, deaths, takedowns,
                       round(apm::numeric, 0) AS apm, played_at, first_award
                FROM my_rows
                ORDER BY played_at DESC NULLS LAST
                LIMIT 20
             ),
             p_row AS (
                SELECT last_name, names FROM players WHERE toon_handle = $1
             )
             SELECT
                (agg.matches > 0 OR EXISTS (SELECT 1 FROM p_row)),
                jsonb_build_object(
                    'toon', $1::text,
                    'name', COALESCE(
                        (SELECT name FROM hist ORDER BY last_seen DESC NULLS LAST, name ASC LIMIT 1),
                        (SELECT last_name FROM p_row)
                    ),
                    'names', COALESCE(
                        (SELECT jsonb_agg(name ORDER BY last_seen DESC NULLS LAST, name ASC) FROM hist),
                        (SELECT names FROM p_row),
                        '[]'::jsonb
                    ),
                    'matches', agg.matches,
                    'wins', agg.wins,
                    'avg_kills', agg.avg_kills,
                    'avg_deaths', agg.avg_deaths,
                    'avg_takedowns', agg.avg_takedowns,
                    'avg_apm', agg.avg_apm,
                    'apm_games', agg.apm_games,
                    'heroes', COALESCE((SELECT jsonb_agg(h ORDER BY h.games DESC) FROM (
                        SELECT hero, count(*) AS games, count(*) FILTER (WHERE win) AS wins,
                               round(avg(kills)::numeric, 1) AS avg_kills,
                               round(avg(deaths)::numeric, 1) AS avg_deaths,
                               round(avg(takedowns)::numeric, 1) AS avg_takedowns
                        FROM my_rows WHERE hero IS NOT NULL
                        GROUP BY hero) h), '[]'::jsonb),
                    'recent', COALESCE((SELECT jsonb_agg(r ORDER BY r.played_at DESC NULLS LAST) FROM (
                        SELECT ri.match_id, ri.hero, ri.map, ri.mode, ri.win, ri.kills, ri.deaths, ri.takedowns,
                               ri.apm, ri.played_at, ri.first_award AS award
                        FROM recent_ids ri) r), '[]'::jsonb))
             FROM agg",
        )
        .bind(&toon)
        .fetch_one(&s.db)
        .await
        .map_err(db_err)?;
        if !found {
            return Err((
                StatusCode::NOT_FOUND,
                crate::api_error::body(code!("unknown_player")),
            ));
        }
        Ok(v)
    })
    .await
}

/// GET /api/heroes — aggregated stats per hero (games/wins).
pub async fn list_heroes(State(s): State<AppState>, Query(f): Query<MatchFilter>) -> Resp {
    validate_match_filter(&f)?;
    let toons = operator_toons(&s).await;
    let cache_key = serde_json::json!([
        "list_heroes",
        f.mode,
        non_empty(&f.from),
        non_empty(&f.to),
        f.mine,
        non_empty(&f.account),
        non_empty(&f.map),
        &toons,
    ])
    .to_string();
    crate::analytics::cached_response(&s, cache_key, || async {
        let v: J = sqlx::query_scalar(
            "WITH ops AS (
                SELECT lower(jsonb_array_elements_text(value)) AS name
                FROM app_settings WHERE key = 'operator_names'
             )
             SELECT COALESCE(jsonb_agg(h ORDER BY h.games DESC), '[]'::jsonb) FROM (
                SELECT mp.hero, count(*) AS games, count(*) FILTER (WHERE mp.win) AS wins
                FROM match_players mp JOIN matches m ON m.id = mp.match_id
                WHERE mp.hero IS NOT NULL
                  AND ($1::int IS NULL OR m.mode = $1)
                  AND ($2::timestamptz IS NULL OR m.played_at >= $2::timestamptz)
                  AND ($3::timestamptz IS NULL OR m.played_at <  $3::timestamptz)
                  AND (NOT $4::bool OR (lower(mp.name) IN (SELECT name FROM ops) OR mp.toon_handle = ANY($6::text[])))
                  AND ($5::text IS NULL OR (lower(mp.name) = lower($5) OR (mp.toon_handle = ANY($6::text[]) AND 'toon:' || mp.toon_handle = $5)))
                  AND ($7::text IS NULL OR m.map = $7)
                GROUP BY mp.hero) h",
        )
        .bind(f.mode)
        .bind(non_empty(&f.from))
        .bind(non_empty(&f.to))
        .bind(f.mine)
        .bind(non_empty(&f.account))
        .bind(&toons)
        .bind(non_empty(&f.map))
        .fetch_one(&s.db)
        .await
        .map_err(db_err)?;
        Ok(v)
    })
    .await
}

/// GET /api/hero/{hero} — hero sheet from the operator's point of view: volume + WR + average KDA
/// and damage/healing/XP averages (`avg_hero_dmg`, `avg_siege_dmg`, `avg_healing`, `avg_xp`; `null`
/// when 0 games or all NULL), WR per map, and most played talent builds (with WR) for this hero.
pub async fn hero_detail(
    State(s): State<AppState>,
    Path(hero): Path<String>,
    Query(f): Query<MatchFilter>,
) -> Resp {
    crate::analytics::reject_nul("hero", &hero)?;
    validate_match_filter(&f)?;
    let toons = operator_toons(&s).await;
    let cache_key = serde_json::json!([
        "hero_detail",
        &hero,
        f.mode,
        non_empty(&f.from),
        non_empty(&f.to),
        f.mine,
        non_empty(&f.account),
        &toons,
    ])
    .to_string();
    // Same filters as /api/heroes (mode/from/to/mine/account) → list ↔ sheet consistency.
    // Default (mine=false, no account) = all players, like the list.
    crate::analytics::cached_response(&s, cache_key, || async {
        let v: J = sqlx::query_scalar(
            "WITH ops AS (
                SELECT lower(jsonb_array_elements_text(value)) AS name FROM app_settings WHERE key='operator_names'
             ),
             g AS MATERIALIZED (
                SELECT mp.win, mp.kills, mp.deaths, mp.takedowns,
                       mp.hero_damage,
                       mp.siege_damage,
                       mp.healing,
                       mp.experience,
                       m.map, mp.data->'talents' AS talents
                FROM match_players mp JOIN matches m ON m.id = mp.match_id
                WHERE mp.hero = $1
                  AND ($2::int IS NULL OR m.mode = $2)
                  AND ($3::timestamptz IS NULL OR m.played_at >= $3::timestamptz)
                  AND ($4::timestamptz IS NULL OR m.played_at <  $4::timestamptz)
                  AND (NOT $5::bool OR (lower(mp.name) IN (SELECT name FROM ops) OR mp.toon_handle = ANY($7::text[])))
                  AND ($6::text IS NULL OR (lower(mp.name) = lower($6) OR (mp.toon_handle = ANY($7::text[]) AND 'toon:' || mp.toon_handle = $6)))
             )
             SELECT jsonb_build_object(
                'hero', $1::text,
                'games', count(*),
                'wins', count(*) FILTER (WHERE win),
                'avg_kills', round(avg(kills)::numeric, 1),
                'avg_deaths', round(avg(deaths)::numeric, 1),
                'avg_takedowns', round(avg(takedowns)::numeric, 1),
                'avg_hero_dmg', round(avg(hero_damage)::numeric, 0),
                'avg_siege_dmg', round(avg(siege_damage)::numeric, 0),
                'avg_healing', round(avg(healing)::numeric, 0),
                'avg_xp', round(avg(experience)::numeric, 0),
                'by_map', (SELECT COALESCE(jsonb_agg(x ORDER BY x.games DESC), '[]'::jsonb) FROM (
                    SELECT map, count(*) AS games, count(*) FILTER (WHERE win) AS wins
                    FROM g GROUP BY map) x),
                'builds', (SELECT COALESCE(jsonb_agg(b ORDER BY b.games DESC), '[]'::jsonb) FROM (
                    SELECT talents, count(*) AS games, count(*) FILTER (WHERE win) AS wins
                    FROM g WHERE talents IS NOT NULL AND talents <> '{}'::jsonb
                    GROUP BY talents ORDER BY count(*) DESC LIMIT 6) b)
             ) FROM g",
        )
        .bind(&hero)
        .bind(f.mode)
        .bind(non_empty(&f.from))
        .bind(non_empty(&f.to))
        .bind(f.mine)
        .bind(non_empty(&f.account))
        .bind(&toons)
        .fetch_one(&s.db)
        .await
        .map_err(db_err)?;
        Ok(v)
    })
    .await
}

/// GET /api/synergies — operator perspective: allies you win the most with (≥3 games
/// together), enemy heroes met (≥3 times), ally heroes played alongside you (`ally_heroes`), and
/// recurring human opponents (`foes`).
pub async fn synergies(
    State(s): State<AppState>,
    Query(f): Query<crate::analytics::MatchFilter>,
) -> Resp {
    if let Some(m) = non_empty(&f.map) {
        crate::analytics::reject_nul("map", m)?;
    }
    if let Some(a) = non_empty(&f.account) {
        crate::analytics::reject_nul("account", a)?;
    }
    crate::analytics::validate_dates(&f.from, &f.to)?;
    let toons = operator_toons(&s).await;
    let cache_key = serde_json::json!([
        "synergies",
        f.mode,
        non_empty(&f.map),
        non_empty(&f.from),
        non_empty(&f.to),
        non_empty(&f.account),
        &toons,
    ])
    .to_string();
    crate::analytics::cached_response(&s, cache_key, || async {
        // Single SQL statement reading `match_players_cover_analytics_idx` (Index Only Scan)
        // once instead of 3 separate `me` + `match_players` self-join round-trips.
        let v: J = sqlx::query_scalar(
            "WITH ops AS MATERIALIZED (
                SELECT lower(jsonb_array_elements_text(value)) AS name
                FROM app_settings WHERE key = 'operator_names'
             ),
             mp_all AS MATERIALIZED (
                SELECT mp.match_id, mp.id, mp.team, mp.win, mp.toon_handle, mp.name, mp.hero,
                       (mp.toon_handle = ANY($1::text[])) AS is_op_toon,
                       (mp.name IS NOT NULL AND lower(mp.name) IN (SELECT name FROM ops)) AS is_op_name
                FROM match_players mp
             ),
             me AS MATERIALIZED (
                SELECT DISTINCT ON (mp.match_id) mp.match_id, mp.team, mp.win, mp.toon_handle, m.played_at
                FROM mp_all mp
                JOIN matches m ON m.id = mp.match_id
                WHERE (mp.is_op_toon OR mp.is_op_name)
                  AND ($2::int IS NULL OR m.mode = $2)
                  AND ($3::text IS NULL OR m.map = $3)
                  AND ($4::timestamptz IS NULL OR m.played_at >= $4::timestamptz)
                  AND ($5::timestamptz IS NULL OR m.played_at <  $5::timestamptz)
                  AND ($6::text IS NULL OR (lower(mp.name) = lower($6) OR (mp.is_op_toon AND 'toon:' || mp.toon_handle = $6)))
                ORDER BY mp.match_id, mp.is_op_toon DESC, mp.team, mp.id
             ),
             others AS MATERIALIZED (
                SELECT (o.team = me.team) AS same_team,
                       me.win,
                       me.played_at,
                       o.toon_handle,
                       o.name,
                       o.hero,
                       o.is_op_toon,
                       o.is_op_name,
                       (o.toon_handle <> me.toon_handle) AS not_me
                FROM me
                JOIN mp_all o ON o.match_id = me.match_id
             )
             SELECT jsonb_build_object(
                'teammates', (SELECT COALESCE(jsonb_agg(t ORDER BY t.games DESC), '[]'::jsonb) FROM (
                    SELECT name, count(*) AS games, count(*) FILTER (WHERE win) AS wins
                    FROM others
                    WHERE same_team AND name IS NOT NULL AND NOT is_op_name AND NOT is_op_toon
                    GROUP BY name HAVING count(*) >= 3
                    ORDER BY count(*) DESC LIMIT 50) t),
                'enemies', (SELECT COALESCE(jsonb_agg(e ORDER BY e.games DESC), '[]'::jsonb) FROM (
                    SELECT hero, count(*) AS games, count(*) FILTER (WHERE win) AS wins
                    FROM others
                    WHERE NOT same_team AND hero IS NOT NULL
                    GROUP BY hero HAVING count(*) >= 3) e),
                'ally_heroes', (SELECT COALESCE(jsonb_agg(a ORDER BY a.games DESC, a.wins DESC, a.hero ASC), '[]'::jsonb) FROM (
                    SELECT hero,
                           count(*)::bigint AS games,
                           count(*) FILTER (WHERE win)::bigint AS wins,
                           round((count(*) FILTER (WHERE win))::numeric * 100.0 / count(*), 1)::float8 AS win_rate
                    FROM others
                    WHERE same_team AND not_me AND hero IS NOT NULL
                    GROUP BY hero HAVING count(*) >= 3) a),
                'foes', (SELECT COALESCE(jsonb_agg(fo ORDER BY fo.games DESC, fo.wins DESC, fo.toon ASC), '[]'::jsonb) FROM (
                    SELECT toon_handle AS toon,
                           (array_agg(name ORDER BY played_at DESC NULLS LAST) FILTER (WHERE name IS NOT NULL))[1] AS name,
                           count(*)::bigint AS games,
                           count(*) FILTER (WHERE win)::bigint AS wins,
                           mode() WITHIN GROUP (ORDER BY hero) FILTER (WHERE hero IS NOT NULL) AS top_hero
                    FROM others
                    WHERE NOT same_team AND NOT is_op_toon AND NOT is_op_name
                    GROUP BY toon_handle HAVING count(*) >= 2
                    ORDER BY games DESC, wins DESC, toon ASC LIMIT 50) fo)
             )",
        )
        .bind(&toons)
        .bind(f.mode)
        .bind(non_empty(&f.map))
        .bind(non_empty(&f.from))
        .bind(non_empty(&f.to))
        .bind(non_empty(&f.account))
        .fetch_one(&s.db)
        .await
        .map_err(db_err)?;

        Ok(v)
    })
    .await
}

#[derive(Deserialize, Default)]
pub struct DimQuery {
    lang: Option<String>,
}

fn dim_locale(q: &DimQuery) -> &'static str {
    q.lang
        .as_deref()
        .and_then(crate::refdata::locale::dataset_code)
        .unwrap_or(crate::refdata::locale::ENUS)
}

/// GET /api/dim/heroes — hero reference data (name → universe/role/icon/displayName) for the universe rings.
pub async fn dim_heroes(State(s): State<AppState>, Query(q): Query<DimQuery>) -> Resp {
    let locale = dim_locale(&q);
    let cache_key = serde_json::json!(["dim_heroes", locale]).to_string();
    crate::analytics::cached_response(&s, cache_key, || async {
        let v: J = sqlx::query_scalar(
            "SELECT COALESCE(jsonb_object_agg(e.name, jsonb_build_object(
                'universe', e.universe, 'role', e.role, 'icon', e.data->'icon',
                'hyperlinkId', COALESCE(e.data->>'hyperlinkId', e.data->>'key', e.name),
                'displayName', COALESCE(l.name, e.name))), '{}'::jsonb)
             FROM dim_heroes e
             LEFT JOIN dim_heroes l ON l.id = e.id AND l.locale = $1
             WHERE e.locale = 'enus'",
        )
        .bind(locale)
        .fetch_one(&s.db)
        .await
        .map_err(db_err)?;
        Ok(v)
    })
    .await
}

/// GET /api/dim/hero-attributes — hero attribute code (4 letters) → canonical parser name
/// (`heroAttribute` of `attr.json`, frozen in storm-stats). Used to resolve the draft bans,
/// which storm-stats stores raw (`match.bans[t][i].hero` = "Crus", "DEAT"…). Static, without a DB:
/// `dim_heroes` does not carry the `attributeId` (missing from the HotsPatchNotes list).
pub async fn dim_hero_attributes() -> Json<J> {
    Json(storm_stats::constants::hero_attribute().clone())
}

/// GET /api/dim/talents — talent reference data (`talentTreeId` → name/tier/hero/icon/displayName) to
/// show the builds in the match sheet. Key = the value stored by the parser; `name` stays English.
pub async fn dim_talents(State(s): State<AppState>, Query(q): Query<DimQuery>) -> Resp {
    let locale = dim_locale(&q);
    let cache_key = serde_json::json!(["dim_talents", locale]).to_string();
    crate::analytics::cached_response(&s, cache_key, || async {
        let v: J = sqlx::query_scalar(
            "SELECT COALESCE(jsonb_object_agg(e.tree_id, jsonb_build_object(
                'name', e.name, 'tier', e.tier, 'hero', e.hero_id, 'icon', e.data->'icon',
                'sort', (e.data->>'sort')::int, 'abilityType', e.data->>'type',
                'isQuest', COALESCE((e.data->>'isQuest')::boolean, false),
                'displayName', COALESCE(l.name, e.name))), '{}'::jsonb)
             FROM dim_talents e
             LEFT JOIN dim_talents l
               ON l.locale = $1 AND l.hero_id = e.hero_id AND l.tier = e.tier AND l.tree_id = e.tree_id
             WHERE e.locale = 'enus' AND e.tree_id IS NOT NULL",
        )
        .bind(locale)
        .fetch_one(&s.db)
        .await
        .map_err(db_err)?;
        Ok(v)
    })
    .await
}

/// GET /api/dim/maps — battleground reference data (English name → slug/displayName).
pub async fn dim_maps(State(s): State<AppState>, Query(q): Query<DimQuery>) -> Resp {
    let locale = dim_locale(&q);
    let cache_key = serde_json::json!(["dim_maps", locale]).to_string();
    crate::analytics::cached_response(&s, cache_key, || async {
        let v: J = sqlx::query_scalar(
            "SELECT COALESCE(jsonb_object_agg(e.id, jsonb_build_object(
                'slug', e.slug, 'displayName', COALESCE(l.name, e.name))), '{}'::jsonb)
             FROM dim_maps e
             LEFT JOIN dim_maps l ON l.id = e.id AND l.locale = $1
             WHERE e.locale = 'enus'",
        )
        .bind(locale)
        .fetch_one(&s.db)
        .await
        .map_err(db_err)?;
        Ok(v)
    })
    .await
}

type CsvRow = (
    i64,
    Option<String>,
    Option<i32>,
    Option<chrono::DateTime<chrono::Utc>>,
    Option<f64>,
    Option<i32>,
    Option<i32>,
);

const CSV_HEADER: &str = "id,map,mode,played_at,length,winner,build\n";
const CSV_BUFFERED_LIMIT: i64 = 5000;
const CSV_STREAM_CHUNK_BYTES: usize = 16 * 1024;

fn format_csv_row(out: &mut String, row: &CsvRow) {
    use std::fmt::Write;
    let (id, map, mode, played, length, winner, build) = row;
    let _ = write!(out, "{id},");
    if let Some(m) = map.as_deref() {
        if m.contains(',') {
            for ch in m.chars() {
                out.push(if ch == ',' { ' ' } else { ch });
            }
        } else {
            out.push_str(m);
        }
    }
    out.push(',');
    if let Some(v) = mode {
        let _ = write!(out, "{v}");
    }
    out.push(',');
    if let Some(d) = played {
        let _ = write!(out, "{}", d.format("%Y-%m-%dT%H:%M:%S%.f%:z"));
    }
    out.push(',');
    if let Some(v) = length {
        let _ = write!(out, "{v:.1}");
    }
    out.push(',');
    if let Some(v) = winner {
        let _ = write!(out, "{v}");
    }
    out.push(',');
    if let Some(v) = build {
        let _ = write!(out, "{v}");
    }
    out.push('\n');
}

fn build_matches_csv_query(
    f: &MatchFilter,
    search: &filter::Search,
    toons: &[String],
    limit: i64,
    offset: i64,
) -> QueryBuilder<Postgres> {
    let mut qb = QueryBuilder::<Postgres>::new(
        "WITH ops AS (
            SELECT lower(jsonb_array_elements_text(value)) AS name
            FROM app_settings WHERE key = 'operator_names'
         )
         SELECT m.id, m.map, m.mode, m.played_at, m.length, m.winner, m.build",
    );
    push_archive_from(&mut qb, f, search, toons);
    qb.push(" ORDER BY m.played_at DESC NULLS LAST, m.id DESC LIMIT ")
        .push_bind(limit)
        .push(" OFFSET ")
        .push_bind(offset);
    qb
}

/// GET /api/matches.csv — CSV export of the matches (same filters, perspective and paging as /api/matches;
/// `limit` default 5,000, max 50,000; cached up to 5,000, streamed in chunks above).
pub async fn matches_csv(
    State(s): State<AppState>,
    Query(f): Query<MatchFilter>,
    Query(raw): Query<Vec<(String, String)>>,
) -> Result<axum::response::Response, (StatusCode, Json<J>)> {
    let toons = operator_toons(&s).await;
    let search = archive_search(&s, &f, &raw, &toons).await?;
    let limit = f.limit.unwrap_or(CSV_BUFFERED_LIMIT).clamp(1, 50000);
    let offset = f.offset.unwrap_or(0).max(0);
    let headers = [
        (axum::http::header::CONTENT_TYPE, "text/csv; charset=utf-8"),
        (
            axum::http::header::CONTENT_DISPOSITION,
            "attachment; filename=\"matches.csv\"",
        ),
    ];
    if limit <= CSV_BUFFERED_LIMIT {
        let mut raw_sorted = raw.clone();
        raw_sorted.sort();
        let cache_key =
            serde_json::json!(["matches_csv", &raw_sorted, limit, offset, &toons]).to_string();
        let (_, csv) = crate::analytics::cached_raw_response(&s, cache_key, || async {
            let mut qb = build_matches_csv_query(&f, &search, &toons, limit, offset);
            let rows: Vec<CsvRow> = qb.build_query_as().fetch_all(&s.db).await.map_err(db_err)?;
            let mut csv = String::with_capacity(CSV_HEADER.len() + rows.len().saturating_mul(60));
            csv.push_str(CSV_HEADER);
            for row in &rows {
                format_csv_row(&mut csv, row);
            }
            Ok((0, csv))
        })
        .await?;
        return Ok((headers, csv).into_response());
    }

    // Large exports (`limit > 5000`) stream rows in bounded ~16 KiB chunks so memory stays O(1).
    let mut qb = build_matches_csv_query(&f, &search, &toons, limit, offset);
    let db = s.db.clone();
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<axum::body::Bytes, sqlx::Error>>(16);
    tokio::spawn(async move {
        use futures_util::StreamExt;
        let mut buf = String::with_capacity(CSV_STREAM_CHUNK_BYTES + 256);
        buf.push_str(CSV_HEADER);
        let mut rows = qb.build_query_as::<CsvRow>().fetch(&db);
        while let Some(next) = rows.next().await {
            match next {
                Ok(row) => {
                    format_csv_row(&mut buf, &row);
                    if buf.len() >= CSV_STREAM_CHUNK_BYTES {
                        let chunk = axum::body::Bytes::from(std::mem::replace(
                            &mut buf,
                            String::with_capacity(CSV_STREAM_CHUNK_BYTES + 256),
                        ));
                        if tx.send(Ok(chunk)).await.is_err() {
                            return;
                        }
                    }
                }
                Err(e) => {
                    tracing::error!("read: matches_csv stream: {e}");
                    let _ = tx.send(Err(e)).await;
                    return;
                }
            }
        }
        if !buf.is_empty() {
            let _ = tx.send(Ok(axum::body::Bytes::from(buf))).await;
        }
    });
    let body = axum::body::Body::from_stream(futures_util::stream::unfold(rx, |mut rx| async {
        rx.recv().await.map(|item| (item, rx))
    }));
    Ok((headers, body).into_response())
}

/// GET /api/maps — games per map + blue team win rate.
pub async fn list_maps(State(s): State<AppState>, Query(f): Query<MatchFilter>) -> Resp {
    validate_match_filter(&f)?;
    let toons = operator_toons(&s).await;
    let cache_key = serde_json::json!([
        "list_maps",
        f.mode,
        non_empty(&f.from),
        non_empty(&f.to),
        f.mine,
        non_empty(&f.account),
        &toons,
    ])
    .to_string();
    crate::analytics::cached_response(&s, cache_key, || async {
        let v: J = sqlx::query_scalar(
            "WITH ops AS (
                SELECT lower(jsonb_array_elements_text(value)) AS name
                FROM app_settings WHERE key = 'operator_names'
             )
             SELECT COALESCE(jsonb_agg(t ORDER BY t.games DESC), '[]'::jsonb) FROM (
                SELECT m.map, count(*) AS games,
                       count(*) FILTER (WHERE m.winner = 0) AS blue_wins,
                       round(avg(m.length)::numeric, 0) AS avg_length,
                       count(me.win) AS my_games,
                       count(*) FILTER (WHERE me.win) AS my_wins
                FROM matches m
                -- operator's row (specific account $5 otherwise operator_names): single pass for personal/map WR
                LEFT JOIN (
                  SELECT DISTINCT ON (p.match_id) p.match_id, p.win
                  FROM match_players p
                  WHERE ($5::text IS NOT NULL AND (lower(p.name) = lower($5) OR (p.toon_handle = ANY($6::text[]) AND 'toon:' || p.toon_handle = $5)))
                     OR ($5::text IS NULL     AND (lower(p.name) IN (SELECT name FROM ops) OR p.toon_handle = ANY($6::text[])))
                  ORDER BY p.match_id, (p.toon_handle = ANY($6::text[])) DESC, p.team, p.id
                ) me ON me.match_id = m.id
                WHERE m.map IS NOT NULL
                  AND ($1::int IS NULL OR m.mode = $1)
                  AND ($2::timestamptz IS NULL OR m.played_at >= $2::timestamptz)
                  AND ($3::timestamptz IS NULL OR m.played_at <  $3::timestamptz)
                  AND (NOT ($4::bool OR $5::text IS NOT NULL) OR me.win IS NOT NULL)
                GROUP BY m.map) t",
        )
        .bind(f.mode)
        .bind(non_empty(&f.from))
        .bind(non_empty(&f.to))
        .bind(f.mine)
        .bind(non_empty(&f.account))
        .bind(&toons)
        .fetch_one(&s.db)
        .await
        .map_err(db_err)?;
        Ok(v)
    })
    .await
}

/// GET /api/trends — cached wrapper over [`crate::manage::trends`] keyed by `DataVersion` and
/// verified operator toons (zero staleness).
pub async fn trends(State(s): State<AppState>) -> Resp {
    let toons = operator_toons(&s).await;
    let cache_key = serde_json::json!(["trends", &toons]).to_string();
    crate::analytics::cached_response(&s, cache_key, || async {
        crate::manage::trends(State(s.clone()))
            .await
            .map(|Json(v)| v)
    })
    .await
}

/// GET /api/patches — list of the patch notes from `dim_patches` (owned by storm-codex; written by
/// the `refdata` adapter). `{items:[…]}` shape (front compat); `channel` and `communityOnly` added.
pub async fn patches_list(State(s): State<AppState>) -> Resp {
    let v: J = sqlx::query_scalar(
        "SELECT jsonb_build_object('items', COALESCE(jsonb_agg(jsonb_build_object(
            'internalId', internal_id, 'patchName', name, 'patchType', type, 'liveDate', live_date,
            'heroCount', hero_count, 'mapCount', map_count,
            'officialLink', data->>'officialLink', 'hasContent', data->'hasContent',
            'channel', data->'channel', 'communityOnly', data->'communityOnly'
         ) ORDER BY live_date DESC NULLS LAST), '[]'::jsonb))
         FROM dim_patches",
    )
    .fetch_one(&s.db)
    .await
    .map_err(db_err)?;
    Ok(Json(v))
}

/// GET /api/patches/{id} — detail of a patch, stored offline in `dim_patches.data.detail` (old API
/// shape, rebuilt by `refdata`). `id` is the dataset id (`live:<build>`, `source:…`) or one of its
/// `aliases` (the old HotsPatchNotes `internalId`): an alias answers with the canonical patch, whose
/// `internalId` is the dataset id. `null` when unknown.
pub async fn patch_detail(State(s): State<AppState>, Path(id): Path<String>) -> Resp {
    crate::analytics::reject_nul("id", &id)?;
    let detail: Option<J> = sqlx::query_scalar(
        "SELECT data->'detail' FROM dim_patches WHERE internal_id = $1 OR $1 = ANY(aliases)
         ORDER BY (internal_id = $1) DESC LIMIT 1",
    )
    .bind(&id)
    .fetch_optional(&s.db)
    .await
    .map_err(db_err)?;
    Ok(Json(detail.unwrap_or(J::Null)))
}

#[derive(Deserialize)]
pub struct HeroChangesFilter {
    hero: Option<String>,
    class: Option<String>, // BUFF | NERF | REWORK | MIXED | NEW
    patch: Option<String>, // patch_internal_id
    limit: Option<i64>,
    offset: Option<i64>,
}

/// GET /api/hero-changes — global feed of the hero adjustments (all Hero-type sections), most recent
/// first, filterable by hero / classification / patch + paginated. Feeds the "by hero" view. PTR
/// candidates (`channel = 'ptr'`) are not live changes and stay out of it.
pub async fn hero_changes(State(s): State<AppState>, Query(f): Query<HeroChangesFilter>) -> Resp {
    if let Some(c) = non_empty(&f.class) {
        crate::analytics::reject_nul("class", c)?;
    }
    if let Some(p) = non_empty(&f.patch) {
        crate::analytics::reject_nul("patch", p)?;
    }
    let limit = f.limit.unwrap_or(60).clamp(1, 300);
    let offset = f.offset.unwrap_or(0).max(0);
    let hkey = f
        .hero
        .as_deref()
        .filter(|h| !h.is_empty())
        .map(crate::refdata::hero_key);
    let v: J = sqlx::query_scalar(
        "SELECT COALESCE(jsonb_agg(jsonb_build_object(
            'patchInternalId', patch_internal_id, 'patchName', patch_name, 'patchType', patch_type,
            'liveDate', live_date, 'anchor', anchor, 'heroName', hero_name,
            'classification', classification, 'shortSummary', short_summary, 'content', content
         ) ORDER BY live_date DESC NULLS LAST, hero_name), '[]'::jsonb)
         FROM (
            SELECT * FROM patch_hero_sections
            WHERE channel IS DISTINCT FROM 'ptr'
              AND ($1::text IS NULL OR hero_key = $1)
              AND ($2::text IS NULL OR upper(classification) = upper($2))
              AND ($3::text IS NULL OR patch_internal_id = $3)
            ORDER BY live_date DESC NULLS LAST, hero_name
            LIMIT $4 OFFSET $5
         ) ph",
    )
    .bind(hkey)
    .bind(f.class.filter(|c| !c.is_empty()))
    .bind(f.patch.filter(|p| !p.is_empty()))
    .bind(limit)
    .bind(offset)
    .fetch_one(&s.db)
    .await
    .map_err(db_err)?;
    Ok(Json(v))
}

/// GET /api/hero-changes/heroes — one hero = one row: number of changes, last patch/date/
/// classification. For the (grouped) "by hero" view. Filterable by classification / patch.
pub async fn hero_changes_heroes(
    State(s): State<AppState>,
    Query(f): Query<HeroChangesFilter>,
) -> Resp {
    if let Some(c) = non_empty(&f.class) {
        crate::analytics::reject_nul("class", c)?;
    }
    if let Some(p) = non_empty(&f.patch) {
        crate::analytics::reject_nul("patch", p)?;
    }
    let v: J = sqlx::query_scalar(
        "SELECT COALESCE(jsonb_agg(jsonb_build_object(
            'heroName', hero_name, 'count', cnt, 'latestDate', latest,
            'latestClass', latest_class, 'latestPatch', latest_patch
         ) ORDER BY latest DESC NULLS LAST, hero_name), '[]'::jsonb)
         FROM (
            SELECT hero_name, count(*) AS cnt, max(live_date) AS latest,
                   (array_agg(classification ORDER BY live_date DESC NULLS LAST))[1] AS latest_class,
                   (array_agg(patch_name    ORDER BY live_date DESC NULLS LAST))[1] AS latest_patch
            FROM patch_hero_sections
            WHERE channel IS DISTINCT FROM 'ptr'
              AND ($1::text IS NULL OR upper(classification) = upper($1))
              AND ($2::text IS NULL OR patch_internal_id = $2)
            GROUP BY hero_name
         ) h",
    )
    .bind(f.class.filter(|c| !c.is_empty()))
    .bind(f.patch.filter(|p| !p.is_empty()))
    .fetch_one(&s.db)
    .await
    .map_err(db_err)?;
    Ok(Json(v))
}

/// GET /api/hero/{hero}/patches — patch note sections concerning this hero (hero → patch direction),
/// most recent first. Tolerant join through the normalised key (see `refdata::hero_key`).
pub async fn hero_patches(State(s): State<AppState>, Path(hero): Path<String>) -> Resp {
    let key = crate::refdata::hero_key(&hero);
    let v: J = sqlx::query_scalar(
        "SELECT COALESCE(jsonb_agg(jsonb_build_object(
            'patchInternalId', patch_internal_id, 'patchName', patch_name, 'patchType', patch_type,
            'liveDate', live_date, 'anchor', anchor, 'heroName', hero_name,
            'classification', classification, 'shortSummary', short_summary, 'content', content
         ) ORDER BY live_date DESC NULLS LAST), '[]'::jsonb)
         FROM patch_hero_sections
         WHERE hero_key = $1 AND channel IS DISTINCT FROM 'ptr'",
    )
    .bind(&key)
    .fetch_one(&s.db)
    .await
    .map_err(db_err)?;
    Ok(Json(v))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod player_cache_tests {
    use crate::{
        api_tests::{call, test_state_with_db},
        players::testutil::{insert_match, row},
        refdata::tests::{drop_db, isolated_db},
    };
    use axum::http::StatusCode;

    #[tokio::test]
    async fn get_player_caches_200_and_skips_404() {
        let Some((db, db_name)) = isolated_db().await else {
            return;
        };
        let state = test_state_with_db(String::new(), db.clone(), None);

        // 404 must not enter ResponseCache.
        let (st, _) = call(&state, "GET", "/api/players/unknown-toon", None).await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        assert!(state.analytics_cache.is_empty_for_test());

        let toon = "1-Hero-1-777";
        insert_match(&db, None, &[row(toon, "CachedPlayer", 0, "Valla")]).await;
        let (st, first) = call(&state, "GET", &format!("/api/players/{toon}"), None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(first["matches"], 1);
        assert_eq!(first["name"], "CachedPlayer");
        assert!(!state.analytics_cache.is_empty_for_test());

        let (st, second) = call(&state, "GET", &format!("/api/players/{toon}"), None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(second, first);

        // New match invalidates DataVersion immediately.
        insert_match(&db, None, &[row(toon, "CachedPlayer", 0, "Jaina")]).await;
        let (st, third) = call(&state, "GET", &format!("/api/players/{toon}"), None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(third["matches"], 2);

        drop(state);
        drop_db(db, &db_name).await;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod csv_stream_tests {
    use super::{format_csv_row, CsvRow, CSV_HEADER};
    use crate::{
        api_tests::{app, test_state_with_db},
        refdata::tests::{drop_db, isolated_db},
    };
    use axum::{
        body::Body,
        http::{header, Request, StatusCode},
    };
    use http_body_util::BodyExt;
    use tower::util::ServiceExt;

    #[test]
    fn format_csv_row_handles_commas_nones_rfc3339_and_length() {
        let mut out = String::from(CSV_HEADER);
        let ts_whole = chrono::DateTime::parse_from_rfc3339("2026-11-03T12:34:56Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let ts_frac = chrono::DateTime::parse_from_rfc3339("2026-11-04T01:02:03.456Z")
            .unwrap()
            .with_timezone(&chrono::Utc);
        let rows: Vec<CsvRow> = vec![
            (
                1,
                Some("Towers of Doom, Revisited".into()),
                Some(50021),
                Some(ts_whole),
                Some(1234.56),
                Some(0),
                Some(94000),
            ),
            (2, None, None, None, None, None, None),
            (
                3,
                Some("Braxis Holdout".into()),
                Some(50091),
                Some(ts_frac),
                Some(600.0),
                Some(1),
                None,
            ),
        ];
        for row in &rows {
            format_csv_row(&mut out, row);
        }
        assert_eq!(
            out,
            "id,map,mode,played_at,length,winner,build\n\
             1,Towers of Doom  Revisited,50021,2026-11-03T12:34:56+00:00,1234.6,0,94000\n\
             2,,,,,,\n\
             3,Braxis Holdout,50091,2026-11-04T01:02:03.456+00:00,600.0,1,\n"
        );
    }

    #[tokio::test]
    async fn matches_csv_streaming_matches_buffered_byte_for_byte() {
        let Some((db, db_name)) = isolated_db().await else {
            return;
        };
        let state = test_state_with_db(String::new(), db.clone(), None);

        // Insert enough rows to exceed one 16 KiB streaming chunk, including commas, NULLs,
        // fractional RFC3339 timestamps, and decimal lengths.
        sqlx::query(
            "INSERT INTO matches (fingerprint, map, mode, played_at, length, winner, build, parser_version, data)
             SELECT
               'fp-csv-' || g,
               CASE WHEN g % 5 = 0 THEN 'Towers, of Doom #' || g
                    WHEN g % 5 = 1 THEN NULL
                    ELSE 'Braxis Holdout ' || g END,
               CASE WHEN g % 7 = 0 THEN NULL ELSE 50021 END,
               CASE WHEN g % 11 = 0 THEN NULL
                    ELSE '2026-11-01T00:00:00.123Z'::timestamptz + make_interval(secs => g) END,
               CASE WHEN g % 13 = 0 THEN NULL ELSE 600.0 + g * 0.25 END,
               CASE WHEN g % 3 = 0 THEN NULL ELSE (g % 2) END,
               CASE WHEN g % 4 = 0 THEN NULL ELSE 94000 + g END,
               1,
               '{}'::jsonb
             FROM generate_series(1, 450) AS g",
        )
        .execute(&db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO matches (fingerprint, map, mode, played_at, length, winner, build, parser_version, data)
             VALUES ('fp-csv-all-null', NULL, NULL, NULL, NULL, NULL, NULL, 1, '{}'::jsonb)",
        )
        .execute(&db)
        .await
        .unwrap();

        let fetch = |path: &str| {
            let state = state.clone();
            let path = path.to_owned();
            async move {
                let resp = app(&state)
                    .oneshot(Request::get(&path).body(Body::empty()).unwrap())
                    .await
                    .unwrap();
                let status = resp.status();
                let ct = resp
                    .headers()
                    .get(header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned);
                let cd = resp
                    .headers()
                    .get(header::CONTENT_DISPOSITION)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned);
                let body = resp.into_body().collect().await.unwrap().to_bytes();
                (status, ct, cd, body)
            }
        };

        // Validation still returns 400 before returning 200 on the streaming path.
        let (st_bad, _, _, _) = fetch("/api/matches.csv?limit=5001&result=bogus").await;
        assert_eq!(st_bad, StatusCode::BAD_REQUEST);

        let (st_buf, ct_buf, cd_buf, body_buf) = fetch("/api/matches.csv?limit=5000").await;
        let (st_str, ct_str, cd_str, body_str) = fetch("/api/matches.csv?limit=5001").await;
        assert_eq!(st_buf, StatusCode::OK);
        assert_eq!(st_str, StatusCode::OK);
        assert_eq!(ct_buf.as_deref(), Some("text/csv; charset=utf-8"));
        assert_eq!(ct_str.as_deref(), Some("text/csv; charset=utf-8"));
        assert_eq!(
            cd_buf.as_deref(),
            Some("attachment; filename=\"matches.csv\"")
        );
        assert_eq!(
            cd_str.as_deref(),
            Some("attachment; filename=\"matches.csv\"")
        );
        assert!(
            body_str.len() > 16 * 1024,
            "expected multi-chunk CSV body, got {} B",
            body_str.len()
        );
        assert_eq!(body_str, body_buf);

        let text = std::str::from_utf8(&body_str).unwrap();
        assert!(text.starts_with(CSV_HEADER));
        assert_eq!(text.lines().count(), 452);
        assert!(text.contains("Towers  of Doom #5,"));
        assert!(text.contains(",,,,,,\n"));

        drop(state);
        drop_db(db, &db_name).await;
    }
}
