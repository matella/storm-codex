//! `/api/scouting/*` routes (spec parts B to E). Writes protected like the existing management
//! (`ADMIN_TOKEN`, open mode if it is missing). Any mutation of a report (replay added or
//! removed, roster, anchors, manual side) triggers `recompute`, under the report's row lock.

use super::analysis;
use super::facts::{self, slug, FactRef, Facts, GameInput};
use super::pack::{self, PackMeta};
use super::side::{self, Source};
use super::summary::{self, GameSummary};
use crate::{api_error::Code, AppState, PARSER_VERSION};
use axum::{
    body::Bytes,
    extract::{Path, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use serde_json::Value as J;
use std::collections::{BTreeMap, HashMap};

type Err = (StatusCode, Json<J>);
type Resp = Result<Json<J>, Err>;

fn err(status: StatusCode, code: Code) -> Err {
    (status, crate::api_error::body(code))
}
/// A pasted analysis the importer refused: one code per variant, with the
/// importer's own figures as arguments (`detail` stays untranslated).
fn import_error(e: analysis::ImportError) -> Err {
    use analysis::ImportError as E;
    let status = StatusCode::UNPROCESSABLE_ENTITY;
    let body = match e {
        E::NoJson => crate::api_error::body(code!("analysis_no_json")),
        E::Invalid(detail) => {
            crate::api_error::body_with_detail(code!("analysis_invalid"), &detail)
        }
        E::FormatVersion(got) => crate::api_error::body_with(
            code!("analysis_format_version"),
            &[("got", serde_json::json!(got))],
        ),
        E::WrongReport { expected, got } => crate::api_error::body_with(
            code!("analysis_wrong_report"),
            &[
                ("expected", serde_json::json!(expected)),
                ("got", serde_json::json!(got)),
            ],
        ),
    };
    (status, body)
}
fn db_err(e: sqlx::Error) -> Err {
    tracing::error!("scouting: {e}");
    err(StatusCode::INTERNAL_SERVER_ERROR, code!("db"))
}
fn guard(h: &HeaderMap, s: &AppState) -> Result<(), Err> {
    if crate::manage::is_admin(h, s) {
        Ok(())
    } else {
        Err(err(StatusCode::UNAUTHORIZED, code!("admin_required")))
    }
}
fn not_found() -> Err {
    err(StatusCode::NOT_FOUND, code!("unknown_report"))
}

/// Derived status (never stored): `empty` → `ready` → `analyzed`, or `stale` if the analysis was
/// made on an earlier state of the facts.
const STATUS_SQL: &str = "CASE
    WHEN (SELECT count(*) FROM scouting_games g WHERE g.report_id = r.id) = 0 THEN 'empty'
    WHEN r.analysis IS NULL THEN 'ready'
    WHEN COALESCE(r.analysis_facts_version, 0) < r.facts_version THEN 'stale'
    ELSE 'analyzed' END";

// ── recalcul ─────────────────────────────────────────────────────────────────

/// Role per hero (name slug → modern `expandedRole` role, fallback on the historical role).
async fn load_roles(db: &sqlx::PgPool) -> HashMap<String, String> {
    let rows: Vec<(String, String, Option<String>)> =
        sqlx::query_as("SELECT id, name, COALESCE(data->>'expandedRole', role) FROM dim_heroes WHERE locale = 'enus'")
            .fetch_all(db)
            .await
            .unwrap_or_default();
    let mut m = HashMap::new();
    for (id, name, role) in rows {
        if let Some(role) = role {
            m.insert(slug(&id), role.clone());
            m.insert(slug(&name), role);
        }
    }
    m
}

fn strings(v: &J) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Recomputes the target sides and facts of a report; increments `facts_version`. Idempotent as to the
/// content. The `FOR UPDATE` lock serialises the concurrent recomputes of the same report.
pub async fn recompute(db: &sqlx::PgPool, report_id: i64) -> Result<(), sqlx::Error> {
    recompute_facts(db, report_id, true).await.map(|_| ())
}

/// `recompute`, except that with `always = false` an unchanged snapshot is not written, so
/// `facts_version` (and an imported analysis's freshness) stays as it is. Returns `true` if written.
async fn recompute_facts(
    db: &sqlx::PgPool,
    report_id: i64,
    always: bool,
) -> Result<bool, sqlx::Error> {
    let roles = load_roles(db).await;
    let mut tx = db.begin().await?;
    let Some((roster, anchors)): Option<(J, J)> =
        sqlx::query_as("SELECT roster, anchors FROM scouting_reports WHERE id = $1 FOR UPDATE")
            .bind(report_id)
            .fetch_optional(&mut *tx)
            .await?
    else {
        return Ok(false);
    };
    let (roster, anchors) = (strings(&roster), strings(&anchors));
    let rows: Vec<(i64, J, Option<i32>, Option<String>)> = sqlx::query_as(
        "SELECT id, summary, target_team, target_source FROM scouting_games
         WHERE report_id = $1 ORDER BY played_at, id",
    )
    .bind(report_id)
    .fetch_all(&mut *tx)
    .await?;
    let games: Vec<(i64, GameSummary, Option<i32>, Option<String>)> = rows
        .into_iter()
        .filter_map(|(id, s, t, src)| serde_json::from_value(s).ok().map(|s| (id, s, t, src)))
        .collect();

    let summaries: Vec<GameSummary> = games.iter().map(|g| g.1.clone()).collect();
    let detection = side::candidates(&summaries, &anchors);
    let effective = side::effective_roster(&roster, &detection);

    let mut sides: Vec<Option<u8>> = Vec::with_capacity(games.len());
    for (gid, g, team, src) in &games {
        let (new_team, new_src) = if src.as_deref() == Some(Source::Manual.as_str()) {
            (
                team.and_then(|t| u8::try_from(t).ok()),
                Some(Source::Manual),
            )
        } else {
            match side::detect(g, &effective, &anchors) {
                Some((t, s)) => (Some(t), Some(s)),
                None => (None, None),
            }
        };
        let new_team_i = new_team.map(i32::from);
        let new_src_s = new_src.map(|s| s.as_str().to_string());
        if new_team_i != *team || new_src_s != *src {
            sqlx::query(
                "UPDATE scouting_games SET target_team = $2, target_source = $3 WHERE id = $1",
            )
            .bind(gid)
            .bind(new_team_i)
            .bind(new_src_s)
            .execute(&mut *tx)
            .await?;
        }
        sides.push(new_team);
    }

    let inputs: Vec<GameInput> = games
        .iter()
        .zip(&sides)
        .filter_map(|((gid, g, _, _), s)| {
            s.map(|side| GameInput {
                gid: *gid,
                summary: g,
                side,
            })
        })
        .collect();
    let excluded = (games.len() - inputs.len()) as u32;
    let computed = facts::compute(&inputs, &effective, excluded, &roles);
    let snapshot = serde_json::json!({
        "facts": computed,
        "detection": detection,
        "roster": effective,
        "roster_auto": roster.is_empty(),
    });
    // compared as jsonb, so the spelling of numbers after a round trip is not a change
    let written = sqlx::query(
        "UPDATE scouting_reports SET facts = $2, facts_version = facts_version + 1, updated_at = now()
         WHERE id = $1 AND ($3 OR facts IS DISTINCT FROM $2)",
    )
    .bind(report_id)
    .bind(snapshot)
    .bind(always)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        > 0;
    tx.commit().await?;
    Ok(written)
}

// ── reference activation (standalone) ────────────────────────────────────────

/// Applies the projection's talent-based hero correction (`project::hero_corrections`) to a parsed
/// scouting replay, in its `data` and its summary. The table's write lock comes first, so a
/// reference activation either sees this row in its repair or commits its lookup before it is read.
async fn correct_heroes(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    out: &mut storm_stats::Output,
    sum: &mut GameSummary,
) -> Result<(), sqlx::Error> {
    sqlx::query("LOCK TABLE scouting_games IN ROW EXCLUSIVE MODE")
        .execute(&mut **tx)
        .await?;
    let (Some(m), Some(players)) = (out.match_.as_mut(), out.players.as_mut()) else {
        return Ok(());
    };
    let lut = crate::project::talent_lookup(tx, players).await;
    let fix = crate::project::hero_corrections(players, &lut);
    crate::project::apply_hero_corrections(m, players, &fix);
    summary::apply_hero_corrections(sum, &fix);
    Ok(())
}

/// Re-applies the hero correction to the stored scouting replays (`data` and `summary`) inside the
/// activation transaction, which has written the new lookup. Keyset batches bound the working set;
/// a repaired row no longer differs from its talents, so a second run changes nothing. Returns the
/// number of repaired replays. The facts are refreshed after commit (`refresh_reference_facts`).
pub(crate) async fn repair_reference_heroes(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> Result<usize, sqlx::Error> {
    sqlx::query("LOCK TABLE scouting_games IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut **tx)
        .await?;
    let lut = crate::project::reference_lut(tx).await?;
    if lut.is_empty() {
        return Ok(0);
    }
    let mut after = 0_i64;
    let mut repaired = 0;
    loop {
        let rows: Vec<(i64, J, J)> = sqlx::query_as(
            "SELECT id, summary, data FROM scouting_games WHERE id > $1 ORDER BY id LIMIT 32",
        )
        .bind(after)
        .fetch_all(&mut **tx)
        .await?;
        let Some((last, _, _)) = rows.last() else {
            return Ok(repaired);
        };
        after = *last;
        for (id, sum, mut data) in rows {
            let Some(players) = data.get("players").and_then(J::as_object) else {
                continue;
            };
            let fix = crate::project::hero_corrections(players, &lut);
            if fix.is_empty() {
                continue;
            }
            let Ok(mut sum) = serde_json::from_value::<GameSummary>(sum) else {
                continue;
            };
            let mut players = players.clone();
            let mut match_ = data
                .get("match")
                .and_then(J::as_object)
                .cloned()
                .unwrap_or_default();
            crate::project::apply_hero_corrections(&mut match_, &mut players, &fix);
            summary::apply_hero_corrections(&mut sum, &fix);
            let Ok(sum) = serde_json::to_value(&sum) else {
                continue;
            };
            data["players"] = J::Object(players);
            if data.get("match").is_some() {
                data["match"] = J::Object(match_);
            }
            sqlx::query("UPDATE scouting_games SET summary = $2, data = $3 WHERE id = $1")
                .bind(id)
                .bind(sum)
                .bind(&data)
                .execute(&mut **tx)
                .await?;
            repaired += 1;
        }
    }
}

/// After a reference activation: recomputes every report's facts (repaired heroes, hero roles from
/// the new `dim_heroes`). A report whose facts are unchanged keeps its `facts_version`. Errors are
/// logged; the next activation or mutation of the report recomputes again. Returns the reports changed.
pub(crate) async fn refresh_reference_facts(db: &sqlx::PgPool) -> usize {
    let ids: Vec<i64> = match sqlx::query_scalar("SELECT id FROM scouting_reports ORDER BY id")
        .fetch_all(db)
        .await
    {
        Ok(ids) => ids,
        Err(e) => {
            tracing::error!("scouting facts refresh: {e}");
            return 0;
        }
    };
    let mut changed = 0;
    for id in ids {
        match recompute_facts(db, id, false).await {
            Ok(true) => changed += 1,
            Ok(false) => {}
            Err(e) => tracing::error!("scouting facts refresh {id}: {e}"),
        }
    }
    changed
}

// ── rapports ─────────────────────────────────────────────────────────────────

/// GET /api/scouting — list, from the most recent to the oldest (without facts or analysis).
pub async fn list(State(s): State<AppState>) -> Resp {
    // SAFETY (audited): only the `STATUS_SQL` constant is interpolated, never user input.
    let v: J = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT COALESCE(jsonb_agg(x ORDER BY x->>'created_at' DESC), '[]'::jsonb) FROM (
           SELECT jsonb_build_object(
             'id', r.id, 'title', r.title, 'target_name', r.target_name,
             'created_at', r.created_at, 'updated_at', r.updated_at,
             'games', (SELECT count(*) FROM scouting_games g WHERE g.report_id = r.id),
             'record', r.facts->'facts'->'overview'->'record',
             'first_date', r.facts->'facts'->'overview'->'first_date',
             'last_date', r.facts->'facts'->'overview'->'last_date',
             'builds', r.facts->'facts'->'overview'->'builds',
             'analysis_imported_at', r.analysis_imported_at,
             'status', {STATUS_SQL}) x
           FROM scouting_reports r) t"
    )))
    .fetch_one(&s.db)
    .await
    .map_err(db_err)?;
    Ok(Json(v))
}

#[derive(Deserialize)]
pub struct CreateBody {
    title: String,
    #[serde(default)]
    target_name: Option<String>,
}

/// POST /api/scouting — creates an empty report.
pub async fn create(
    State(s): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<CreateBody>,
) -> Result<(StatusCode, Json<J>), Err> {
    guard(&headers, &s)?;
    let title = b.title.trim();
    if title.is_empty() {
        return Err(err(StatusCode::BAD_REQUEST, code!("title_required")));
    }
    let target = b
        .target_name
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty());
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO scouting_reports (title, target_name) VALUES ($1, $2) RETURNING id",
    )
    .bind(title)
    .bind(target)
    .fetch_one(&s.db)
    .await
    .map_err(db_err)?;
    recompute(&s.db, id).await.map_err(db_err)?;
    Ok((StatusCode::CREATED, Json(serde_json::json!({ "id": id }))))
}

