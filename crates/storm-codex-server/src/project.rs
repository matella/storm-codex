//! Projection of a `storm_stats::Output` (successful parse) into Postgres rows, in an
//! idempotent transaction: delete-then-insert by fingerprint (re-process driven by
//! `parser_version`). Large structures in JSONB `data`, scalars promoted for the filters.

use chrono::{DateTime, Utc};
use serde_json::{Map, Value as J};
use sqlx::PgPool;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

/// Actions per minute: `actions` commands over `length_secs` seconds of play. `None` if the duration is
/// unknown or zero (no division by zero, no invented value).
pub fn apm(actions: i64, length_secs: Option<f64>) -> Option<f64> {
    let minutes = length_secs.filter(|l| *l > 0.0)? / 60.0;
    Some(actions as f64 / minutes)
}

#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    #[error("database: {0}")]
    Db(#[from] sqlx::Error),
    #[error("parse output without match/players")]
    Empty,
}

fn i(m: &Map<String, J>, k: &str) -> Option<i64> {
    m.get(k).and_then(J::as_i64)
}
fn gs_i(p: &J, k: &str) -> Option<i64> {
    p.get("gameStats")
        .and_then(|g| g.get(k))
        .and_then(J::as_f64)
        .map(|v| v as i64)
}
fn gs_f(p: &J, k: &str) -> Option<f64> {
    p.get("gameStats")
        .and_then(|g| g.get(k))
        .and_then(J::as_f64)
        .filter(|v| v.is_finite())
}
fn gs_first_award(p: &J) -> Option<&str> {
    p.get("gameStats")
        .and_then(|g| g.get("awards"))
        .and_then(J::as_array)
        .and_then(|a| a.first())
        .and_then(J::as_str)
}
fn gs_awards(p: &J) -> Option<sqlx::types::Json<Vec<&str>>> {
    let items: Vec<&str> = p
        .get("gameStats")
        .and_then(|g| g.get("awards"))
        .and_then(J::as_array)?
        .iter()
        .filter_map(J::as_str)
        .collect();
    (!items.is_empty()).then_some(sqlx::types::Json(items))
}

/// Hero really played, derived from the talents via `dim_talents`. Locale-independent and immune to the
/// ARAM shuffle (where attribute 4002 read by the parser can be one of the *offered* heroes, not the one
/// played — see Johanna's talents stored while `hero`="D.Va"). Majority vote: an ambiguous generic
/// talent cannot win over the hero's specific talents. `None` if no
/// talent is resolvable (player without talents, or empty/incomplete `dim_talents` reference data) →
/// the caller then keeps the parser's `hero`.
fn talent_hero(p: &J, lut: &HashMap<String, String>) -> Option<String> {
    let talents = p.get("talents").and_then(J::as_object)?;
    let mut tally: HashMap<&str, u32> = HashMap::new();
    for tid in talents.values().filter_map(J::as_str) {
        if let Some(h) = lut.get(tid) {
            *tally.entry(h.as_str()).or_default() += 1;
        }
    }
    tally
        .into_iter()
        .max_by(|(a, n), (b, m)| n.cmp(m).then_with(|| b.cmp(a)))
        .map(|(h, _)| h.to_string())
}

/// Canonical hero name from `EndOfGameTalentChoices`'s `internalHeroName` using the verified
/// `live/hero_units.json` table (91/91 bijection with `storm-stats/data/attr.json`'s
/// `heroAttribute`). Returns `None` when absent or unknown — never invents unverified mappings.
fn internal_hero(p: &J) -> Option<String> {
    let unit = p.get("internalHeroName").and_then(J::as_str)?;
    crate::live::state::lookup_hero_unit(unit).map(str::to_owned)
}

/// Toon → played hero, only for the players whose resolved hero differs from the parser's hero
/// (attribute 4002). `dim_talents` majority vote (`talent_hero`) is primary; when it returns
/// `None` (e.g. offline DB with empty `dim_talents`), falls back conservatively to
/// `internalHeroName` via `live::state::lookup_hero_unit`.
pub(crate) fn hero_corrections(
    players: &Map<String, J>,
    lut: &HashMap<String, String>,
) -> HashMap<String, String> {
    players
        .iter()
        .filter_map(|(toon, p)| {
            let played = talent_hero(p, lut).or_else(|| internal_hero(p))?;
            (p.get("hero").and_then(J::as_str) != Some(played.as_str()))
                .then(|| (toon.clone(), played))
        })
        .collect()
}

/// Rewrites the hero of each `victim`/`killers[]` copy of a takedowns array, by the player's
/// handle (never by hero name: two players can share the same parser hero).
/// The killer `player: "0"` ("Nexus Forces") is in no correction → intact.
fn fix_takedown_heroes(tds: Option<&mut J>, fix: &HashMap<String, String>) {
    let Some(tds) = tds.and_then(J::as_array_mut) else {
        return;
    };
    let mut fix_one = |who: &mut J| {
        let hero = who
            .get("player")
            .and_then(J::as_str)
            .and_then(|h| fix.get(h));
        if let (Some(hero), Some(obj)) = (hero, who.as_object_mut()) {
            obj.insert("hero".into(), J::from(hero.clone()));
        }
    };
    for td in tds {
        if let Some(v) = td.get_mut("victim") {
            fix_one(v);
            if let Some(kb) = v.get_mut("killedBy") {
                fix_one(kb);
            }
        }
        if let Some(ks) = td.get_mut("killers").and_then(J::as_array_mut) {
            ks.iter_mut().for_each(&mut fix_one);
        }
    }
}

/// Applies the hero corrections everywhere storm-stats copied the parser's hero:
/// `players[].hero` (original traced in `heroCorrectedFrom`), `players[].deaths`,
/// `players[].takedowns` (of **all** the players: an uncorrected player can have a corrected
/// killer) and `match.takedowns`. No correction → input unchanged.
pub(crate) fn apply_hero_corrections(
    match_: &mut Map<String, J>,
    players: &mut Map<String, J>,
    fix: &HashMap<String, String>,
) {
    if fix.is_empty() {
        return;
    }
    for (toon, p) in players.iter_mut() {
        let Some(obj) = p.as_object_mut() else {
            continue;
        };
        if let Some(h) = fix.get(toon) {
            let orig = obj.get("hero").cloned().unwrap_or(J::Null);
            obj.entry("heroCorrectedFrom").or_insert(orig);
            obj.insert("hero".into(), J::from(h.clone()));
        }
        fix_takedown_heroes(obj.get_mut("deaths"), fix);
        fix_takedown_heroes(obj.get_mut("takedowns"), fix);
    }
    fix_takedown_heroes(match_.get_mut("takedowns"), fix);
}

