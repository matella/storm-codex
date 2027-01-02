//! Analytics REST endpoints and pure aggregation/scoring helpers:
//! 1. Per-tier talent analytics & interactive conditional talent builder (`/api/hero/{hero}/talents`, `/api/players/{toon}/talents`)
//! 2. Hero-vs-hero matchups (`/api/hero/{hero}/matchups`), 5-role team compositions (`/api/compositions`), and `/api/synergies` extensions
//! 3. Deeper player profile analytics (`/api/players/{toon}/deep`)
//! 4. Map death heatmaps (`/api/maps/{map}/deaths`) and match XP/vitals enrichment (`extract_match_extras`)
//! 5. Draft meta analytics (`/api/draft-meta`)
//! 6. Storm League rank history (`/api/rank/history`) and deterministic 0–100 local performance scores (`performance_scores_for_match`, `compute_score`)

use crate::{standalone::operator_toons, AppState};
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Datelike, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as J};
use sqlx::PgPool;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::RwLock;

type Resp = Result<Json<J>, (StatusCode, Json<J>)>;

/// Canonical HotS talent tier levels in display order.
pub const TALENT_TIERS: [i32; 7] = [1, 4, 7, 10, 13, 16, 20];

/// Storm-stats `PlayerDeath` coordinates are fixed-point (tiles × 4096).
const DEATH_FIXED_POINT: f64 = 4096.0;

/// Caps for `GET /api/maps/{map}/deaths` to keep responses well within the 100 ms API budget.
const MAX_DEATH_MATCHES: i64 = 250;
const MAX_DEATH_POINTS: usize = 4_000;
/// Above this point count, `GET /api/maps/{map}/deaths` clusters nearby deaths into spatial grid
/// cells so low-end browsers never have to lay out thousands of overlapping SVG `<circle>` nodes.
const DEATH_BUCKET_THRESHOLD: usize = 400;
/// Upper bound on emitted spatial buckets; cell size starts at `0.5` tiles and doubles only when
/// deaths are unusually scattered across the entire map.
const MAX_BUCKETED_DEATH_POINTS: usize = 800;
const DEATH_BUCKET_BASE_CELL: f64 = 0.5;

/// Bounded entry cap for [`ResponseCache`] (keeps memory overhead ~2–5 MiB worst case).
const ANALYTICS_CACHE_CAPACITY: usize = 128;
/// Maximum byte length of a [`ResponseCache`] key; absurdly long keys (e.g. adversarial `?t1=`
/// or `?hero=` strings) bypass the cache instead of inflating memory.
const MAX_CACHE_KEY_LEN: usize = 2048;
/// Maximum byte length of a cached raw response body (`list_matches`, `matches_csv`, `chat`).
const MAX_RAW_CACHE_BODY_LEN: usize = 512 * 1024;

/// Maximum rows returned in `all_enemies` / `all_allies` of `GET /api/hero/{hero}/matchups`.
const MAX_MATCHUP_ROWS: usize = 60;
/// Maximum rows returned in each highlight list (`strong_against`, `weak_against`, `best_with`, `worst_with`).
const MAX_MATCHUP_HIGHLIGHTS: usize = 8;
/// Maximum compositions returned by `GET /api/compositions`.
const MAX_COMPOSITIONS: usize = 30;
/// Minimum local archive samples required for a hero-specific performance baseline before falling back to within-match comparison.
const MIN_PERF_BASELINE_GAMES: i64 = 5;

/// Cheap, zero-staleness version fingerprint covering all tables that feed cached analytics
/// and read aggregate endpoints (`matches`, `app_settings` `operator_names` + refdata revisions,
/// `dim_heroes`, `dim_talents`, `dim_maps`, `ranked_results`, plus `insights::cache::generation()`
/// for in-place hero repairs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DataVersion {
    match_count: i64,
    max_match_id: i64,
    parser_sum: i64,
    insights_gen: u64,
    operator_names: String,
    refdata_version: String,
    dim_count: i64,
    ranked_version: String,
}

/// Cached per-hero metadata (`dim_heroes.role` and archive `PerfBaselines`) keyed by
/// `DataVersion`. Storing `baseline: None` when a hero has `< MIN_PERF_BASELINE_GAMES` samples
/// avoids re-scanning sparse heroes on every match-detail request.
#[derive(Debug, Clone)]
struct CachedHeroPerf {
    role: Option<String>,
    baseline: Option<PerfBaselines>,
}

#[derive(Default)]
struct CacheInner {
    version: Option<DataVersion>,
    entries: HashMap<String, (u64, J)>,
    raw_entries: HashMap<String, (u64, (i64, String))>,
    perf_baselines: HashMap<String, (u64, CachedHeroPerf)>,
    tick: u64,
}

/// Bounded, zero-staleness in-memory cache for heavy aggregate analytics endpoints
/// (`draft_meta`, `compositions`, `hero_matchups`, `hero_talents`, `player_deep`,
/// `player_talents`, `rank_history`, `map_deaths`, `party_stats`) plus per-hero `PerfBaselines`
/// for `GET /api/matches/{id}` (stored separately so ~90 heroes never evict cached endpoints).
/// Uses an `RwLock` so concurrent cache hits never block each other and never hold a lock across
/// database I/O.
#[derive(Default)]
pub struct ResponseCache {
    inner: RwLock<CacheInner>,
}

impl ResponseCache {
    #[cfg(test)]
    pub(crate) fn is_empty_for_test(&self) -> bool {
        self.inner
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entries
            .is_empty()
    }

    fn get(&self, version: &DataVersion, key: &str) -> Option<J> {
        if key.len() > MAX_CACHE_KEY_LEN {
            return None;
        }
        let guard = self
            .inner
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.version.as_ref() == Some(version) {
            guard.entries.get(key).map(|(_, v)| v.clone())
        } else {
            None
        }
    }

    fn insert(&self, version: DataVersion, key: String, value: J) {
        if key.len() > MAX_CACHE_KEY_LEN {
            return;
        }
        let mut guard = self
            .inner
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.version.as_ref() != Some(&version) {
            guard.entries.clear();
            guard.raw_entries.clear();
            guard.perf_baselines.clear();
            guard.version = Some(version);
        }
        if !guard.entries.contains_key(&key) && guard.entries.len() >= ANALYTICS_CACHE_CAPACITY {
            if let Some(oldest_key) = guard
                .entries
                .iter()
                .min_by_key(|(_, (t, _))| *t)
                .map(|(k, _)| k.clone())
            {
                guard.entries.remove(&oldest_key);
            }
        }
        guard.tick = guard.tick.wrapping_add(1);
        let tick = guard.tick;
        guard.entries.insert(key, (tick, value));
    }

    fn get_raw(&self, version: &DataVersion, key: &str) -> Option<(i64, String)> {
        if key.len() > MAX_CACHE_KEY_LEN {
            return None;
        }
        let guard = self
            .inner
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.version.as_ref() == Some(version) {
            guard.raw_entries.get(key).map(|(_, v)| v.clone())
        } else {
            None
        }
    }

    fn insert_raw(&self, version: DataVersion, key: String, value: (i64, String)) {
        if key.len() > MAX_CACHE_KEY_LEN || value.1.len() > MAX_RAW_CACHE_BODY_LEN {
            return;
        }
        let mut guard = self
            .inner
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.version.as_ref() != Some(&version) {
            guard.entries.clear();
            guard.raw_entries.clear();
            guard.perf_baselines.clear();
            guard.version = Some(version);
        }
        if !guard.raw_entries.contains_key(&key)
            && guard.raw_entries.len() >= ANALYTICS_CACHE_CAPACITY
        {
            if let Some(oldest_key) = guard
                .raw_entries
                .iter()
                .min_by_key(|(_, (t, _))| *t)
                .map(|(k, _)| k.clone())
            {
                guard.raw_entries.remove(&oldest_key);
            }
        }
        guard.tick = guard.tick.wrapping_add(1);
        let tick = guard.tick;
        guard.raw_entries.insert(key, (tick, value));
    }

    fn get_perf_baselines(
        &self,
        version: &DataVersion,
        heroes: &[String],
    ) -> (HashMap<String, CachedHeroPerf>, Vec<String>) {
        let guard = self
            .inner
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut hits = HashMap::with_capacity(heroes.len());
        let mut missing = Vec::new();
        if guard.version.as_ref() != Some(version) {
            missing.extend(heroes.iter().cloned());
            return (hits, missing);
        }
        for hero in heroes {
            if let Some((_, entry)) = guard.perf_baselines.get(hero) {
                hits.insert(hero.clone(), entry.clone());
            } else {
                missing.push(hero.clone());
            }
        }
        (hits, missing)
    }

    fn insert_perf_baselines(
        &self,
        version: DataVersion,
        items: impl IntoIterator<Item = (String, CachedHeroPerf)>,
    ) {
        let mut guard = self
            .inner
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.version.as_ref() != Some(&version) {
            guard.entries.clear();
            guard.raw_entries.clear();
            guard.perf_baselines.clear();
            guard.version = Some(version);
        }
        for (hero, entry) in items {
            if !guard.perf_baselines.contains_key(&hero)
                && guard.perf_baselines.len() >= ANALYTICS_CACHE_CAPACITY
            {
                if let Some(oldest_key) = guard
                    .perf_baselines
                    .iter()
                    .min_by_key(|(_, (t, _))| *t)
                    .map(|(k, _)| k.clone())
                {
                    guard.perf_baselines.remove(&oldest_key);
                }
            }
            guard.tick = guard.tick.wrapping_add(1);
            let tick = guard.tick;
            guard.perf_baselines.insert(hero, (tick, entry));
        }
    }
}

pub(crate) async fn current_data_version(db: &PgPool) -> Result<DataVersion, sqlx::Error> {
    let (
        match_count,
        max_match_id,
        parser_sum,
        operator_names,
        refdata_version,
        dim_count,
        ranked_version,
    ): (i64, i64, i64, String, String, i64, String) = sqlx::query_as(
        "SELECT count(*)::bigint,
                COALESCE(max(id), 0)::bigint,
                COALESCE(sum(parser_version), 0)::bigint,
                COALESCE((SELECT value::text FROM app_settings WHERE key = 'operator_names'), ''),
                COALESCE((SELECT value::text FROM app_settings WHERE key = 'refdata_dataset_version'), '')
                  || '|'
                  || COALESCE((SELECT value::text FROM app_settings WHERE key = 'standalone_reference_active'), ''),
                (SELECT count(*)::bigint FROM dim_heroes)
                  + (SELECT count(*)::bigint FROM dim_talents)
                  + (SELECT count(*)::bigint FROM dim_maps),
                COALESCE((
                    SELECT count(*)::text
                      || '|' || COALESCE(max(id), 0)
                      || '|' || COALESCE(count(match_id), 0)
                      || '|' || COALESCE(count(match_fingerprint), 0)
                      || '|' || COALESCE(count(*) FILTER (WHERE status = 'valide'), 0)
                      || '|' || COALESCE(sum(total_points), 0)
                      || '|' || COALESCE(sum(points_delta), 0)
                      || '|' || COALESCE(max(read_at)::text, '')
                    FROM ranked_results
                ), '')
         FROM matches",
    )
    .fetch_one(db)
    .await?;
    Ok(DataVersion {
        match_count,
        max_match_id,
        parser_sum,
        insights_gen: crate::insights::cache::generation(),
        operator_names,
        refdata_version,
        dim_count,
        ranked_version,
    })
}

pub(crate) async fn cached_response<F, Fut>(s: &AppState, key: String, compute: F) -> Resp
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<J, (StatusCode, Json<J>)>>,
{
    if key.len() > MAX_CACHE_KEY_LEN {
        return Ok(Json(compute().await?));
    }
    let ver = current_data_version(&s.db).await.map_err(db_err)?;
    if let Some(hit) = s.analytics_cache.get(&ver, &key) {
        return Ok(Json(hit));
    }
    let body = compute().await?;
    s.analytics_cache.insert(ver, key, body.clone());
    Ok(Json(body))
}

/// Zero-staleness cache wrapper for pre-serialized raw `(total_count, body)` responses
/// (`list_matches`, `matches_csv`, `chat::search`). Avoids re-parsing JSON into `Value`.
pub(crate) async fn cached_raw_response<F, Fut>(
    s: &AppState,
    key: String,
    compute: F,
) -> Result<(i64, String), (StatusCode, Json<J>)>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<(i64, String), (StatusCode, Json<J>)>>,
{
    if key.len() > MAX_CACHE_KEY_LEN {
        return compute().await;
    }
    let ver = current_data_version(&s.db).await.map_err(db_err)?;
    if let Some(hit) = s.analytics_cache.get_raw(&ver, &key) {
        return Ok(hit);
    }
    let result = compute().await?;
    s.analytics_cache.insert_raw(ver, key, result.clone());
    Ok(result)
}

/// Variant of [`cached_raw_response`] that hands the already-fetched [`DataVersion`] to `compute`
/// so handlers that read sub-caches (like `read::get_match` → `performance_scores_for_match_with_ver`)
/// avoid issuing a second `current_data_version` query on cache misses.
pub(crate) async fn cached_raw_response_with_ver<F, Fut>(
    s: &AppState,
    key: String,
    compute: F,
) -> Result<(i64, String), (StatusCode, Json<J>)>
where
    F: FnOnce(Option<DataVersion>) -> Fut,
    Fut: std::future::Future<Output = Result<(i64, String), (StatusCode, Json<J>)>>,
{
    if key.len() > MAX_CACHE_KEY_LEN {
        return compute(None).await;
    }
    let ver = current_data_version(&s.db).await.map_err(db_err)?;
    if let Some(hit) = s.analytics_cache.get_raw(&ver, &key) {
        return Ok(hit);
    }
    let result = compute(Some(ver.clone())).await?;
    s.analytics_cache.insert_raw(ver, key, result.clone());
    Ok(result)
}

fn db_err(e: sqlx::Error) -> (StatusCode, Json<J>) {
    tracing::error!("analytics: {e}");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        crate::api_error::body(code!("db")),
    )
}

fn non_empty(v: &Option<String>) -> Option<&str> {
    v.as_deref().filter(|s| !s.is_empty())
}

pub(crate) fn is_valid_timestamp(v: &str) -> bool {
    chrono::DateTime::parse_from_rfc3339(v)
        .map(|dt| dt.year() >= 1)
        .or_else(|_| chrono::NaiveDate::parse_from_str(v, "%Y-%m-%d").map(|d| d.year() >= 1))
        .unwrap_or(false)
}

/// Rejects NUL bytes (`\0`) before binding to Postgres `text` parameters (SQLSTATE `22021`).
pub(crate) fn reject_nul(param: &str, value: &str) -> Result<(), (StatusCode, Json<J>)> {
    if value.contains('\0') {
        return Err((
            StatusCode::BAD_REQUEST,
            crate::api_error::body_with(code!("bad_filter"), &[("param", json!(param))]),
        ));
    }
    Ok(())
}

fn reject_nul_opt(param: &str, value: &Option<String>) -> Result<(), (StatusCode, Json<J>)> {
    if let Some(v) = non_empty(value) {
        reject_nul(param, v)?;
    }
    Ok(())
}

pub(crate) fn validate_dates(
    from: &Option<String>,
    to: &Option<String>,
) -> Result<(), (StatusCode, Json<J>)> {
    for (name, value) in [("from", from), ("to", to)] {
        if let Some(v) = non_empty(value) {
            if !is_valid_timestamp(v) {
                return Err((
                    StatusCode::BAD_REQUEST,
                    crate::api_error::body_with(code!("bad_filter"), &[("param", json!(name))]),
                ));
            }
        }
    }
    Ok(())
}

fn round1(v: f64) -> f64 {
    if v.is_finite() {
        (v * 10.0).round() / 10.0
    } else {
        0.0
    }
}

fn round2(v: f64) -> f64 {
    if v.is_finite() {
        (v * 100.0).round() / 100.0
    } else {
        0.0
    }
}

fn pct1(num: i64, den: i64) -> f64 {
    if den <= 0 {
        0.0
    } else {
        round1(num as f64 * 100.0 / den as f64)
    }
}

fn decamelize(id: &str) -> String {
    let mut out = String::with_capacity(id.len() + 4);
    let mut prev: Option<char> = None;
    for c in id.chars() {
        if c.is_ascii_uppercase() && prev.is_some_and(|p| p.is_ascii_lowercase()) {
            out.push(' ');
        }
        out.push(c);
        prev = Some(c);
    }
    out
}

fn json_num(v: &J) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .filter(|x| x.is_finite())
}

fn dim_locale(lang: Option<&str>) -> &'static str {
    lang.and_then(crate::refdata::locale::dataset_code)
        .unwrap_or(crate::refdata::locale::ENUS)
}

/// Shared filter parameters matching `read::MatchFilter` semantics (`mode`, `map`, `from`, `to`,
/// `mine`, `account`).
#[derive(Debug, Default, Clone, Deserialize)]
pub struct MatchFilter {
    pub map: Option<String>,
    pub mode: Option<i32>,
    pub from: Option<String>,
    pub to: Option<String>,
    #[serde(default)]
    pub mine: bool,
    pub account: Option<String>,
}

// ============================================================================
// 1. Per-Tier Talent Analytics & Interactive Talent Builder
// ============================================================================

#[derive(Debug, Default, Clone, Deserialize)]
pub struct TalentFilter {
    pub map: Option<String>,
    pub mode: Option<i32>,
    pub from: Option<String>,
    pub to: Option<String>,
    #[serde(default)]
    pub mine: bool,
    pub account: Option<String>,
    pub lang: Option<String>,
    pub t1: Option<String>,
    pub t4: Option<String>,
    pub t7: Option<String>,
    pub t10: Option<String>,
    pub t13: Option<String>,
    pub t16: Option<String>,
    pub t20: Option<String>,
}

#[derive(Debug, Default, Clone, Deserialize)]
pub struct PlayerTalentFilter {
    pub hero: Option<String>,
    pub map: Option<String>,
    pub mode: Option<i32>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub lang: Option<String>,
    pub t1: Option<String>,
    pub t4: Option<String>,
    pub t7: Option<String>,
    pub t10: Option<String>,
    pub t13: Option<String>,
    pub t16: Option<String>,
    pub t20: Option<String>,
}

/// Active conditional tier selections (`t1`, `t4`, `t7`, `t10`, `t13`, `t16`, `t20`).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub struct TalentSelection {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub t1: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub t4: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub t7: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub t10: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub t13: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub t16: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub t20: Option<String>,
}