fn index_of(snapshot: &J) -> BTreeMap<String, FactRef> {
    serde_json::from_value(snapshot["facts"]["index"].clone()).unwrap_or_default()
}

/// GET /api/scouting/{id} — complete report: facts (snapshot), games, roster detection,
/// analysis with evidence resolved against the CURRENT facts, derived status.
pub async fn get(State(s): State<AppState>, Path(id): Path<i64>) -> Resp {
    // SAFETY (audited): only the `STATUS_SQL` constant is interpolated, never user input.
    let v: Option<J> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT jsonb_build_object(
           'id', r.id, 'title', r.title, 'target_name', r.target_name,
           'roster', r.roster, 'anchors', r.anchors,
           'facts_version', r.facts_version, 'snapshot', r.facts,
           'analysis', r.analysis, 'analysis_facts_version', r.analysis_facts_version,
           'analysis_model', r.analysis_model, 'analysis_imported_at', r.analysis_imported_at,
           'created_at', r.created_at, 'updated_at', r.updated_at,
           'status', {STATUS_SQL},
           'games', COALESCE((SELECT jsonb_agg(jsonb_build_object(
               'gid', g.id, 'filename', g.filename, 'played_at', g.played_at, 'map', g.map,
               'length_s', g.summary->'length_s', 'winner', g.summary->'winner',
               'target_team', g.target_team, 'target_source', g.target_source,
               'teams', jsonb_build_array(
                   (SELECT COALESCE(jsonb_agg(jsonb_build_object('toon', p->'toon', 'name', p->'name', 'hero', p->'hero')), '[]'::jsonb)
                      FROM jsonb_array_elements(g.summary->'teams'->0) p),
                   (SELECT COALESCE(jsonb_agg(jsonb_build_object('toon', p->'toon', 'name', p->'name', 'hero', p->'hero')), '[]'::jsonb)
                      FROM jsonb_array_elements(g.summary->'teams'->1) p)))
             ORDER BY g.played_at, g.id) FROM scouting_games g WHERE g.report_id = r.id), '[]'::jsonb))
         FROM scouting_reports r WHERE r.id = $1"
    )))
    .bind(id)
    .fetch_optional(&s.db)
    .await
    .map_err(db_err)?;
    let Some(mut v) = v else {
        return Err(not_found());
    };
    if let Ok(a) = serde_json::from_value::<analysis::Analysis>(v["analysis"].clone()) {
        if !v["analysis"].is_null() {
            let (resolved, tally) = analysis::resolve(&a, &index_of(&v["snapshot"]));
            v["analysis"] = resolved;
            v["analysis_tally"] = serde_json::to_value(tally).unwrap_or(J::Null);
        }
    }
    Ok(Json(v))
}