/// The whole talent → hero lookup, as seen by `tx` (activation writes it before repairing).
pub(crate) async fn reference_lut(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> Result<HashMap<String, String>, sqlx::Error> {
    Ok(sqlx::query_as::<_, (String, String)>(
        "SELECT tree_id, hero_id FROM dim_talents WHERE locale = 'enus' AND tree_id IS NOT NULL ORDER BY tree_id, hero_id",
    )
    .fetch_all(&mut **tx)
    .await?
    .into_iter()
    .collect())
}

struct CachedTalentLut {
    insights_gen: u64,
    dim_talents_count: i64,
    dim_talents_hash: i64,
    lut: Arc<HashMap<String, String>>,
}

/// Process-wide cache of the full `dim_talents` (`tree_id -> hero_id`) lookup (~600 rows).
/// Checked inside the caller's projection transaction (after `LOCK TABLE matches IN ROW EXCLUSIVE
/// MODE`) against `(insights::cache::generation(), count, xor_hash)` so reference activations
/// (including `repaired == 0` and in-place updates with unchanged row count) are never missed,
/// while avoiding per-match `ANY($1)` scans, sorting, and `HashMap` allocations.
#[derive(Default)]
pub struct TalentLutCache {
    inner: RwLock<Option<CachedTalentLut>>,
}

impl TalentLutCache {
    pub async fn invalidate(&self) {
        *self.inner.write().await = None;
    }

    pub(crate) async fn get_or_load(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ) -> Arc<HashMap<String, String>> {
        let insights_gen = crate::insights::cache::generation();
        let Ok((count, hash)) = sqlx::query_as::<_, (i64, i64)>(
            "SELECT count(*)::bigint,
                    COALESCE(bit_xor(hashtextextended(tree_id || E'\\x1f' || hero_id, 0)), 0)::bigint
             FROM dim_talents
             WHERE locale = 'enus' AND tree_id IS NOT NULL",
        )
        .fetch_one(&mut **tx)
        .await
        else {
            return Arc::new(HashMap::new());
        };
        {
            let guard = self.inner.read().await;
            if let Some(entry) = guard.as_ref() {
                if entry.insights_gen == insights_gen
                    && entry.dim_talents_count == count
                    && entry.dim_talents_hash == hash
                {
                    return Arc::clone(&entry.lut);
                }
            }
        }
        let lut = if count == 0 {
            Arc::new(HashMap::new())
        } else {
            match reference_lut(tx).await {
                Ok(map) => Arc::new(map),
                Err(_) => return Arc::new(HashMap::new()),
            }
        };
        *self.inner.write().await = Some(CachedTalentLut {
            insights_gen,
            dim_talents_count: count,
            dim_talents_hash: hash,
            lut: Arc::clone(&lut),
        });
        lut
    }
}

/// Talent → hero lookup restricted to the talents of `players`, for a projection. Best-effort, like
/// the projection itself: an empty or unreadable `dim_talents` gives an empty lookup.
pub(crate) async fn talent_lookup(
    conn: &mut sqlx::PgConnection,
    players: &Map<String, J>,
) -> HashMap<String, String> {
    let talent_ids: Vec<String> = players
        .values()
        .filter_map(|p| p.get("talents").and_then(J::as_object))
        .flat_map(|t| t.values().filter_map(J::as_str).map(str::to_owned))
        .collect();
    if talent_ids.is_empty() {
        return HashMap::new();
    }
    sqlx::query_as::<_, (String, String)>(
        "SELECT tree_id, hero_id FROM dim_talents WHERE locale = 'enus' AND tree_id = ANY($1) ORDER BY tree_id, hero_id",
    )
    .bind(&talent_ids)
    .fetch_all(conn)
    .await
    .unwrap_or_default()
    .into_iter()
    .collect()
}

/// Re-apply the same hero correction to stored projections without decoding replays or
/// replacing match IDs. The caller holds the projection writer fence and has written the new
/// lookup in this transaction. Keyset batches bound the working set, even for large archives.
pub(crate) async fn repair_reference_heroes(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> Result<usize, sqlx::Error> {
    let lut = reference_lut(tx).await?;
    if lut.is_empty() {
        return Ok(0);
    }
    let mut after = 0_i64;
    let mut repaired = 0;
    loop {
        let ids: Vec<i64> =
            sqlx::query_scalar("SELECT id FROM matches WHERE id > $1 ORDER BY id LIMIT 32")
                .bind(after)
                .fetch_all(&mut **tx)
                .await?;
        let Some(last) = ids.last() else {
            return Ok(repaired);
        };
        after = *last;
        let mut groups: HashMap<i64, Map<String, J>> = HashMap::new();
        for (id, toon, data) in sqlx::query_as::<_, (i64, String, J)>(
            "SELECT match_id, toon_handle, data FROM match_players WHERE match_id = ANY($1)",
        )
        .bind(&ids)
        .fetch_all(&mut **tx)
        .await?
        {
            groups.entry(id).or_default().insert(toon, data);
        }
        for (id, mut players) in groups {
            let corrections = hero_corrections(&players, &lut);
            if corrections.is_empty() {
                continue;
            }
            let sqlx::types::Json(mut match_data): sqlx::types::Json<Map<String, J>> =
                sqlx::query_scalar("SELECT data FROM matches WHERE id = $1")
                    .bind(id)
                    .fetch_one(&mut **tx)
                    .await?;
            apply_hero_corrections(&mut match_data, &mut players, &corrections);
            sqlx::query("UPDATE matches SET data = $2 WHERE id = $1")
                .bind(id)
                .bind(sqlx::types::Json(match_data))
                .execute(&mut **tx)
                .await?;
            for (toon, data) in players {
                sqlx::query("UPDATE match_players SET hero = $3, data = $4 WHERE match_id = $1 AND toon_handle = $2")
                    .bind(id).bind(toon).bind(data.get("hero").and_then(J::as_str)).bind(&data)
                    .execute(&mut **tx).await?;
            }
            repaired += 1;
        }
    }
}

/// `true` if the error is a deadlock (40P01) or a serialisation failure (40001) — transient,
/// hence retryable.
fn is_retryable(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(db) if matches!(db.code().as_deref(), Some("40P01") | Some("40001")))
}

/// Best-effort extraction of `replay.server.battlelobby` party memberships from a replay file.
/// Returns `None` if the archive or its `battlelobby` stream cannot be read, or if no structured
/// player party headers were found.
pub fn extract_replay_parties(path: &std::path::Path) -> Option<HashMap<String, Option<i64>>> {
    let replay = storm_replay::Replay::open(path).ok()?;
    let blob = replay.battlelobby_raw().ok()?;
    let parties = storm_lobby::extract_parties(&blob);
    (!parties.is_empty()).then_some(parties)
}

/// Resolves `(party_id, party_size)` per `toon_handle` by matching `match_players` rows (`name` +
/// integer `tag`) against the decoded `replay.server.battlelobby` party map.
///
/// - Confirmed solo (`Some(None)` in `parties`) → `(None, Some(1))`.
/// - Grouped player (`Some(Some(pid))`) on a known team → `(Some(pid), Some(teammate_count))`
///   where `teammate_count` counts players on the **same team** sharing `pid`.
/// - Unmatched player or empty/absent party map → `(None, None)`.
pub(crate) fn resolve_player_parties(
    players: &Map<String, J>,
    parties: &HashMap<String, Option<i64>>,
) -> HashMap<String, (Option<i64>, Option<i16>)> {
    if parties.is_empty() {
        return HashMap::new();
    }

    // Fallback index by account name only when unique in `parties` (handles rare cases where
    // `storm-stats` did not attach a numeric `tag` to a player).
    let mut unique_by_name: HashMap<&str, Option<Option<i64>>> = HashMap::new();
    for (bt, &pid) in parties {
        if let Some((name, _)) = bt.split_once('#') {
            unique_by_name
                .entry(name)
                .and_modify(|slot| *slot = None)
                .or_insert(Some(pid));
        }
    }

    let mut matched: HashMap<&str, Option<i64>> = HashMap::with_capacity(players.len());
    let mut group_counts: HashMap<(i64, i64), i16> = HashMap::new();

    for (toon, p) in players {
        let Some(name) = p.get("name").and_then(J::as_str) else {
            continue;
        };
        let found = p
            .get("tag")
            .and_then(J::as_i64)
            .and_then(|tag| parties.get(&format!("{name}#{tag}")).copied())
            .or_else(|| unique_by_name.get(name).copied().flatten());

        let Some(pid_opt) = found else {
            continue;
        };
        let pid_opt = pid_opt.filter(|&id| id != 0);
        matched.insert(toon.as_str(), pid_opt);

        if let (Some(team), Some(pid)) = (p.get("team").and_then(J::as_i64), pid_opt) {
            let count = group_counts.entry((team, pid)).or_insert(0);
            *count = count.saturating_add(1);
        }
    }

    let mut resolved = HashMap::with_capacity(matched.len());
    for (toon, p) in players {
        let Some(&pid_opt) = matched.get(toon.as_str()) else {
            continue;
        };
        let party_size = match (pid_opt, p.get("team").and_then(J::as_i64)) {
            (None, _) => Some(1),
            (Some(pid), Some(team)) => group_counts.get(&(team, pid)).copied(),
            (Some(_), None) => None,
        };
        resolved.insert(toon.clone(), (pid_opt, party_size));
    }
    resolved
}

/// Projects the match with retry on deadlock (concurrent backfill: several transactions
/// touch the same `players` / `matches` rows).
pub async fn project_match(
    db: &PgPool,
    fingerprint: &str,
    parser_version: i32,
    output: &storm_stats::Output,
) -> Result<i64, ProjectError> {
    project_match_with_parties(db, fingerprint, parser_version, output, None).await
}

/// Projects the match alongside optional decoded `replay.server.battlelobby` party memberships,
/// with retry on deadlock.
pub async fn project_match_with_parties(
    db: &PgPool,
    fingerprint: &str,
    parser_version: i32,
    output: &storm_stats::Output,
    parties: Option<&HashMap<String, Option<i64>>>,
) -> Result<i64, ProjectError> {
    project_match_with_parties_cached(db, fingerprint, parser_version, output, parties, None).await
}

/// Projects the match alongside optional party memberships and an optional shared
/// [`TalentLutCache`], with retry on deadlock.
pub async fn project_match_with_parties_cached(
    db: &PgPool,
    fingerprint: &str,
    parser_version: i32,
    output: &storm_stats::Output,
    parties: Option<&HashMap<String, Option<i64>>>,
    talent_lut_cache: Option<&TalentLutCache>,
) -> Result<i64, ProjectError> {
    let mut attempt = 0;
    loop {
        match project_once(
            db,
            fingerprint,
            parser_version,
            output,
            parties,
            talent_lut_cache,
        )
        .await
        {
            Err(ProjectError::Db(e)) if is_retryable(&e) && attempt < 4 => {
                attempt += 1;
                tokio::time::sleep(std::time::Duration::from_millis(20 * attempt)).await;
            }
            other => return other,
        }
    }
}

/// Fills the `match_messages` read table (migration 0025) for one match from its
/// `match.messages` array: chat only (`type` = 0), because a ping or a callout has no text to
/// search. `seq` is the index in the **whole** array (`WITH ORDINALITY` runs before the `WHERE`),
/// so a search result can link to the feed row the match page renders.
///
/// This is the one Rust definition of that projection; migration 0025 repeats it once, as the
/// backfill of the rows that already existed. `messages` that is absent or not an array indexes
/// nothing instead of failing, which is what `jsonb_array_elements` would do on its own.
pub async fn index_messages<'e, E>(ex: E, match_id: i64, messages: &J) -> Result<(), sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    let Some(arr) = messages.as_array() else {
        return Ok(());
    };

    fn json_i32(v: Option<&J>) -> Option<i32> {
        let v = v?;
        let n = v
            .as_f64()
            .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))?;
        (n.is_finite() && n >= f64::from(i32::MIN) && n <= f64::from(i32::MAX))
            .then(|| n.round() as i32)
    }

    fn json_f64(v: Option<&J>) -> Option<f64> {
        let v = v?;
        v.as_f64()
            .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
            .filter(|n| n.is_finite())
    }

    fn json_text(v: Option<&J>) -> Option<std::borrow::Cow<'_, str>> {
        match v? {
            J::Null => None,
            J::String(s) => Some(std::borrow::Cow::Borrowed(s.as_str())),
            other => Some(std::borrow::Cow::Owned(other.to_string())),
        }
    }

    let mut seqs: Vec<i32> = Vec::new();
    let mut toons: Vec<Option<std::borrow::Cow<'_, str>>> = Vec::new();
    let mut teams: Vec<Option<i32>> = Vec::new();
    let mut recipients: Vec<Option<i32>> = Vec::new();
    let mut loops: Vec<Option<i32>> = Vec::new();
    let mut times: Vec<Option<f64>> = Vec::new();
    let mut texts: Vec<std::borrow::Cow<'_, str>> = Vec::new();

    for (ord, msg) in arr.iter().enumerate() {
        let Some(obj) = msg.as_object() else {
            continue;
        };
        if json_i32(obj.get("type")) != Some(0) {
            continue;
        }
        let Some(text) = json_text(obj.get("text")) else {
            continue;
        };
        let Ok(seq) = i32::try_from(ord) else {
            continue;
        };
        seqs.push(seq);
        toons.push(json_text(obj.get("player")));
        teams.push(json_i32(obj.get("team")));
        recipients.push(json_i32(obj.get("recipient")));
        loops.push(json_i32(obj.get("loop")));
        times.push(json_f64(obj.get("time")));
        texts.push(text);
    }

    if seqs.is_empty() {
        return Ok(());
    }

    let toons_ref: Vec<Option<&str>> = toons.iter().map(|t| t.as_deref()).collect();
    let texts_ref: Vec<&str> = texts.iter().map(std::borrow::Cow::as_ref).collect();

    sqlx::query(
        "INSERT INTO match_messages (match_id, seq, toon_handle, team, recipient, loop, time_s, text)
         SELECT $1, t.seq, t.toon_handle, t.team, t.recipient, t.loop, t.time_s, t.text
         FROM UNNEST($2::int[], $3::text[], $4::int[], $5::int[], $6::int[], $7::float8[], $8::text[])
              AS t(seq, toon_handle, team, recipient, loop, time_s, text)",
    )
    .bind(match_id)
    .bind(&seqs)
    .bind(&toons_ref)
    .bind(&teams)
    .bind(&recipients)
    .bind(&loops)
    .bind(&times)
    .bind(&texts_ref)
    .execute(ex)
    .await
    .map(|_| ())
}