impl TalentSelection {
    fn from_tiers(tiers: [&Option<String>; 7]) -> Self {
        Self {
            t1: non_empty(tiers[0]).map(str::to_owned),
            t4: non_empty(tiers[1]).map(str::to_owned),
            t7: non_empty(tiers[2]).map(str::to_owned),
            t10: non_empty(tiers[3]).map(str::to_owned),
            t13: non_empty(tiers[4]).map(str::to_owned),
            t16: non_empty(tiers[5]).map(str::to_owned),
            t20: non_empty(tiers[6]).map(str::to_owned),
        }
    }

    fn as_slots(&self) -> [Option<&str>; 7] {
        [
            self.t1.as_deref(),
            self.t4.as_deref(),
            self.t7.as_deref(),
            self.t10.as_deref(),
            self.t13.as_deref(),
            self.t16.as_deref(),
            self.t20.as_deref(),
        ]
    }
}

/// Reference metadata for a talent `tree_id` loaded from `dim_talents`.
#[derive(Debug, Clone)]
pub struct TalentMeta {
    pub tier: i32,
    pub name: String,
    pub icon: Option<String>,
    pub sort: Option<i32>,
    pub ability_type: Option<String>,
    pub description: Option<String>,
    pub is_quest: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TalentStatRow {
    pub tree_id: String,
    pub name: String,
    pub icon: Option<String>,
    pub sort: Option<i32>,
    pub ability_type: Option<String>,
    pub description: Option<String>,
    pub is_quest: bool,
    pub picks: i64,
    pub wins: i64,
    pub pick_rate: f64,
    pub win_rate: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TalentTierRow {
    pub tier: i32,
    pub total_picks: i64,
    pub talents: Vec<TalentStatRow>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TalentAnalytics {
    pub hero: Option<String>,
    pub games: i64,
    pub wins: i64,
    pub tiers: Vec<TalentTierRow>,
    pub selected: TalentSelection,
}

/// Maps a HotS level tier (1, 4, 7, 10, 13, 16, 20) to its 0..7 slot index.
fn tier_level_to_slot(level: i32) -> Option<usize> {
    TALENT_TIERS.iter().position(|&t| t == level)
}

/// Maps a `match_players.data->'talents'` key (`Tier1Choice`..`Tier7Choice`, or level-based
/// `Tier10Choice`/`Tier13Choice`/`Tier16Choice`/`Tier20Choice`) to its 0..7 slot index.
fn talent_key_to_slot(key: &str) -> Option<usize> {
    let rest = key.strip_prefix("Tier")?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let n: i32 = digits.parse().ok()?;
    match n {
        1..=7 => Some((n - 1) as usize),
        10 => Some(3),
        13 => Some(4),
        16 => Some(5),
        20 => Some(6),
        _ => None,
    }
}

/// Extracts the 7 tier picks `[t1, t4, t7, t10, t13, t16, t20]` from a player's `talents` JSON
/// object. Uses `dim_talents` tier metadata when available and falls back to `Tier{1..7}Choice`
/// positional mapping.
pub fn extract_player_talents(
    talents_json: &J,
    dim_meta: &HashMap<String, TalentMeta>,
) -> [Option<String>; 7] {
    let mut slots: [Option<String>; 7] = Default::default();
    let Some(obj) = talents_json.as_object() else {
        return slots;
    };
    for (k, v) in obj {
        let Some(tree_id) = v.as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        let slot = dim_meta
            .get(tree_id)
            .and_then(|m| tier_level_to_slot(m.tier))
            .or_else(|| talent_key_to_slot(k));
        if let Some(idx) = slot {
            slots[idx] = Some(tree_id.to_owned());
        }
    }
    slots
}

/// Pure aggregation for per-tier talent analytics with conditional tier filtering (`t1`..`t20`).
/// Every row in `rows` is `(win, talents_json)`. Only rows matching all active filters in
/// `selected` contribute to `games`, `wins`, and per-tier pick/win tallies.
pub fn aggregate_talents(
    hero: Option<String>,
    rows: &[(bool, J)],
    dim_meta: &HashMap<String, TalentMeta>,
    selected: TalentSelection,
) -> TalentAnalytics {
    let filters = selected.as_slots();
    let mut games: i64 = 0;
    let mut wins: i64 = 0;
    let mut tier_counts: [HashMap<String, (i64, i64)>; 7] = Default::default();
    if hero.is_some() {
        for (tree_id, meta) in dim_meta {
            if let Some(idx) = tier_level_to_slot(meta.tier) {
                tier_counts[idx].entry(tree_id.clone()).or_default();
            }
        }
    }

    for (win, talents_json) in rows {
        let picked = extract_player_talents(talents_json, dim_meta);
        let matches_all = filters
            .iter()
            .enumerate()
            .all(|(idx, want)| want.is_none_or(|w| picked[idx].as_deref() == Some(w)));
        if !matches_all {
            continue;
        }
        games += 1;
        if *win {
            wins += 1;
        }
        for (idx, choice) in picked.into_iter().enumerate() {
            if let Some(tree_id) = choice {
                let entry = tier_counts[idx].entry(tree_id).or_default();
                entry.0 += 1;
                if *win {
                    entry.1 += 1;
                }
            }
        }
    }

    let tiers = TALENT_TIERS
        .iter()
        .enumerate()
        .map(|(idx, &tier)| {
            let total_picks: i64 = tier_counts[idx].values().map(|(p, _)| *p).sum();
            let mut talents: Vec<TalentStatRow> = tier_counts[idx]
                .iter()
                .map(|(tree_id, &(picks, t_wins))| {
                    let meta = dim_meta.get(tree_id);
                    TalentStatRow {
                        tree_id: tree_id.clone(),
                        name: meta
                            .map(|m| m.name.clone())
                            .unwrap_or_else(|| decamelize(tree_id)),
                        icon: meta.and_then(|m| m.icon.clone()),
                        sort: meta.and_then(|m| m.sort),
                        ability_type: meta.and_then(|m| m.ability_type.clone()),
                        description: meta.and_then(|m| m.description.clone()),
                        is_quest: meta.is_some_and(|m| m.is_quest),
                        picks,
                        wins: t_wins,
                        pick_rate: pct1(picks, total_picks),
                        win_rate: pct1(t_wins, picks),
                    }
                })
                .collect();
            talents.sort_by(|a, b| {
                a.sort
                    .unwrap_or(99)
                    .cmp(&b.sort.unwrap_or(99))
                    .then_with(|| b.picks.cmp(&a.picks))
                    .then_with(|| b.win_rate.total_cmp(&a.win_rate))
                    .then_with(|| a.tree_id.cmp(&b.tree_id))
            });
            TalentTierRow {
                tier,
                total_picks,
                talents,
            }
        })
        .collect();

    TalentAnalytics {
        hero,
        games,
        wins,
        tiers,
        selected,
    }
}

#[derive(sqlx::FromRow)]
struct DimTalentRow {
    tree_id: String,
    tier: i32,
    name: String,
    icon: Option<String>,
    sort: Option<i32>,
    ability_type: Option<String>,
    description: Option<String>,
    is_quest: bool,
}

async fn load_talent_meta(
    db: &PgPool,
    locale: &str,
    hero: Option<&str>,
) -> Result<HashMap<String, TalentMeta>, sqlx::Error> {
    let rows: Vec<DimTalentRow> = sqlx::query_as(
        "SELECT e.tree_id, e.tier, COALESCE(l.name, e.name) AS name, e.data->>'icon' AS icon,
                (e.data->>'sort')::int AS sort, e.data->>'type' AS ability_type,
                e.data->>'description' AS description,
                COALESCE((e.data->>'isQuest')::boolean, false) AS is_quest
         FROM dim_talents e
         LEFT JOIN dim_talents l
           ON l.locale = $1 AND l.hero_id = e.hero_id AND l.tier = e.tier AND l.tree_id = e.tree_id
         WHERE e.locale = 'enus' AND e.tree_id IS NOT NULL
           AND ($2::text IS NULL OR e.hero_id = $2)",
    )
    .bind(locale)
    .bind(hero)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            (
                r.tree_id,
                TalentMeta {
                    tier: r.tier,
                    name: r.name,
                    icon: r.icon,
                    sort: r.sort,
                    ability_type: r.ability_type,
                    description: r.description,
                    is_quest: r.is_quest,
                },
            )
        })
        .collect())
}

#[derive(sqlx::FromRow)]
struct PlayerTalentSample {
    win: Option<bool>,
    talents: Option<J>,
}

/// `GET /api/hero/{hero}/talents` — per-tier talent pick/win rates with optional conditional
/// tier filters (`t1`, `t4`, `t7`, `t10`, `t13`, `t16`, `t20`) and `MatchFilter` scope.
pub async fn hero_talents(
    State(s): State<AppState>,
    Path(hero): Path<String>,
    Query(f): Query<TalentFilter>,
) -> Resp {
    reject_nul("hero", &hero)?;
    reject_nul_opt("map", &f.map)?;
    reject_nul_opt("account", &f.account)?;
    validate_dates(&f.from, &f.to)?;
    let toons = operator_toons(&s).await;
    let locale = dim_locale(f.lang.as_deref());
    let cache_key = json!([
        "hero_talents",
        &hero,
        locale,
        f.mode,
        non_empty(&f.map),
        non_empty(&f.from),
        non_empty(&f.to),
        f.mine,
        non_empty(&f.account),
        non_empty(&f.t1),
        non_empty(&f.t4),
        non_empty(&f.t7),
        non_empty(&f.t10),
        non_empty(&f.t13),
        non_empty(&f.t16),
        non_empty(&f.t20),
        &toons,
    ])
    .to_string();

    cached_response(&s, cache_key, || async {
        let samples: Vec<PlayerTalentSample> = sqlx::query_as(
            "WITH ops AS (
                SELECT lower(jsonb_array_elements_text(value)) AS name
                FROM app_settings WHERE key = 'operator_names'
             )
             SELECT mp.win, mp.data->'talents' AS talents
             FROM match_players mp
             JOIN matches m ON m.id = mp.match_id
             WHERE mp.hero = $1
               AND ($2::int IS NULL OR m.mode = $2)
               AND ($3::text IS NULL OR m.map = $3)
               AND ($4::timestamptz IS NULL OR m.played_at >= $4::timestamptz)
               AND ($5::timestamptz IS NULL OR m.played_at <  $5::timestamptz)
               AND (NOT $6::bool OR (lower(mp.name) IN (SELECT name FROM ops) OR mp.toon_handle = ANY($8::text[])))
               AND ($7::text IS NULL OR (lower(mp.name) = lower($7) OR (mp.toon_handle = ANY($8::text[]) AND 'toon:' || mp.toon_handle = $7)))",
        )
        .bind(&hero)
        .bind(f.mode)
        .bind(non_empty(&f.map))
        .bind(non_empty(&f.from))
        .bind(non_empty(&f.to))
        .bind(f.mine)
        .bind(non_empty(&f.account))
        .bind(&toons)
        .fetch_all(&s.db)
        .await
        .map_err(db_err)?;

        let dim_meta = load_talent_meta(&s.db, locale, Some(&hero))
            .await
            .map_err(db_err)?;
        let rows: Vec<(bool, J)> = samples
            .into_iter()
            .map(|r| (r.win.unwrap_or(false), r.talents.unwrap_or(J::Null)))
            .collect();
        let selected =
            TalentSelection::from_tiers([&f.t1, &f.t4, &f.t7, &f.t10, &f.t13, &f.t16, &f.t20]);
        let out = aggregate_talents(Some(hero), &rows, &dim_meta, selected);
        Ok(json!(out))
    })
    .await
}

/// `GET /api/players/{toon}/talents?hero=&mode=&map=&from=&to=` — per-tier talent stats for a
/// specific player (optionally scoped to a hero and conditional tier picks `t1`..`t20`).
/// Only `200 OK` responses are cached in [`ResponseCache`]; unknown players (`404`) never pollute
/// the bounded cache.
pub async fn player_talents(
    State(s): State<AppState>,
    Path(toon): Path<String>,
    Query(f): Query<PlayerTalentFilter>,
) -> Resp {
    reject_nul("toon", &toon)?;
    reject_nul_opt("hero", &f.hero)?;
    reject_nul_opt("map", &f.map)?;
    validate_dates(&f.from, &f.to)?;
    let hero = non_empty(&f.hero).map(str::to_owned);
    let locale = dim_locale(f.lang.as_deref());
    let cache_key = json!([
        "player_talents",
        &toon,
        hero.as_deref(),
        locale,
        f.mode,
        non_empty(&f.map),
        non_empty(&f.from),
        non_empty(&f.to),
        non_empty(&f.t1),
        non_empty(&f.t4),
        non_empty(&f.t7),
        non_empty(&f.t10),
        non_empty(&f.t13),
        non_empty(&f.t16),
        non_empty(&f.t20),
    ])
    .to_string();

    cached_response(&s, cache_key, || async {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM players WHERE toon_handle = $1)
                 OR EXISTS (SELECT 1 FROM match_players WHERE toon_handle = $1)",
        )
        .bind(&toon)
        .fetch_one(&s.db)
        .await
        .map_err(db_err)?;
        if !exists {
            return Err((
                StatusCode::NOT_FOUND,
                crate::api_error::body(code!("unknown_player")),
            ));
        }

        let samples: Vec<PlayerTalentSample> = sqlx::query_as(
            "SELECT mp.win, mp.data->'talents' AS talents
             FROM match_players mp
             JOIN matches m ON m.id = mp.match_id
             WHERE mp.toon_handle = $1
               AND ($2::text IS NULL OR mp.hero = $2)
               AND ($3::int IS NULL OR m.mode = $3)
               AND ($4::text IS NULL OR m.map = $4)
               AND ($5::timestamptz IS NULL OR m.played_at >= $5::timestamptz)
               AND ($6::timestamptz IS NULL OR m.played_at <  $6::timestamptz)",
        )
        .bind(&toon)
        .bind(hero.as_deref())
        .bind(f.mode)
        .bind(non_empty(&f.map))
        .bind(non_empty(&f.from))
        .bind(non_empty(&f.to))
        .fetch_all(&s.db)
        .await
        .map_err(db_err)?;

        let dim_meta = load_talent_meta(&s.db, locale, hero.as_deref())
            .await
            .map_err(db_err)?;
        let rows: Vec<(bool, J)> = samples
            .into_iter()
            .map(|r| (r.win.unwrap_or(false), r.talents.unwrap_or(J::Null)))
            .collect();
        let selected =
            TalentSelection::from_tiers([&f.t1, &f.t4, &f.t7, &f.t10, &f.t13, &f.t16, &f.t20]);
        let out = aggregate_talents(hero, &rows, &dim_meta, selected);
        Ok(json!({
            "toon": toon,
            "hero": out.hero,
            "games": out.games,
            "wins": out.wins,
            "tiers": out.tiers,
            "selected": out.selected,
        }))
    })
    .await
}

