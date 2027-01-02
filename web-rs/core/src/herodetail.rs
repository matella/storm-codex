//! Hero page: wire types and the pure rules (best map, talent build steps).
//! Port of the logic of `web/src/pages/Hero.tsx`.

use std::collections::{BTreeMap, HashMap};

use crate::json::{j_bool, j_f64, j_i64, j_opt_str, j_str, j_vec};
use serde_json::Value as J;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeroMap {
    /// `null` for the games without a known map.
    pub map: Option<String>,
    pub games: i64,
    pub wins: i64,
}

impl HeroMap {
    #[must_use]
    pub fn from_json(v: &J) -> HeroMap {
        HeroMap {
            // i18n-ignore
            map: j_opt_str(v, "map"),
            // i18n-ignore
            games: j_i64(v, "games"),
            // i18n-ignore
            wins: j_i64(v, "wins"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeroBuild {
    /// `TierNChoice` → talent tree id.
    pub talents: BTreeMap<String, String>,
    pub games: i64,
    pub wins: i64,
}

impl HeroBuild {
    #[must_use]
    pub fn from_json(v: &J) -> HeroBuild {
        let mut talents = BTreeMap::new();
        // i18n-ignore
        if let Some(obj) = v.get("talents").and_then(J::as_object) {
            for (k, val) in obj {
                if let Some(s) = val.as_str() {
                    talents.insert(k.clone(), s.to_owned());
                }
            }
        }
        HeroBuild {
            talents,
            // i18n-ignore
            games: j_i64(v, "games"),
            // i18n-ignore
            wins: j_i64(v, "wins"),
        }
    }
}

/// `GET /api/hero/:name`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeroDetail {
    pub hero: String,
    pub games: i64,
    pub wins: i64,
    pub avg_kills: Option<f64>,
    pub avg_deaths: Option<f64>,
    pub avg_takedowns: Option<f64>,
    pub avg_hero_dmg: Option<f64>,
    pub avg_siege_dmg: Option<f64>,
    pub avg_healing: Option<f64>,
    pub avg_xp: Option<f64>,
    pub by_map: Vec<HeroMap>,
    pub builds: Vec<HeroBuild>,
}

impl HeroDetail {
    #[must_use]
    pub fn from_json(v: &J) -> HeroDetail {
        HeroDetail {
            // i18n-ignore
            hero: j_str(v, "hero"),
            // i18n-ignore
            games: j_i64(v, "games"),
            // i18n-ignore
            wins: j_i64(v, "wins"),
            // i18n-ignore
            avg_kills: v.get("avg_kills").and_then(J::as_f64),
            // i18n-ignore
            avg_deaths: v.get("avg_deaths").and_then(J::as_f64),
            // i18n-ignore
            avg_takedowns: v.get("avg_takedowns").and_then(J::as_f64),
            // i18n-ignore
            avg_hero_dmg: v.get("avg_hero_dmg").and_then(J::as_f64),
            // i18n-ignore
            avg_siege_dmg: v.get("avg_siege_dmg").and_then(J::as_f64),
            // i18n-ignore
            avg_healing: v.get("avg_healing").and_then(J::as_f64),
            // i18n-ignore
            avg_xp: v.get("avg_xp").and_then(J::as_f64),
            by_map: v
                // i18n-ignore
                .get("by_map")
                .and_then(J::as_array)
                .map(|arr| arr.iter().map(HeroMap::from_json).collect())
                .unwrap_or_default(),
            builds: v
                // i18n-ignore
                .get("builds")
                .and_then(J::as_array)
                .map(|arr| arr.iter().map(HeroBuild::from_json).collect())
                .unwrap_or_default(),
        }
    }
}

/// One talent of the reference data (`GET /api/dim/talents`, keyed by talent tree id).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DimTalent {
    pub name: String,
    pub tier: i64,
    pub hero: Option<String>,
    pub icon: Option<String>,
    pub sort: Option<i64>,
    pub ability_type: Option<String>,
    pub is_quest: bool,
    pub display_name: Option<String>,
}

impl DimTalent {
    #[must_use]
    pub fn from_json(v: &J) -> DimTalent {
        DimTalent {
            // i18n-ignore
            name: j_str(v, "name"),
            // i18n-ignore
            tier: j_i64(v, "tier"),
            // i18n-ignore
            hero: j_opt_str(v, "hero"),
            // i18n-ignore
            icon: j_opt_str(v, "icon"),
            // i18n-ignore
            sort: v.get("sort").and_then(J::as_i64).filter(|&n| n > 0),
            // i18n-ignore
            ability_type: j_opt_str(v, "abilityType"),
            // i18n-ignore
            is_quest: j_bool(v, "isQuest"),
            // i18n-ignore
            display_name: j_opt_str(v, "displayName"),
        }
    }

    #[must_use]
    pub fn map_from_json(v: &J) -> HashMap<String, DimTalent> {
        let mut out = HashMap::new();
        if let Some(obj) = v.as_object() {
            for (k, val) in obj {
                out.insert(k.clone(), DimTalent::from_json(val));
            }
        }
        out
    }

    /// Localized talent name, falling back to the English `name`.
    pub fn label(&self) -> &str {
        self.display_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.name)
    }
}

/// Canonical HotS talent tier unlock levels in display order.
pub const TALENT_TIER_LEVELS: [i64; 7] = [1, 4, 7, 10, 13, 16, 20];

/// Query parameter name (`t1`..`t20`) for a talent unlock level.
#[must_use]
pub fn tier_param_key(tier: i64) -> Option<&'static str> {
    match tier {
        // i18n-ignore
        1 => Some("t1"),
        // i18n-ignore
        4 => Some("t4"),
        // i18n-ignore
        7 => Some("t7"),
        // i18n-ignore
        10 => Some("t10"),
        // i18n-ignore
        13 => Some("t13"),
        // i18n-ignore
        16 => Some("t16"),
        // i18n-ignore
        20 => Some("t20"),
        _ => None,
    }
}