/// Inserts/replaces the match and its players (one attempt). Returns the match id.
async fn project_once(
    db: &PgPool,
    fingerprint: &str,
    parser_version: i32,
    output: &storm_stats::Output,
    parties: Option<&HashMap<String, Option<i64>>>,
    talent_lut_cache: Option<&TalentLutCache>,
) -> Result<i64, ProjectError> {
    let m = output.match_.as_ref().ok_or(ProjectError::Empty)?;
    let players = output.players.as_ref().ok_or(ProjectError::Empty)?;

    let build = m
        .get("version")
        .and_then(|v| v.get("m_build"))
        .and_then(J::as_i64)
        .map(|v| v as i32);
    let mode = i(m, "mode").map(|v| v as i32);
    let map = m.get("map").and_then(J::as_str);
    let duration_loops = i(m, "loopLength").map(|v| v as i32);
    let length = m.get("length").and_then(J::as_f64);
    let played_at: Option<DateTime<Utc>> = m
        .get("date")
        .and_then(J::as_str)
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&Utc));
    let winner = i(m, "winner").map(|v| v as i32);
    let first_pick_win = m.get("firstPickWin").and_then(J::as_bool);
    let first_objective = i(m, "firstObjective").map(|v| v as i32);
    let first_fort = i(m, "firstFort").map(|v| v as i32);
    let first_keep = i(m, "firstKeep").map(|v| v as i32);

    let mut tx = db.begin().await?;
    // Serialise concurrent projections for the same fingerprint so two overlapping uploads
    // cannot both miss `old_id` and collide on `matches_fingerprint_key` (23505).
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(fingerprint)
        .execute(&mut *tx)
        .await?;
    // Lock the old match against new override rows, then take its override before the
    // cascade. Deleting the override returns its latest value, including a NULL target.
    let old_id: Option<i64> =
        sqlx::query_scalar("SELECT id FROM matches WHERE fingerprint = $1 FOR UPDATE")
            .bind(fingerprint)
            .fetch_optional(&mut *tx)
            .await?;
    let assignment: Option<Option<i64>> = if let Some(old_id) = old_id {
        let assignment = sqlx::query_scalar(
            "DELETE FROM match_session_overrides WHERE match_id = $1 RETURNING manual_session_id",
        )
        .bind(old_id)
        .fetch_optional(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM matches WHERE id = $1")
            .bind(old_id)
            .execute(&mut *tx)
            .await?;
        assignment
    } else {
        None
    };

    // Acquire `ROW EXCLUSIVE` on `matches` before reading `dim_talents` so concurrent reference
    // activation (`LOCK TABLE matches IN SHARE ROW EXCLUSIVE MODE` in `refdata/standalone.rs`)
    // cannot commit and run `repair_reference_heroes` before a newly inserted match is visible.
    sqlx::query("LOCK TABLE matches IN ROW EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await?;

    // Hero correction (see talent_hero): we resolve the played hero via dim_talents for all the
    // talents of the match in one query, BEFORE writing `matches.data` (which carries `takedowns`).
    // Best-effort — empty reference data → empty LUT → we keep the parser's hero.
    // Only clone `match_` and `players` when a correction actually needs to be applied.
    let corrections = match talent_lut_cache {
        Some(cache) => {
            let lut = cache.get_or_load(&mut tx).await;
            hero_corrections(players, &lut)
        }
        None => {
            let talent_lut = talent_lookup(&mut tx, players).await;
            hero_corrections(players, &talent_lut)
        }
    };
    let owned_corrected = if corrections.is_empty() {
        None
    } else {
        let mut match_obj = m.clone();
        let mut players_obj = players.clone();
        apply_hero_corrections(&mut match_obj, &mut players_obj, &corrections);
        Some((match_obj, players_obj))
    };
    let (match_ref, players_ref) = match owned_corrected.as_ref() {
        Some((mo, po)) => (mo, po),
        None => (m, players),
    };

    let match_id: i64 = sqlx::query_scalar(
        "INSERT INTO matches (fingerprint, build, mode, map, duration_loops, length, played_at,
            winner, first_pick_win, first_objective, first_fort, first_keep, parser_version, data)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14) RETURNING id",
    )
    .bind(fingerprint)
    .bind(build)
    .bind(mode)
    .bind(map)
    .bind(duration_loops)
    .bind(length)
    .bind(played_at)
    .bind(winner)
    .bind(first_pick_win)
    .bind(first_objective)
    .bind(first_fort)
    .bind(first_keep)
    .bind(parser_version)
    .bind(sqlx::types::Json(match_ref))
    .fetch_one(&mut *tx)
    .await?;

    if let Some(target) = assignment {
        sqlx::query(
            "INSERT INTO match_session_overrides (match_id, manual_session_id) VALUES ($1, $2)",
        )
        .bind(match_id)
        .bind(target)
        .execute(&mut *tx)
        .await?;
    }

    let resolved_parties = parties
        .map(|map| resolve_player_parties(players_ref, map))
        .unwrap_or_default();

    let n_players = players_ref.len();
    if n_players > 0 {
        let mut p_toons: Vec<&str> = Vec::with_capacity(n_players);
        let mut p_names: Vec<Option<&str>> = Vec::with_capacity(n_players);
        let mut p_heroes: Vec<Option<&str>> = Vec::with_capacity(n_players);
        let mut p_teams: Vec<Option<i32>> = Vec::with_capacity(n_players);
        let mut p_wins: Vec<Option<bool>> = Vec::with_capacity(n_players);
        let mut p_hero_levels: Vec<Option<i32>> = Vec::with_capacity(n_players);
        let mut p_kills: Vec<Option<i32>> = Vec::with_capacity(n_players);
        let mut p_takedowns: Vec<Option<i32>> = Vec::with_capacity(n_players);
        let mut p_deaths: Vec<Option<i32>> = Vec::with_capacity(n_players);
        let mut p_hero_damage: Vec<Option<i64>> = Vec::with_capacity(n_players);
        let mut p_healing: Vec<Option<i64>> = Vec::with_capacity(n_players);
        let mut p_experience: Vec<Option<i64>> = Vec::with_capacity(n_players);
        let mut p_data: Vec<sqlx::types::Json<&J>> = Vec::with_capacity(n_players);
        let mut p_hotkeys: Vec<Option<&str>> = Vec::with_capacity(n_players);
        let mut p_apms: Vec<Option<f64>> = Vec::with_capacity(n_players);
        let mut p_party_ids: Vec<Option<i64>> = Vec::with_capacity(n_players);
        let mut p_party_sizes: Vec<Option<i16>> = Vec::with_capacity(n_players);
        let mut p_assists: Vec<Option<f64>> = Vec::with_capacity(n_players);
        let mut p_siege_damage: Vec<Option<f64>> = Vec::with_capacity(n_players);
        let mut p_self_healing: Vec<Option<f64>> = Vec::with_capacity(n_players);
        let mut p_damage_taken: Vec<Option<f64>> = Vec::with_capacity(n_players);
        let mut p_merc_captures: Vec<Option<f64>> = Vec::with_capacity(n_players);
        let mut p_cc_time: Vec<Option<f64>> = Vec::with_capacity(n_players);
        let mut p_protection_given: Vec<Option<f64>> = Vec::with_capacity(n_players);
        let mut p_first_awards: Vec<Option<&str>> = Vec::with_capacity(n_players);
        let mut p_awards: Vec<Option<sqlx::types::Json<Vec<&str>>>> = Vec::with_capacity(n_players);

        for (toon, p) in players_ref {
            let (party_id, party_size) =
                resolved_parties.get(toon).copied().unwrap_or((None, None));
            p_toons.push(toon.as_str());
            p_names.push(p.get("name").and_then(J::as_str));
            p_heroes.push(p.get("hero").and_then(J::as_str));
            p_teams.push(p.get("team").and_then(J::as_i64).map(|v| v as i32));
            p_wins.push(p.get("win").and_then(J::as_bool));
            p_hero_levels.push(p.get("heroLevel").and_then(J::as_i64).map(|v| v as i32));
            p_kills.push(gs_i(p, "SoloKill").map(|v| v as i32));
            p_takedowns.push(gs_i(p, "Takedowns").map(|v| v as i32));
            p_deaths.push(gs_i(p, "Deaths").map(|v| v as i32));
            p_hero_damage.push(gs_i(p, "HeroDamage"));
            p_healing.push(gs_i(p, "Healing"));
            p_experience.push(gs_i(p, "ExperienceContribution"));
            p_data.push(sqlx::types::Json(p));
            p_hotkeys.push(output.hotkey_profiles.get(toon).map(String::as_str));
            p_apms.push(output.actions.get(toon).and_then(|n| apm(*n, length)));
            p_party_ids.push(party_id);
            p_party_sizes.push(party_size);
            p_assists.push(gs_f(p, "Assists"));
            p_siege_damage.push(gs_f(p, "SiegeDamage"));
            p_self_healing.push(gs_f(p, "SelfHealing"));
            p_damage_taken.push(gs_f(p, "DamageTaken"));
            p_merc_captures.push(gs_f(p, "MercCampCaptures"));
            p_cc_time.push(gs_f(p, "TimeCCdEnemyHeroes"));
            p_protection_given.push(gs_f(p, "ProtectionGivenToAllies"));
            p_first_awards.push(gs_first_award(p));
            p_awards.push(gs_awards(p));
        }

        sqlx::query(
            "INSERT INTO match_players (match_id, toon_handle, name, hero, team, win, hero_level,
                kills, takedowns, deaths, hero_damage, healing, experience, data, hotkey_profile, apm,
                party_id, party_size, assists, siege_damage, self_healing, damage_taken,
                merc_captures, cc_time, protection_given, first_award, awards)
             SELECT $1, t.toon_handle, t.name, t.hero, t.team, t.win, t.hero_level,
                    t.kills, t.takedowns, t.deaths, t.hero_damage, t.healing, t.experience,
                    t.data, t.hotkey_profile, t.apm, t.party_id, t.party_size,
                    t.assists, t.siege_damage, t.self_healing, t.damage_taken,
                    t.merc_captures, t.cc_time, t.protection_given, t.first_award,
                    CASE WHEN t.awards IS NOT NULL AND jsonb_typeof(t.awards) = 'array'
                         THEN ARRAY(SELECT jsonb_array_elements_text(t.awards))
                    END
             FROM UNNEST($2::text[], $3::text[], $4::text[], $5::int[], $6::bool[], $7::int[],
                         $8::int[], $9::int[], $10::int[], $11::bigint[], $12::bigint[], $13::bigint[],
                         $14::jsonb[], $15::text[], $16::float8[], $17::bigint[], $18::smallint[],
                         $19::float8[], $20::float8[], $21::float8[], $22::float8[],
                         $23::float8[], $24::float8[], $25::float8[], $26::text[], $27::jsonb[])
                  AS t(toon_handle, name, hero, team, win, hero_level,
                       kills, takedowns, deaths, hero_damage, healing, experience,
                       data, hotkey_profile, apm, party_id, party_size,
                       assists, siege_damage, self_healing, damage_taken,
                       merc_captures, cc_time, protection_given, first_award, awards)",
        )
        .bind(match_id)
        .bind(&p_toons)
        .bind(&p_names)
        .bind(&p_heroes)
        .bind(&p_teams)
        .bind(&p_wins)
        .bind(&p_hero_levels)
        .bind(&p_kills)
        .bind(&p_takedowns)
        .bind(&p_deaths)
        .bind(&p_hero_damage)
        .bind(&p_healing)
        .bind(&p_experience)
        .bind(&p_data)
        .bind(&p_hotkeys)
        .bind(&p_apms)
        .bind(&p_party_ids)
        .bind(&p_party_sizes)
        .bind(&p_assists)
        .bind(&p_siege_damage)
        .bind(&p_self_healing)
        .bind(&p_damage_taken)
        .bind(&p_merc_captures)
        .bind(&p_cc_time)
        .bind(&p_protection_given)
        .bind(&p_first_awards)
        .bind(&p_awards)
        .execute(&mut *tx)
        .await?;
    }

    // No deletion first: the `DELETE FROM matches` above already cascaded the previous rows away,
    // which is what keeps a re-process idempotent.
    index_messages(
        &mut *tx,
        match_id,
        match_ref.get("messages").unwrap_or(&J::Null),
    )
    .await?;

    tx.commit().await?;

    // rank readings attached to the fingerprint: find their game again after a re-process (best-effort)
    if let Err(e) = crate::rank::attach_by_fingerprint(db, fingerprint, match_id).await {
        tracing::error!("rank attach (empreinte): {e}");
    }

    // Player reference data (denormalised aggregate, derivable from match_players): UPSERT OUTSIDE the
    // match transaction, in a single autocommit statement ordered by `toon_handle` (deadlock-free).
    // All the games share players (the archive owner is in all of them); keeping this UPSERT in the
    // match transaction would serialise the whole backfill on those rows. Best-effort: a failure here
    // does not undo the already projected match.
    let mut roster: Vec<(&str, &str)> = players_ref
        .iter()
        .filter_map(|(toon, p)| {
            p.get("name")
                .and_then(J::as_str)
                .map(|n| (toon.as_str(), n))
        })
        .collect();
    if !roster.is_empty() {
        roster.sort_unstable_by(|a, b| a.0.cmp(b.0));
        let r_toons: Vec<&str> = roster.iter().map(|(t, _)| *t).collect();
        let r_names: Vec<&str> = roster.iter().map(|(_, n)| *n).collect();
        if let Err(e) = sqlx::query(
            "INSERT INTO players (toon_handle, last_name, names, updated_at)
             SELECT t.toon_handle, t.last_name, jsonb_build_array(t.last_name), now()
             FROM UNNEST($1::text[], $2::text[]) AS t(toon_handle, last_name)
             ORDER BY t.toon_handle
             ON CONFLICT (toon_handle) DO UPDATE SET
                last_name = EXCLUDED.last_name,
                names = CASE WHEN players.names ? EXCLUDED.last_name THEN players.names
                             ELSE players.names || jsonb_build_array(EXCLUDED.last_name) END,
                updated_at = now()",
        )
        .bind(&r_toons)
        .bind(&r_names)
        .execute(db)
        .await
        {
            tracing::warn!("player reference data: batch upsert failed: {e}");
        }
    }

    Ok(match_id)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use sqlx::postgres::PgPoolOptions;
    use std::path::PathBuf;

    #[test]
    fn apm_est_le_nombre_de_commandes_par_minute() {
        assert_eq!(apm(600, Some(300.0)), Some(120.0));
        assert_eq!(apm(0, Some(300.0)), Some(0.0));
    }

    #[test]
    fn apm_absent_si_duree_inconnue_ou_nulle() {
        assert_eq!(apm(600, None), None);
        assert_eq!(apm(600, Some(0.0)), None);
        assert_eq!(apm(600, Some(-5.0)), None);
    }

    #[test]
    fn talent_hero_vote_majoritaire() {
        let lut: HashMap<String, String> = [
            ("CrusaderPassiveDivineFortress", "Johanna"),
            ("CrusaderBlessedHammer", "Johanna"),
            ("GenericMountTalent", "Autre"), // ambiguous (shared) talent → minority
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();

        // 2 Johanna talents + 1 ambiguous → Johanna wins (immune to the ARAM shuffle).
        let p = serde_json::json!({"talents": {
            "Tier1Choice": "CrusaderPassiveDivineFortress",
            "Tier2Choice": "GenericMountTalent",
            "Tier3Choice": "CrusaderBlessedHammer",
        }});
        assert_eq!(talent_hero(&p, &lut).as_deref(), Some("Johanna"));

        // no resolvable talent → None (the caller keeps the parser's hero).
        let p2 = serde_json::json!({"talents": {"Tier1Choice": "Inconnu"}});
        assert_eq!(talent_hero(&p2, &lut), None);
        // no talents at all → None.
        assert_eq!(talent_hero(&serde_json::json!({}), &lut), None);
    }

    /// Regression (ARAM Braxis Outpost, build 98348): `players[].hero` was corrected but the
    /// copies of the hero in the deaths kept the parser hero (Kel'Thuzad shown as "Kharazim").
    #[test]
    fn corrections_propagees_aux_morts_et_takedowns() {
        use serde_json::json;
        // A and B have the SAME parser hero (Stukov) but play Arthas / Rehgar; C is correct.
        let td_a_dies = json!({"victim": {"player": "A", "hero": "Stukov", "killedBy": {"player": "B", "hero": "Stukov"}},
            "killers": [{"player": "C", "hero": "Zagara"}, {"player": "B", "hero": "Stukov"}]});
        let td_c_dies = json!({"victim": {"player": "C", "hero": "Zagara", "killedBy": {"player": "A", "hero": "Stukov"}},
            "killers": [{"player": "A", "hero": "Stukov"}]});
        let td_creep = json!({"victim": {"player": "B", "hero": "Stukov", "killedBy": {"player": "0", "hero": "Nexus Forces"}},
            "killers": [{"player": "0", "hero": "Nexus Forces"}]});
        let mut players: Map<String, J> = serde_json::from_value(json!({
            "A": {"hero": "Stukov", "talents": {"T1": "ArthasT"},
                  "deaths": [td_a_dies], "takedowns": [td_c_dies]},
            "B": {"hero": "Stukov", "talents": {"T1": "RehgarT"},
                  "deaths": [td_creep], "takedowns": [td_a_dies]},
            "C": {"hero": "Zagara", "talents": {"T1": "ZagaraT"},
                  "deaths": [td_c_dies], "takedowns": [td_a_dies]},
        }))
        .unwrap();
        let mut match_: Map<String, J> =
            serde_json::from_value(json!({"takedowns": [td_a_dies, td_c_dies, td_creep]})).unwrap();

        // empty reference data → no correction → input strictly unchanged
        let empty = hero_corrections(&players, &HashMap::new());
        assert!(empty.is_empty());
        let (p0, m0) = (players.clone(), match_.clone());
        apply_hero_corrections(&mut match_, &mut players, &empty);
        assert_eq!((&players, &match_), (&p0, &m0));

        let lut: HashMap<String, String> = [
            ("ArthasT", "Arthas"),
            ("RehgarT", "Rehgar"),
            ("ZagaraT", "Zagara"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let fix = hero_corrections(&players, &lut);
        assert_eq!(fix.len(), 2, "C is already correct: {fix:?}");
        apply_hero_corrections(&mut match_, &mut players, &fix);

        assert_eq!(players["A"]["hero"], "Arthas");
        assert_eq!(players["A"]["heroCorrectedFrom"], "Stukov");
        assert!(players["C"].get("heroCorrectedFrom").is_none());
        // victim corrected, killers and killedBy corrected by handle (A ≠ B despite the same parser hero)
        assert_eq!(players["A"]["deaths"][0]["victim"]["hero"], "Arthas");
        assert_eq!(
            players["A"]["deaths"][0]["victim"]["killedBy"]["hero"],
            "Rehgar"
        );
        assert_eq!(players["A"]["deaths"][0]["killers"][1]["hero"], "Rehgar");
        // uncorrected player (C): their copies still see the corrected killer
        assert_eq!(players["C"]["deaths"][0]["victim"]["hero"], "Zagara");
        assert_eq!(
            players["C"]["deaths"][0]["victim"]["killedBy"]["hero"],
            "Arthas"
        );
        assert_eq!(players["C"]["deaths"][0]["killers"][0]["hero"], "Arthas");
        assert_eq!(players["C"]["takedowns"][0]["victim"]["hero"], "Arthas");
        assert_eq!(
            players["C"]["takedowns"][0]["victim"]["killedBy"]["hero"],
            "Rehgar"
        );
        // « Nexus Forces » intact
        assert_eq!(
            players["B"]["deaths"][0]["killers"][0]["hero"],
            "Nexus Forces"
        );
        assert_eq!(
            players["B"]["deaths"][0]["victim"]["killedBy"]["hero"],
            "Nexus Forces"
        );
        assert_eq!(players["B"]["deaths"][0]["victim"]["hero"], "Rehgar");
        // match.takedowns too
        assert_eq!(match_["takedowns"][0]["victim"]["hero"], "Arthas");
        assert_eq!(
            match_["takedowns"][0]["victim"]["killedBy"]["hero"],
            "Rehgar"
        );
        assert_eq!(match_["takedowns"][1]["killers"][0]["hero"], "Arthas");
        assert_eq!(match_["takedowns"][2]["victim"]["hero"], "Rehgar");
        assert_eq!(
            match_["takedowns"][2]["victim"]["killedBy"]["hero"],
            "Nexus Forces"
        );
    }

    /// Integration test: projects a replay and checks idempotence. Skipped if DATABASE_URL is
    /// missing (CI without a DB) — run with the dev Docker Postgres.
    #[tokio::test]
    async fn projette_et_reste_idempotent() {
        let Ok(url) = std::env::var("DATABASE_URL") else {
            eprintln!("DATABASE_URL missing → projection test skipped");
            return;
        };
        let db = PgPoolOptions::new().connect(&url).await.expect("connexion");
        sqlx::migrate!("./migrations")
            .run(&db)
            .await
            .expect("migrations");

        // a replay of storm-replay's mini-corpus (committed)
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../storm-replay/tests/data");
        let replay = std::fs::read_dir(&dir)
            .expect("tests/data")
            .filter_map(|e| e.ok().map(|e| e.path()))
            .find(|p| p.extension().is_some_and(|x| x == "StormReplay"))
            .expect("at least one replay");

        let out = storm_stats::process_replay(&replay, "test.StormReplay");
        assert_eq!(out.status, 1, "test replay not parsed");
        let parties = extract_replay_parties(&replay).expect("parties extracted from fixture");

        let fp = "test-projection-fingerprint";
        sqlx::query("DELETE FROM matches WHERE fingerprint = $1")
            .bind(fp)
            .execute(&db)
            .await
            .unwrap();

        let id1 = project_match_with_parties(&db, fp, 1, &out, Some(&parties))
            .await
            .expect("projection 1");
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM match_players WHERE match_id = $1")
            .bind(id1)
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(n, 10, "expected 10 players");
        let with_party_size: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM match_players WHERE match_id = $1 AND party_size BETWEEN 1 AND 5",
        )
        .bind(id1)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(
            with_party_size, 10,
            "party_size projected for all 10 players"
        );
        let with_profile: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM match_players WHERE match_id = $1 AND hotkey_profile IS NOT NULL",
        )
        .bind(id1)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(
            with_profile,
            i64::try_from(out.hotkey_profiles.len()).unwrap(),
            "hotkey profiles projected"
        );
        assert!(with_profile > 0);
        let with_apm: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM match_players WHERE match_id = $1 AND apm > 0",
        )
        .bind(id1)
        .fetch_one(&db)
        .await
        .unwrap();
        assert_eq!(
            with_apm,
            i64::try_from(out.actions.len()).unwrap(),
            "APM projected for each counted player"
        );
        assert!(with_apm > 0);

        // re-projection (re-process): replaces, no duplicate
        let id2 = project_match_with_parties(&db, fp, 1, &out, Some(&parties))
            .await
            .expect("projection 2");
        let matches: i64 =
            sqlx::query_scalar("SELECT count(*) FROM matches WHERE fingerprint = $1")
                .bind(fp)
                .fetch_one(&db)
                .await
                .unwrap();
        assert_eq!(matches, 1, "re-process created a duplicate");
        assert_ne!(id1, id2, "the id should change after delete+insert");
        let n2: i64 = sqlx::query_scalar("SELECT count(*) FROM match_players WHERE match_id = $1")
            .bind(id2)
            .fetch_one(&db)
            .await
            .unwrap();
        assert_eq!(n2, 10);

        sqlx::query("DELETE FROM matches WHERE fingerprint = $1")
            .bind(fp)
            .execute(&db)
            .await
            .unwrap();
    }

    #[test]
    fn resolve_player_parties_counts_teammates_per_team_and_handles_solos() {
        let players: Map<String, J> = serde_json::from_value(serde_json::json!({
            "T0": {"name": "Solo", "tag": 1111, "team": 0},
            "T1": {"name": "DuoA", "tag": 2222, "team": 0},
            "T2": {"name": "DuoB", "tag": 3333, "team": 0},
            "T3": {"name": "CrossTeam", "tag": 4444, "team": 1},
            "T4": {"name": "NoTag", "team": 1},
            "T5": {"name": "Unknown", "tag": 6666, "team": 1},
        }))
        .unwrap();
        let parties: HashMap<String, Option<i64>> = [
            ("Solo#1111".into(), None),
            ("DuoA#2222".into(), Some(42)),
            ("DuoB#3333".into(), Some(42)),
            ("CrossTeam#4444".into(), Some(42)),
            ("NoTag#5555".into(), None),
        ]
        .into_iter()
        .collect();

        let res = resolve_player_parties(&players, &parties);
        assert_eq!(res.get("T0"), Some(&(None, Some(1))));
        assert_eq!(res.get("T1"), Some(&(Some(42), Some(2))));
        assert_eq!(res.get("T2"), Some(&(Some(42), Some(2))));
        // Same party_id on the opposite team is counted strictly within team 1.
        assert_eq!(res.get("T3"), Some(&(Some(42), Some(1))));
        // Unique-name fallback when `tag` is missing.
        assert_eq!(res.get("T4"), Some(&(None, Some(1))));
        // Absent from lobby map → omitted (NULL in DB).
        assert_eq!(res.get("T5"), None);
    }

    #[test]
    fn extract_and_resolve_parties_on_all_three_committed_fixtures() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../storm-replay/tests/data");
        let cases = [
            (
                "2024-10-07 22.29.55 Industrial District.StormReplay",
                vec![2_i16, 2, 2, 2, 3, 3, 3, 3, 3, 3],
            ),
            (
                "2026-05-27 22.37.45 Industrial District.StormReplay",
                vec![1_i16, 4, 4, 4, 4, 5, 5, 5, 5, 5],
            ),
            (
                "2026-06-09 20.35.02 Industrial District.StormReplay",
                vec![1_i16, 1, 1, 1, 2, 2, 4, 4, 4, 4],
            ),
        ];
        for (file, expected_sorted_sizes) in cases {
            let path = dir.join(file);
            let out = storm_stats::process_replay(&path, file);
            assert_eq!(out.status, 1, "{file}");
            let parties = extract_replay_parties(&path).expect(file);
            let resolved = resolve_player_parties(out.players.as_ref().unwrap(), &parties);
            assert_eq!(resolved.len(), 10, "{file}: all 10 players matched");
            let mut sizes: Vec<i16> = resolved.values().map(|(_, s)| s.unwrap()).collect();
            sizes.sort_unstable();
            assert_eq!(sizes, expected_sorted_sizes, "{file}");
        }
    }

    #[test]
    fn aram_internal_hero_fallback_corrects_industrial_district_without_dim_talents() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../storm-replay/tests/data");
        let file = "2024-10-07 22.29.55 Industrial District.StormReplay";
        let out = storm_stats::process_replay(&dir.join(file), file);
        assert_eq!(out.status, 1, "{file}");
        let players = out.players.as_ref().unwrap();
        let empty_lut = HashMap::new();

        // Every player in this ARAM replay has a verified internalHeroName in hero_units.json.
        for (toon, p) in players {
            let unit = p.get("internalHeroName").and_then(J::as_str).unwrap();
            assert!(
                crate::live::state::lookup_hero_unit(unit).is_some(),
                "{toon}: unmapped internalHeroName {unit}"
            );
        }

        let fix = hero_corrections(players, &empty_lut);
        assert!(!fix.is_empty(), "expected ARAM shuffle corrections");

        let pairs: Vec<(&str, &str)> = fix
            .iter()
            .map(|(toon, new_hero)| (players[toon]["hero"].as_str().unwrap(), new_hero.as_str()))
            .collect();
        assert!(
            pairs.contains(&("Valeera", "Kael'thas")),
            "expected Valeera → Kael'thas in {pairs:?}"
        );
        assert!(
            pairs.contains(&("Xul", "Lt. Morales")),
            "expected Xul → Lt. Morales in {pairs:?}"
        );
        assert!(
            pairs.contains(&("Medivh", "Cassia")),
            "expected Medivh → Cassia in {pairs:?}"
        );
        assert!(
            pairs.contains(&("Muradin", "Li-Ming")),
            "expected Muradin → Li-Ming in {pairs:?}"
        );
        assert!(
            pairs.contains(&("Muradin", "Tychus")),
            "expected Muradin → Tychus in {pairs:?}"
        );

        let mut match_obj = out.match_.clone().unwrap();
        let mut players_obj = players.clone();
        apply_hero_corrections(&mut match_obj, &mut players_obj, &fix);
        for (toon, new_hero) in &fix {
            assert_eq!(players_obj[toon]["hero"].as_str(), Some(new_hero.as_str()));
            assert_eq!(
                players_obj[toon]["heroCorrectedFrom"],
                players[toon]["hero"]
            );
        }
    }

    #[test]
    fn internal_hero_fallback_keeps_talent_primary_and_ignores_matching_or_unknown() {
        let players: Map<String, J> = serde_json::from_value(serde_json::json!({
            // Non-ARAM: hero matches internalHeroName → no correction.
            "match": {
                "hero": "Valla",
                "internalHeroName": "HeroDemonHunter",
                "talents": {"Tier1Choice": "DemonHunterVampiricAssault"}
            },
            // Unknown internalHeroName → never invents a stripped name.
            "unknown": {
                "hero": "Valeera",
                "internalHeroName": "HeroUnknownFutureHero",
                "talents": {}
            },
            // dim_talents majority vote overrides internalHeroName as primary.
            "override": {
                "hero": "Valeera",
                "internalHeroName": "HeroKaelthas",
                "talents": {"Tier1Choice": "ArthasTalent"}
            }
        }))
        .unwrap();

        let empty_lut = HashMap::new();
        let offline = hero_corrections(&players, &empty_lut);
        assert!(!offline.contains_key("match"));
        assert!(!offline.contains_key("unknown"));
        assert_eq!(
            offline.get("override").map(String::as_str),
            Some("Kael'thas")
        );

        let lut: HashMap<String, String> = [("ArthasTalent".to_string(), "Arthas".to_string())]
            .into_iter()
            .collect();
        let online = hero_corrections(&players, &lut);
        assert!(!online.contains_key("match"));
        assert!(!online.contains_key("unknown"));
        assert_eq!(online.get("override").map(String::as_str), Some("Arthas"));
    }

    #[test]
    fn internal_hero_units_cover_all_committed_replays() {
        let roots = [
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../storm-replay/tests/data"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../storm-stats/tests/data"),
        ];
        for root in roots {
            for entry in std::fs::read_dir(&root).unwrap().flatten() {
                let path = entry.path();
                if path.extension().is_none_or(|e| e != "StormReplay") {
                    continue;
                }
                let name = path.file_name().unwrap().to_string_lossy();
                let out = storm_stats::process_replay(&path, &name);
                assert_eq!(out.status, 1, "{name}");
                for (toon, p) in out.players.as_ref().unwrap() {
                    if let Some(unit) = p.get("internalHeroName").and_then(J::as_str) {
                        assert!(
                            crate::live::state::lookup_hero_unit(unit).is_some(),
                            "{name} ({toon}): unmapped internalHeroName {unit}"
                        );
                    }
                }
            }
        }
    }
}