// ============================================================================
// 2. Hero Matchups (Counters & Synergies), Role Compositions & Synergies Extra
// ============================================================================

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MatchupRow {
    pub hero: String,
    pub games: i64,
    pub wins: i64,
    pub win_rate: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HeroMatchups {
    pub hero: String,
    pub games: i64,
    pub wins: i64,
    pub strong_against: Vec<MatchupRow>,
    pub weak_against: Vec<MatchupRow>,
    pub best_with: Vec<MatchupRow>,
    pub worst_with: Vec<MatchupRow>,
    pub all_enemies: Vec<MatchupRow>,
    pub all_allies: Vec<MatchupRow>,
}

/// Pure matchup builder from raw `(same_team, other_hero, games, wins)` tallies.
/// Highlights require at least 3 games (falling back to 2 games on small archives) and split
/// favorable (`>= 50.0%`) from unfavorable (`< 50.0%`). Full lists are sorted by volume desc and
/// capped at `MAX_MATCHUP_ROWS`.
pub fn build_hero_matchups(
    hero: String,
    games: i64,
    wins: i64,
    raw: &[(bool, String, i64, i64)],
) -> HeroMatchups {
    let mut enemies: Vec<MatchupRow> = Vec::new();
    let mut allies: Vec<MatchupRow> = Vec::new();
    for (same_team, other_hero, g, w) in raw {
        if *g <= 0 {
            continue;
        }
        let row = MatchupRow {
            hero: other_hero.clone(),
            games: *g,
            wins: *w,
            win_rate: pct1(*w, *g),
        };
        if *same_team {
            allies.push(row);
        } else {
            enemies.push(row);
        }
    }

    let split_highlights = |list: &[MatchupRow]| -> (Vec<MatchupRow>, Vec<MatchupRow>) {
        let min_games = if list.iter().any(|r| r.games >= 3) {
            3
        } else {
            2
        };
        let mut high: Vec<MatchupRow> = list
            .iter()
            .filter(|r| r.games >= min_games && r.win_rate >= 50.0)
            .cloned()
            .collect();
        high.sort_by(|a, b| {
            b.win_rate
                .total_cmp(&a.win_rate)
                .then_with(|| b.games.cmp(&a.games))
                .then_with(|| a.hero.cmp(&b.hero))
        });
        high.truncate(MAX_MATCHUP_HIGHLIGHTS);

        let mut low: Vec<MatchupRow> = list
            .iter()
            .filter(|r| r.games >= min_games && r.win_rate < 50.0)
            .cloned()
            .collect();
        low.sort_by(|a, b| {
            a.win_rate
                .total_cmp(&b.win_rate)
                .then_with(|| b.games.cmp(&a.games))
                .then_with(|| a.hero.cmp(&b.hero))
        });
        low.truncate(MAX_MATCHUP_HIGHLIGHTS);
        (high, low)
    };

    let (strong_against, weak_against) = split_highlights(&enemies);
    let (best_with, worst_with) = split_highlights(&allies);

    let sort_all = |list: &mut Vec<MatchupRow>| {
        list.sort_by(|a, b| {
            b.games
                .cmp(&a.games)
                .then_with(|| b.win_rate.total_cmp(&a.win_rate))
                .then_with(|| a.hero.cmp(&b.hero))
        });
        list.truncate(MAX_MATCHUP_ROWS);
    };
    sort_all(&mut enemies);
    sort_all(&mut allies);

    HeroMatchups {
        hero,
        games,
        wins,
        strong_against,
        weak_against,
        best_with,
        worst_with,
        all_enemies: enemies,
        all_allies: allies,
    }
}

#[derive(sqlx::FromRow)]
struct MatchupSqlRow {
    is_total: bool,
    same_team: bool,
    other_hero: String,
    games: i64,
    wins: i64,
}

/// `GET /api/hero/{hero}/matchups` — counters and ally hero synergies for `{hero}`.
pub async fn hero_matchups(
    State(s): State<AppState>,
    Path(hero): Path<String>,
    Query(f): Query<MatchFilter>,
) -> Resp {
    reject_nul("hero", &hero)?;
    reject_nul_opt("map", &f.map)?;
    reject_nul_opt("account", &f.account)?;
    validate_dates(&f.from, &f.to)?;
    let toons = operator_toons(&s).await;
    let cache_key = json!([
        "hero_matchups",
        &hero,
        f.mode,
        non_empty(&f.map),
        non_empty(&f.from),
        non_empty(&f.to),
        f.mine,
        non_empty(&f.account),
        &toons,
    ])
    .to_string();

    cached_response(&s, cache_key, || async {
        // Single materialized scan computes both overall totals and per-opponent/ally breakdown
        // in one DB round-trip (cutting work in half vs separate totals + join queries).
        let rows: Vec<MatchupSqlRow> = sqlx::query_as(
            "WITH ops AS (
                SELECT lower(jsonb_array_elements_text(value)) AS name
                FROM app_settings WHERE key = 'operator_names'
             ),
             base AS MATERIALIZED (
                SELECT mp.match_id, mp.toon_handle, mp.team, mp.win
                FROM match_players mp
                JOIN matches m ON m.id = mp.match_id
                WHERE mp.hero = $1
                  AND ($2::int IS NULL OR m.mode = $2)
                  AND ($3::text IS NULL OR m.map = $3)
                  AND ($4::timestamptz IS NULL OR m.played_at >= $4::timestamptz)
                  AND ($5::timestamptz IS NULL OR m.played_at <  $5::timestamptz)
                  AND (NOT $6::bool OR (lower(mp.name) IN (SELECT name FROM ops) OR mp.toon_handle = ANY($8::text[])))
                  AND ($7::text IS NULL OR (lower(mp.name) = lower($7) OR (mp.toon_handle = ANY($8::text[]) AND 'toon:' || mp.toon_handle = $7)))
             )
             SELECT false AS is_total,
                    (o.team = b.team) AS same_team,
                    o.hero AS other_hero,
                    count(*)::bigint AS games,
                    count(*) FILTER (WHERE b.win)::bigint AS wins
             FROM base b
             JOIN match_players o
               ON o.match_id = b.match_id
              AND o.toon_handle <> b.toon_handle
              AND o.hero IS NOT NULL
              AND o.team IS NOT NULL
             WHERE b.team IS NOT NULL
             GROUP BY (o.team = b.team), o.hero
             UNION ALL
             SELECT true AS is_total,
                    false AS same_team,
                    '' AS other_hero,
                    count(*)::bigint AS games,
                    count(*) FILTER (WHERE win)::bigint AS wins
             FROM base",
        )
        .bind(&hero)
        .bind(f.mode)
        .bind(non_empty(&f.map))
        .bind(non_empty(&f.from))
        .bind(non_empty(&f.to))
        .bind(f.mine)
        .bind(non_empty(&f.account))
        .bind(&toons)
        .fetch_all(&s.db)
        .await
        .map_err(db_err)?;

        let mut total_games = 0i64;
        let mut total_wins = 0i64;
        let mut raw: Vec<(bool, String, i64, i64)> = Vec::with_capacity(rows.len());
        for r in rows {
            if r.is_total {
                total_games = r.games;
                total_wins = r.wins;
            } else {
                raw.push((r.same_team, r.other_hero, r.games, r.wins));
            }
        }
        let out = build_hero_matchups(hero, total_games, total_wins, &raw);
        Ok(json!(out))
    })
    .await
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CompositionRow {
    pub roles: Vec<String>,
    pub games: i64,
    pub wins: i64,
    pub win_rate: f64,
    pub avg_length: f64,
}

/// Normalizes a 5-hero team's roles into a canonical sorted signature. Returns `None` if the team
/// does not have exactly 5 non-empty roles.
pub fn composition_signature(roles: &[&str]) -> Option<Vec<String>> {
    if roles.len() != 5 || roles.iter().any(|r| r.trim().is_empty()) {
        return None;
    }
    let mut sig: Vec<String> = roles.iter().map(|r| r.trim().to_owned()).collect();
    sig.sort();
    Some(sig)
}

/// Pure composition aggregation from `(roles, games, wins, avg_length)` buckets (or 1-game
/// samples when `games = 1`). Canonicalizes each 5-role signature via `composition_signature`
/// (reusing already-sorted clean vectors without re-allocating), merges identical signatures,
/// applies minimum 2 games when any composition reaches 2 games (falling back to all on tiny DBs),
/// sorts by games desc then wins desc, and caps at `MAX_COMPOSITIONS`.
pub fn aggregate_compositions(
    samples: &[(Vec<String>, i64, i64, Option<f64>)],
) -> Vec<CompositionRow> {
    let mut grouped: HashMap<Vec<String>, (i64, i64, f64, i64)> = HashMap::new();
    for (roles, games, wins, avg_len) in samples {
        if *games <= 0 || roles.len() != 5 {
            continue;
        }
        let already_clean_sorted = roles.iter().all(|r| !r.is_empty() && r.trim() == r)
            && roles.windows(2).all(|w| w[0] <= w[1]);
        let e = if already_clean_sorted {
            if let Some(e) = grouped.get_mut(roles) {
                e
            } else {
                grouped.entry(roles.clone()).or_default()
            }
        } else {
            let refs: Vec<&str> = roles.iter().map(String::as_str).collect();
            let Some(sig) = composition_signature(&refs) else {
                continue;
            };
            grouped.entry(sig).or_default()
        };
        e.0 += *games;
        e.1 += *wins;
        if let Some(l) = avg_len.filter(|x| x.is_finite() && *x > 0.0) {
            e.2 += l * (*games as f64);
            e.3 += *games;
        }
    }
    let min_games = if grouped.values().any(|(g, _, _, _)| *g >= 2) {
        2
    } else {
        1
    };
    let mut out: Vec<CompositionRow> = grouped
        .into_iter()
        .filter(|(_, (g, _, _, _))| *g >= min_games)
        .map(|(roles, (games, wins, len_sum, len_cnt))| CompositionRow {
            roles,
            games,
            wins,
            win_rate: pct1(wins, games),
            avg_length: if len_cnt > 0 {
                (len_sum / len_cnt as f64).round()
            } else {
                0.0
            },
        })
        .collect();
    out.sort_by(|a, b| {
        b.games
            .cmp(&a.games)
            .then_with(|| b.wins.cmp(&a.wins))
            .then_with(|| a.roles.cmp(&b.roles))
    });
    out.truncate(MAX_COMPOSITIONS);
    out
}

#[derive(sqlx::FromRow)]
struct CompositionSqlRow {
    roles: Vec<String>,
    games: i64,
    wins: i64,
    avg_length: Option<f64>,
}

/// `GET /api/compositions` — sorted 5-role team composition win rates via `dim_heroes.role`.
pub async fn compositions(State(s): State<AppState>, Query(f): Query<MatchFilter>) -> Resp {
    reject_nul_opt("map", &f.map)?;
    reject_nul_opt("account", &f.account)?;
    validate_dates(&f.from, &f.to)?;
    let toons = operator_toons(&s).await;
    let cache_key = json!([
        "compositions",
        f.mode,
        non_empty(&f.map),
        non_empty(&f.from),
        non_empty(&f.to),
        f.mine,
        non_empty(&f.account),
        &toons,
    ])
    .to_string();

    cached_response(&s, cache_key, || async {
        let rows: Vec<CompositionSqlRow> = sqlx::query_as(
            "WITH ops AS (
                SELECT lower(jsonb_array_elements_text(value)) AS name
                FROM app_settings WHERE key = 'operator_names'
             ),
             dh AS MATERIALIZED (
                SELECT DISTINCT ON (name) name, role
                FROM dim_heroes
                WHERE locale = 'enus' AND role IS NOT NULL AND role <> ''
                ORDER BY name, id
             ),
             filtered_matches AS MATERIALIZED (
                SELECT m.id, m.length
                FROM matches m
                WHERE ($1::int IS NULL OR m.mode = $1)
                  AND ($2::text IS NULL OR m.map = $2)
                  AND ($3::timestamptz IS NULL OR m.played_at >= $3::timestamptz)
                  AND ($4::timestamptz IS NULL OR m.played_at <  $4::timestamptz)
             ),
             team_comps AS (
                SELECT mp.match_id,
                       mp.team,
                       bool_or(COALESCE(mp.win, false)) AS win,
                       m.length,
                       array_agg(dh.role ORDER BY dh.role) AS roles
                FROM match_players mp
                JOIN filtered_matches m ON m.id = mp.match_id
                JOIN dh ON dh.name = mp.hero
                WHERE mp.team IN (0, 1)
                GROUP BY mp.match_id, mp.team, m.length
                HAVING count(*) = 5
                  AND (NOT $5::bool OR bool_or(lower(mp.name) IN (SELECT name FROM ops) OR mp.toon_handle = ANY($7::text[])))
                  AND ($6::text IS NULL OR bool_or(lower(mp.name) = lower($6) OR (mp.toon_handle = ANY($7::text[]) AND 'toon:' || mp.toon_handle = $6)))
             )
             SELECT roles,
                    count(*)::bigint AS games,
                    count(*) FILTER (WHERE win)::bigint AS wins,
                    avg(length)::float8 AS avg_length
             FROM team_comps
             GROUP BY roles
             ORDER BY games DESC, wins DESC, roles ASC",
        )
        .bind(f.mode)
        .bind(non_empty(&f.map))
        .bind(non_empty(&f.from))
        .bind(non_empty(&f.to))
        .bind(f.mine)
        .bind(non_empty(&f.account))
        .bind(&toons)
        .fetch_all(&s.db)
        .await
        .map_err(db_err)?;

        let samples: Vec<(Vec<String>, i64, i64, Option<f64>)> = rows
            .into_iter()
            .map(|r| (r.roles, r.games, r.wins, r.avg_length))
            .collect();
        let compositions = aggregate_compositions(&samples);
        Ok(json!({ "compositions": compositions }))
    })
    .await
}

// ============================================================================
// 3. Deeper Player Profile Analytics
// ============================================================================

#[derive(Debug, Default, Clone, Deserialize)]
pub struct PlayerDeepFilter {
    pub mode: Option<i32>,
    pub map: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub hero: Option<String>,
}

#[derive(sqlx::FromRow)]
struct PartySizeRow {
    party_size: i16,
    games: i64,
    wins: i64,
}

/// `GET /api/players/{toon}/deep?mode=&map=&from=&to=&hero=` — filtered deep profile: summary,
/// role breakdown, full map table, top 20 friends, top 20 foes, awards, party sizes, and hero pool.
/// Only `200 OK` responses are cached in [`ResponseCache`]; unknown players (`404`) never pollute
/// the bounded cache.
pub async fn player_deep(
    State(s): State<AppState>,
    Path(toon): Path<String>,
    Query(f): Query<PlayerDeepFilter>,
) -> Resp {
    reject_nul("toon", &toon)?;
    reject_nul_opt("map", &f.map)?;
    reject_nul_opt("hero", &f.hero)?;
    validate_dates(&f.from, &f.to)?;
    let map = non_empty(&f.map);
    let from = non_empty(&f.from);
    let to = non_empty(&f.to);
    let hero = non_empty(&f.hero);
    let cache_key = json!(["player_deep", &toon, f.mode, map, from, to, hero]).to_string();

    cached_response(&s, cache_key, || async {
        // Single round-trip: combine existence check, all player aggregates, peers (served via
        // `match_players_cover_analytics_idx` Index Only Scan), and `party_sizes` from `base`
        // so we never scan `match_players_toon_match_idx` a second time.
        let (found, body): (bool, J) = sqlx::query_as(
            "WITH base AS MATERIALIZED (
                SELECT mp.match_id, mp.team, mp.win, mp.hero,
                       mp.kills, mp.deaths, mp.takedowns,
                       mp.hero_damage, mp.healing, mp.experience, mp.apm,
                       m.map, m.length, m.played_at,
                       mp.assists,
                       mp.siege_damage,
                       mp.awards,
                       mp.party_size
                FROM match_players mp
                JOIN matches m ON m.id = mp.match_id
                WHERE mp.toon_handle = $1
                  AND ($2::int IS NULL OR m.mode = $2)
                  AND ($3::text IS NULL OR m.map = $3)
                  AND ($4::timestamptz IS NULL OR m.played_at >= $4::timestamptz)
                  AND ($5::timestamptz IS NULL OR m.played_at <  $5::timestamptz)
                  AND ($6::text IS NULL OR mp.hero = $6)
             ),
             dh AS (
                SELECT DISTINCT ON (name) name, role
                FROM dim_heroes
                WHERE locale = 'enus' AND role IS NOT NULL AND role <> ''
                ORDER BY name, id
             ),
             tot AS (
                SELECT count(*)::bigint AS games,
                       count(*) FILTER (WHERE win)::bigint AS wins,
                       COALESCE(round(avg(kills)::numeric, 1), 0) AS kills,
                       COALESCE(round(avg(deaths)::numeric, 1), 0) AS deaths,
                       COALESCE(round(avg(COALESCE(assists, GREATEST(0, COALESCE(takedowns, 0) - COALESCE(kills, 0))::float8))::numeric, 1), 0) AS assists,
                       COALESCE(round(avg(hero_damage)::numeric, 0), 0) AS avg_hero_dmg,
                       COALESCE(round(avg(siege_damage)::numeric, 0), 0) AS avg_siege_dmg,
                       COALESCE(round(avg(healing)::numeric, 0), 0) AS avg_healing,
                       COALESCE(round(avg(experience)::numeric, 0), 0) AS avg_xp,
                       round(avg(apm)::numeric, 0) AS avg_apm,
                       count(*) FILTER (WHERE awards @> ARRAY['EndOfMatchAwardMVPBoolean']::text[])::bigint AS mvp_count
                FROM base
             ),
             peers AS MATERIALIZED (
                SELECT o.toon_handle AS toon,
                       (o.team = b.team) AS is_friend,
                       (array_agg(o.name ORDER BY b.played_at DESC NULLS LAST) FILTER (WHERE o.name IS NOT NULL))[1] AS name,
                       count(*)::bigint AS games,
                       count(*) FILTER (WHERE b.win)::bigint AS wins,
                       max(b.played_at) AS last_seen
                FROM base b
                JOIN match_players o
                  ON o.match_id = b.match_id
                 AND o.toon_handle <> $1
                 AND o.team IS NOT NULL
                 AND b.team IS NOT NULL
                GROUP BY o.toon_handle, (o.team = b.team)
             )
             SELECT
                (EXISTS (SELECT 1 FROM players WHERE toon_handle = $1)
                 OR EXISTS (SELECT 1 FROM match_players WHERE toon_handle = $1)),
                jsonb_build_object(
                'summary', (
                    SELECT jsonb_build_object(
                        'games', games,
                        'wins', wins,
                        'kills', kills,
                        'deaths', deaths,
                        'assists', assists,
                        'avg_hero_dmg', avg_hero_dmg,
                        'avg_siege_dmg', avg_siege_dmg,
                        'avg_healing', avg_healing,
                        'avg_xp', avg_xp,
                        'avg_apm', avg_apm,
                        'mvp_count', mvp_count,
                        'mvp_rate', CASE WHEN games > 0 THEN round((mvp_count::numeric * 100.0) / games, 1) ELSE 0 END
                    ) FROM tot
                ),
                'roles', COALESCE((
                    SELECT jsonb_agg(r ORDER BY r.games DESC, r.role ASC) FROM (
                        SELECT dh.role,
                               count(*)::bigint AS games,
                               count(*) FILTER (WHERE b.win)::bigint AS wins,
                               COALESCE(round(avg(b.kills)::numeric, 1), 0) AS kills,
                               COALESCE(round(avg(b.deaths)::numeric, 1), 0) AS deaths,
                               COALESCE(round(avg(COALESCE(b.assists, GREATEST(0, COALESCE(b.takedowns, 0) - COALESCE(b.kills, 0))::float8))::numeric, 1), 0) AS assists,
                               COALESCE(round(avg(b.hero_damage)::numeric, 0), 0) AS avg_hero_dmg,
                               COALESCE(round(avg(b.healing)::numeric, 0), 0) AS avg_healing,
                               COALESCE(round(avg(b.experience)::numeric, 0), 0) AS avg_xp
                        FROM base b
                        JOIN dh ON dh.name = b.hero
                        GROUP BY dh.role
                    ) r
                ), '[]'::jsonb),
                'maps', COALESCE((
                    SELECT jsonb_agg(mp ORDER BY mp.games DESC, mp.map ASC) FROM (
                        SELECT b.map,
                               count(*)::bigint AS games,
                               count(*) FILTER (WHERE b.win)::bigint AS wins,
                               COALESCE(round(avg(b.kills)::numeric, 1), 0) AS kills,
                               COALESCE(round(avg(b.deaths)::numeric, 1), 0) AS deaths,
                               COALESCE(round(avg(COALESCE(b.assists, GREATEST(0, COALESCE(b.takedowns, 0) - COALESCE(b.kills, 0))::float8))::numeric, 1), 0) AS assists,
                               COALESCE(round(avg(b.length)::numeric, 0), 0) AS avg_length
                        FROM base b
                        WHERE b.map IS NOT NULL
                        GROUP BY b.map
                    ) mp
                ), '[]'::jsonb),
                'friends', COALESCE((
                    SELECT jsonb_agg(fr ORDER BY fr.games DESC, fr.wins DESC, fr.toon ASC) FROM (
                        SELECT toon, name, games, wins, last_seen
                        FROM peers
                        WHERE is_friend
                        ORDER BY games DESC, wins DESC, toon ASC
                        LIMIT 20
                    ) fr
                ), '[]'::jsonb),
                'foes', COALESCE((
                    SELECT jsonb_agg(fo ORDER BY fo.games DESC, fo.wins DESC, fo.toon ASC) FROM (
                        SELECT toon, name, games, wins, last_seen
                        FROM peers
                        WHERE NOT is_friend
                        ORDER BY games DESC, wins DESC, toon ASC
                        LIMIT 20
                    ) fo
                ), '[]'::jsonb),
                'awards', COALESCE((
                    SELECT jsonb_agg(aw ORDER BY aw.count DESC, aw.award ASC) FROM (
                        SELECT a.award,
                               count(*)::bigint AS count,
                               CASE WHEN (SELECT games FROM tot) > 0
                                    THEN round((count(*)::numeric * 100.0) / (SELECT games FROM tot), 1)
                                    ELSE 0 END AS rate
                        FROM base b,
                             LATERAL unnest(b.awards) AS a(award)
                        GROUP BY a.award
                    ) aw
                ), '[]'::jsonb),
                'heroes', COALESCE((
                    SELECT jsonb_agg(h ORDER BY h.games DESC, h.wins DESC, h.hero ASC) FROM (
                        SELECT b.hero,
                               count(*)::bigint AS games,
                               count(*) FILTER (WHERE b.win)::bigint AS wins,
                               COALESCE(round(avg(b.kills)::numeric, 1), 0) AS kills,
                               COALESCE(round(avg(b.deaths)::numeric, 1), 0) AS deaths,
                               COALESCE(round(avg(COALESCE(b.assists, GREATEST(0, COALESCE(b.takedowns, 0) - COALESCE(b.kills, 0))::float8))::numeric, 1), 0) AS assists,
                               COALESCE(round(avg(b.hero_damage)::numeric, 0), 0) AS avg_hero_dmg,
                               COALESCE(round(avg(b.experience)::numeric, 0), 0) AS avg_xp
                        FROM base b
                        WHERE b.hero IS NOT NULL
                        GROUP BY b.hero
                    ) h
                ), '[]'::jsonb),
                'party_sizes', COALESCE((
                    SELECT jsonb_agg(ps ORDER BY ps.party_size ASC) FROM (
                        SELECT b.party_size,
                               count(*)::bigint AS games,
                               count(*) FILTER (WHERE b.win)::bigint AS wins
                        FROM base b
                        WHERE b.party_size IS NOT NULL
                        GROUP BY b.party_size
                    ) ps
                ), '[]'::jsonb)
             )",
        )
        .bind(&toon)
        .bind(f.mode)
        .bind(map)
        .bind(from)
        .bind(to)
        .bind(hero)
        .fetch_one(&s.db)
        .await
        .map_err(db_err)?;

        if !found {
            return Err((
                StatusCode::NOT_FOUND,
                crate::api_error::body(code!("unknown_player")),
            ));
        }
        Ok(body)
    })
    .await
}