#[derive(Deserialize)]
pub struct PatchBody {
    title: Option<String>,
    target_name: Option<String>,
    roster: Option<Vec<String>>,
    anchors: Option<Vec<String>>,
}

/// PATCH /api/scouting/{id} — title, team, roster, anchors (the last two → recompute).
pub async fn patch(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(b): Json<PatchBody>,
) -> Resp {
    guard(&headers, &s)?;
    let clean = |v: Vec<String>| -> J {
        let mut out: Vec<String> = Vec::new();
        for t in v {
            let t = t.trim().to_string();
            if !t.is_empty() && !out.contains(&t) {
                out.push(t);
            }
        }
        serde_json::to_value(out).unwrap_or_else(|_| serde_json::json!([]))
    };
    let title = b.title.as_deref().map(str::trim).filter(|t| !t.is_empty());
    let recalc = b.roster.is_some() || b.anchors.is_some();
    let done = sqlx::query(
        "UPDATE scouting_reports SET
           title = COALESCE($2, title),
           target_name = CASE WHEN $3::text IS NULL THEN target_name ELSE NULLIF(trim($3), '') END,
           roster = COALESCE($4, roster),
           anchors = COALESCE($5, anchors),
           updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(title)
    .bind(b.target_name)
    .bind(b.roster.map(clean))
    .bind(b.anchors.map(clean))
    .execute(&s.db)
    .await
    .map_err(db_err)?;
    if done.rows_affected() == 0 {
        return Err(not_found());
    }
    if recalc {
        recompute(&s.db, id).await.map_err(db_err)?;
    }
    get(State(s), Path(id)).await
}

/// DELETE /api/scouting/{id} — the games go in cascade; the archived raw files stay.
pub async fn delete(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> Result<StatusCode, Err> {
    guard(&headers, &s)?;
    let done = sqlx::query("DELETE FROM scouting_reports WHERE id = $1")
        .bind(id)
        .execute(&s.db)
        .await
        .map_err(db_err)?;
    if done.rows_affected() == 0 {
        return Err(not_found());
    }
    Ok(StatusCode::NO_CONTENT)
}

// ── replays ──────────────────────────────────────────────────────────────────

/// Parse + summary of an archived replay (CPU, off the HTTP thread).
async fn parse(
    s: &AppState,
    path: std::path::PathBuf,
    name: String,
) -> Result<(storm_stats::Output, GameSummary, String), String> {
    let _permit = s
        .parse_sem
        .acquire()
        .await
        .map_err(|_| "pool".to_string())?;
    let out = tokio::task::spawn_blocking(move || storm_stats::process_replay(&path, &name))
        .await
        .map_err(|_| "panic".to_string())?;
    if out.status != 1 {
        return Err(crate::upload::reject_class(out.status).to_string());
    }
    let fp = crate::upload::game_fingerprint(&out).ok_or("no_fingerprint")?;
    let sum = summary::summarize(&out).map_err(|_| "summary".to_string())?;
    Ok((out, sum, fp))
}

/// POST /api/scouting/{id}/replays — adds a replay (raw bytes, `X-Filename` header), same
/// contract as `/api/upload`. Response: `added` / `duplicate` / `parse_failed`.
pub async fn add_replay(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    bytes: Bytes,
) -> Resp {
    guard(&headers, &s)?;
    let exists: Option<i64> = sqlx::query_scalar("SELECT id FROM scouting_reports WHERE id = $1")
        .bind(id)
        .fetch_optional(&s.db)
        .await
        .map_err(db_err)?;
    if exists.is_none() {
        return Err(not_found());
    }
    let bytes_for_hash = bytes.clone();
    let sha = tokio::task::spawn_blocking(move || crate::upload::sha256_hex(&bytes_for_hash))
        .await
        .map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, code!("io")))?;
    let dup: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM scouting_games WHERE report_id = $1 AND file_sha256 = $2",
    )
    .bind(id)
    .bind(&sha)
    .fetch_optional(&s.db)
    .await
    .map_err(db_err)?;
    if let Some(gid) = dup {
        return Ok(Json(
            serde_json::json!({ "status": "duplicate", "gid": gid }),
        ));
    }

    // archive first (source of truth), like the main upload
    let dir = s.cfg.archive_dir.join(crate::config::SCOUTING_DIR);
    let path = dir.join(format!("{sha}.StormReplay"));
    let written = async {
        tokio::fs::create_dir_all(&dir).await?;
        crate::upload::write_atomic(&path, &bytes).await
    };
    if let Err(e) = written.await {
        tracing::error!("scouting archiving: {e}");
        return Err(err(StatusCode::INTERNAL_SERVER_ERROR, code!("io")));
    }
    let filename = crate::upload::filename(&headers);
    let (mut out, mut sum, fp) = match parse(
        &s,
        path.clone(),
        filename
            .clone()
            .unwrap_or_else(|| path.to_string_lossy().into()),
    )
    .await
    {
        Ok(x) => x,
        Err(class) => {
            return Ok(Json(
                serde_json::json!({ "status": "parse_failed", "error_class": class }),
            ))
        }
    };
    let mut tx = s.db.begin().await.map_err(db_err)?;
    correct_heroes(&mut tx, &mut out, &mut sum)
        .await
        .map_err(db_err)?;
    let gid: Option<i64> = sqlx::query_scalar(
        "INSERT INTO scouting_games (report_id, fingerprint, file_sha256, archived_path, filename,
            played_at, map, build, summary, data, parser_version)
         VALUES ($1, $2, $3, $4, $5, $6::timestamptz, $7, $8, $9, $10, $11)
         ON CONFLICT (report_id, fingerprint) DO NOTHING RETURNING id",
    )
    .bind(id)
    .bind(&fp)
    .bind(&sha)
    .bind(crate::config::Config::scouting_entry(&sha))
    .bind(filename)
    .bind(sum.date.as_deref())
    .bind(&sum.map)
    .bind(sum.build.and_then(|b| i32::try_from(b).ok()))
    .bind(serde_json::to_value(&sum).unwrap_or(J::Null))
    .bind(out.to_json())
    .bind(PARSER_VERSION)
    .fetch_optional(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    let Some(gid) = gid else {
        // same game, different file (re-export): duplicate in the game sense
        return Ok(Json(serde_json::json!({ "status": "duplicate" })));
    };
    recompute(&s.db, id).await.map_err(db_err)?;
    let team: Option<(Option<i32>, Option<String>)> =
        sqlx::query_as("SELECT target_team, target_source FROM scouting_games WHERE id = $1")
            .bind(gid)
            .fetch_optional(&s.db)
            .await
            .map_err(db_err)?;
    let (target_team, target_source) = team.unwrap_or((None, None));
    Ok(Json(serde_json::json!({
        "status": "added", "gid": gid, "map": sum.map,
        "target_team": target_team, "target_source": target_source,
    })))
}