/// `builds.picks` key (`Tier1Choice`..`Tier7Choice`) for a talent unlock level.
#[must_use]
pub fn tier_choice_key(tier: i64) -> Option<&'static str> {
    match tier {
        // i18n-ignore
        1 => Some("Tier1Choice"),
        // i18n-ignore
        4 => Some("Tier2Choice"),
        // i18n-ignore
        7 => Some("Tier3Choice"),
        // i18n-ignore
        10 => Some("Tier4Choice"),
        // i18n-ignore
        13 => Some("Tier5Choice"),
        // i18n-ignore
        16 => Some("Tier6Choice"),
        // i18n-ignore
        20 => Some("Tier7Choice"),
        _ => None,
    }
}

/// Encodes active conditional tier picks (`1`..`20` → `tree_id`) as query params (`t1=...&t4=...`).
#[must_use]
pub fn talent_selection_query(selected: &BTreeMap<i64, String>) -> String {
    let mut parts = Vec::new();
    for (&tier, tid) in selected {
        if tid.is_empty() {
            continue;
        }
        if let Some(k) = tier_param_key(tier) {
            // i18n-ignore
            parts.push(format!("{k}={}", crate::aggregates::form_encode(tid)));
        }
    }
    parts.join("&")
}

/// Converts selected conditional tier picks (`1`..`20` → `tree_id`) to `POST /api/builds` `picks`.
#[must_use]
pub fn selection_to_build_picks(selected: &BTreeMap<i64, String>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (&tier, tid) in selected {
        if tid.is_empty() {
            continue;
        }
        if let Some(k) = tier_choice_key(tier) {
            out.insert(k.to_owned(), tid.clone());
        }
    }
    out
}

/// One talent option inside a tier of `GET /api/hero/{hero}/talents`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TalentStat {
    pub tree_id: String,
    pub name: String,
    pub icon: Option<String>,
    pub sort: Option<i64>,
    pub ability_type: Option<String>,
    pub description: Option<String>,
    pub is_quest: bool,
    pub picks: i64,
    pub wins: i64,
    pub pick_rate: f64,
    pub win_rate: f64,
}

impl TalentStat {
    fn from_json(v: &J) -> TalentStat {
        TalentStat {
            // i18n-ignore
            tree_id: j_str(v, "tree_id"),
            // i18n-ignore
            name: j_str(v, "name"),
            // i18n-ignore
            icon: j_opt_str(v, "icon"),
            // i18n-ignore
            sort: v.get("sort").and_then(J::as_i64).filter(|&n| n > 0),
            // i18n-ignore
            ability_type: j_opt_str(v, "ability_type"),
            // i18n-ignore
            description: j_opt_str(v, "description"),
            // i18n-ignore
            is_quest: j_bool(v, "is_quest"),
            // i18n-ignore
            picks: j_i64(v, "picks"),
            // i18n-ignore
            wins: j_i64(v, "wins"),
            // i18n-ignore
            pick_rate: j_f64(v, "pick_rate"),
            // i18n-ignore
            win_rate: j_f64(v, "win_rate"),
        }
    }
}

/// One tier row (`1`, `4`, `7`, `10`, `13`, `16`, `20`) of `GET /api/hero/{hero}/talents`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TalentTier {
    pub tier: i64,
    pub total_picks: i64,
    pub talents: Vec<TalentStat>,
}

impl TalentTier {
    fn from_json(v: &J) -> TalentTier {
        TalentTier {
            // i18n-ignore
            tier: j_i64(v, "tier"),
            // i18n-ignore
            total_picks: j_i64(v, "total_picks"),
            // i18n-ignore
            talents: j_vec(v, "talents", TalentStat::from_json),
        }
    }
}