// ============================================================================
// 4. Death Heatmaps & Match XP / Vitals Enrichment
// ============================================================================

#[derive(Debug, Default, Clone, Deserialize)]
pub struct DeathMapFilter {
    pub hero: Option<String>,
    pub player: Option<String>,
    #[serde(default)]
    pub mine: bool,
    pub mode: Option<i32>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub account: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DeathPoint {
    pub x: f64,
    pub y: f64,
    pub team: i32,
    pub hero: String,
    pub time_s: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct DeathBounds {
    pub min_x: f64,
    pub max_x: f64,
    pub min_y: f64,
    pub max_y: f64,
}

#[derive(sqlx::FromRow)]
struct DeathPlayerRow {
    match_id: i64,
    team: Option<i32>,
    hero: Option<String>,
    deaths: Option<J>,
}

/// Converts a raw `PlayerDeath` coordinate (fixed-point × 4096 from storm-stats) to map tiles.
fn death_coord(raw: f64) -> f64 {
    round2(raw / DEATH_FIXED_POINT)
}

/// Buckets death points into spatial grid cells when the point count exceeds
/// [`DEATH_BUCKET_THRESHOLD`] (400), preserving exact points below the threshold. Starts at
/// `0.5`-tile cells and only widens (`1.0`, `2.0`, `4.0`) if points are so scattered across the
/// map that more than [`MAX_BUCKETED_DEATH_POINTS`] cells would be emitted. Exact sum of weights
/// is always conserved.
pub fn bucket_death_points(points: Vec<DeathPoint>) -> Vec<DeathPoint> {
    if points.len() <= DEATH_BUCKET_THRESHOLD {
        return points;
    }

    struct Bucket {
        sum_x: f64,
        sum_y: f64,
        sum_time: f64,
        count: u32,
        hero: String,
    }

    let mut cell = DEATH_BUCKET_BASE_CELL;
    let mut grouped: HashMap<(i32, i64, i64), Bucket> = HashMap::new();
    loop {
        grouped.clear();
        for p in &points {
            let cx = (p.x / cell).round() as i64;
            let cy = (p.y / cell).round() as i64;
            let w = p.weight.unwrap_or(1);
            let wf = f64::from(w);
            grouped
                .entry((p.team, cx, cy))
                .and_modify(|b| {
                    b.sum_x += p.x * wf;
                    b.sum_y += p.y * wf;
                    b.sum_time += p.time_s * wf;
                    b.count = b.count.saturating_add(w);
                })
                .or_insert_with(|| Bucket {
                    sum_x: p.x * wf,
                    sum_y: p.y * wf,
                    sum_time: p.time_s * wf,
                    count: w,
                    hero: p.hero.clone(),
                });
        }
        if grouped.len() <= MAX_BUCKETED_DEATH_POINTS || cell >= 16.0 {
            break;
        }
        cell *= 2.0;
    }

    let mut out: Vec<DeathPoint> = grouped
        .into_iter()
        .map(|((team, _, _), b)| {
            let n = f64::from(b.count.max(1));
            DeathPoint {
                x: round2(b.sum_x / n),
                y: round2(b.sum_y / n),
                team,
                hero: b.hero,
                time_s: round1(b.sum_time / n),
                weight: Some(b.count),
            }
        })
        .collect();
    out.sort_by(|a, b| {
        b.weight
            .cmp(&a.weight)
            .then_with(|| a.team.cmp(&b.team))
            .then_with(|| a.x.total_cmp(&b.x))
            .then_with(|| a.y.total_cmp(&b.y))
    });
    out
}

/// `GET /api/maps/{map}/deaths?hero=&player=&mine=&mode=&from=&to=&account=` — death coordinate
/// heatmap points for `{map}`, capped at the latest 250 matching games / 4,000 raw deaths and
/// spatially bucketed when more than 400 points would be emitted.
pub async fn map_deaths(
    State(s): State<AppState>,
    Path(map): Path<String>,
    Query(f): Query<DeathMapFilter>,
) -> Resp {
    reject_nul("map", &map)?;
    reject_nul_opt("hero", &f.hero)?;
    reject_nul_opt("player", &f.player)?;
    reject_nul_opt("account", &f.account)?;
    validate_dates(&f.from, &f.to)?;
    let toons = operator_toons(&s).await;
    let hero = non_empty(&f.hero);
    let player = non_empty(&f.player);
    let account = non_empty(&f.account);
    let cache_key = json!([
        "map_deaths",
        &map,
        hero,
        player,
        f.mine,
        f.mode,
        non_empty(&f.from),
        non_empty(&f.to),
        account,
        &toons,
    ])
    .to_string();

    cached_response(&s, cache_key, || async {
        let rows: Vec<DeathPlayerRow> = sqlx::query_as(
            "WITH ops AS (
                SELECT lower(jsonb_array_elements_text(value)) AS name
                FROM app_settings WHERE key = 'operator_names'
             ),
             recent_matches AS (
                SELECT m.id, m.played_at
                FROM matches m
                WHERE m.map = $1
                  AND ($2::int IS NULL OR m.mode = $2)
                  AND ($3::timestamptz IS NULL OR m.played_at >= $3::timestamptz)
                  AND ($4::timestamptz IS NULL OR m.played_at <  $4::timestamptz)
                  AND EXISTS (
                      SELECT 1 FROM match_players p
                      WHERE p.match_id = m.id
                        AND ($5::text IS NULL OR p.hero = $5)
                        AND ($6::text IS NULL OR p.toon_handle = $6)
                        AND (NOT $7::bool OR (lower(p.name) IN (SELECT name FROM ops) OR p.toon_handle = ANY($9::text[])))
                        AND ($8::text IS NULL OR (lower(p.name) = lower($8) OR (p.toon_handle = ANY($9::text[]) AND 'toon:' || p.toon_handle = $8)))
                  )
                ORDER BY m.played_at DESC NULLS LAST, m.id DESC
                LIMIT $10
             )
             SELECT mp.match_id,
                    mp.team,
                    mp.hero,
                    CASE WHEN COALESCE(mp.deaths, 1) > 0 THEN mp.data->'deaths' ELSE NULL END AS deaths
             FROM recent_matches rm
             JOIN match_players mp ON mp.match_id = rm.id
             WHERE ($5::text IS NULL OR mp.hero = $5)
               AND ($6::text IS NULL OR mp.toon_handle = $6)
               AND (NOT $7::bool OR (lower(mp.name) IN (SELECT name FROM ops) OR mp.toon_handle = ANY($9::text[])))
               AND ($8::text IS NULL OR (lower(mp.name) = lower($8) OR (mp.toon_handle = ANY($9::text[]) AND 'toon:' || mp.toon_handle = $8)))
             ORDER BY rm.played_at DESC NULLS LAST, rm.id DESC, mp.id ASC",
        )
        .bind(&map)
        .bind(f.mode)
        .bind(non_empty(&f.from))
        .bind(non_empty(&f.to))
        .bind(hero)
        .bind(player)
        .bind(f.mine)
        .bind(account)
        .bind(&toons)
        .bind(MAX_DEATH_MATCHES)
        .fetch_all(&s.db)
        .await
        .map_err(db_err)?;

        let mut seen_matches: HashSet<i64> = HashSet::new();
        let mut total_deaths: i64 = 0;
        let mut points: Vec<DeathPoint> = Vec::new();
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;

        for row in rows {
            seen_matches.insert(row.match_id);
            let team = row.team.unwrap_or(0);
            let hero_name = row.hero.unwrap_or_default();
            let Some(arr) = row.deaths.as_ref().and_then(J::as_array) else {
                continue;
            };
            for d in arr {
                let (Some(rx), Some(ry)) = (json_num(&d["x"]), json_num(&d["y"])) else {
                    continue;
                };
                total_deaths += 1;
                if points.len() >= MAX_DEATH_POINTS {
                    continue;
                }
                let x = death_coord(rx);
                let y = death_coord(ry);
                let time_s = round1(json_num(&d["time"]).unwrap_or(0.0));
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
                points.push(DeathPoint {
                    x,
                    y,
                    team,
                    hero: hero_name.clone(),
                    time_s,
                    weight: None,
                });
            }
        }

        let bounds = if points.is_empty() {
            DeathBounds {
                min_x: 0.0,
                max_x: 0.0,
                min_y: 0.0,
                max_y: 0.0,
            }
        } else {
            DeathBounds {
                min_x,
                max_x,
                min_y,
                max_y,
            }
        };
        let points = bucket_death_points(points);

        Ok(json!({
            "map": map,
            "matches": seen_matches.len(),
            "total_deaths": total_deaths,
            "bounds": bounds,
            "points": points,
        }))
    })
    .await
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct TeamXpTotals {
    pub minion: f64,
    pub creep: f64,
    pub structure: f64,
    pub hero: f64,
    pub trickle: f64,
    pub total: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct MatchXpBreakdown {
    pub team0: TeamXpTotals,
    pub team1: TeamXpTotals,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct PlayerVitals {
    pub time_spent_dead: f64,
    pub dead_pct: f64,
    pub regen_globes: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct MatchExtras {
    pub xp_breakdown: MatchXpBreakdown,
    pub vitals: BTreeMap<String, PlayerVitals>,
}

/// Pure helper extracting per-team end-of-game XP totals from `matches.data->'XPBreakdown'` and
/// per-player vitals (`time_spent_dead`, `dead_pct`, `regen_globes`) from `players` + `match.length`.
///
/// `XPBreakdown` entries produced by `storm-stats` (`PeriodicXPBreakdown` + trailing
/// `EndOfGameXPBreakdown`) are cumulative snapshots; this picks the latest snapshot (highest
/// `time`, preferring later array index on ties) for each team (`0` and `1`).
pub fn extract_match_extras(match_json: &J, players_json: &J) -> MatchExtras {
    let mut latest_xp: [Option<(f64, TeamXpTotals)>; 2] = [None, None];
    if let Some(arr) = match_json.get("XPBreakdown").and_then(J::as_array) {
        for entry in arr {
            let Some(obj) = entry.as_object() else {
                continue;
            };
            let team = match obj.get("team").and_then(json_num) {
                Some(t) if (t - 0.0).abs() < f64::EPSILON => 0usize,
                Some(t) if (t - 1.0).abs() < f64::EPSILON => 1usize,
                _ => continue,
            };
            let Some(bd) = obj.get("breakdown").and_then(J::as_object) else {
                continue;
            };
            let time = obj.get("time").and_then(json_num).unwrap_or(0.0);
            let read_xp = |k: &str| bd.get(k).and_then(json_num).map(f64::round).unwrap_or(0.0);
            let minion = read_xp("MinionXP");
            let creep = read_xp("CreepXP");
            let structure = read_xp("StructureXP");
            let hero = read_xp("HeroXP");
            let trickle = read_xp("TrickleXP");
            let total = (minion + creep + structure + hero + trickle).round();
            let replace = latest_xp[team]
                .as_ref()
                .is_none_or(|(prev_t, _)| time >= *prev_t);
            if replace {
                latest_xp[team] = Some((
                    time,
                    TeamXpTotals {
                        minion,
                        creep,
                        structure,
                        hero,
                        trickle,
                        total,
                    },
                ));
            }
        }
    }

    let match_length = match_json.get("length").and_then(json_num).unwrap_or(0.0);
    let mut vitals = BTreeMap::new();
    if let Some(players) = players_json.as_object() {
        for (toon, p) in players {
            let time_spent_dead = p
                .get("gameStats")
                .and_then(|gs| gs.get("TimeSpentDead"))
                .and_then(json_num)
                .map(round1)
                .unwrap_or(0.0);
            let len = if match_length > 0.0 {
                match_length
            } else {
                p.get("length").and_then(json_num).unwrap_or(0.0)
            };
            let dead_pct = if len > 0.0 {
                round1((time_spent_dead / len * 100.0).clamp(0.0, 100.0))
            } else {
                0.0
            };
            let regen_globes = p
                .get("globes")
                .and_then(|g| g.get("count"))
                .and_then(J::as_u64)
                .unwrap_or(0);
            vitals.insert(
                toon.clone(),
                PlayerVitals {
                    time_spent_dead,
                    dead_pct,
                    regen_globes,
                },
            );
        }
    }

    MatchExtras {
        xp_breakdown: MatchXpBreakdown {
            team0: latest_xp[0].take().map(|(_, t)| t).unwrap_or_default(),
            team1: latest_xp[1].take().map(|(_, t)| t).unwrap_or_default(),
        },
        vitals,
    }
}

// ============================================================================
// 5. Draft Meta Analytics
// ============================================================================

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DraftMetaHero {
    pub hero: String,
    pub games: i64,
    pub wins: i64,
    pub win_rate: f64,
    pub bans: i64,
    pub ban_rate: f64,
    pub pick_rate: f64,
    pub popularity: f64,
    pub early_picks: i64,
    pub early_wins: i64,
    pub late_picks: i64,
    pub late_wins: i64,
    /// Centered impact score: `popularity * (win_rate - 50.0) / 100.0` (0.0 when unpicked).
    pub influence: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DraftMetaEnvelope {
    pub total_draft_games: i64,
    pub heroes: Vec<DraftMetaHero>,
}

/// Input representation of one draft match for pure aggregation (`aggregate_draft_meta`).
#[derive(Debug, Clone)]
pub struct DraftGameInput {
    pub winner: Option<i32>,
    pub bans: J,
    pub picks: J,
    /// `(hero, win)` from `match_players` for this match.
    pub players: Vec<(String, bool)>,
}

/// Resolves a 4-letter HotS hero attribute code (e.g. `"Crus"` -> `"Johanna"`) via
/// `storm_stats::constants::hero_attribute()`. Returns `None` for empty/skipped ban slots.
pub fn resolve_ban_hero(code: &str) -> Option<String> {
    let trimmed = code.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return None;
    }
    let resolved = storm_stats::constants::hero_attribute()
        .get(trimmed)
        .and_then(J::as_str)
        .unwrap_or(trimmed);
    (!resolved.is_empty()).then(|| resolved.to_owned())
}

/// Computes draft meta statistics across `games`.
///
/// Draft rotation split matches HotS standard draft (`storm_stats::process::draft`):
/// - First-pick team (`picks.first`): indices `0, 1, 2` are `early_picks`, `3, 4` are `late_picks`.
/// - Second-pick team: indices `0, 1` are `early_picks`, `2, 3, 4` are `late_picks`.
/// - `influence = round1(popularity * (win_rate - 50.0) / 100.0)` when `games > 0`, else `0.0`.
pub fn aggregate_draft_meta(games: &[DraftGameInput]) -> DraftMetaEnvelope {
    #[derive(Default)]
    struct Acc {
        games: i64,
        wins: i64,
        bans: i64,
        early_picks: i64,
        early_wins: i64,
        late_picks: i64,
        late_wins: i64,
    }

    let mut total_draft_games: i64 = 0;
    let mut by_hero: HashMap<String, Acc> = HashMap::new();

    for g in games {
        let mut game_bans: Vec<String> = Vec::new();
        for side in ["0", "1"] {
            if let Some(arr) = g.bans.get(side).and_then(J::as_array) {
                for b in arr {
                    if let Some(code) = b.get("hero").and_then(J::as_str) {
                        if let Some(hero) = resolve_ban_hero(code) {
                            game_bans.push(hero);
                        }
                    }
                }
            }
        }
        let has_picks = ["0", "1"].iter().any(|side| {
            g.picks
                .get(*side)
                .and_then(J::as_array)
                .is_some_and(|a| !a.is_empty())
        });
        if game_bans.is_empty() && !has_picks {
            continue;
        }
        total_draft_games += 1;

        for hero in game_bans {
            by_hero.entry(hero).or_default().bans += 1;
        }

        for (hero, win) in &g.players {
            if hero.is_empty() {
                continue;
            }
            let e = by_hero.entry(hero.clone()).or_default();
            e.games += 1;
            if *win {
                e.wins += 1;
            }
        }

        let first_team = g.picks.get("first").and_then(J::as_i64);
        for (side_idx, side_key) in [(0i64, "0"), (1i64, "1")] {
            let Some(arr) = g.picks.get(side_key).and_then(J::as_array) else {
                continue;
            };
            let early_cutoff = if first_team == Some(side_idx) { 3 } else { 2 };
            let team_won = g.winner.is_some_and(|w| i64::from(w) == side_idx);
            for (slot, val) in arr.iter().enumerate() {
                let Some(hero) = val.as_str().filter(|s| !s.is_empty()) else {
                    continue;
                };
                let e = by_hero.entry(hero.to_owned()).or_default();
                if slot < early_cutoff {
                    e.early_picks += 1;
                    if team_won {
                        e.early_wins += 1;
                    }
                } else {
                    e.late_picks += 1;
                    if team_won {
                        e.late_wins += 1;
                    }
                }
            }
        }
    }

    let mut heroes: Vec<DraftMetaHero> = by_hero
        .into_iter()
        .map(|(hero, a)| {
            let win_rate = pct1(a.wins, a.games);
            let ban_rate = pct1(a.bans, total_draft_games);
            let pick_rate = pct1(a.games, total_draft_games);
            let popularity = pct1(a.games + a.bans, total_draft_games).min(100.0);
            let influence = if a.games > 0 {
                round1(popularity * (win_rate - 50.0) / 100.0)
            } else {
                0.0
            };
            DraftMetaHero {
                hero,
                games: a.games,
                wins: a.wins,
                win_rate,
                bans: a.bans,
                ban_rate,
                pick_rate,
                popularity,
                early_picks: a.early_picks,
                early_wins: a.early_wins,
                late_picks: a.late_picks,
                late_wins: a.late_wins,
                influence,
            }
        })
        .collect();

    heroes.sort_by(|a, b| {
        b.popularity
            .total_cmp(&a.popularity)
            .then_with(|| b.games.cmp(&a.games))
            .then_with(|| b.win_rate.total_cmp(&a.win_rate))
            .then_with(|| a.hero.cmp(&b.hero))
    });

    DraftMetaEnvelope {
        total_draft_games,
        heroes,
    }
}

/// `GET /api/draft-meta?mode=&map=&from=&to=&account=` — pick/ban/popularity/influence and
/// early-vs-late rotation stats across draft matches.
pub async fn draft_meta(State(s): State<AppState>, Query(f): Query<MatchFilter>) -> Resp {
    reject_nul_opt("map", &f.map)?;
    reject_nul_opt("account", &f.account)?;
    validate_dates(&f.from, &f.to)?;
    let toons = operator_toons(&s).await;
    let cache_key = json!([
        "draft_meta",
        f.mode,
        non_empty(&f.map),
        non_empty(&f.from),
        non_empty(&f.to),
        f.mine,
        non_empty(&f.account),
        &toons,
    ])
    .to_string();

    cached_response(&s, cache_key, || async {
        #[derive(sqlx::FromRow)]
        struct DraftCombinedRow {
            winner: Option<i32>,
            bans: Option<J>,
            picks: Option<J>,
            heroes: Option<Vec<String>>,
            wins: Option<Vec<bool>>,
        }

        // Read pre-extracted `bans_json`/`picks_json` stored generated columns (migration 0030)
        // so PostgreSQL never detoasts `matches.data` blobs, and Hash Join against the covering
        // `match_players_cover_analytics_idx` Index Only Scan instead of 1,600 lateral lookups.
        let draft_rows: Vec<DraftCombinedRow> = sqlx::query_as(
            "WITH ops AS (
                SELECT lower(jsonb_array_elements_text(value)) AS name
                FROM app_settings WHERE key = 'operator_names'
             )
             SELECT m.winner, m.bans_json AS bans, m.picks_json AS picks, p.heroes, p.wins
             FROM matches m
             LEFT JOIN (
                SELECT mp.match_id,
                       array_agg(mp.hero) AS heroes,
                       array_agg(COALESCE(mp.win, false)) AS wins
                FROM match_players mp
                WHERE mp.hero IS NOT NULL
                GROUP BY mp.match_id
             ) p ON p.match_id = m.id
             WHERE (m.mode IS NULL OR m.mode NOT IN (50001, 50021, 50031, 50041))
               AND (m.bans_json IS NOT NULL OR m.picks_json IS NOT NULL)
               AND ($1::int IS NULL OR m.mode = $1)
               AND ($2::text IS NULL OR m.map = $2)
               AND ($3::timestamptz IS NULL OR m.played_at >= $3::timestamptz)
               AND ($4::timestamptz IS NULL OR m.played_at <  $4::timestamptz)
               AND (
                   (NOT $5::bool AND $6::text IS NULL)
                   OR EXISTS (
                       SELECT 1 FROM match_players p2
                       WHERE p2.match_id = m.id
                         AND (NOT $5::bool OR (lower(p2.name) IN (SELECT name FROM ops) OR p2.toon_handle = ANY($7::text[])))
                         AND ($6::text IS NULL OR (lower(p2.name) = lower($6) OR (p2.toon_handle = ANY($7::text[]) AND 'toon:' || p2.toon_handle = $6)))
                   )
               )",
        )
        .bind(f.mode)
        .bind(non_empty(&f.map))
        .bind(non_empty(&f.from))
        .bind(non_empty(&f.to))
        .bind(f.mine)
        .bind(non_empty(&f.account))
        .bind(&toons)
        .fetch_all(&s.db)
        .await
        .map_err(db_err)?;

        let inputs: Vec<DraftGameInput> = draft_rows
            .into_iter()
            .map(|r| {
                let players = match (r.heroes, r.wins) {
                    (Some(heroes), Some(wins)) => heroes.into_iter().zip(wins).collect(),
                    _ => Vec::new(),
                };
                DraftGameInput {
                    winner: r.winner,
                    bans: r.bans.unwrap_or(J::Null),
                    picks: r.picks.unwrap_or(J::Null),
                    players,
                }
            })
            .collect();

        Ok(json!(aggregate_draft_meta(&inputs)))
    })
    .await
}

// ============================================================================
// 6. Storm League Rank History & Local Performance Score (0–100)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Serialize, sqlx::FromRow)]
pub struct RankHistoryEntry {
    pub id: i64,
    pub rank_name: Option<String>,
    pub total_points: Option<i32>,
    pub points_delta: Option<i32>,
    pub promotion_required: Option<i32>,
    pub read_at: DateTime<Utc>,
    pub match_id: Option<i64>,
    pub map: Option<String>,
    pub hero: Option<String>,
    pub win: Option<bool>,
    pub played_at: Option<DateTime<Utc>>,
}

/// `GET /api/rank/history` — chronological Storm League rank readings (`status = 'valide'`),
/// enriched with linked match map, operator hero, and win/loss when available. Cached in
/// [`ResponseCache`] and invalidated immediately via `DataVersion.ranked_version` when
/// `ranked_results` changes.
pub async fn rank_history(State(s): State<AppState>) -> Resp {
    let toons = operator_toons(&s).await;
    let cache_key = json!(["rank_history", &toons]).to_string();

    cached_response(&s, cache_key, || async {
        let entries: Vec<RankHistoryEntry> = sqlx::query_as(
            "WITH ops AS (
                SELECT lower(jsonb_array_elements_text(value)) AS name
                FROM app_settings WHERE key = 'operator_names'
             )
             SELECT r.id,
                    r.rank_name,
                    r.total_points,
                    r.points_delta,
                    r.promotion_required,
                    r.read_at,
                    m.id AS match_id,
                    m.map,
                    me.hero,
                    me.win,
                    m.played_at
             FROM ranked_results r
             LEFT JOIN LATERAL (
                SELECT m.id, m.map, m.played_at
                FROM matches m
                WHERE m.id = r.match_id
                   OR (r.match_fingerprint IS NOT NULL AND m.fingerprint = r.match_fingerprint)
                ORDER BY (m.id = r.match_id) DESC
                LIMIT 1
             ) m ON true
             LEFT JOIN LATERAL (
                SELECT p.hero, p.win
                FROM match_players p
                WHERE p.match_id = m.id
                  AND (lower(p.name) IN (SELECT name FROM ops) OR p.toon_handle = ANY($1::text[]))
                ORDER BY (p.toon_handle = ANY($1::text[])) DESC, p.team, p.id
                LIMIT 1
             ) me ON m.id IS NOT NULL
             WHERE r.status = 'valide'
             ORDER BY COALESCE(m.played_at, r.read_at) ASC, r.id ASC",
        )
        .bind(&toons)
        .fetch_all(&s.db)
        .await
        .map_err(db_err)?;

        Ok(json!({ "entries": entries }))
    })
    .await
}

/// Normalized per-minute / ratio performance metrics for one player in one match.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlayerPerfStats {
    pub hero: String,
    pub role: Option<String>,
    pub kda: f64,
    pub deaths_per_min: f64,
    pub hero_dmg_per_min: f64,
    pub siege_dmg_per_min: f64,
    pub healing_per_min: f64,
    pub dmg_taken_per_min: f64,
    pub xp_per_min: f64,
}

/// Mean and standard deviation for a single performance metric.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MetricBaseline {
    pub mean: f64,
    pub stddev: f64,
}

impl MetricBaseline {
    pub const fn new(mean: f64, stddev: f64) -> Self {
        Self { mean, stddev }
    }