#[derive(Deserialize)]
pub struct SideBody {
    /// 0/1 = side set by hand; `null` = back to automatic detection.
    target_team: Option<u8>,
}

/// PATCH /api/scouting/{id}/replays/{gid} — manual target side (or back to automatic).
pub async fn set_side(
    State(s): State<AppState>,
    Path((id, gid)): Path<(i64, i64)>,
    headers: HeaderMap,
    Json(b): Json<SideBody>,
) -> Resp {
    guard(&headers, &s)?;
    if b.target_team.is_some_and(|t| t > 1) {
        return Err(err(StatusCode::BAD_REQUEST, code!("bad_target_team")));
    }
    let (team, src) = match b.target_team {
        Some(t) => (Some(i32::from(t)), Some(Source::Manual.as_str())),
        None => (None, None),
    };
    let done = sqlx::query(
        "UPDATE scouting_games SET target_team = $3, target_source = $4 WHERE id = $2 AND report_id = $1",
    )
    .bind(id)
    .bind(gid)
    .bind(team)
    .bind(src)
    .execute(&s.db)
    .await
    .map_err(db_err)?;
    if done.rows_affected() == 0 {
        return Err(err(StatusCode::NOT_FOUND, code!("unknown_match")));
    }
    recompute(&s.db, id).await.map_err(db_err)?;
    get(State(s), Path(id)).await
}