/// `GET /api/hero/{hero}/talents`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeroTalents {
    pub hero: String,
    pub games: i64,
    pub wins: i64,
    pub tiers: Vec<TalentTier>,
    pub selected: BTreeMap<i64, String>,
}

impl HeroTalents {
    #[must_use]
    pub fn from_json(v: &J) -> HeroTalents {
        let mut selected = BTreeMap::new();
        // i18n-ignore
        if let Some(obj) = v.get("selected").and_then(J::as_object) {
            for &tier in &TALENT_TIER_LEVELS {
                if let Some(k) = tier_param_key(tier) {
                    if let Some(tid) = obj.get(k).and_then(J::as_str).filter(|s| !s.is_empty()) {
                        selected.insert(tier, tid.to_owned());
                    }
                }
            }
        }
        HeroTalents {
            // i18n-ignore
            hero: j_str(v, "hero"),
            // i18n-ignore
            games: j_i64(v, "games"),
            // i18n-ignore
            wins: j_i64(v, "wins"),
            // i18n-ignore
            tiers: j_vec(v, "tiers", TalentTier::from_json),
            selected,
        }
    }
}

/// One saved build returned by `GET /api/builds?hero=...`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedBuild {
    pub id: i64,
    pub hero_id: String,
    pub name: String,
    pub picks: BTreeMap<String, String>,
    pub notes: Option<String>,
    pub is_default: bool,
}

impl SavedBuild {
    #[must_use]
    pub fn from_json(v: &J) -> SavedBuild {
        let mut picks = BTreeMap::new();
        // i18n-ignore
        if let Some(obj) = v.get("picks").and_then(J::as_object) {
            for (k, val) in obj {
                if let Some(s) = val.as_str().filter(|s| !s.is_empty()) {
                    picks.insert(k.clone(), s.to_owned());
                }
            }
        }
        SavedBuild {
            // i18n-ignore
            id: j_i64(v, "id"),
            // i18n-ignore
            hero_id: j_str(v, "hero_id"),
            // i18n-ignore
            name: j_str(v, "name"),
            picks,
            // i18n-ignore
            notes: j_opt_str(v, "notes"),
            // i18n-ignore
            is_default: j_bool(v, "is_default"),
        }
    }

    #[must_use]
    pub fn list_from_json(v: &J) -> Vec<SavedBuild> {
        v.as_array()
            .map(|arr| arr.iter().map(SavedBuild::from_json).collect())
            .unwrap_or_default()
    }
}

/// Safe `/images/talents/<file>.png` URL (with optional `?ref=<rev>`), rejecting path traversal.
#[must_use]
pub fn talent_icon_src(icon: &str, rev: Option<&str>) -> Option<String> {
    let name = icon.trim();
    if name.len() <= 4
        // i18n-ignore
        || !name.ends_with(".png")
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
        || name.contains("..")
    {
        return None;
    }
    Some(match rev.filter(|r| !r.is_empty()) {
        // i18n-ignore
        Some(r) => format!(
            "/images/talents/{name}?ref={}",
            crate::route::uri_component(r)
        ),
        // i18n-ignore
        None => format!("/images/talents/{name}"),
    })
}

/// Converts a `TierNChoice -> tree_id` map into canonical level (`1,4,7,10,13,16,20`) -> `tree_id`.
#[must_use]
pub fn selection_from_picks(
    picks: &BTreeMap<String, String>,
    talents: &HashMap<String, DimTalent>,
) -> BTreeMap<i64, String> {
    let mut out = BTreeMap::new();
    for (k, tid) in picks {
        if tid.is_empty() {
            continue;
        }
        let tier = talents
            .get(tid)
            .map(|d| d.tier)
            .filter(|t| TALENT_TIER_LEVELS.contains(t))
            .or_else(|| {
                let n: usize = k
                    // i18n-ignore
                    .strip_prefix("Tier")?
                    // i18n-ignore
                    .strip_suffix("Choice")?
                    .parse()
                    .ok()?;
                match n {
                    1..=7 => Some(TALENT_TIER_LEVELS[n - 1]),
                    10 | 13 | 16 | 20 => Some(n as i64),
                    _ => None,
                }
            });
        if let Some(t) = tier {
            out.insert(t, tid.clone());
        }
    }
    out
}