    fn from_values(vals: &[f64]) -> Self {
        if vals.is_empty() {
            return Self::default();
        }
        let n = vals.len() as f64;
        let mean = vals.iter().sum::<f64>() / n;
        let var = vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n;
        Self {
            mean,
            stddev: var.sqrt(),
        }
    }
}

/// Baseline distribution (hero archive averages or within-match fallback) for `compute_score`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PerfBaselines {
    pub kda: MetricBaseline,
    pub deaths_per_min: MetricBaseline,
    pub hero_dmg_per_min: MetricBaseline,
    pub siege_dmg_per_min: MetricBaseline,
    pub healing_per_min: MetricBaseline,
    pub dmg_taken_per_min: MetricBaseline,
    pub xp_per_min: MetricBaseline,
}

impl PerfBaselines {
    /// Builds within-match baselines across all players in a match (fallback when the local
    /// archive has fewer than 5 games for a hero).
    pub fn from_match(players: &[PlayerPerfStats]) -> Self {
        let collect = |f: fn(&PlayerPerfStats) -> f64| -> MetricBaseline {
            let vals: Vec<f64> = players.iter().map(f).collect();
            MetricBaseline::from_values(&vals)
        };
        Self {
            kda: collect(|p| p.kda),
            deaths_per_min: collect(|p| p.deaths_per_min),
            hero_dmg_per_min: collect(|p| p.hero_dmg_per_min),
            siege_dmg_per_min: collect(|p| p.siege_dmg_per_min),
            healing_per_min: collect(|p| p.healing_per_min),
            dmg_taken_per_min: collect(|p| p.dmg_taken_per_min),
            xp_per_min: collect(|p| p.xp_per_min),
        }
    }
}

fn metric_z(value: f64, base: MetricBaseline) -> f64 {
    if !value.is_finite() || !base.mean.is_finite() {
        return 0.0;
    }
    let denom = if base.stddev.is_finite() && base.stddev > 1e-6 {
        base.stddev
    } else if base.mean.abs() > 1e-6 {
        // Fallback spread (~35% CV) when sample variance is zero.
        base.mean.abs() * 0.35
    } else {
        return 0.0;
    };
    ((value - base.mean) / denom).clamp(-3.0, 3.0)
}

/// Role-aware weights for `(kda, deaths_per_min, hero_dmg, siege_dmg, healing, dmg_taken, xp)`.
fn role_weights(role: Option<&str>) -> [f64; 7] {
    let r = role.unwrap_or("").trim().to_ascii_lowercase();
    if r.contains("healer") || r.contains("support") {
        [0.20, 0.20, 0.10, 0.05, 0.35, 0.00, 0.10]
    } else if r.contains("tank") {
        [0.22, 0.23, 0.12, 0.06, 0.00, 0.25, 0.12]
    } else if r.contains("bruiser") || r.contains("warrior") {
        [0.18, 0.17, 0.18, 0.14, 0.00, 0.15, 0.18]
    } else if r.contains("specialist") {
        [0.15, 0.15, 0.18, 0.26, 0.00, 0.00, 0.26]
    } else {
        // Melee Assassin, Ranged Assassin, Assassin, or unknown role.
        [0.22, 0.18, 0.30, 0.15, 0.00, 0.00, 0.15]
    }
}

/// Deterministic **0–100** role-adjusted local performance score.
///
/// Computes role-weighted z-scores across KDA, inverted deaths/min, hero damage/min, siege/min,
/// healing/min (for healers/supports), damage taken/min (for tanks/bruisers), and XP/min against
/// `baselines`, then projects the composite z-score through a smooth logistic sigmoid centered at
/// 50 (`z = 0.0 -> 50`, `z = +1.0 -> 76`, `z = -1.0 -> 24`).
pub fn compute_score(stats: &PlayerPerfStats, baselines: &PerfBaselines) -> u8 {
    let weights = role_weights(stats.role.as_deref());
    let z = [
        metric_z(stats.kda, baselines.kda),
        -metric_z(stats.deaths_per_min, baselines.deaths_per_min),
        metric_z(stats.hero_dmg_per_min, baselines.hero_dmg_per_min),
        metric_z(stats.siege_dmg_per_min, baselines.siege_dmg_per_min),
        metric_z(stats.healing_per_min, baselines.healing_per_min),
        metric_z(stats.dmg_taken_per_min, baselines.dmg_taken_per_min),
        metric_z(stats.xp_per_min, baselines.xp_per_min),
    ];
    let mut weight_sum = 0.0;
    let mut weighted_z = 0.0;
    for (w, zi) in weights.into_iter().zip(z) {
        if w > 0.0 {
            weight_sum += w;
            weighted_z += w * zi;
        }
    }
    let composite = if weight_sum > 0.0 {
        weighted_z / weight_sum
    } else {
        0.0
    };
    let raw = 100.0 / (1.0 + (-composite * 1.15).exp());
    raw.round().clamp(0.0, 100.0) as u8
}

/// Extracts `PlayerPerfStats` for one player from match/player JSON objects.
pub fn extract_player_perf_stats(
    match_json: &J,
    player_json: &J,
    role: Option<String>,
) -> PlayerPerfStats {
    let length_s = match_json
        .get("length")
        .and_then(json_num)
        .or_else(|| player_json.get("length").and_then(json_num))
        .unwrap_or(0.0);
    let length_min = (length_s / 60.0).max(1.0);
    let gs = player_json.get("gameStats").unwrap_or(&J::Null);
    let num = |k: &str| gs.get(k).and_then(json_num).unwrap_or(0.0).max(0.0);

    let takedowns = num("Takedowns");
    let deaths = num("Deaths");
    let hero_dmg = num("HeroDamage");
    let siege_dmg = num("SiegeDamage");
    let healing = num("Healing") + num("ProtectionGivenToAllies");
    let dmg_taken = num("DamageTaken");
    let xp = num("ExperienceContribution");

    PlayerPerfStats {
        hero: player_json
            .get("hero")
            .and_then(J::as_str)
            .unwrap_or_default()
            .to_owned(),
        role,
        kda: takedowns / deaths.max(1.0),
        deaths_per_min: deaths / length_min,
        hero_dmg_per_min: hero_dmg / length_min,
        siege_dmg_per_min: siege_dmg / length_min,
        healing_per_min: healing / length_min,
        dmg_taken_per_min: dmg_taken / length_min,
        xp_per_min: xp / length_min,
    }
}

#[derive(sqlx::FromRow)]
struct HeroBaselineSqlRow {
    hero: String,
    sample_games: i64,
    kda_mean: Option<f64>,
    kda_sd: Option<f64>,
    deaths_mean: Option<f64>,
    deaths_sd: Option<f64>,
    hd_mean: Option<f64>,
    hd_sd: Option<f64>,
    sd_mean: Option<f64>,
    sd_sd: Option<f64>,
    heal_mean: Option<f64>,
    heal_sd: Option<f64>,
    dt_mean: Option<f64>,
    dt_sd: Option<f64>,
    xp_mean: Option<f64>,
    xp_sd: Option<f64>,
}

/// Computes a deterministic 0–100 role/hero-adjusted local performance score for each player in
/// `players_json`. Uses local archive averages (latest 200 games per hero) when the archive has at
/// least 5 games for that hero, and falls back gracefully to within-match comparison otherwise.
/// Per-hero `PerfBaselines` and `dim_heroes.role` lookups are cached in `cache` keyed by
/// [`DataVersion`] so repeat match-detail requests skip the baseline scan completely.
pub(crate) async fn performance_scores_for_match_with_ver(
    db: &PgPool,
    cache: &ResponseCache,
    pre_ver: Option<DataVersion>,
    match_json: &J,
    players_json: &J,
) -> Result<BTreeMap<String, u8>, sqlx::Error> {
    let Some(players_obj) = players_json.as_object() else {
        return Ok(BTreeMap::new());
    };
    if players_obj.is_empty() {
        return Ok(BTreeMap::new());
    }

    let mut heroes: Vec<String> = players_obj
        .values()
        .filter_map(|p| p.get("hero").and_then(J::as_str).map(str::to_owned))
        .filter(|h| !h.is_empty())
        .collect();
    heroes.sort();
    heroes.dedup();

    let hero_perf = if heroes.is_empty() {
        HashMap::new()
    } else {
        let ver = match pre_ver {
            Some(v) => v,
            None => current_data_version(db).await?,
        };
        let (mut merged, missing) = cache.get_perf_baselines(&ver, &heroes);
        if !missing.is_empty() {
            let roles_fut = sqlx::query_as::<_, (String, String)>(
                "SELECT DISTINCT ON (name) name, role
                 FROM dim_heroes
                 WHERE locale = 'enus' AND name = ANY($1) AND role IS NOT NULL AND role <> ''
                 ORDER BY name, id",
            )
            .bind(&missing)
            .fetch_all(db);

            let rows_fut = sqlx::query_as::<_, HeroBaselineSqlRow>(
                "SELECT h.hero,
                        count(*)::bigint AS sample_games,
                        avg(s.kda)::float8 AS kda_mean,
                        stddev_samp(s.kda)::float8 AS kda_sd,
                        avg(s.deaths_pm)::float8 AS deaths_mean,
                        stddev_samp(s.deaths_pm)::float8 AS deaths_sd,
                        avg(s.hd_pm)::float8 AS hd_mean,
                        stddev_samp(s.hd_pm)::float8 AS hd_sd,
                        avg(s.sd_pm)::float8 AS sd_mean,
                        stddev_samp(s.sd_pm)::float8 AS sd_sd,
                        avg(s.heal_pm)::float8 AS heal_mean,
                        stddev_samp(s.heal_pm)::float8 AS heal_sd,
                        avg(s.dt_pm)::float8 AS dt_mean,
                        stddev_samp(s.dt_pm)::float8 AS dt_sd,
                        avg(s.xp_pm)::float8 AS xp_mean,
                        stddev_samp(s.xp_pm)::float8 AS xp_sd
                 FROM unnest($1::text[]) AS h(hero)
                 JOIN LATERAL (
                    SELECT
                        (COALESCE(raw.takedowns, 0)::float8 / GREATEST(COALESCE(raw.deaths, 0)::float8, 1.0)) AS kda,
                        (COALESCE(raw.deaths, 0)::float8 / (raw.length / 60.0)) AS deaths_pm,
                        (COALESCE(raw.hero_damage, 0)::float8 / (raw.length / 60.0)) AS hd_pm,
                        (COALESCE(raw.siege_damage, 0.0) / (raw.length / 60.0)) AS sd_pm,
                        ((COALESCE(raw.healing, 0)::float8 + COALESCE(raw.protection_given, 0.0)) / (raw.length / 60.0)) AS heal_pm,
                        (COALESCE(raw.damage_taken, 0.0) / (raw.length / 60.0)) AS dt_pm,
                        (COALESCE(raw.experience, 0)::float8 / (raw.length / 60.0)) AS xp_pm
                    FROM (
                        SELECT mp.takedowns, mp.deaths, mp.hero_damage, mp.healing, mp.experience,
                               mp.siege_damage, mp.protection_given, mp.damage_taken, m.length
                        FROM match_players mp
                        JOIN matches m ON m.id = mp.match_id
                        WHERE mp.hero = h.hero AND m.length > 60
                        ORDER BY m.played_at DESC NULLS LAST, mp.id DESC
                        LIMIT 200
                    ) raw
                 ) s ON true
                 GROUP BY h.hero",
            )
            .bind(&missing)
            .fetch_all(db);

            let (roles_vec, rows) = tokio::try_join!(roles_fut, rows_fut)?;
            let mut roles: HashMap<String, String> = roles_vec.into_iter().collect();

            let mut baselines_by_hero: HashMap<String, PerfBaselines> = rows
                .into_iter()
                .filter(|r| r.sample_games >= MIN_PERF_BASELINE_GAMES)
                .map(|r| {
                    let mb = |m: Option<f64>, s: Option<f64>| {
                        MetricBaseline::new(m.unwrap_or(0.0), s.unwrap_or(0.0))
                    };
                    (
                        r.hero,
                        PerfBaselines {
                            kda: mb(r.kda_mean, r.kda_sd),
                            deaths_per_min: mb(r.deaths_mean, r.deaths_sd),
                            hero_dmg_per_min: mb(r.hd_mean, r.hd_sd),
                            siege_dmg_per_min: mb(r.sd_mean, r.sd_sd),
                            healing_per_min: mb(r.heal_mean, r.heal_sd),
                            dmg_taken_per_min: mb(r.dt_mean, r.dt_sd),
                            xp_per_min: mb(r.xp_mean, r.xp_sd),
                        },
                    )
                })
                .collect();

            let mut fresh = Vec::with_capacity(missing.len());
            for hero in missing {
                let entry = CachedHeroPerf {
                    role: roles.remove(&hero),
                    baseline: baselines_by_hero.remove(&hero),
                };
                fresh.push((hero, entry));
            }
            cache.insert_perf_baselines(ver, fresh.clone());
            for (hero, entry) in fresh {
                merged.insert(hero, entry);
            }
        }
        merged
    };

    let mut extracted: Vec<(String, PlayerPerfStats)> = Vec::with_capacity(players_obj.len());
    for (toon, p) in players_obj {
        let role = p
            .get("hero")
            .and_then(J::as_str)
            .and_then(|h| hero_perf.get(h))
            .and_then(|entry| entry.role.clone());
        extracted.push((toon.clone(), extract_player_perf_stats(match_json, p, role)));
    }

    let all_stats: Vec<PlayerPerfStats> = extracted.iter().map(|(_, s)| s.clone()).collect();
    let match_fallback = PerfBaselines::from_match(&all_stats);

    let mut scores = BTreeMap::new();
    for (toon, stats) in extracted {
        let baseline = hero_perf
            .get(&stats.hero)
            .and_then(|entry| entry.baseline.as_ref())
            .unwrap_or(&match_fallback);
        scores.insert(toon, compute_score(&stats, baseline));
    }
    Ok(scores)
}