/// DELETE /api/scouting/{id}/replays/{gid}
pub async fn delete_replay(
    State(s): State<AppState>,
    Path((id, gid)): Path<(i64, i64)>,
    headers: HeaderMap,
) -> Resp {
    guard(&headers, &s)?;
    let done = sqlx::query("DELETE FROM scouting_games WHERE id = $2 AND report_id = $1")
        .bind(id)
        .bind(gid)
        .execute(&s.db)
        .await
        .map_err(db_err)?;
    if done.rows_affected() == 0 {
        return Err(err(StatusCode::NOT_FOUND, code!("unknown_match")));
    }
    recompute(&s.db, id).await.map_err(db_err)?;
    get(State(s), Path(id)).await
}

// ── pack ─────────────────────────────────────────────────────────────────────

async fn load_pack(s: &AppState, id: i64) -> Result<(String, Option<String>, i32, Facts), Err> {
    let row: Option<(String, Option<String>, i32, Option<J>)> = sqlx::query_as(
        "SELECT title, target_name, facts_version, facts FROM scouting_reports WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&s.db)
    .await
    .map_err(db_err)?;
    let Some((title, target, fv, snap)) = row else {
        return Err(not_found());
    };
    let facts: Facts = snap
        .and_then(|v| serde_json::from_value(v["facts"].clone()).ok())
        .ok_or_else(|| err(StatusCode::CONFLICT, code!("facts_pending")))?;
    Ok((title, target, fv, facts))
}

fn file_name(title: &str, ext: &str) -> String {
    let base = slug(title);
    format!(
        "scouting-{}.{ext}",
        if base.is_empty() {
            "report".into()
        } else {
            base
        }
    )
}

/// GET /api/scouting/{id}/pack.md
pub async fn pack_md(State(s): State<AppState>, Path(id): Path<i64>) -> Result<Response, Err> {
    let (title, target, fv, facts) = load_pack(&s, id).await?;
    let meta = PackMeta {
        report_id: id,
        facts_version: fv,
        title: &title,
        target_name: target.as_deref(),
    };
    let body = pack::markdown(&meta, &facts);
    Ok((
        [
            (
                header::CONTENT_TYPE,
                "text/markdown; charset=utf-8".to_string(),
            ),
            (
                header::CONTENT_DISPOSITION,
                format!("inline; filename=\"{}\"", file_name(&title, "md")),
            ),
        ],
        body,
    )
        .into_response())
}

/// GET /api/scouting/{id}/pack.xlsx
pub async fn pack_xlsx(State(s): State<AppState>, Path(id): Path<i64>) -> Result<Response, Err> {
    let (title, target, fv, facts) = load_pack(&s, id).await?;
    let title_for_header = title.clone();
    let bytes = tokio::task::spawn_blocking(move || {
        let meta = PackMeta {
            report_id: id,
            facts_version: fv,
            title: &title,
            target_name: target.as_deref(),
        };
        super::xlsx::workbook(&meta, &facts)
    })
    .await
    .map_err(|e| {
        tracing::error!("xlsx task failed: {e}");
        err(StatusCode::INTERNAL_SERVER_ERROR, code!("xlsx"))
    })?
    .map_err(|e| {
        tracing::error!("xlsx: {e}");
        err(StatusCode::INTERNAL_SERVER_ERROR, code!("xlsx"))
    })?;
    Ok((
        [
            (
                header::CONTENT_TYPE,
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_string(),
            ),
            (
                header::CONTENT_DISPOSITION,
                format!(
                    "attachment; filename=\"{}\"",
                    file_name(&title_for_header, "xlsx")
                ),
            ),
        ],
        bytes,
    )
        .into_response())
}

// ── analyse ──────────────────────────────────────────────────────────────────

/// PUT /api/scouting/{id}/analysis — body = raw text of the LLM response. Overwrites the existing
/// analysis (operator decision); refuses without overwriting anything if the JSON is invalid.
pub async fn put_analysis(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    body: String,
) -> Resp {
    guard(&headers, &s)?;
    let row: Option<(i32, Option<J>)> =
        sqlx::query_as("SELECT facts_version, facts FROM scouting_reports WHERE id = $1")
            .bind(id)
            .fetch_optional(&s.db)
            .await
            .map_err(db_err)?;
    let Some((fv, snap)) = row else {
        return Err(not_found());
    };
    let imported = tokio::task::spawn_blocking(move || analysis::import(&body, id, i64::from(fv)))
        .await
        .map_err(|e| {
            tracing::error!("analysis import task failed: {e}");
            err(StatusCode::INTERNAL_SERVER_ERROR, code!("io"))
        })?
        .map_err(import_error)?;
    let stored_fv = imported
        .facts_version
        .and_then(|v| i32::try_from(v).ok())
        .unwrap_or(fv);
    let a = &imported.analysis;
    sqlx::query(
        "UPDATE scouting_reports SET analysis = $2, analysis_facts_version = $3, analysis_model = $4,
            analysis_imported_at = now(), updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(serde_json::to_value(a).unwrap_or(J::Null))
    .bind(stored_fv)
    .bind(a.model.as_deref())
    .execute(&s.db)
    .await
    .map_err(db_err)?;
    let (_, tally) = analysis::resolve(a, &snap.as_ref().map(index_of).unwrap_or_default());
    Ok(Json(
        serde_json::json!({ "imported": true, "warnings": imported.warnings, "tally": tally }),
    ))
}

/// DELETE /api/scouting/{id}/analysis
pub async fn delete_analysis(
    State(s): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> Result<StatusCode, Err> {
    guard(&headers, &s)?;
    let done = sqlx::query(
        "UPDATE scouting_reports SET analysis = NULL, analysis_facts_version = NULL, analysis_model = NULL,
            analysis_imported_at = NULL, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .execute(&s.db)
    .await
    .map_err(db_err)?;
    if done.rows_affected() == 0 {
        return Err(not_found());
    }
    Ok(StatusCode::NO_CONTENT)
}

// ── re-process ───────────────────────────────────────────────────────────────

/// Re-parses the scouting replays whose `parser_version` is outdated, then recomputes the
/// affected reports. Called by `POST /api/admin/reprocess` (in the background). Returns the number of replays.
pub async fn reprocess_stale(s: &AppState) -> usize {
    let targets: Vec<(i64, i64, String, Option<String>)> = sqlx::query_as(
        "SELECT id, report_id, archived_path, filename FROM scouting_games WHERE parser_version < $1",
    )
    .bind(PARSER_VERSION)
    .fetch_all(&s.db)
    .await
    .unwrap_or_default();
    let n = targets.len();
    let mut reports = std::collections::BTreeSet::new();
    for (gid, rid, path, name) in targets {
        let p = s.cfg.archived_file(&path);
        let name = name.unwrap_or_else(|| p.to_string_lossy().into_owned());
        match parse(s, p, name).await {
            Ok((mut out, mut sum, _)) => {
                let written = async {
                    let mut tx = s.db.begin().await?;
                    correct_heroes(&mut tx, &mut out, &mut sum).await?;
                    sqlx::query(
                        "UPDATE scouting_games SET summary = $2, data = $3, parser_version = $4 WHERE id = $1",
                    )
                    .bind(gid)
                    .bind(serde_json::to_value(&sum).unwrap_or(J::Null))
                    .bind(out.to_json())
                    .bind(PARSER_VERSION)
                    .execute(&mut *tx)
                    .await?;
                    tx.commit().await
                };
                match written.await {
                    Ok(_) => {
                        reports.insert(rid);
                    }
                    Err(e) => tracing::error!("reprocess scouting {gid}: write: {e}"),
                }
            }
            Err(class) => tracing::warn!("reprocess scouting {gid}: {class}"),
        }
    }
    for rid in reports {
        if let Err(e) = recompute(&s.db, rid).await {
            tracing::error!("scouting recompute {rid}: {e}");
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn import_errors_become_codes_with_arguments() {
        use analysis::ImportError as E;
        let (status, body) = import_error(E::WrongReport {
            expected: 3,
            got: 4,
        });
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body.0,
            json!({"error": "analysis_wrong_report", "expected": 3, "got": 4})
        );
        assert_eq!(
            import_error(E::NoJson).1 .0,
            json!({"error": "analysis_no_json"})
        );
        assert_eq!(
            import_error(E::FormatVersion("1".into())).1 .0,
            json!({"error": "analysis_format_version", "got": "1"})
        );
        assert_eq!(
            import_error(E::Invalid("bad field".into())).1 .0,
            json!({"error": "analysis_invalid", "detail": "bad field"})
        );
    }
}
