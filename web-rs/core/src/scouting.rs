//! Scouting reports: types of `/api/scouting/*` and the pure display helpers. Port of `web/src/scouting.ts` and of
//! `humanize` / `compactEvidence` from `web/src/reportHtml.ts`.

use crate::i18n::{t, t_args};
use crate::json::{
    j_bool, j_f64, j_i64, j_opt_bool, j_opt_f64, j_opt_i64, j_opt_str, j_str, j_str_vec, j_vec,
};
use serde_json::Value as J;
use std::collections::HashMap;

fn j_obj<T: Default>(v: &J, key: &str, f: fn(&J) -> T) -> T {
    v.get(key).map(f).unwrap_or_default()
}

fn j_opt_obj<T>(v: &J, key: &str, f: fn(&J) -> T) -> Option<T> {
    v.get(key).filter(|x| x.is_object()).map(f)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReportStatus {
    #[default]
    Empty,
    Ready,
    Analyzed,
    Stale,
}

impl ReportStatus {
    #[must_use]
    pub fn from_json(v: &J) -> ReportStatus {
        match v.as_str() {
            // i18n-ignore
            Some("ready") => Self::Ready,
            // i18n-ignore
            Some("analyzed") => Self::Analyzed,
            // i18n-ignore
            Some("stale") => Self::Stale,
            _ => Self::Empty,
        }
    }

    pub fn class(self) -> &'static str {
        match self {
            // i18n-ignore
            Self::Empty => "empty",
            // i18n-ignore
            Self::Ready => "ready",
            // i18n-ignore
            Self::Analyzed => "analyzed",
            // i18n-ignore
            Self::Stale => "stale",
        }
    }
    pub fn label(self) -> String {
        match self {
            Self::Empty => t("scouting.status_empty"),
            Self::Ready => t("scouting.status_ready"),
            Self::Analyzed => t("scouting.status_analyzed"),
            Self::Stale => t("scouting.status_stale"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rate {
    pub k: i64,
    pub n: i64,
}

impl Rate {
    #[must_use]
    pub fn from_json(v: &J) -> Rate {
        Rate {
            // i18n-ignore
            k: j_i64(v, "k"),
            // i18n-ignore
            n: j_i64(v, "n"),
        }
    }
}

/// One line of `GET /api/scouting`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScoutingListItem {
    pub id: i64,
    pub title: String,
    pub target_name: Option<String>,
    pub created_at: String,
    pub games: i64,
    pub record: Option<Rate>,
    pub first_date: Option<String>,
    pub last_date: Option<String>,
    pub status: ReportStatus,
}

impl ScoutingListItem {
    #[must_use]
    pub fn from_json(v: &J) -> ScoutingListItem {
        ScoutingListItem {
            // i18n-ignore
            id: j_i64(v, "id"),
            // i18n-ignore
            title: j_str(v, "title"),
            // i18n-ignore
            target_name: j_opt_str(v, "target_name"),
            // i18n-ignore
            created_at: j_str(v, "created_at"),
            // i18n-ignore
            games: j_i64(v, "games"),
            // i18n-ignore
            record: j_opt_obj(v, "record", Rate::from_json),
            // i18n-ignore
            first_date: j_opt_str(v, "first_date"),
            // i18n-ignore
            last_date: j_opt_str(v, "last_date"),
            // i18n-ignore
            status: j_obj(v, "status", ReportStatus::from_json),
        }
    }

    #[must_use]
    pub fn list_from_json(v: &J) -> Vec<ScoutingListItem> {
        v.as_array()
            .map(|arr| arr.iter().map(ScoutingListItem::from_json).collect())
            .unwrap_or_default()
    }
}

/// `day`: the date part of an ISO timestamp, `?` when missing.
pub fn day(iso: Option<&str>) -> String {
    iso.map_or("?".to_string(), |s| s.chars().take(10).collect())
}

// ── report ──────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeroRow {
    pub id: String,
    pub hero: String,
    pub picks: Rate,
    pub record: Rate,
    pub by: Vec<String>,
}

impl HeroRow {
    fn from_json(v: &J) -> HeroRow {
        HeroRow {
            // i18n-ignore
            id: j_str(v, "id"),
            // i18n-ignore
            hero: j_str(v, "hero"),
            // i18n-ignore
            picks: j_obj(v, "picks", Rate::from_json),
            // i18n-ignore
            record: j_obj(v, "record", Rate::from_json),
            // i18n-ignore
            by: j_str_vec(v, "by"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Count {
    pub id: String,
    pub key: String,
    pub count: Rate,
}

impl Count {
    fn from_json(v: &J) -> Count {
        Count {
            // i18n-ignore
            id: j_str(v, "id"),
            // i18n-ignore
            key: j_str(v, "key"),
            // i18n-ignore
            count: j_obj(v, "count", Rate::from_json),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AvgStats {
    pub kills: f64,
    pub deaths: f64,
    pub assists: f64,
    pub kill_participation_pct: f64,
    pub hero_damage_pm: f64,
    pub healing_pm: f64,
    pub time_dead_pct: f64,
}

impl AvgStats {
    fn from_json(v: &J) -> AvgStats {
        AvgStats {
            // i18n-ignore
            kills: j_f64(v, "kills"),
            // i18n-ignore
            deaths: j_f64(v, "deaths"),
            // i18n-ignore
            assists: j_f64(v, "assists"),
            // i18n-ignore
            kill_participation_pct: j_f64(v, "kill_participation_pct"),
            // i18n-ignore
            hero_damage_pm: j_f64(v, "hero_damage_pm"),
            // i18n-ignore
            healing_pm: j_f64(v, "healing_pm"),
            // i18n-ignore
            time_dead_pct: j_f64(v, "time_dead_pct"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerFacts {
    pub pid: String,
    pub toon: String,
    pub name: String,
    pub core: bool,
    pub record: Rate,
    pub heroes: Vec<HeroRow>,
    pub roles: Vec<Count>,
    pub stats: AvgStats,
}

impl PlayerFacts {
    fn from_json(v: &J) -> PlayerFacts {
        PlayerFacts {
            // i18n-ignore
            pid: j_str(v, "pid"),
            // i18n-ignore
            toon: j_str(v, "toon"),
            // i18n-ignore
            name: j_str(v, "name"),
            // i18n-ignore
            core: j_bool(v, "core"),
            // i18n-ignore
            record: j_obj(v, "record", Rate::from_json),
            // i18n-ignore
            heroes: j_vec(v, "heroes", HeroRow::from_json),
            // i18n-ignore
            roles: j_vec(v, "roles", Count::from_json),
            // i18n-ignore
            stats: j_obj(v, "stats", AvgStats::from_json),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapFacts {
    pub map: String,
    pub record: Rate,
    pub wilson: Option<[f64; 2]>,
    pub picks: Vec<HeroRow>,
    pub bans: Vec<Count>,
    pub bans_against: Vec<Count>,
}

impl MapFacts {
    fn from_json(v: &J) -> MapFacts {
        MapFacts {
            // i18n-ignore
            map: j_str(v, "map"),
            // i18n-ignore
            record: j_obj(v, "record", Rate::from_json),
            wilson: v
                // i18n-ignore
                .get("wilson")
                .and_then(J::as_array)
                .and_then(|a| Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?])),
            // i18n-ignore
            picks: j_vec(v, "picks", HeroRow::from_json),
            // i18n-ignore
            bans: j_vec(v, "bans", Count::from_json),
            // i18n-ignore
            bans_against: j_vec(v, "bans_against", Count::from_json),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DraftFacts {
    pub first_pick: Rate,
    pub bans_first: Vec<Count>,
    pub bans_mid: Vec<Count>,
    pub bans_against: Vec<Count>,
    pub openers: Vec<Count>,
    pub opener_roles: Vec<Count>,
    pub last_picks: Vec<Count>,
    pub faced: Vec<HeroRow>,
}

impl DraftFacts {
    fn from_json(v: &J) -> DraftFacts {
        DraftFacts {
            // i18n-ignore
            first_pick: j_obj(v, "first_pick", Rate::from_json),
            // i18n-ignore
            bans_first: j_vec(v, "bans_first", Count::from_json),
            // i18n-ignore
            bans_mid: j_vec(v, "bans_mid", Count::from_json),
            // i18n-ignore
            bans_against: j_vec(v, "bans_against", Count::from_json),
            // i18n-ignore
            openers: j_vec(v, "openers", Count::from_json),
            // i18n-ignore
            opener_roles: j_vec(v, "opener_roles", Count::from_json),
            // i18n-ignore
            last_picks: j_vec(v, "last_picks", Count::from_json),
            // i18n-ignore
            faced: j_vec(v, "faced", HeroRow::from_json),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LevelDiff {
    pub id: String,
    pub minute: i64,
    pub avg: f64,
    pub n: i64,
}

impl LevelDiff {
    fn from_json(v: &J) -> LevelDiff {
        LevelDiff {
            // i18n-ignore
            id: j_str(v, "id"),
            // i18n-ignore
            minute: j_i64(v, "minute"),
            // i18n-ignore
            avg: j_f64(v, "avg"),
            // i18n-ignore
            n: j_i64(v, "n"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LengthBucket {
    pub id: String,
    pub label: String,
    pub record: Rate,
}

impl LengthBucket {
    fn from_json(v: &J) -> LengthBucket {
        LengthBucket {
            // i18n-ignore
            id: j_str(v, "id"),
            // i18n-ignore
            label: j_str(v, "label"),
            // i18n-ignore
            record: j_obj(v, "record", Rate::from_json),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FlowFacts {
    pub first_to_10: Rate,
    pub first_to_10_record: Rate,
    pub first_fort: Rate,
    pub first_fort_record: Rate,
    pub first_objective: Rate,
    pub first_objective_record: Rate,
    pub level_diff: Vec<LevelDiff>,
    pub length: Vec<LengthBucket>,
    pub comebacks: Rate,
    pub throws: Rate,
}

impl FlowFacts {
    fn from_json(v: &J) -> FlowFacts {
        FlowFacts {
            // i18n-ignore
            first_to_10: j_obj(v, "first_to_10", Rate::from_json),
            // i18n-ignore
            first_to_10_record: j_obj(v, "first_to_10_record", Rate::from_json),
            // i18n-ignore
            first_fort: j_obj(v, "first_fort", Rate::from_json),
            // i18n-ignore
            first_fort_record: j_obj(v, "first_fort_record", Rate::from_json),
            // i18n-ignore
            first_objective: j_obj(v, "first_objective", Rate::from_json),
            // i18n-ignore
            first_objective_record: j_obj(v, "first_objective_record", Rate::from_json),
            // i18n-ignore
            level_diff: j_vec(v, "level_diff", LevelDiff::from_json),
            // i18n-ignore
            length: j_vec(v, "length", LengthBucket::from_json),
            // i18n-ignore
            comebacks: j_obj(v, "comebacks", Rate::from_json),
            // i18n-ignore
            throws: j_obj(v, "throws", Rate::from_json),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GamePick {
    pub hero: String,
    pub player: String,
}

impl GamePick {
    fn from_json(v: &J) -> GamePick {
        GamePick {
            // i18n-ignore
            hero: j_str(v, "hero"),
            // i18n-ignore
            player: j_str(v, "player"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameRow {
    pub gid: i64,
    pub date: Option<String>,
    pub map: String,
    pub won: bool,
    pub length_s: f64,
    pub first_pick: Option<bool>,
    pub picks: Vec<GamePick>,
    pub opp_picks: Vec<GamePick>,
    pub bans: Vec<String>,
    pub bans_against: Vec<String>,
}

impl GameRow {
    fn from_json(v: &J) -> GameRow {
        GameRow {
            // i18n-ignore
            gid: j_i64(v, "gid"),
            // i18n-ignore
            date: j_opt_str(v, "date"),
            // i18n-ignore
            map: j_str(v, "map"),
            // i18n-ignore
            won: j_bool(v, "won"),
            // i18n-ignore
            length_s: j_f64(v, "length_s"),
            // i18n-ignore
            first_pick: j_opt_bool(v, "first_pick"),
            // i18n-ignore
            picks: j_vec(v, "picks", GamePick::from_json),
            // i18n-ignore
            opp_picks: j_vec(v, "opp_picks", GamePick::from_json),
            // i18n-ignore
            bans: j_str_vec(v, "bans"),
            // i18n-ignore
            bans_against: j_str_vec(v, "bans_against"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overview {
    pub games: i64,
    pub record: Rate,
    pub excluded: i64,
    pub first_date: Option<String>,
    pub last_date: Option<String>,
    pub builds: Vec<i64>,
    pub avg_length_s: f64,
}

impl Overview {
    fn from_json(v: &J) -> Overview {
        Overview {
            // i18n-ignore
            games: j_i64(v, "games"),
            // i18n-ignore
            record: j_obj(v, "record", Rate::from_json),
            // i18n-ignore
            excluded: j_i64(v, "excluded"),
            // i18n-ignore
            first_date: j_opt_str(v, "first_date"),
            // i18n-ignore
            last_date: j_opt_str(v, "last_date"),
            builds: v
                // i18n-ignore
                .get("builds")
                .and_then(J::as_array)
                .map(|arr| arr.iter().filter_map(J::as_i64).collect())
                .unwrap_or_default(),
            // i18n-ignore
            avg_length_s: j_f64(v, "avg_length_s"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub overview: Overview,
    pub players: Vec<PlayerFacts>,
    pub maps: Vec<MapFacts>,
    pub draft: DraftFacts,
    pub flow: FlowFacts,
    pub games: Vec<GameRow>,
}

impl Facts {
    fn from_json(v: &J) -> Facts {
        Facts {
            // i18n-ignore
            overview: j_obj(v, "overview", Overview::from_json),
            // i18n-ignore
            players: j_vec(v, "players", PlayerFacts::from_json),
            // i18n-ignore
            maps: j_vec(v, "maps", MapFacts::from_json),
            // i18n-ignore
            draft: j_obj(v, "draft", DraftFacts::from_json),
            // i18n-ignore
            flow: j_obj(v, "flow", FlowFacts::from_json),
            // i18n-ignore
            games: j_vec(v, "games", GameRow::from_json),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Candidate {
    pub toon: String,
}

impl Candidate {
    fn from_json(v: &J) -> Candidate {
        Candidate {
            // i18n-ignore
            toon: j_str(v, "toon"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Detection {
    pub candidates: Vec<Candidate>,
    pub ambiguous: bool,
}

impl Detection {
    fn from_json(v: &J) -> Detection {
        Detection {
            // i18n-ignore
            candidates: j_vec(v, "candidates", Candidate::from_json),
            // i18n-ignore
            ambiguous: j_bool(v, "ambiguous"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub facts: Facts,
    pub detection: Detection,
    pub roster: Vec<String>,
    pub roster_auto: bool,
}

impl Snapshot {
    fn from_json(v: &J) -> Snapshot {
        Snapshot {
            // i18n-ignore
            facts: j_obj(v, "facts", Facts::from_json),
            // i18n-ignore
            detection: j_obj(v, "detection", Detection::from_json),
            // i18n-ignore
            roster: j_str_vec(v, "roster"),
            // i18n-ignore
            roster_auto: j_bool(v, "roster_auto"),
        }
    }
}

/// A fact the server resolved for a claim.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Evidence {
    pub id: String,
    pub known: bool,
    pub label: Option<String>,
    pub text: Option<String>,
    pub low: Option<bool>,
}

impl Evidence {
    fn from_json(v: &J) -> Evidence {
        Evidence {
            // i18n-ignore
            id: j_str(v, "id"),
            // i18n-ignore
            known: j_bool(v, "known"),
            // i18n-ignore
            label: j_opt_str(v, "label"),
            // i18n-ignore
            text: j_opt_str(v, "text"),
            // i18n-ignore
            low: j_opt_bool(v, "low"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeroCall {
    pub hero: String,
    pub phase: Option<String>,
    pub player: Option<String>,
    pub why: String,
    pub evidence: Vec<Evidence>,
    pub unsupported: bool,
}

impl HeroCall {
    fn from_json(v: &J) -> HeroCall {
        HeroCall {
            // i18n-ignore
            hero: j_str(v, "hero"),
            // i18n-ignore
            phase: j_opt_str(v, "phase"),
            // i18n-ignore
            player: j_opt_str(v, "player"),
            // i18n-ignore
            why: j_str(v, "why"),
            // i18n-ignore
            evidence: j_vec(v, "evidence", Evidence::from_json),
            // i18n-ignore
            unsupported: j_bool(v, "unsupported"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapCall {
    pub map: String,
    pub why: String,
    pub evidence: Vec<Evidence>,
    pub unsupported: bool,
}

impl MapCall {
    fn from_json(v: &J) -> MapCall {
        MapCall {
            // i18n-ignore
            map: j_str(v, "map"),
            // i18n-ignore
            why: j_str(v, "why"),
            // i18n-ignore
            evidence: j_vec(v, "evidence", Evidence::from_json),
            // i18n-ignore
            unsupported: j_bool(v, "unsupported"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Point {
    pub point: String,
    pub evidence: Vec<Evidence>,
    pub unsupported: bool,
}

impl Point {
    fn from_json(v: &J) -> Point {
        Point {
            // i18n-ignore
            point: j_str(v, "point"),
            // i18n-ignore
            evidence: j_vec(v, "evidence", Evidence::from_json),
            // i18n-ignore
            unsupported: j_bool(v, "unsupported"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapPlan {
    pub map: String,
    pub confidence: Option<String>,
    pub overview: String,
    pub bans: Vec<HeroCall>,
    pub picks: Vec<HeroCall>,
    pub their_picks: Vec<HeroCall>,
    pub considerations: Vec<Point>,
    pub evidence: Vec<Evidence>,
    pub unsupported: bool,
}

impl MapPlan {
    fn from_json(v: &J) -> MapPlan {
        MapPlan {
            // i18n-ignore
            map: j_str(v, "map"),
            // i18n-ignore
            confidence: j_opt_str(v, "confidence"),
            // i18n-ignore
            overview: j_str(v, "overview"),
            // i18n-ignore
            bans: j_vec(v, "bans", HeroCall::from_json),
            // i18n-ignore
            picks: j_vec(v, "picks", HeroCall::from_json),
            // i18n-ignore
            their_picks: j_vec(v, "their_picks", HeroCall::from_json),
            // i18n-ignore
            considerations: j_vec(v, "considerations", Point::from_json),
            // i18n-ignore
            evidence: j_vec(v, "evidence", Evidence::from_json),
            // i18n-ignore
            unsupported: j_bool(v, "unsupported"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapChoice {
    pub pick: Vec<MapCall>,
    pub avoid: Vec<MapCall>,
}

impl MapChoice {
    fn from_json(v: &J) -> MapChoice {
        MapChoice {
            // i18n-ignore
            pick: j_vec(v, "pick", MapCall::from_json),
            // i18n-ignore
            avoid: j_vec(v, "avoid", MapCall::from_json),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct General {
    pub bans: Vec<HeroCall>,
    pub picks: Vec<HeroCall>,
    pub considerations: Vec<Point>,
}

impl General {
    fn from_json(v: &J) -> General {
        General {
            // i18n-ignore
            bans: j_vec(v, "bans", HeroCall::from_json),
            // i18n-ignore
            picks: j_vec(v, "picks", HeroCall::from_json),
            // i18n-ignore
            considerations: j_vec(v, "considerations", Point::from_json),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Analysis {
    pub summary: String,
    pub map_choice: MapChoice,
    pub maps: Vec<MapPlan>,
    pub general: General,
}

impl Analysis {
    fn from_json(v: &J) -> Analysis {
        Analysis {
            // i18n-ignore
            summary: j_str(v, "summary"),
            // i18n-ignore
            map_choice: j_obj(v, "map_choice", MapChoice::from_json),
            // i18n-ignore
            maps: j_vec(v, "maps", MapPlan::from_json),
            // i18n-ignore
            general: j_obj(v, "general", General::from_json),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tally {
    pub claims: i64,
    pub unsupported: i64,
    pub unknown_ids: i64,
}

impl Tally {
    fn from_json(v: &J) -> Tally {
        Tally {
            // i18n-ignore
            claims: j_i64(v, "claims"),
            // i18n-ignore
            unsupported: j_i64(v, "unsupported"),
            // i18n-ignore
            unknown_ids: j_i64(v, "unknown_ids"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScoutTeamPlayer {
    pub toon: String,
    pub name: String,
    pub hero: String,
}

impl ScoutTeamPlayer {
    fn from_json(v: &J) -> ScoutTeamPlayer {
        ScoutTeamPlayer {
            // i18n-ignore
            toon: j_str(v, "toon"),
            // i18n-ignore
            name: j_str(v, "name"),
            // i18n-ignore
            hero: j_str(v, "hero"),
        }
    }

    fn list_from_json(v: &J) -> Vec<ScoutTeamPlayer> {
        v.as_array()
            .map(|arr| arr.iter().map(ScoutTeamPlayer::from_json).collect())
            .unwrap_or_default()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScoutGame {
    pub gid: i64,
    pub played_at: Option<String>,
    pub map: Option<String>,
    pub length_s: Option<f64>,
    pub winner: Option<i64>,
    pub target_team: Option<i64>,
    pub target_source: Option<String>,
    pub teams: [Vec<ScoutTeamPlayer>; 2],
}

impl ScoutGame {
    fn from_json(v: &J) -> ScoutGame {
        // i18n-ignore
        let teams = match v.get("teams").and_then(J::as_array) {
            Some(arr) => [
                arr.first()
                    .map(ScoutTeamPlayer::list_from_json)
                    .unwrap_or_default(),
                arr.get(1)
                    .map(ScoutTeamPlayer::list_from_json)
                    .unwrap_or_default(),
            ],
            None => [Vec::new(), Vec::new()],
        };
        ScoutGame {
            // i18n-ignore
            gid: j_i64(v, "gid"),
            // i18n-ignore
            played_at: j_opt_str(v, "played_at"),
            // i18n-ignore
            map: j_opt_str(v, "map"),
            // i18n-ignore
            length_s: j_opt_f64(v, "length_s"),
            // i18n-ignore
            winner: j_opt_i64(v, "winner"),
            // i18n-ignore
            target_team: j_opt_i64(v, "target_team"),
            // i18n-ignore
            target_source: j_opt_str(v, "target_source"),
            teams,
        }
    }
}

/// `GET /api/scouting/{id}`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScoutingReport {
    pub id: i64,
    pub title: String,
    pub target_name: Option<String>,
    pub anchors: Vec<String>,
    pub facts_version: i64,
    pub snapshot: Option<Snapshot>,
    pub analysis: Option<Analysis>,
    pub analysis_facts_version: Option<i64>,
    pub analysis_model: Option<String>,
    pub analysis_imported_at: Option<String>,
    pub analysis_tally: Option<Tally>,
    pub created_at: String,
    pub updated_at: String,
    pub status: ReportStatus,
    pub games: Vec<ScoutGame>,
}

impl ScoutingReport {
    #[must_use]
    pub fn from_json(v: &J) -> ScoutingReport {
        ScoutingReport {
            // i18n-ignore
            id: j_i64(v, "id"),
            // i18n-ignore
            title: j_str(v, "title"),
            // i18n-ignore
            target_name: j_opt_str(v, "target_name"),
            // i18n-ignore
            anchors: j_str_vec(v, "anchors"),
            // i18n-ignore
            facts_version: j_i64(v, "facts_version"),
            // i18n-ignore
            snapshot: j_opt_obj(v, "snapshot", Snapshot::from_json),
            // i18n-ignore
            analysis: j_opt_obj(v, "analysis", Analysis::from_json),
            // i18n-ignore
            analysis_facts_version: j_opt_i64(v, "analysis_facts_version"),
            // i18n-ignore
            analysis_model: j_opt_str(v, "analysis_model"),
            // i18n-ignore
            analysis_imported_at: j_opt_str(v, "analysis_imported_at"),
            // i18n-ignore
            analysis_tally: j_opt_obj(v, "analysis_tally", Tally::from_json),
            // i18n-ignore
            created_at: j_str(v, "created_at"),
            // i18n-ignore
            updated_at: j_str(v, "updated_at"),
            // i18n-ignore
            status: j_obj(v, "status", ReportStatus::from_json),
            // i18n-ignore
            games: j_vec(v, "games", ScoutGame::from_json),
        }
    }
}

#[cfg(test)]
impl<'de> serde::Deserialize<'de> for ScoutingReport {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let v = J::deserialize(deserializer)?;
        Ok(Self::from_json(&v))
    }
}

/// `7/9 · 78%`; `—` without a sample.
pub fn fmt_rate(r: Option<Rate>) -> String {
    match r {
        Some(r) if r.n > 0 => format!(
            "{}/{} · {}%",
            r.k,
            r.n,
            js_round(r.k as f64 * 100.0 / r.n as f64)
        ),
        _ => "—".to_string(),
    }
}

/// `Math.round`: halves go up.
fn js_round(x: f64) -> i64 {
    (x + 0.5).floor() as i64
}

/// Percentage of a rate, `None` without a sample (`pct` of the page).
pub fn pct(r: Option<Rate>) -> Option<i64> {
    r.filter(|r| r.n > 0)
        .map(|r| js_round(r.k as f64 * 100.0 / r.n as f64))
}

/// `2/3` alone, `—` without a sample (`kn`).
pub fn kn(r: Option<Rate>) -> String {
    match r {
        Some(r) if r.n > 0 => format!("{}/{}", r.k, r.n),
        _ => "—".to_string(),
    }
}

/// `m:ss` of a duration, `?` when unknown.
pub fn fmt_len(s: Option<f64>) -> String {
    s.map_or("?".to_string(), |s| {
        format!(
            "{}:{:02}",
            (s / 60.0).floor() as i64,
            (s % 60.0).floor() as i64
        )
    })
}

/// pN → name of the target team's players.
pub fn pid_names(facts: Option<&Facts>) -> HashMap<String, String> {
    facts
        .map(|f| {
            f.players
                .iter()
                .map(|p| (p.pid.clone(), p.name.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// Anchor of a map (`#map-braxis-holdout`), identical to the HTML export's.
pub fn map_anchor(map: &str) -> String {
    let mut slug = String::new();
    let mut dash = false;
    for c in map.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            slug.push(c);
            dash = false;
        } else if !dash {
            slug.push('-');
            dash = true;
        }
    }
    // i18n-ignore
    format!("map-{}", slug.trim_matches('-'))
}

/// Result of a replay upload → label of the upload queue.
pub fn upload_label(
    status: Option<&str>,
    error_class: Option<&str>,
    target_team: Option<i64>,
) -> String {
    match status {
        // i18n-ignore
        Some("added") if target_team.is_none() => t("scouting.upload_added_missing"),
        // i18n-ignore
        Some("added") => t("scouting.upload_added"),
        // i18n-ignore
        Some("duplicate") => t("scouting.upload_duplicate"),
        // i18n-ignore
        Some("parse_failed") => {
            let err = error_class
                .map(str::to_string)
                .unwrap_or_else(|| t("scouting.upload_error"));
            t_args("scouting.upload_parse_failed", &[("error", err.as_str())])
        }
        Some(other) => other.to_string(),
        None => t("scouting.upload_error"),
    }
}

/// One map of the report: the replays' facts and/or the draft plan.
#[derive(Clone, Debug, PartialEq)]
pub struct MapRow {
    pub map: String,
    pub facts: Option<MapFacts>,
    pub plan: Option<MapPlan>,
}

/// Facts and plans grouped by map (maps of both sides, played maps first in the order of the facts), matched
/// case-insensitively.
pub fn maps_with_plans(facts: Option<&Facts>, plans: &[MapPlan]) -> Vec<MapRow> {
    let key = |m: &str| m.trim().to_lowercase();
    let mut by_key: Vec<(String, MapPlan)> = Vec::new();
    for p in plans {
        let k = key(&p.map);
        if let Some(slot) = by_key.iter_mut().find(|(x, _)| *x == k) {
            slot.1 = p.clone();
        } else {
            by_key.push((k, p.clone()));
        }
    }
    let mut out = Vec::new();
    for m in facts.map(|f| f.maps.as_slice()).unwrap_or_default() {
        let k = key(&m.map);
        let plan = by_key
            .iter()
            .position(|(x, _)| *x == k)
            .map(|i| by_key.remove(i).1);
        out.push(MapRow {
            map: m.map.clone(),
            facts: Some(m.clone()),
            plan,
        });
    }
    for (_, p) in by_key {
        out.push(MapRow {
            map: p.map.clone(),
            facts: None,
            plan: Some(p),
        });
    }
    out
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Replaces every `pN` word with the player's name when known (`\bp(\d+)\b`).
fn replace_pids(text: &str, names: &HashMap<String, String>) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let boundary = i == 0 || !is_word(chars[i - 1]);
        if boundary && chars[i] == 'p' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1 && (j == chars.len() || !is_word(chars[j])) {
                let token: String = chars[i..j].iter().collect();
                out.push_str(names.get(&token).map_or(token.as_str(), String::as_str));
                i = j;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Removes every ` (…)` group, with the whitespace before it, up to the first `)`.
fn strip_parens(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    let mut pending = String::new();
    while let Some(c) = chars.next() {
        if c.is_whitespace() {
            pending.push(c);
        } else if c == '(' {
            for d in chars.by_ref() {
                if d == ')' {
                    break;
                }
            }
            // an unclosed group stays: JS would not match it
            pending.clear();
        } else {
            out.push_str(&pending);
            pending.clear();
            out.push(c);
        }
    }
    out.push_str(&pending);
    out
}

/// Free text of the LLM: `Solo (p5)` → `Solo`, a lone `p3` → its player's name.
pub fn humanize(text: &str, names: &HashMap<String, String>) -> String {
    // `\s*\(p\d+\)` first
    let chars: Vec<char> = text.chars().collect();
    let mut stripped = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() || chars[i] == '(' {
            let mut j = i;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j < chars.len() && chars[j] == '(' && j + 1 < chars.len() && chars[j + 1] == 'p' {
                let mut k = j + 2;
                while k < chars.len() && chars[k].is_ascii_digit() {
                    k += 1;
                }
                if k > j + 2 && k < chars.len() && chars[k] == ')' {
                    i = k + 1;
                    continue;
                }
            }
        }
        stripped.push(chars[i]);
        i += 1;
    }
    replace_pids(&stripped, names)
}

/// Evidence readable by a player: no technical parentheses, no repeat of the board's map, names for `pN`.
pub fn compact_evidence(
    e: &Evidence,
    names: &HashMap<String, String>,
    map: Option<&str>,
) -> (String, String) {
    let mut label = strip_parens(e.label.as_deref().unwrap_or_default())
        .trim()
        .to_string();
    if let Some(m) = map.filter(|m| !m.is_empty()) {
        let prefix = format!("{} — ", m);
        if let Some(rest) = label.strip_prefix(&prefix) {
            label = rest.to_string();
        }
    }
    (
        replace_pids(&label, names),
        replace_pids(e.text.as_deref().unwrap_or_default(), names),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> HashMap<String, String> {
        HashMap::from([("p3".to_string(), "Solo".to_string())])
    }

    #[test]
    fn day_cuts_the_iso_date_and_defaults_to_a_question_mark() {
        assert_eq!(day(Some("2026-11-02T10:00:00Z")), "2026-11-02");
        assert_eq!(day(None), "?");
    }

    #[test]
    fn list_items_decode_with_a_lowercase_status() {
        let raw: J = serde_json::from_str(
            r#"{"id":3,"title":"W4","target_name":null,"created_at":"2026-11-02T10:00:00Z","games":2,"record":{"k":1,"n":2},"first_date":null,"last_date":null,"status":"stale"}"#,
        )
        .unwrap();
        let v = ScoutingListItem::from_json(&raw);
        assert_eq!(v.status.label(), "plan outdated");
        assert_eq!(v.record, Some(Rate { k: 1, n: 2 }));

        let rep = ScoutingReport::from_json(&serde_json::json!({
            "id": 9,
            "title": "Playoffs",
            "status": "analyzed",
            "snapshot": {
                "facts": {
                    "maps": [{ "map": "Braxis Holdout", "wilson": [0.4, 0.9] }]
                },
                "roster": ["t1"],
                "roster_auto": true
            },
            "games": [{
                "gid": 1,
                "teams": [
                    [{ "toon": "a", "name": "A", "hero": "Valla" }],
                    [{ "toon": "b", "name": "B", "hero": "Diablo" }]
                ]
            }]
        }));
        assert_eq!(rep.status, ReportStatus::Analyzed);
        assert_eq!(
            rep.snapshot.as_ref().unwrap().facts.maps[0].wilson,
            Some([0.4, 0.9])
        );
        assert_eq!(rep.games[0].teams[0][0].hero, "Valla");
        assert_eq!(rep.games[0].teams[1][0].hero, "Diablo");
    }

    #[test]
    fn rates_format_like_the_react_helpers() {
        let r = Some(Rate { k: 7, n: 9 });
        assert_eq!(fmt_rate(r), "7/9 · 78%");
        assert_eq!(fmt_rate(Some(Rate { k: 0, n: 0 })), "—");
        assert_eq!(fmt_rate(None), "—");
        assert_eq!(pct(r), Some(78));
        assert_eq!(pct(Some(Rate { k: 1, n: 0 })), None);
        assert_eq!(kn(r), "7/9");
        assert_eq!(kn(None), "—");
    }

    #[test]
    fn lengths_use_minutes_and_two_digit_seconds() {
        assert_eq!(fmt_len(Some(125.0)), "2:05");
        assert_eq!(fmt_len(None), "?");
    }

    #[test]
    fn map_anchors_slug_the_name() {
        assert_eq!(map_anchor("Braxis Holdout"), "map-braxis-holdout");
        assert_eq!(
            map_anchor("Tomb of the Spider Queen"),
            "map-tomb-of-the-spider-queen"
        );
        assert_eq!(map_anchor("  Alterac Pass!"), "map-alterac-pass");
    }

    #[test]
    fn humanize_drops_pid_parentheses_and_names_bare_pids() {
        let n = names();
        assert_eq!(humanize("Solo (p3) opens", &n), "Solo opens");
        assert_eq!(humanize("p3 and p9 play", &n), "Solo and p9 play");
        assert_eq!(humanize("sp3 stays, p3x too", &n), "sp3 stays, p3x too");
    }

    #[test]
    fn compact_evidence_removes_technical_parentheses_and_the_board_map() {
        let e = Evidence {
            label: Some("Braxis Holdout — Picks (n=3)".into()),
            text: Some("p3 won 2/3".into()),
            ..Default::default()
        };
        assert_eq!(
            compact_evidence(&e, &names(), Some("Braxis Holdout")),
            ("Picks".to_string(), "Solo won 2/3".to_string())
        );
        assert_eq!(
            compact_evidence(&e, &names(), None).0,
            "Braxis Holdout — Picks"
        );
    }

    #[test]
    fn maps_with_plans_matches_case_insensitively_and_appends_plan_only_maps() {
        let facts = Facts {
            maps: vec![MapFacts {
                map: "Cursed Hollow".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let plans = vec![
            MapPlan {
                map: "cursed hollow".into(),
                ..Default::default()
            },
            MapPlan {
                map: "Sky Temple".into(),
                ..Default::default()
            },
        ];
        let rows = maps_with_plans(Some(&facts), &plans);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].facts.is_some() && rows[0].plan.is_some());
        assert!(rows[1].facts.is_none() && rows[1].plan.is_some());
    }

    #[test]
    fn upload_labels() {
        assert_eq!(
            upload_label(Some("added"), None, None),
            "added · team not found"
        );
        assert_eq!(upload_label(Some("added"), None, Some(0)), "added");
        assert_eq!(
            upload_label(Some("parse_failed"), Some("old"), None),
            "could not read (old)"
        );
        assert_eq!(upload_label(None, None, None), "error");
    }
}