/// Encodes a tier (`1..=20`) -> `tree_id` map as an in-game HotS build code (`[T2312113,Thrall]`).
/// Returns `None` if no selected talent resolves to a `1..=9` slot digit.
#[must_use]
pub fn encode_hots_build(
    selected: &BTreeMap<i64, String>,
    hero_code: &str,
    talents: &HashMap<String, DimTalent>,
) -> Option<String> {
    let mut digits = [b'0'; 7];
    let mut any = false;
    for (idx, &tier) in TALENT_TIER_LEVELS.iter().enumerate() {
        if let Some(tid) = selected.get(&tier) {
            if let Some(sort) = talents
                .get(tid)
                .and_then(|d| d.sort)
                .filter(|&s| (1..=9).contains(&s))
            {
                digits[idx] = b'0' + sort as u8;
                any = true;
            }
        }
    }
    if !any {
        return None;
    }
    let clean_hero: String = hero_code
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    if clean_hero.is_empty() {
        return None;
    }
    let d_str = std::str::from_utf8(&digits).ok()?;
    // i18n-ignore
    Some(format!("[T{d_str},{clean_hero}]"))
}

/// Encodes a `TierNChoice -> tree_id` map as `[T...,Hero]`.
#[must_use]
pub fn encode_picks_hots_build(
    picks: &BTreeMap<String, String>,
    hero_code: &str,
    talents: &HashMap<String, DimTalent>,
) -> Option<String> {
    encode_hots_build(&selection_from_picks(picks, talents), hero_code, talents)
}

/// Encodes an ordered slice of talent `tree_id`s (from a match row) as `[T...,Hero]`.
#[must_use]
pub fn encode_vec_hots_build(
    picks: &[String],
    hero_code: &str,
    talents: &HashMap<String, DimTalent>,
) -> Option<String> {
    let mut sel = BTreeMap::new();
    for (i, tid) in picks.iter().enumerate() {
        if tid.is_empty() {
            continue;
        }
        let tier = talents
            .get(tid)
            .map(|d| d.tier)
            .filter(|t| TALENT_TIER_LEVELS.contains(t))
            .or_else(|| TALENT_TIER_LEVELS.get(i).copied());
        if let Some(t) = tier {
            sel.insert(t, tid.clone());
        }
    }
    encode_hots_build(&sel, hero_code, talents)
}

/// Parses an in-game HotS build code (`[T1231214,Thrall]`, `[T1201204,Thrall]`, or `T1231214`)
/// against a hero's ordered `tiers`. Returns `(optional_hero_hint, selected_by_tier)`.
#[must_use]
pub fn decode_hots_build(
    raw: &str,
    tiers: &[TalentTier],
) -> Option<(Option<String>, BTreeMap<i64, String>)> {
    let s = raw.trim();
    let inner = s
        .strip_prefix('[')
        .and_then(|x| x.strip_suffix(']'))
        .unwrap_or(s);
    let (code_part, hero_part) = match inner.split_once(',') {
        Some((c, h)) => {
            let h = h.trim();
            (c.trim(), (!h.is_empty()).then(|| h.to_owned()))
        }
        None => (inner.trim(), None),
    };
    let digits = code_part
        .strip_prefix('T')
        .or_else(|| code_part.strip_prefix('t'))?;
    if digits.len() != 7 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut out = BTreeMap::new();
    for (idx, b) in digits.bytes().enumerate() {
        let slot = i64::from(b - b'0');
        if slot == 0 {
            continue;
        }
        let tier_lvl = TALENT_TIER_LEVELS[idx];
        let Some(row) = tiers.iter().find(|t| t.tier == tier_lvl) else {
            continue;
        };
        let pick = row
            .talents
            .iter()
            .find(|t| t.sort == Some(slot))
            .or_else(|| row.talents.get((slot - 1) as usize));
        if let Some(p) = pick {
            out.insert(tier_lvl, p.tree_id.clone());
        }
    }
    (!out.is_empty()).then_some((hero_part, out))
}

/// Picks the highest-pick-rate talent in each tier that has recorded picks.
#[must_use]
pub fn most_picked_selection(data: &HeroTalents) -> BTreeMap<i64, String> {
    let mut out = BTreeMap::new();
    for t in &data.tiers {
        if let Some(best) = t.talents.iter().filter(|x| x.picks > 0).max_by(|a, b| {
            a.picks
                .cmp(&b.picks)
                .then_with(|| a.win_rate.total_cmp(&b.win_rate))
        }) {
            out.insert(t.tier, best.tree_id.clone());
        }
    }
    out
}

/// Picks the highest-win-rate talent in each tier that has recorded picks.
#[must_use]
pub fn highest_wr_selection(data: &HeroTalents) -> BTreeMap<i64, String> {
    let mut out = BTreeMap::new();
    for t in &data.tiers {
        if let Some(best) = t.talents.iter().filter(|x| x.picks > 0).max_by(|a, b| {
            a.win_rate
                .total_cmp(&b.win_rate)
                .then_with(|| a.picks.cmp(&b.picks))
        }) {
            out.insert(t.tier, best.tree_id.clone());
        }
    }
    out
}