/// `GET /api/party-stats` — win rate by party/stack size (`1`..=`5`) from `match_players.party_size`
/// with `MatchFilter` support (`mode`, `map`, `from`, `to`, `mine`, `account`). Degrades gracefully
/// to `{"party_sizes": []}` when no rows have `party_size` populated yet.
pub async fn party_stats(State(s): State<AppState>, Query(f): Query<MatchFilter>) -> Resp {
    reject_nul_opt("map", &f.map)?;
    reject_nul_opt("account", &f.account)?;
    validate_dates(&f.from, &f.to)?;
    let toons = operator_toons(&s).await;
    let cache_key = json!([
        "party_stats",
        f.mode,
        non_empty(&f.map),
        non_empty(&f.from),
        non_empty(&f.to),
        f.mine,
        non_empty(&f.account),
        &toons,
    ])
    .to_string();

    cached_response(&s, cache_key, || async {
        let res: Result<Vec<PartySizeRow>, sqlx::Error> = sqlx::query_as(
            "WITH ops AS (
                SELECT lower(jsonb_array_elements_text(value)) AS name
                FROM app_settings WHERE key = 'operator_names'
             )
             SELECT mp.party_size,
                    count(*)::bigint AS games,
                    count(*) FILTER (WHERE mp.win)::bigint AS wins
             FROM match_players mp
             JOIN matches m ON m.id = mp.match_id
             WHERE mp.party_size IS NOT NULL
               AND ($1::int IS NULL OR m.mode = $1)
               AND ($2::text IS NULL OR m.map = $2)
               AND ($3::timestamptz IS NULL OR m.played_at >= $3::timestamptz)
               AND ($4::timestamptz IS NULL OR m.played_at <  $4::timestamptz)
               AND (NOT $5::bool OR (lower(mp.name) IN (SELECT name FROM ops) OR mp.toon_handle = ANY($7::text[])))
               AND ($6::text IS NULL OR (lower(mp.name) = lower($6) OR (mp.toon_handle = ANY($7::text[]) AND 'toon:' || mp.toon_handle = $6)))
             GROUP BY mp.party_size
             ORDER BY mp.party_size ASC",
        )
        .bind(f.mode)
        .bind(non_empty(&f.map))
        .bind(non_empty(&f.from))
        .bind(non_empty(&f.to))
        .bind(f.mine)
        .bind(non_empty(&f.account))
        .bind(&toons)
        .fetch_all(&s.db)
        .await;

        let party_sizes: Vec<J> = match res {
            Ok(rows) => rows
                .into_iter()
                .map(|r| {
                    json!({
                        "party_size": r.party_size,
                        "games": r.games,
                        "wins": r.wins,
                        "win_rate": pct1(r.wins, r.games),
                    })
                })
                .collect(),
            Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("42703") => Vec::new(),
            Err(e) => return Err(db_err(e)),
        };

        Ok(json!({ "party_sizes": party_sizes }))
    })
    .await
}