/// Resolves the hero's default build: saved `is_default` build, else first saved build, else
/// most-picked archive talents. Returns `(optional_saved_name, selection)`.
#[must_use]
pub fn default_or_top_build(
    saved: &[SavedBuild],
    data: Option<&HeroTalents>,
    talents: &HashMap<String, DimTalent>,
) -> (Option<String>, BTreeMap<i64, String>) {
    if let Some(b) = saved
        .iter()
        .find(|b| b.is_default && !b.picks.is_empty())
        .or_else(|| saved.iter().find(|b| !b.picks.is_empty()))
    {
        return (
            Some(b.name.clone()),
            selection_from_picks(&b.picks, talents),
        );
    }
    (None, data.map(most_picked_selection).unwrap_or_default())
}

/// One row of `GET /api/hero/{hero}/matchups`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MatchupEntry {
    pub hero: String,
    pub games: i64,
    pub wins: i64,
    pub win_rate: f64,
}

impl MatchupEntry {
    fn from_json(v: &J) -> MatchupEntry {
        MatchupEntry {
            // i18n-ignore
            hero: j_str(v, "hero"),
            // i18n-ignore
            games: j_i64(v, "games"),
            // i18n-ignore
            wins: j_i64(v, "wins"),
            // i18n-ignore
            win_rate: j_f64(v, "win_rate"),
        }
    }
}

/// `GET /api/hero/{hero}/matchups`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeroMatchups {
    pub hero: String,
    pub games: i64,
    pub wins: i64,
    pub strong_against: Vec<MatchupEntry>,
    pub weak_against: Vec<MatchupEntry>,
    pub best_with: Vec<MatchupEntry>,
    pub worst_with: Vec<MatchupEntry>,
}

impl HeroMatchups {
    #[must_use]
    pub fn from_json(v: &J) -> HeroMatchups {
        HeroMatchups {
            // i18n-ignore
            hero: j_str(v, "hero"),
            // i18n-ignore
            games: j_i64(v, "games"),
            // i18n-ignore
            wins: j_i64(v, "wins"),
            // i18n-ignore
            strong_against: j_vec(v, "strong_against", MatchupEntry::from_json),
            // i18n-ignore
            weak_against: j_vec(v, "weak_against", MatchupEntry::from_json),
            // i18n-ignore
            best_with: j_vec(v, "best_with", MatchupEntry::from_json),
            // i18n-ignore
            worst_with: j_vec(v, "worst_with", MatchupEntry::from_json),
        }
    }

    pub fn has_any(&self) -> bool {
        !self.strong_against.is_empty()
            || !self.weak_against.is_empty()
            || !self.best_with.is_empty()
            || !self.worst_with.is_empty()
    }
}

/// One hero row of `GET /api/draft-meta`.
#[derive(Clone, Debug, Default, PartialEq)]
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
    pub influence: f64,
}

impl DraftMetaHero {
    fn from_json(v: &J) -> DraftMetaHero {
        DraftMetaHero {
            // i18n-ignore
            hero: j_str(v, "hero"),
            // i18n-ignore
            games: j_i64(v, "games"),
            // i18n-ignore
            wins: j_i64(v, "wins"),
            // i18n-ignore
            win_rate: j_f64(v, "win_rate"),
            // i18n-ignore
            bans: j_i64(v, "bans"),
            // i18n-ignore
            ban_rate: j_f64(v, "ban_rate"),
            // i18n-ignore
            pick_rate: j_f64(v, "pick_rate"),
            // i18n-ignore
            popularity: j_f64(v, "popularity"),
            // i18n-ignore
            early_picks: j_i64(v, "early_picks"),
            // i18n-ignore
            early_wins: j_i64(v, "early_wins"),
            // i18n-ignore
            late_picks: j_i64(v, "late_picks"),
            // i18n-ignore
            late_wins: j_i64(v, "late_wins"),
            // i18n-ignore
            influence: j_f64(v, "influence"),
        }
    }
}

/// `GET /api/draft-meta`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DraftMeta {
    pub total_draft_games: i64,
    pub heroes: Vec<DraftMetaHero>,
}

impl DraftMeta {
    #[must_use]
    pub fn from_json(v: &J) -> DraftMeta {
        DraftMeta {
            // i18n-ignore
            total_draft_games: j_i64(v, "total_draft_games"),
            // i18n-ignore
            heroes: j_vec(v, "heroes", DraftMetaHero::from_json),
        }
    }

    pub fn by_hero(&self, hero: &str) -> Option<&DraftMetaHero> {
        self.heroes.iter().find(|h| h.hero == hero)
    }

    pub fn hero_map(&self) -> HashMap<String, DraftMetaHero> {
        self.heroes
            .iter()
            .map(|h| (h.hero.clone(), h.clone()))
            .collect()
    }
}

/// One 5-role composition row of `GET /api/compositions`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Composition {
    pub roles: Vec<String>,
    pub games: i64,
    pub wins: i64,
    pub win_rate: f64,
    pub avg_length: f64,
}

impl Composition {
    fn from_json(v: &J) -> Composition {
        Composition {
            roles: v
                // i18n-ignore
                .get("roles")
                .and_then(J::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(J::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            // i18n-ignore
            games: j_i64(v, "games"),
            // i18n-ignore
            wins: j_i64(v, "wins"),
            // i18n-ignore
            win_rate: j_f64(v, "win_rate"),
            // i18n-ignore
            avg_length: j_f64(v, "avg_length"),
        }
    }

    #[must_use]
    pub fn list_from_json(v: &J) -> Vec<Composition> {
        // i18n-ignore
        j_vec(v, "compositions", Composition::from_json)
    }
}

/// Maps of the hero, most played first (stable for equal counts).
pub fn maps_by_games(maps: &[HeroMap]) -> Vec<HeroMap> {
    let mut out = maps.to_vec();
    out.sort_by_key(|m| std::cmp::Reverse(m.games));
    out
}

/// Best map with 5+ games: highest win rate, the most played one winning ties (input is most played first).
pub fn best_map(maps: &[HeroMap]) -> Option<&HeroMap> {
    let mut best: Option<&HeroMap> = None;
    for m in maps.iter().filter(|m| m.games >= 5) {
        let rate = |x: &HeroMap| x.wins as f64 / x.games as f64;
        if best.is_none_or(|b| rate(m) > rate(b)) {
            best = Some(m);
        }
    }
    best
}

/// `tierNum`: the first number of a `TierNChoice` key (0 without one).
fn tier_num(key: &str) -> i64 {
    let digits: String = key
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().unwrap_or(0)
}

/// Talent tree ids of a build in level order (`Tier1Choice`, `Tier2Choice`...); other keys are ignored.
pub fn build_picks(talents: &BTreeMap<String, String>) -> Vec<String> {
    let mut picks: Vec<(&String, &String)> = talents
        .iter()
        .filter(|(k, _)| {
            // i18n-ignore
            k.strip_prefix("Tier")
                .is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
        })
        .collect();
    picks.sort_by_key(|(k, _)| tier_num(k));
    picks.into_iter().map(|(_, id)| id.clone()).collect()
}

/// `replace(/([a-z])([A-Z])/g, "$1 $2")`: a talent id shown as words when the reference data does not know it.
pub fn decamelize(id: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn map(m: &str, g: i64, w: i64) -> HeroMap {
        HeroMap {
            map: Some(m.into()),
            games: g,
            wins: w,
        }
    }

    #[test]
    fn the_best_map_needs_five_games_and_ties_go_to_the_most_played() {
        let maps = maps_by_games(&[
            map("A", 4, 4),
            map("B", 10, 6),
            map("C", 5, 3),
            map("D", 20, 12),
        ]);
        assert_eq!(
            maps.iter()
                .filter_map(|m| m.map.as_deref())
                .collect::<Vec<_>>(),
            ["D", "B", "C", "A"]
        );
        // D = B = C = 60 %: the first one (most played) stays
        assert_eq!(best_map(&maps).and_then(|m| m.map.as_deref()), Some("D"));
        assert_eq!(best_map(&[map("A", 4, 4)]), None);
    }

    #[test]
    fn build_steps_follow_the_levels_and_ignore_other_keys() {
        let t: BTreeMap<String, String> = [
            ("Tier10Choice", "ten"),
            ("Tier2Choice", "two"),
            ("Tier1Choice", "one"),
            ("Name", "x"),
            ("TierX", "y"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        assert_eq!(build_picks(&t), ["one", "two", "ten"]);
        assert_eq!(decamelize("HanzoPOTG"), "Hanzo POTG");
        assert_eq!(decamelize("ArthasRime"), "Arthas Rime");
    }

    #[test]
    fn dim_talent_label_prefers_display_name() {
        let parse = |s: &str| DimTalent::from_json(&serde_json::from_str::<J>(s).unwrap());
        let fr =
            parse(r#"{"name":"Pressurized Glands","tier":1,"displayName":"Glandes pressurisées"}"#);
        assert_eq!(fr.label(), "Glandes pressurisées");
        assert_eq!(fr.name, "Pressurized Glands");
        assert_eq!(fr.tier, 1);

        let empty = parse(r#"{"name":"Alpha Wolf","tier":16,"displayName":""}"#);
        assert_eq!(empty.label(), "Alpha Wolf");

        let legacy = parse(r#"{"name":"Alpha Wolf","tier":16}"#);
        assert_eq!(legacy.label(), "Alpha Wolf");

        let map = DimTalent::map_from_json(&serde_json::json!({
            "GreymaneAlphaWolf": { "name": "Alpha Wolf", "tier": 16 }
        }));
        assert_eq!(map["GreymaneAlphaWolf"].label(), "Alpha Wolf");
    }

    #[test]
    fn hero_detail_parses_from_json() {
        let detail = HeroDetail::from_json(&serde_json::json!({
            "hero": "Valla",
            "games": 12,
            "wins": 8,
            "avg_kills": 5.5,
            "avg_deaths": 2,
            "avg_takedowns": null,
            "avg_hero_dmg": 62500,
            "avg_siege_dmg": 48200,
            "avg_healing": 0,
            "avg_xp": null,
            "by_map": [
                { "map": "Cursed Hollow", "games": 6, "wins": 4 },
                { "map": null, "games": 1, "wins": 1 }
            ],
            "builds": [
                { "talents": { "Tier1Choice": "VallaHotPursuit" }, "games": 4, "wins": 3 }
            ]
        }));
        assert_eq!(detail.hero, "Valla");
        assert_eq!(detail.games, 12);
        assert_eq!(detail.wins, 8);
        assert_eq!(detail.avg_kills, Some(5.5));
        assert_eq!(detail.avg_deaths, Some(2.0));
        assert_eq!(detail.avg_takedowns, None);
        assert_eq!(detail.avg_hero_dmg, Some(62500.0));
        assert_eq!(detail.avg_siege_dmg, Some(48200.0));
        assert_eq!(detail.avg_healing, Some(0.0));
        assert_eq!(detail.avg_xp, None);
        assert_eq!(detail.by_map.len(), 2);
        assert_eq!(detail.by_map[0].map.as_deref(), Some("Cursed Hollow"));
        assert_eq!(detail.by_map[1].map, None);
        assert_eq!(
            detail.builds[0]
                .talents
                .get("Tier1Choice")
                .map(String::as_str),
            Some("VallaHotPursuit")
        );
    }

    #[test]
    fn hero_talents_query_and_build_picks_round_trip() {
        let parsed = HeroTalents::from_json(&serde_json::json!({
            "hero": "Valla",
            "games": 8,
            "wins": 5,
            "tiers": [{
                "tier": 1,
                "total_picks": 8,
                "talents": [{
                    "tree_id": "VallaHotPursuit",
                    "name": "Hot Pursuit",
                    "icon": null,
                    "picks": 6,
                    "wins": 4,
                    "pick_rate": 75.0,
                    "win_rate": 66.7
                }]
            }],
            "selected": { "t1": "VallaHotPursuit", "t10": "VallaStrafe" }
        }));
        assert_eq!(parsed.hero, "Valla");
        assert_eq!(parsed.games, 8);
        assert_eq!(parsed.wins, 5);
        assert_eq!(parsed.tiers[0].talents[0].pick_rate, 75.0);
        assert_eq!(
            talent_selection_query(&parsed.selected),
            "t1=VallaHotPursuit&t10=VallaStrafe"
        );
        let picks = selection_to_build_picks(&parsed.selected);
        assert_eq!(
            picks.get("Tier1Choice").map(String::as_str),
            Some("VallaHotPursuit")
        );
        assert_eq!(
            picks.get("Tier4Choice").map(String::as_str),
            Some("VallaStrafe")
        );
    }

    #[test]
    fn matchups_draft_meta_and_compositions_parse_from_json() {
        let mu = HeroMatchups::from_json(&serde_json::json!({
            "hero": "Valla",
            "games": 10,
            "wins": 6,
            "strong_against": [{ "hero": "Diablo", "games": 4, "wins": 3, "win_rate": 75.0 }],
            "weak_against": [{ "hero": "Zeratul", "games": 3, "wins": 1, "win_rate": 33.3 }],
            "best_with": [],
            "worst_with": []
        }));
        assert!(mu.has_any());
        assert_eq!(mu.strong_against[0].hero, "Diablo");
        assert_eq!(mu.weak_against[0].win_rate, 33.3);

        let dm = DraftMeta::from_json(&serde_json::json!({
            "total_draft_games": 20,
            "heroes": [{
                "hero": "Valla",
                "games": 10,
                "wins": 6,
                "win_rate": 60.0,
                "bans": 5,
                "ban_rate": 25.0,
                "pick_rate": 50.0,
                "popularity": 75.0,
                "early_picks": 6,
                "early_wins": 4,
                "late_picks": 4,
                "late_wins": 2,
                "influence": 7.5
            }]
        }));
        assert_eq!(dm.total_draft_games, 20);
        let v = dm.by_hero("Valla").unwrap();
        assert_eq!(v.ban_rate, 25.0);
        assert_eq!(v.popularity, 75.0);
        assert_eq!(v.influence, 7.5);
        assert!(dm.by_hero("Unknown").is_none());

        let comps = Composition::list_from_json(&serde_json::json!({
            "compositions": [{
                "roles": ["Bruiser", "Healer", "Ranged Assassin", "Ranged Assassin", "Tank"],
                "games": 6,
                "wins": 4,
                "win_rate": 66.7,
                "avg_length": 1140.0
            }]
        }));
        assert_eq!(comps.len(), 1);
        assert_eq!(comps[0].roles.len(), 5);
        assert_eq!(comps[0].win_rate, 66.7);
        assert_eq!(comps[0].avg_length, 1140.0);
    }

    #[test]
    fn talent_icon_src_and_hots_build_codec() {
        assert_eq!(
            talent_icon_src("storm_ui_icon_thrall_chainlightning.png", Some("rev-1")).as_deref(),
            Some("/images/talents/storm_ui_icon_thrall_chainlightning.png?ref=rev-1")
        );
        assert_eq!(talent_icon_src("../evil.png", None), None);
        assert_eq!(talent_icon_src("icon.jpg", None), None);

        let dim = DimTalent::map_from_json(&serde_json::json!({
            "T1A": { "name": "A1", "tier": 1, "sort": 2, "icon": "a1.png", "abilityType": "Q", "isQuest": true },
            "T4B": { "name": "B4", "tier": 4, "sort": 1, "icon": "b4.png", "abilityType": "W" },
            "T10R": { "name": "R10", "tier": 10, "sort": 2, "icon": "r10.png", "abilityType": "R" },
            "T20Z": { "name": "Z20", "tier": 20, "sort": 4, "icon": "z20.png", "abilityType": "D" }
        }));
        assert!(dim["T1A"].is_quest);
        assert_eq!(dim["T1A"].sort, Some(2));
        assert_eq!(dim["T1A"].icon.as_deref(), Some("a1.png"));

        let sel: BTreeMap<i64, String> = [
            (1, "T1A".into()),
            (4, "T4B".into()),
            (10, "T10R".into()),
            (20, "T20Z".into()),
        ]
        .into();
        let code = encode_hots_build(&sel, "Li-Ming", &dim).unwrap();
        assert_eq!(code, "[T2102004,LiMing]");

        let tiers = vec![
            TalentTier {
                tier: 1,
                total_picks: 10,
                talents: vec![
                    TalentStat {
                        tree_id: "T1X".into(),
                        sort: Some(1),
                        picks: 2,
                        win_rate: 50.0,
                        ..Default::default()
                    },
                    TalentStat {
                        tree_id: "T1A".into(),
                        sort: Some(2),
                        picks: 8,
                        win_rate: 62.5,
                        ..Default::default()
                    },
                ],
            },
            TalentTier {
                tier: 4,
                total_picks: 10,
                talents: vec![TalentStat {
                    tree_id: "T4B".into(),
                    sort: Some(1),
                    picks: 7,
                    win_rate: 55.0,
                    ..Default::default()
                }],
            },
            TalentTier {
                tier: 10,
                total_picks: 10,
                talents: vec![
                    TalentStat {
                        tree_id: "T10A".into(),
                        sort: Some(1),
                        picks: 3,
                        win_rate: 40.0,
                        ..Default::default()
                    },
                    TalentStat {
                        tree_id: "T10R".into(),
                        sort: Some(2),
                        picks: 7,
                        win_rate: 60.0,
                        ..Default::default()
                    },
                ],
            },
            TalentTier {
                tier: 20,
                total_picks: 10,
                talents: vec![TalentStat {
                    tree_id: "T20Z".into(),
                    sort: Some(4),
                    picks: 5,
                    win_rate: 70.0,
                    ..Default::default()
                }],
            },
        ];
        let (hint, decoded) = decode_hots_build(&code, &tiers).unwrap();
        assert_eq!(hint.as_deref(), Some("LiMing"));
        assert_eq!(decoded, sel);
        assert!(decode_hots_build("not-a-build", &tiers).is_none());

        let saved = SavedBuild::list_from_json(&serde_json::json!([{
            "id": 4,
            "hero_id": "Li-Ming",
            "name": "Orb",
            "picks": { "Tier1Choice": "T1A", "Tier4Choice": "T10R" },
            "is_default": true
        }]));
        let (lbl, def_sel) = default_or_top_build(&saved, None, &dim);
        assert_eq!(lbl.as_deref(), Some("Orb"));
        assert_eq!(def_sel.get(&1).map(String::as_str), Some("T1A"));
        assert_eq!(def_sel.get(&10).map(String::as_str), Some("T10R"));
        assert_eq!(
            encode_picks_hots_build(&saved[0].picks, "LiMing", &dim).as_deref(),
            Some("[T2002000,LiMing]")
        );
    }
}