// ============================================================================
// Pure Unit Tests
// ============================================================================

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn score_calculation_is_centered_monotonic_and_role_adjusted() {
        let base = PerfBaselines {
            kda: MetricBaseline::new(4.0, 2.0),
            deaths_per_min: MetricBaseline::new(0.25, 0.10),
            hero_dmg_per_min: MetricBaseline::new(3000.0, 800.0),
            siege_dmg_per_min: MetricBaseline::new(4000.0, 1200.0),
            healing_per_min: MetricBaseline::new(3500.0, 900.0),
            dmg_taken_per_min: MetricBaseline::new(3200.0, 800.0),
            xp_per_min: MetricBaseline::new(600.0, 150.0),
        };

        // Exact average performance -> 50 regardless of role.
        let avg_assassin = PlayerPerfStats {
            hero: "Valla".into(),
            role: Some("Ranged Assassin".into()),
            kda: 4.0,
            deaths_per_min: 0.25,
            hero_dmg_per_min: 3000.0,
            siege_dmg_per_min: 4000.0,
            healing_per_min: 0.0,
            dmg_taken_per_min: 1000.0,
            xp_per_min: 600.0,
        };
        assert_eq!(compute_score(&avg_assassin, &base), 50);

        // Carry assassin (high KDA, low deaths, high damage) scores high.
        let carry = PlayerPerfStats {
            kda: 9.0,
            deaths_per_min: 0.05,
            hero_dmg_per_min: 5000.0,
            siege_dmg_per_min: 6000.0,
            xp_per_min: 850.0,
            ..avg_assassin.clone()
        };
        let carry_score = compute_score(&carry, &base);
        assert!((85..=100).contains(&carry_score), "carry={carry_score}");

        // Feeding assassin scores low.
        let feeder = PlayerPerfStats {
            kda: 0.5,
            deaths_per_min: 0.60,
            hero_dmg_per_min: 1200.0,
            siege_dmg_per_min: 1500.0,
            xp_per_min: 300.0,
            ..avg_assassin.clone()
        };
        let feeder_score = compute_score(&feeder, &base);
        assert!(feeder_score <= 20, "feeder={feeder_score}");

        // Healer is rewarded strongly for healing/min, whereas assassin ignores healing/min.
        let strong_healer = PlayerPerfStats {
            hero: "Rehgar".into(),
            role: Some("Healer".into()),
            kda: 4.0,
            deaths_per_min: 0.25,
            hero_dmg_per_min: 3000.0,
            siege_dmg_per_min: 4000.0,
            healing_per_min: 5500.0,
            dmg_taken_per_min: 1500.0,
            xp_per_min: 600.0,
        };
        let healer_score = compute_score(&strong_healer, &base);
        assert!(healer_score > 65, "healer={healer_score}");

        // Tank is rewarded for damage taken + low deaths.
        let strong_tank = PlayerPerfStats {
            hero: "Johanna".into(),
            role: Some("Tank".into()),
            kda: 5.0,
            deaths_per_min: 0.10,
            hero_dmg_per_min: 3000.0,
            siege_dmg_per_min: 4000.0,
            healing_per_min: 0.0,
            dmg_taken_per_min: 5000.0,
            xp_per_min: 650.0,
        };
        assert!(compute_score(&strong_tank, &base) > 70);
    }

    #[test]
    fn score_handles_zero_stddev_and_match_fallback() {
        let p1 = PlayerPerfStats {
            hero: "Valla".into(),
            role: Some("Ranged Assassin".into()),
            kda: 8.0,
            deaths_per_min: 0.1,
            hero_dmg_per_min: 4500.0,
            siege_dmg_per_min: 4500.0,
            healing_per_min: 0.0,
            dmg_taken_per_min: 1200.0,
            xp_per_min: 700.0,
        };
        let p2 = PlayerPerfStats {
            hero: "Jaina".into(),
            role: Some("Ranged Assassin".into()),
            kda: 1.5,
            deaths_per_min: 0.4,
            hero_dmg_per_min: 2000.0,
            siege_dmg_per_min: 2000.0,
            healing_per_min: 0.0,
            dmg_taken_per_min: 1200.0,
            xp_per_min: 400.0,
        };
        let fallback = PerfBaselines::from_match(&[p1.clone(), p2.clone()]);
        assert!(compute_score(&p1, &fallback) > compute_score(&p2, &fallback));

        // Zero stddev baseline never produces NaN or panics.
        let flat = PerfBaselines::from_match(std::slice::from_ref(&p1));
        assert_eq!(compute_score(&p1, &flat), 50);
    }

    #[test]
    fn extract_match_extras_uses_latest_cumulative_xp_and_computes_vitals() {
        let match_json = json!({
            "length": 1200.0,
            "XPBreakdown": [
                {
                    "time": 60.0,
                    "team": 0.0,
                    "breakdown": {
                        "MinionXP": 1000.0,
                        "CreepXP": 200.0,
                        "StructureXP": 0.0,
                        "HeroXP": 300.0,
                        "TrickleXP": 1200.0
                    }
                },
                {
                    "time": 1200.0,
                    "team": 0,
                    "breakdown": {
                        "MinionXP": 32000.4,
                        "CreepXP": 4500.0,
                        "StructureXP": 8000.0,
                        "HeroXP": 14000.0,
                        "TrickleXP": 24000.0
                    }
                },
                {
                    "time": 1200.0,
                    "team": 1,
                    "breakdown": {
                        "MinionXP": 28000.0,
                        "CreepXP": 3000.0,
                        "StructureXP": 4000.0,
                        "HeroXP": 10000.0,
                        "TrickleXP": 24000.0
                    }
                },
                null
            ]
        });
        let players_json = json!({
            "1-Hero-1-1": {
                "gameStats": { "TimeSpentDead": 120.0 },
                "globes": { "count": 24 }
            },
            "1-Hero-1-2": {
                "gameStats": { "TimeSpentDead": 0.0 },
                "globes": { "count": 7 }
            }
        });

        let extras = extract_match_extras(&match_json, &players_json);
        assert_eq!(extras.xp_breakdown.team0.minion, 32000.0);
        assert_eq!(extras.xp_breakdown.team0.creep, 4500.0);
        assert_eq!(extras.xp_breakdown.team0.structure, 8000.0);
        assert_eq!(extras.xp_breakdown.team0.hero, 14000.0);
        assert_eq!(extras.xp_breakdown.team0.trickle, 24000.0);
        assert_eq!(extras.xp_breakdown.team0.total, 82500.0);
        assert_eq!(extras.xp_breakdown.team1.total, 69000.0);

        let v1 = &extras.vitals["1-Hero-1-1"];
        assert_eq!(v1.time_spent_dead, 120.0);
        assert_eq!(v1.dead_pct, 10.0);
        assert_eq!(v1.regen_globes, 24);

        let v2 = &extras.vitals["1-Hero-1-2"];
        assert_eq!(v2.time_spent_dead, 0.0);
        assert_eq!(v2.dead_pct, 0.0);
        assert_eq!(v2.regen_globes, 7);
    }

    #[test]
    fn draft_meta_resolves_bans_rotations_and_influence() {
        let games = vec![
            // Game 1: team 0 picks first, wins. Johanna ("Crus") banned.
            DraftGameInput {
                winner: Some(0),
                bans: json!({
                    "0": [{"hero": "Crus", "order": 1, "absolute": 1}, {"hero": "", "order": 1, "absolute": 2}],
                    "1": [{"hero": "Malf", "order": 1, "absolute": 1}]
                }),
                picks: json!({
                    "first": 0,
                    "0": ["Valla", "Diablo", "Rehgar", "Blaze", "Jaina"],
                    "1": ["Muradin", "Brightwing", "Falstad", "Leoric", "Sylvanas"]
                }),
                players: vec![
                    ("Valla".into(), true),
                    ("Diablo".into(), true),
                    ("Rehgar".into(), true),
                    ("Blaze".into(), true),
                    ("Jaina".into(), true),
                    ("Muradin".into(), false),
                    ("Brightwing".into(), false),
                    ("Falstad".into(), false),
                    ("Leoric".into(), false),
                    ("Sylvanas".into(), false),
                ],
            },
            // Game 2: team 1 picks first, wins. Valla banned, Johanna picked late by team 0 and loses.
            DraftGameInput {
                winner: Some(1),
                bans: json!({
                    "0": [{"hero": "Demo", "order": 1, "absolute": 1}],
                    "1": []
                }),
                picks: json!({
                    "first": 1,
                    "0": ["Muradin", "Rehgar", "Johanna", "Jaina", "Falstad"],
                    "1": ["Diablo", "Brightwing", "Blaze", "Leoric", "Sylvanas"]
                }),
                players: vec![
                    ("Muradin".into(), false),
                    ("Rehgar".into(), false),
                    ("Johanna".into(), false),
                    ("Jaina".into(), false),
                    ("Falstad".into(), false),
                    ("Diablo".into(), true),
                    ("Brightwing".into(), true),
                    ("Blaze".into(), true),
                    ("Leoric".into(), true),
                    ("Sylvanas".into(), true),
                ],
            },
        ];

        let meta = aggregate_draft_meta(&games);
        assert_eq!(meta.total_draft_games, 2);

        // Valla: picked 1 (early, win) + banned 1 ("Demo" -> Valla) -> 100% popularity, 100% WR -> influence = +50.0
        let valla = meta.heroes.iter().find(|h| h.hero == "Valla").unwrap();
        assert_eq!(valla.games, 1);
        assert_eq!(valla.wins, 1);
        assert_eq!(valla.bans, 1);
        assert_eq!(valla.pick_rate, 50.0);
        assert_eq!(valla.ban_rate, 50.0);
        assert_eq!(valla.popularity, 100.0);
        assert_eq!(valla.win_rate, 100.0);
        assert_eq!(valla.early_picks, 1);
        assert_eq!(valla.early_wins, 1);
        assert_eq!(valla.late_picks, 0);
        assert_eq!(valla.influence, 50.0);

        // Johanna: banned 1 ("Crus" -> Johanna) + picked 1 (slot 2 of second-pick team = late pick, loss)
        let johanna = meta.heroes.iter().find(|h| h.hero == "Johanna").unwrap();
        assert_eq!(johanna.games, 1);
        assert_eq!(johanna.wins, 0);
        assert_eq!(johanna.bans, 1);
        assert_eq!(johanna.early_picks, 0);
        assert_eq!(johanna.late_picks, 1);
        assert_eq!(johanna.late_wins, 0);
        assert_eq!(johanna.influence, -50.0);

        // Diablo: picked 2 (early both times), 2 wins -> 100% popularity, 100% WR, influence = +50.0
        let diablo = meta.heroes.iter().find(|h| h.hero == "Diablo").unwrap();
        assert_eq!(diablo.games, 2);
        assert_eq!(diablo.early_picks, 2);
        assert_eq!(diablo.early_wins, 2);
        assert_eq!(diablo.influence, 50.0);
    }

    #[test]
    fn conditional_talent_filtering_updates_downstream_tiers() {
        let mut dim = HashMap::new();
        for (id, tier, name) in [
            ("VallaCreed", 1, "Creed of the Hunter"),
            ("VallaHotPursuit", 1, "Hot Pursuit"),
            ("VallaPuncturing", 4, "Puncturing Arrow"),
            ("VallaArsenal", 4, "Arsenal"),
            ("VallaStrafe", 10, "Strafe"),
            ("VallaRain", 10, "Rain of Vengeance"),
        ] {
            dim.insert(
                id.to_owned(),
                TalentMeta {
                    tier,
                    name: name.to_owned(),
                    icon: Some(format!("{id}.png")),
                    sort: Some(match id {
                        "VallaCreed" | "VallaPuncturing" | "VallaStrafe" => 1,
                        _ => 2,
                    }),
                    ability_type: Some("Q".into()),
                    description: Some(format!("{name} description")),
                    is_quest: id == "VallaCreed",
                },
            );
        }

        let rows = vec![
            (
                true,
                json!({"Tier1Choice": "VallaCreed", "Tier2Choice": "VallaPuncturing", "Tier4Choice": "VallaStrafe"}),
            ),
            (
                true,
                json!({"Tier1Choice": "VallaCreed", "Tier2Choice": "VallaPuncturing", "Tier4Choice": "VallaRain"}),
            ),
            (
                false,
                json!({"Tier1Choice": "VallaCreed", "Tier2Choice": "VallaArsenal", "Tier4Choice": "VallaStrafe"}),
            ),
            (
                false,
                json!({"Tier1Choice": "VallaHotPursuit", "Tier2Choice": "VallaArsenal", "Tier4Choice": "VallaRain"}),
            ),
        ];

        // Unfiltered: 4 games, 2 wins.
        let all = aggregate_talents(
            Some("Valla".into()),
            &rows,
            &dim,
            TalentSelection::default(),
        );
        assert_eq!(all.games, 4);
        assert_eq!(all.wins, 2);
        assert_eq!(all.tiers.len(), 7);
        assert_eq!(all.tiers[0].tier, 1);
        assert_eq!(all.tiers[0].total_picks, 4);
        assert_eq!(all.tiers[0].talents[0].tree_id, "VallaCreed");
        assert_eq!(all.tiers[0].talents[0].pick_rate, 75.0);
        assert_eq!(all.tiers[0].talents[0].win_rate, 66.7);

        // Conditional on t1 = VallaCreed: 3 games, 2 wins; tier 4 shows Puncturing (2/2) & Arsenal (1/0).
        let cond = aggregate_talents(
            Some("Valla".into()),
            &rows,
            &dim,
            TalentSelection {
                t1: Some("VallaCreed".into()),
                ..Default::default()
            },
        );
        assert_eq!(cond.games, 3);
        assert_eq!(cond.wins, 2);
        let t4 = &cond.tiers[1];
        assert_eq!(t4.tier, 4);
        assert_eq!(t4.total_picks, 3);
        assert_eq!(t4.talents[0].tree_id, "VallaPuncturing");
        assert_eq!(t4.talents[0].picks, 2);
        assert_eq!(t4.talents[0].win_rate, 100.0);
        assert_eq!(t4.talents[1].tree_id, "VallaArsenal");
        assert_eq!(t4.talents[1].picks, 1);
        assert_eq!(t4.talents[1].win_rate, 0.0);
    }

    #[test]
    fn talent_tree_seeds_zero_pick_talents_in_sort_order() {
        let mut dim = HashMap::new();
        for (id, tier, sort, abil, is_quest) in [
            ("ThrallThird", 1, 3, "D", false),
            ("ThrallFirst", 1, 1, "Q", true),
            ("ThrallSecond", 1, 2, "W", false),
        ] {
            dim.insert(
                id.to_owned(),
                TalentMeta {
                    tier,
                    name: id.to_owned(),
                    icon: Some(format!("{id}.png")),
                    sort: Some(sort),
                    ability_type: Some(abil.into()),
                    description: Some(format!("Desc {id}")),
                    is_quest,
                },
            );
        }

        // Even with 0 matches played, a hero's full talent tree is returned in exact slot order.
        let out = aggregate_talents(Some("Thrall".into()), &[], &dim, TalentSelection::default());
        assert_eq!(out.games, 0);
        let t1 = &out.tiers[0].talents;
        assert_eq!(t1.len(), 3);
        assert_eq!(
            t1.iter().map(|r| r.tree_id.as_str()).collect::<Vec<_>>(),
            vec!["ThrallFirst", "ThrallSecond", "ThrallThird"]
        );
        assert_eq!(t1[0].sort, Some(1));
        assert_eq!(t1[0].ability_type.as_deref(), Some("Q"));
        assert!(t1[0].is_quest);
        assert_eq!(t1[0].description.as_deref(), Some("Desc ThrallFirst"));
        assert_eq!(t1[0].picks, 0);
        assert_eq!(t1[0].pick_rate, 0.0);
    }

    #[test]
    fn role_composition_signatures_are_canonical_and_sorted() {
        let sig1 = composition_signature(&[
            "Tank",
            "Healer",
            "Ranged Assassin",
            "Bruiser",
            "Ranged Assassin",
        ])
        .unwrap();
        let sig2 = composition_signature(&[
            "Ranged Assassin",
            "Bruiser",
            "Tank",
            "Ranged Assassin",
            "Healer",
        ])
        .unwrap();
        assert_eq!(sig1, sig2);
        assert_eq!(
            sig1,
            vec![
                "Bruiser",
                "Healer",
                "Ranged Assassin",
                "Ranged Assassin",
                "Tank"
            ]
        );
        assert_eq!(composition_signature(&["Tank", "Healer"]), None);
        assert_eq!(
            composition_signature(&["Tank", "Healer", "", "Bruiser", "Support"]),
            None
        );

        let comps = aggregate_compositions(&[
            (sig1.clone(), 1, 1, Some(1200.0)),
            (sig2, 1, 0, Some(1000.0)),
            (
                vec![
                    "Bruiser".into(),
                    "Healer".into(),
                    "Melee Assassin".into(),
                    "Ranged Assassin".into(),
                    "Tank".into(),
                ],
                1,
                1,
                Some(900.0),
            ),
        ]);
        // Only the 2-game signature meets min_games=2 once any composition has >=2 games.
        assert_eq!(comps.len(), 1);
        assert_eq!(comps[0].games, 2);
        assert_eq!(comps[0].wins, 1);
        assert_eq!(comps[0].win_rate, 50.0);
        assert_eq!(comps[0].avg_length, 1100.0);
    }

    #[test]
    fn hero_matchups_splits_strong_weak_best_worst_and_caps_all() {
        let raw = vec![
            (false, "Diablo".into(), 5, 4), // 80% strong
            (false, "Genji".into(), 4, 1),  // 25% weak
            (false, "Murky".into(), 1, 1),  // below threshold -> all_enemies only
            (true, "Rehgar".into(), 6, 5),  // 83.3% best_with
            (true, "Abathur".into(), 3, 1), // 33.3% worst_with
        ];
        let m = build_hero_matchups("Valla".into(), 20, 12, &raw);
        assert_eq!(m.strong_against.len(), 1);
        assert_eq!(m.strong_against[0].hero, "Diablo");
        assert_eq!(m.weak_against.len(), 1);
        assert_eq!(m.weak_against[0].hero, "Genji");
        assert_eq!(m.best_with.len(), 1);
        assert_eq!(m.best_with[0].hero, "Rehgar");
        assert_eq!(m.worst_with.len(), 1);
        assert_eq!(m.worst_with[0].hero, "Abathur");
        assert_eq!(m.all_enemies.len(), 3);
        assert_eq!(m.all_allies.len(), 2);
    }

    #[test]
    fn extract_player_perf_stats_handles_zero_deaths_and_protection() {
        let m = json!({ "length": 900.0 });
        let p = json!({
            "hero": "Uther",
            "gameStats": {
                "Takedowns": 12,
                "Deaths": 0,
                "HeroDamage": 15000,
                "SiegeDamage": 9000,
                "Healing": 45000,
                "ProtectionGivenToAllies": 15000,
                "DamageTaken": 30000,
                "ExperienceContribution": 7500
            }
        });
        let s = extract_player_perf_stats(&m, &p, Some("Healer".into()));
        assert_eq!(s.kda, 12.0);
        assert_eq!(s.deaths_per_min, 0.0);
        assert_eq!(s.healing_per_min, 4000.0);
        assert_eq!(s.hero_dmg_per_min, 1000.0);
        assert_eq!(s.xp_per_min, 500.0);
    }

    #[test]
    fn death_coord_and_ban_resolution_handle_edge_cases() {
        assert_eq!(death_coord(409_600.0), 100.0);
        assert_eq!(death_coord(0.0), 0.0);
        assert_eq!(resolve_ban_hero("Crus").as_deref(), Some("Johanna"));
        assert_eq!(resolve_ban_hero("   "), None);
        assert_eq!(resolve_ban_hero("NONE"), None);
    }

    #[test]
    fn death_point_bucketing_keeps_small_sets_exact_and_clusters_large_sets() {
        // <= 400 points: kept exact with no weight field emitted.
        let small: Vec<DeathPoint> = (0..10)
            .map(|i| DeathPoint {
                x: 100.0 + i as f64 * 0.1,
                y: 50.0,
                team: 0,
                hero: "Valla".into(),
                time_s: 60.0 + i as f64,
                weight: None,
            })
            .collect();
        let exact = bucket_death_points(small.clone());
        assert_eq!(exact, small);
        assert!(serde_json::to_value(&exact[0])
            .unwrap()
            .get("weight")
            .is_none());

        // > 400 clustered points: snapped into 0.5-tile cells conserving exact weight sum.
        let mut clustered = Vec::new();
        for i in 0..600 {
            let team = i % 2;
            clustered.push(DeathPoint {
                x: if team == 0 { 100.05 } else { 140.02 },
                y: 80.04,
                team,
                hero: if team == 0 { "Valla" } else { "Diablo" }.into(),
                time_s: 200.0,
                weight: None,
            });
        }
        let bucketed = bucket_death_points(clustered);
        assert_eq!(bucketed.len(), 2);
        assert_eq!(bucketed[0].weight, Some(300));
        assert_eq!(bucketed[1].weight, Some(300));

        // 4,000 widely scattered points across a 220x160 map: bounded <= MAX_BUCKETED_DEATH_POINTS
        // with exact total weight conserved.
        let mut scattered = Vec::with_capacity(4_000);
        for i in 0..4_000usize {
            scattered.push(DeathPoint {
                x: ((i * 7) % 220) as f64 + 0.2,
                y: ((i * 13) % 160) as f64 + 0.3,
                team: (i % 2) as i32,
                hero: "Jaina".into(),
                time_s: (i % 1200) as f64,
                weight: None,
            });
        }
        let bounded = bucket_death_points(scattered);
        assert!(
            bounded.len() <= MAX_BUCKETED_DEATH_POINTS,
            "got {} buckets",
            bounded.len()
        );
        let total_weight: u32 = bounded.iter().map(|p| p.weight.unwrap_or(0)).sum();
        assert_eq!(total_weight, 4_000);
    }

    #[test]
    fn response_cache_hits_evicts_at_cap_and_invalidates_on_version_change() {
        let cache = ResponseCache::default();
        let v1 = DataVersion {
            match_count: 10,
            max_match_id: 10,
            parser_sum: 60,
            insights_gen: 0,
            operator_names: "[\"me\"]".into(),
            refdata_version: "v1|".into(),
            dim_count: 2000,
            ranked_version: "0|0|0|0|0|0|0|".into(),
        };
        cache.insert(v1.clone(), "k0".into(), json!({"ok": 0}));
        assert_eq!(cache.get(&v1, "k0"), Some(json!({"ok": 0})));

        // Per-hero PerfBaselines share version invalidation without evicting HTTP entries.
        let perf_sample = CachedHeroPerf {
            role: Some("Ranged Assassin".into()),
            baseline: Some(PerfBaselines {
                kda: MetricBaseline::new(4.0, 1.5),
                ..Default::default()
            }),
        };
        cache.insert_perf_baselines(v1.clone(), vec![("Valla".into(), perf_sample)]);
        let (hits, missing) = cache.get_perf_baselines(&v1, &["Valla".into(), "Diablo".into()]);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits["Valla"].role.as_deref(), Some("Ranged Assassin"));
        assert_eq!(missing, vec!["Diablo".to_string()]);

        // Fill beyond capacity (128): oldest entry (`k0`) is evicted, newest retained,
        // and `perf_baselines` remains untouched (separate bounded map).
        for i in 1..=ANALYTICS_CACHE_CAPACITY {
            cache.insert(v1.clone(), format!("k{i}"), json!({"ok": i}));
        }
        assert_eq!(cache.get(&v1, "k0"), None);
        assert_eq!(
            cache.get(&v1, &format!("k{ANALYTICS_CACHE_CAPACITY}")),
            Some(json!({"ok": ANALYTICS_CACHE_CAPACITY}))
        );
        let (hits, missing) = cache.get_perf_baselines(&v1, &["Valla".into()]);
        assert_eq!(hits.len(), 1);
        assert!(missing.is_empty());

        // Any change in DataVersion immediately misses and clears both entries and baselines.
        let v2 = DataVersion {
            match_count: 11,
            ..v1.clone()
        };
        assert_eq!(
            cache.get(&v2, &format!("k{ANALYTICS_CACHE_CAPACITY}")),
            None
        );
        let (hits, missing) = cache.get_perf_baselines(&v2, &["Valla".into()]);
        assert!(hits.is_empty());
        assert_eq!(missing, vec!["Valla".to_string()]);
        cache.insert(v2.clone(), "fresh".into(), json!({"fresh": true}));
        assert_eq!(cache.get(&v2, "fresh"), Some(json!({"fresh": true})));
        assert_eq!(cache.get(&v1, "k1"), None);

        // Changing ranked_version also invalidates immediately.
        let v3 = DataVersion {
            ranked_version: "1|1|0|0|1|100|200|2027-01-01".into(),
            ..v2.clone()
        };
        assert_eq!(cache.get(&v3, "fresh"), None);
    }

    #[tokio::test]
    async fn analytics_cache_hits_and_invalidates_on_new_match() {
        use axum::body::Body;
        use axum::http::{Request, StatusCode};
        use http_body_util::BodyExt;
        use tower::util::ServiceExt;

        let Some((db, db_name)) = crate::refdata::tests::isolated_db().await else {
            return;
        };
        let state = crate::api_tests::test_state_with_db(String::new(), db.clone(), None);
        let router = crate::api_tests::app(&state);

        let get_json = |path: &'static str| {
            let router = router.clone();
            async move {
                let resp = router
                    .oneshot(Request::get(path).body(Body::empty()).unwrap())
                    .await
                    .unwrap();
                assert_eq!(resp.status(), StatusCode::OK);
                let bytes = resp.into_body().collect().await.unwrap().to_bytes();
                serde_json::from_slice::<J>(&bytes).unwrap()
            }
        };

        // First call populates the cache (0 draft games).
        let first = get_json("/api/draft-meta").await;
        assert_eq!(first["total_draft_games"], 0);
        {
            let guard = state.analytics_cache.inner.read().unwrap();
            assert_eq!(guard.entries.len(), 1);
        }

        // Second call hits the cache with identical result.
        let second = get_json("/api/draft-meta").await;
        assert_eq!(second, first);

        // Inserting a draft match immediately changes DataVersion -> zero-staleness refresh.
        sqlx::query(
            "INSERT INTO matches (fingerprint, mode, map, length, played_at, winner, parser_version, data)
             VALUES ('fp-cache-test', 50091, 'Sky Temple', 1100.0, now(), 0, 6, $1)",
        )
        .bind(json!({
            "bans": {"0": [{"hero": "Crus", "order": 1, "absolute": 1}], "1": []},
            "picks": {"first": 0, "0": ["Valla"], "1": ["Diablo"]}
        }))
        .execute(&db)
        .await
        .unwrap();

        let third = get_json("/api/draft-meta").await;
        assert_eq!(third["total_draft_games"], 1);
        assert_eq!(third["heroes"][0]["hero"], "Johanna");
        assert_eq!(third["heroes"][0]["bans"], 1);

        crate::refdata::tests::drop_db(db, &db_name).await;
    }

    #[tokio::test]
    async fn read_aggregate_and_dim_routes_cache_and_invalidate_immediately() {
        use axum::body::Body;
        use axum::http::{Request, StatusCode};
        use http_body_util::BodyExt;
        use tower::util::ServiceExt;

        let Some((db, db_name)) = crate::refdata::tests::isolated_db().await else {
            return;
        };
        let state = crate::api_tests::test_state_with_db(String::new(), db.clone(), None);
        let router = crate::api_tests::app(&state);

        let get_json = |path: &'static str| {
            let router = router.clone();
            async move {
                let resp = router
                    .oneshot(Request::get(path).body(Body::empty()).unwrap())
                    .await
                    .unwrap();
                assert_eq!(resp.status(), StatusCode::OK, "{path}");
                let bytes = resp.into_body().collect().await.unwrap().to_bytes();
                serde_json::from_slice::<J>(&bytes).unwrap()
            }
        };

        // Populate cache for all newly cached read.rs aggregate & dim routes.
        for path in [
            "/api/heroes",
            "/api/hero/Valla",
            "/api/synergies",
            "/api/maps",
            "/api/trends",
            "/api/dim/heroes",
            "/api/dim/talents",
            "/api/dim/maps",
        ] {
            let first = get_json(path).await;
            let second = get_json(path).await;
            assert_eq!(second, first, "{path}");
        }
        {
            let guard = state.analytics_cache.inner.read().unwrap();
            assert_eq!(guard.entries.len(), 8);
        }

        // Inserting into dim_maps immediately invalidates the cache (zero staleness).
        sqlx::query(
            "INSERT INTO dim_maps (id, locale, name, slug, data)
             VALUES ('Sky Temple', 'enus', 'Sky Temple', 'sky-temple', '{}'::jsonb)",
        )
        .execute(&db)
        .await
        .unwrap();
        let maps_after = get_json("/api/dim/maps").await;
        assert_eq!(maps_after["Sky Temple"]["slug"], "sky-temple");
        assert_eq!(maps_after["Sky Temple"]["displayName"], "Sky Temple");

        // Inserting a match + player immediately invalidates /api/heroes, /api/maps, /api/trends.
        let mid: i64 = sqlx::query_scalar(
            "INSERT INTO matches (fingerprint, mode, map, length, played_at, winner, build, parser_version, data)
             VALUES ('fp-read-cache-test', 50091, 'Sky Temple', 1000.0, now(), 0, 92264, 6, '{}'::jsonb)
             RETURNING id",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO match_players (match_id, toon_handle, name, hero, team, win, kills, deaths, takedowns, data)
             VALUES ($1, '1-Hero-1-99', 'Op', 'Valla', 0, true, 5, 1, 10, '{}'::jsonb)",
        )
        .bind(mid)
        .execute(&db)
        .await
        .unwrap();

        let heroes = get_json("/api/heroes").await;
        assert_eq!(heroes[0]["hero"], "Valla");
        assert_eq!(heroes[0]["games"], 1);
        let detail = get_json("/api/hero/Valla").await;
        assert_eq!(detail["games"], 1);
        let maps = get_json("/api/maps").await;
        assert_eq!(maps[0]["map"], "Sky Temple");
        let trends = get_json("/api/trends").await;
        assert_eq!(trends[0]["build"], 92264);

        crate::refdata::tests::drop_db(db, &db_name).await;
    }

    #[tokio::test]
    async fn pass4_caches_perf_baselines_player_routes_and_rank_history() {
        use axum::body::Body;
        use axum::http::{Request, StatusCode};
        use http_body_util::BodyExt;
        use tower::util::ServiceExt;

        let Some((db, db_name)) = crate::refdata::tests::isolated_db().await else {
            return;
        };
        let state = crate::api_tests::test_state_with_db(String::new(), db.clone(), None);
        let router = crate::api_tests::app(&state);

        let get_resp = |path: String| {
            let router = router.clone();
            async move {
                let resp = router
                    .oneshot(Request::get(path).body(Body::empty()).unwrap())
                    .await
                    .unwrap();
                let status = resp.status();
                let bytes = resp.into_body().collect().await.unwrap().to_bytes();
                (status, serde_json::from_slice::<J>(&bytes).unwrap())
            }
        };

        // Unknown player returns 404 and MUST NOT pollute ResponseCache.
        let (st_deep_404, _) = get_resp("/api/players/nonexistent-toon/deep".into()).await;
        assert_eq!(st_deep_404, StatusCode::NOT_FOUND);
        let (st_tal_404, _) = get_resp("/api/players/nonexistent-toon/talents".into()).await;
        assert_eq!(st_tal_404, StatusCode::NOT_FOUND);
        {
            let guard = state.analytics_cache.inner.read().unwrap();
            assert!(guard.entries.is_empty(), "404 responses must not be cached");
        }

        // Seed 6 matches for Valla (exceeds MIN_PERF_BASELINE_GAMES = 5) so baseline is Some(..),
        // and 1 match for Diablo so baseline is None (sparse hero cached as None too).
        let mut last_match_id = 0i64;
        for i in 0..6i64 {
            let mid: i64 = sqlx::query_scalar(
                "INSERT INTO matches (fingerprint, mode, map, length, played_at, winner, build, parser_version, data)
                 VALUES ($1, 50091, 'Sky Temple', 1000.0, now() - make_interval(hours => $2::int), 0, 92264, 6, '{}'::jsonb)
                 RETURNING id",
            )
            .bind(format!("fp-p4-{i}"))
            .bind((6 - i) as i32)
            .fetch_one(&db)
            .await
            .unwrap();
            last_match_id = mid;
            sqlx::query(
                "INSERT INTO match_players (match_id, toon_handle, name, hero, team, win, kills, deaths, takedowns, hero_damage, healing, experience, siege_damage, data)
                 VALUES ($1, '1-Hero-1-42', 'Op', 'Valla', 0, true, 5, 1, 10, 40000, 0, 9000, 30000, $2)",
            )
            .bind(mid)
            .bind(json!({
                "hero": "Valla",
                "gameStats": {
                    "Takedowns": 10,
                    "Deaths": 1,
                    "HeroDamage": 40000,
                    "SiegeDamage": 30000,
                    "ExperienceContribution": 9000
                },
                "talents": {"Tier1Choice": "VallaCreed"}
            }))
            .execute(&db)
            .await
            .unwrap();
            if i == 5 {
                sqlx::query(
                    "INSERT INTO match_players (match_id, toon_handle, name, hero, team, win, kills, deaths, takedowns, hero_damage, healing, experience, siege_damage, damage_taken, data)
                     VALUES ($1, '1-Hero-1-99', 'Other', 'Diablo', 1, false, 1, 4, 2, 15000, 0, 6000, 12000, 45000, $2)",
                )
                .bind(mid)
                .bind(json!({
                    "hero": "Diablo",
                    "gameStats": {
                        "Takedowns": 2,
                        "Deaths": 4,
                        "HeroDamage": 15000,
                        "SiegeDamage": 12000,
                        "DamageTaken": 45000,
                        "ExperienceContribution": 6000
                    }
                }))
                .execute(&db)
                .await
                .unwrap();
            }
        }

        // 1. player_deep & player_talents cache hits (empty string filter normalized with omitted).
        let (st, deep1) = get_resp("/api/players/1-Hero-1-42/deep".into()).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(deep1["summary"]["games"], 6);
        let (st, deep2) = get_resp("/api/players/1-Hero-1-42/deep?hero=&map=".into()).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(deep2, deep1);

        let (st, tal1) = get_resp("/api/players/1-Hero-1-42/talents".into()).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(tal1["games"], 6);
        let (st, tal2) = get_resp("/api/players/1-Hero-1-42/talents?hero=".into()).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(tal2, tal1);

        // 2. rank_history cached & immediately invalidated on INSERT and UPDATE to ranked_results.
        let (st, rh1) = get_resp("/api/rank/history".into()).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(rh1["entries"].as_array().unwrap().len(), 0);

        {
            let guard = state.analytics_cache.inner.read().unwrap();
            assert_eq!(
                guard.entries.len(),
                3,
                "deep (normalized), talents (normalized), rank_history"
            );
        }

        let rid: i64 = sqlx::query_scalar(
            "INSERT INTO ranked_results (session_id, status, rank_name, total_points, points_delta)
             VALUES (repeat('a', 64), 'valide', 'Gold 3', 500, 200)
             RETURNING id",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        let (st, rh2) = get_resp("/api/rank/history".into()).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(rh2["entries"].as_array().unwrap().len(), 1);
        assert_eq!(rh2["entries"][0]["total_points"], 500);
        assert!(rh2["entries"][0]["match_id"].is_null());

        // Linking match_id in-place (without touching count/max_id/read_at) must still invalidate!
        sqlx::query("UPDATE ranked_results SET match_id = $1 WHERE id = $2")
            .bind(last_match_id)
            .bind(rid)
            .execute(&db)
            .await
            .unwrap();
        let (st, rh3) = get_resp("/api/rank/history".into()).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(rh3["entries"][0]["match_id"], last_match_id);

        // 3. PerfBaselines cached per hero (Valla has baseline Some, Diablo cached as None).
        let (st, m1) = get_resp(format!("/api/matches/{last_match_id}")).await;
        assert_eq!(st, StatusCode::OK);
        assert!(m1["performance_scores"]["1-Hero-1-42"].is_u64());
        assert!(m1["performance_scores"]["1-Hero-1-99"].is_u64());
        {
            let guard = state.analytics_cache.inner.read().unwrap();
            assert_eq!(guard.perf_baselines.len(), 2);
            assert!(guard.perf_baselines["Valla"].1.baseline.is_some());
            assert!(guard.perf_baselines["Diablo"].1.baseline.is_none());
        }
        // Repeat match detail hits cache and produces identical scores.
        let (st, m2) = get_resp(format!("/api/matches/{last_match_id}")).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(m2["performance_scores"], m1["performance_scores"]);

        // Inserting a new match invalidates PerfBaselines, player_deep, and player_talents.
        let new_mid: i64 = sqlx::query_scalar(
            "INSERT INTO matches (fingerprint, mode, map, length, played_at, winner, build, parser_version, data)
             VALUES ('fp-p4-new', 50091, 'Sky Temple', 1000.0, now(), 0, 92264, 6, '{}'::jsonb)
             RETURNING id",
        )
        .fetch_one(&db)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO match_players (match_id, toon_handle, name, hero, team, win, kills, deaths, takedowns, hero_damage, healing, experience, data)
             VALUES ($1, '1-Hero-1-42', 'Op', 'Valla', 0, true, 8, 0, 14, 60000, 0, 12000, '{}'::jsonb)",
        )
        .bind(new_mid)
        .execute(&db)
        .await
        .unwrap();

        let (st, deep_after) = get_resp("/api/players/1-Hero-1-42/deep".into()).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(deep_after["summary"]["games"], 7);
        let (st, tal_after) = get_resp("/api/players/1-Hero-1-42/talents".into()).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(tal_after["games"], 7);
        {
            let guard = state.analytics_cache.inner.read().unwrap();
            assert!(
                guard.perf_baselines.is_empty(),
                "new match must invalidate cached PerfBaselines"
            );
        }

        crate::refdata::tests::drop_db(db, &db_name).await;
    }

    fn assert_no_non_finite_json(v: &J, ctx: &str) {
        match v {
            J::Number(n) => {
                if let Some(f) = n.as_f64() {
                    assert!(f.is_finite(), "non-finite float in {ctx}: {n}");
                }
            }
            J::Array(arr) => {
                for (i, item) in arr.iter().enumerate() {
                    assert_no_non_finite_json(item, &format!("{ctx}[{i}]"));
                }
            }
            J::Object(map) => {
                for (k, val) in map {
                    assert_no_non_finite_json(val, &format!("{ctx}.{k}"));
                }
            }
            _ => {}
        }
    }

    #[test]
    fn response_cache_skips_oversized_keys() {
        let cache = ResponseCache::default();
        let ver = DataVersion {
            match_count: 1,
            max_match_id: 1,
            parser_sum: 6,
            insights_gen: 0,
            operator_names: String::new(),
            refdata_version: String::new(),
            dim_count: 0,
            ranked_version: String::new(),
        };
        let huge_key = "x".repeat(MAX_CACHE_KEY_LEN + 1);
        cache.insert(ver.clone(), huge_key.clone(), json!({"big": true}));
        assert_eq!(cache.get(&ver, &huge_key), None);
        {
            let guard = cache.inner.read().unwrap();
            assert!(
                guard.entries.is_empty(),
                "oversized cache keys must not be stored"
            );
        }
        // Exactly at the cap is still cached normally.
        let exact_key = "k".repeat(MAX_CACHE_KEY_LEN);
        cache.insert(ver.clone(), exact_key.clone(), json!({"ok": true}));
        assert_eq!(cache.get(&ver, &exact_key), Some(json!({"ok": true})));
    }

    #[test]
    fn validate_dates_and_reject_nul_guard_adversarial_inputs() {
        assert!(validate_dates(&None, &None).is_ok());
        assert!(validate_dates(&Some(String::new()), &Some(String::new())).is_ok());
        assert!(validate_dates(
            &Some("2024-01-01".into()),
            &Some("2024-12-31T23:59:59Z".into())
        )
        .is_ok());
        for bad in [
            "not-a-date",
            "9999-99-99",
            "2024-02-30",
            "0000-01-01",
            "0000-01-01T00:00:00Z",
        ] {
            assert!(
                validate_dates(&Some(bad.into()), &None).is_err(),
                "expected bad_filter for from={bad}"
            );
            assert!(
                validate_dates(&None, &Some(bad.into())).is_err(),
                "expected bad_filter for to={bad}"
            );
        }
        assert!(reject_nul("hero", "Valla").is_ok());
        assert!(reject_nul("hero", "Valla\0").is_err());
    }

    #[tokio::test]
    async fn empty_db_all_analytics_and_read_routes_return_clean_json_without_nan() {
        use axum::body::Body;
        use axum::http::{Request, StatusCode};
        use http_body_util::BodyExt;
        use tower::util::ServiceExt;

        let Some((db, db_name)) = crate::refdata::tests::isolated_db().await else {
            return;
        };
        let state = crate::api_tests::test_state_with_db(String::new(), db.clone(), None);
        let router = crate::api_tests::app(&state);

        let routes: [(&str, StatusCode); 15] = [
            ("/api/hero/Valla/talents", StatusCode::OK),
            ("/api/hero/Valla/matchups", StatusCode::OK),
            ("/api/draft-meta", StatusCode::OK),
            ("/api/compositions", StatusCode::OK),
            ("/api/maps/Cursed%20Hollow/deaths", StatusCode::OK),
            ("/api/rank/history", StatusCode::OK),
            ("/api/party-stats", StatusCode::OK),
            ("/api/players/unknown/deep", StatusCode::NOT_FOUND),
            ("/api/players/unknown/talents", StatusCode::NOT_FOUND),
            ("/api/synergies", StatusCode::OK),
            ("/api/lobby/scout?q=ab", StatusCode::OK),
            ("/api/lobby/hero-build/Valla", StatusCode::OK),
            ("/api/matches/999999", StatusCode::NOT_FOUND),
            ("/api/heroes?map=Cursed%20Hollow", StatusCode::OK),
            ("/api/hero/Valla", StatusCode::OK),
        ];

        for (path, expected_status) in routes {
            let resp = router
                .clone()
                .oneshot(Request::get(path).body(Body::empty()).unwrap())
                .await
                .unwrap();
            let status = resp.status();
            assert_eq!(status, expected_status, "{path}");
            assert_ne!(status, StatusCode::INTERNAL_SERVER_ERROR, "{path}");
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            let raw = String::from_utf8(bytes.to_vec()).expect("valid utf-8 json");
            let val: J = serde_json::from_str(&raw).expect("valid json");
            assert_no_non_finite_json(&val, path);
        }

        crate::refdata::tests::drop_db(db, &db_name).await;
    }

    #[tokio::test]
    async fn adversarial_inputs_never_return_500_and_validate_dates_consistently() {
        use axum::body::Body;
        use axum::http::{Request, StatusCode};
        use http_body_util::BodyExt;
        use tower::util::ServiceExt;

        let Some((db, db_name)) = crate::refdata::tests::isolated_db().await else {
            return;
        };
        let state = crate::api_tests::test_state_with_db(String::new(), db.clone(), None);
        let router = crate::api_tests::app(&state);

        let send = |req: Request<Body>| {
            let router = router.clone();
            async move {
                let resp = router.oneshot(req).await.unwrap();
                let status = resp.status();
                let bytes = resp.into_body().collect().await.unwrap().to_bytes();
                (status, bytes)
            }
        };

        // 1. Malformed / year-0 dates return 400 bad_filter consistently across analytics & read routes.
        for base in [
            "/api/hero/Valla/talents",
            "/api/hero/Valla/matchups",
            "/api/draft-meta",
            "/api/compositions",
            "/api/maps/Sky%20Temple/deaths",
            "/api/party-stats",
            "/api/players/unknown/deep",
            "/api/players/unknown/talents",
            "/api/synergies",
            "/api/heroes",
            "/api/hero/Valla",
            "/api/maps",
            "/api/matches",
        ] {
            for bad_q in ["from=not-a-date", "to=9999-99-99", "from=0000-01-01"] {
                let path = format!("{base}?{bad_q}");
                let (st, bytes) = send(Request::get(&path).body(Body::empty()).unwrap()).await;
                assert_eq!(st, StatusCode::BAD_REQUEST, "{path}");
                let val: J = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(val["error"], "bad_filter", "{path}");
            }
            // Empty date params treated consistently as unset (never 500).
            let path = format!("{base}?from=&to=");
            let (st, _) = send(Request::get(&path).body(Body::empty()).unwrap()).await;
            assert_ne!(st, StatusCode::INTERNAL_SERVER_ERROR, "{path}");
            assert_ne!(st, StatusCode::BAD_REQUEST, "{path}");
        }

        // 2. Negative mode, 500-char params, SQL metacharacters, path traversal, weird Unicode, NUL bytes.
        let long_500 = "A".repeat(500);
        let huge_t = "T".repeat(3000);
        let sqli = "%25%27%22%3B--";
        let traversal = "..%2F..%2Fetc%2Fpasswd";
        let unicode = "%F0%9F%94%A5%D0%9F%D1%80%D0%B8%D0%B2%D0%B5%D1%82";
        let paths = vec![
            "/api/hero/Valla/talents?mode=-999".to_string(),
            format!("/api/hero/{long_500}/talents?map={long_500}"),
            format!("/api/hero/{sqli}/matchups?map={sqli}&account={sqli}"),
            format!("/api/maps/{traversal}/deaths?hero={sqli}&player={unicode}"),
            format!("/api/players/{long_500}/deep?hero={sqli}&map={traversal}"),
            format!("/api/players/{unicode}/talents?t1={huge_t}&t4={huge_t}&t20={huge_t}"),
            format!("/api/hero/Valla/talents?t1={huge_t}&t7={sqli}&t10={unicode}&t13={huge_t}"),
            format!("/api/lobby/scout?q={sqli}"),
            format!("/api/lobby/scout?q={unicode}"),
            format!("/api/lobby/scout?q={long_500}"),
            "/api/lobby/scout?q=ab%00cd".to_string(),
            "/api/lobby/hero-build/Valla%00".to_string(),
            "/api/hero/Valla%00/talents".to_string(),
            "/api/hero/Valla%00/matchups".to_string(),
            "/api/players/foo%00bar/deep".to_string(),
            "/api/players/foo%00bar/talents".to_string(),
            "/api/players/foo%00bar".to_string(),
            "/api/maps/Sky%00Temple/deaths".to_string(),
            "/api/heroes?map=Sky%00Temple".to_string(),
            "/api/hero/Valla%00".to_string(),
            "/api/matches?hero=Valla%00".to_string(),
            "/api/synergies?map=Sky%00Temple".to_string(),
            "/api/draft-meta?account=me%00".to_string(),
            "/api/compositions?map=Sky%00Temple".to_string(),
            "/api/party-stats?account=me%00".to_string(),
            "/api/patches/foo%00bar".to_string(),
            "/api/hero-changes?class=BUFF%00".to_string(),
            "/api/hero-changes/heroes?patch=p%00".to_string(),
        ];

        for path in paths {
            let (st, bytes) = send(Request::get(&path).body(Body::empty()).unwrap()).await;
            assert!(
                st.as_u16() < 500,
                "unexpected 5xx ({st}) for adversarial path {path}"
            );
            if let Ok(val) = serde_json::from_slice::<J>(&bytes) {
                assert_no_non_finite_json(&val, &path);
            }
        }

        // 3. Verify oversized `?t1=` did not enter ResponseCache.
        {
            let guard = state.analytics_cache.inner.read().unwrap();
            assert!(
                guard.entries.keys().all(|k| k.len() <= MAX_CACHE_KEY_LEN),
                "cache contains oversized key"
            );
        }

        // 4. Lobby ingest handles weird Unicode, non-UTF8 garbage, and empty/short blobs without 500.
        for payload in [
            b"".as_slice(),
            b"short".as_slice(),
            b"\xff\xfe\xfd\x80\x81\x82\xc0\xaf\x00\x01\x02\x03".as_slice(),
            "Игрок#0042🔥🔥🔥".as_bytes(),
        ] {
            let (st, bytes) = send(
                Request::post("/api/lobby")
                    .header("content-type", "application/octet-stream")
                    .body(Body::from(payload.to_vec()))
                    .unwrap(),
            )
            .await;
            assert!(st.as_u16() < 500, "lobby ingest returned {st}");
            let val: J = serde_json::from_slice(&bytes).unwrap();
            assert_no_non_finite_json(&val, "POST /api/lobby");
        }

        // 5. Verify PUT /api/admin/settings invalidates ResponseCache immediately (operator_names).
        let (st, _) = send(
            Request::put("/api/admin/settings")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"operator_names":["NewOp"]}"#))
                .unwrap(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let (st, _) = send(Request::get("/api/synergies").body(Body::empty()).unwrap()).await;
        assert_eq!(st, StatusCode::OK);
        assert!(
            state
                .analytics_cache
                .inner
                .read()
                .unwrap()
                .version
                .as_ref()
                .unwrap()
                .operator_names
                .contains("NewOp"),
            "expected NewOp in cached DataVersion"
        );
        let (st, _) = send(
            Request::put("/api/admin/settings")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"operator_names":["AnotherOp"]}"#))
                .unwrap(),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        // Trigger version check on next cached request -> DataVersion updates to AnotherOp.
        let (st, _) = send(Request::get("/api/synergies").body(Body::empty()).unwrap()).await;
        assert_eq!(st, StatusCode::OK);
        assert!(
            state
                .analytics_cache
                .inner
                .read()
                .unwrap()
                .version
                .as_ref()
                .unwrap()
                .operator_names
                .contains("AnotherOp"),
            "expected AnotherOp in cached DataVersion after PUT /api/admin/settings"
        );

        crate::refdata::tests::drop_db(db, &db_name).await;
    }
}
