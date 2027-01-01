//! Wire types of `GET /api/cast` (mirror of `crates/storm-codex-server/src/cast/mod.rs`).
//! Unknown fields are ignored, so a server that grows a field never breaks the overlay.

use crate::json::{
    j_bool, j_f64, j_opt_f64, j_opt_pair_u32, j_opt_str, j_opt_usize, j_str, j_str_vec, j_u32,
    j_u64, j_usize, j_vec,
};
use serde::{Deserialize, Serialize};
use serde_json::Value as J;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[default]
    Blue,
    Red,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scene {
    Lineups,
    Series,
    Draft,
    Ingame,
    #[default]
    Hide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MapStatus {
    Available,
    Banned,
    Picked,
    Decider,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PoolMap {
    pub name: String,
    pub status: MapStatus,
    /// Only present for banned / picked.
    #[serde(default)]
    pub by: Option<Side>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct CastPlayer {
    pub name: String,
    pub tagline: String,
    pub toon: Option<String>,
}

/// A team as the server stores it, and as `PUT /api/cast/teams` takes it back.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Team {
    pub name: String,
    #[serde(default)]
    pub logo: Option<String>,
    #[serde(default)]
    pub record: String,
    /// Always 5 entries on the server side.
    #[serde(default)]
    pub players: Vec<CastPlayer>,
    #[serde(default)]
    pub captain: Option<usize>,
}

impl Team {
    pub fn named(name: &str) -> Team {
        Team {
            name: name.into(),
            ..Team::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Game {
    pub number: u32,
    pub map: String,
    pub winner: Option<Side>,
    #[serde(default)]
    pub takedowns: (u32, u32),
    /// Replay summary. Read leniently: a malformed one counts as absent instead of breaking the whole
    /// series (React's check is "not null"; the two only differ on a malformed summary).
    #[serde(default, deserialize_with = "lenient")]
    pub summary: Option<GameSummary>,
}

fn lenient<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<GameSummary>, D::Error> {
    Ok(Option::<serde_json::Value>::deserialize(d)?.and_then(|v| serde_json::from_value(v).ok()))
}

/// One player line of the replay summary (`PlayerSummary` in cast/mod.rs).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct PlayerSummary {
    pub side: Option<Side>,
    pub toon: String,
    pub name: String,
    pub hero: String,
    pub kills: u32,
    pub takedowns: u32,
    pub deaths: u32,
    pub assists: u32,
    pub hero_damage: f64,
    pub siege_damage: f64,
    pub healing: f64,
}

/// Replay summary of one game. Pairs are `(blue, red)`; `None` / empty = value absent -> row removed.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct GameSummary {
    /// Map of the replay (storm-stats name); absent in an old summary.
    #[serde(default)]
    pub map: Option<String>,
    /// Game date (ISO 8601 UTC).
    #[serde(default)]
    pub played_at: Option<String>,
    pub duration_secs: f64,
    pub winner: Side,
    pub takedowns: (u32, u32),
    #[serde(default)]
    pub team_level: Option<(u32, u32)>,
    #[serde(default)]
    pub structures: Option<(u32, u32)>,
    #[serde(default)]
    pub merc_camps: Option<(u32, u32)>,
    #[serde(default)]
    pub objectives: Option<(u32, u32)>,
    #[serde(default)]
    pub bans: (Vec<String>, Vec<String>),
    #[serde(default)]
    pub players: Vec<PlayerSummary>,
    /// `(seconds, Blue's XP lead)`; negative = Red ahead.
    #[serde(default)]
    pub xp_lead: Vec<(f64, f64)>,
}

/// `GET /api/cast/lineup`: recent heroes per player (<= 3, empty = hidden).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct HeroCount {
    pub hero: String,
    pub games: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct CastLineup {
    #[serde(default)]
    pub blue: Vec<Vec<HeroCount>>,
    #[serde(default)]
    pub red: Vec<Vec<HeroCount>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineupMode {
    #[default]
    Auto,
    A,
    B,
}

/// `GET /api/draft` (mirror of `DraftState` in api.ts, only what the overlay reads).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct DraftState {
    pub format: String,
    pub first_pick: Side,
    pub map: String,
    pub blue: DraftTeam,
    pub red: DraftTeam,
    pub score: (u32, u32),
    pub bo: u32,
    pub steps: Vec<DraftStep>,
    pub cursor: usize,
    pub assignments: Vec<Option<String>>,
    #[serde(default)]
    pub manual_unavailable: Vec<String>,
    #[serde(default)]
    pub series_bans: Vec<String>,
    #[serde(default)]
    pub replay: Option<DraftReplay>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct DraftTeam {
    pub name: String,
    #[serde(default)]
    pub players: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DraftOrder {
    First,
    Second,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DraftAction {
    Ban,
    Pick,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct DraftStep {
    pub order: DraftOrder,
    pub action: DraftAction,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DraftReplay {
    #[serde(default)]
    pub current: Option<usize>,
    #[serde(default)]
    pub playing: bool,
    #[serde(default)]
    pub next_at_ms: Option<f64>,
    #[serde(default)]
    pub interval_ms: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Slide {
    pub game: Option<u32>,
    pub index: usize,
    pub auto: bool,
    pub interval_ms: u64,
    /// Anchor of the auto rotation (ms, server clock).
    pub since_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct CastSeries {
    /// Identity of the series (uuid set by "New series"; empty before the first one).
    #[serde(default)]
    pub series_id: String,
    pub active: bool,
    pub blue: Team,
    pub red: Team,
    pub bo: u32,
    pub format: String,
    pub score_override: Option<(u32, u32)>,
    pub pool: Vec<PoolMap>,
    pub games: Vec<Game>,
    pub scene: Scene,
    pub slide: Slide,
    #[serde(default)]
    pub lineup_mode: LineupMode,
}

impl Side {
    fn from_json_opt(v: &J) -> Option<Side> {
        match v.as_str() {
            // i18n-ignore
            Some("blue") => Some(Self::Blue),
            // i18n-ignore
            Some("red") => Some(Self::Red),
            _ => None,
        }
    }
}

impl Scene {
    fn from_json(v: &J) -> Scene {
        match v.as_str() {
            // i18n-ignore
            Some("lineups") => Self::Lineups,
            // i18n-ignore
            Some("series") => Self::Series,
            // i18n-ignore
            Some("draft") => Self::Draft,
            // i18n-ignore
            Some("ingame") => Self::Ingame,
            _ => Self::Hide,
        }
    }
}

impl MapStatus {
    fn from_json(v: &J) -> MapStatus {
        match v.as_str() {
            // i18n-ignore
            Some("banned") => Self::Banned,
            // i18n-ignore
            Some("picked") => Self::Picked,
            // i18n-ignore
            Some("decider") => Self::Decider,
            _ => Self::Available,
        }
    }
}

impl PoolMap {
    fn from_json(v: &J) -> PoolMap {
        PoolMap {
            // i18n-ignore
            name: j_str(v, "name"),
            status: v
                // i18n-ignore
                .get("status")
                .map(MapStatus::from_json)
                .unwrap_or(MapStatus::Available),
            // i18n-ignore
            by: v.get("by").and_then(Side::from_json_opt),
        }
    }
}

impl CastPlayer {
    fn from_json(v: &J) -> CastPlayer {
        CastPlayer {
            // i18n-ignore
            name: j_str(v, "name"),
            // i18n-ignore
            tagline: j_str(v, "tagline"),
            // i18n-ignore
            toon: j_opt_str(v, "toon"),
        }
    }
}

impl Team {
    fn from_json(v: &J) -> Team {
        Team {
            // i18n-ignore
            name: j_str(v, "name"),
            // i18n-ignore
            logo: j_opt_str(v, "logo"),
            // i18n-ignore
            record: j_str(v, "record"),
            // i18n-ignore
            players: j_vec(v, "players", CastPlayer::from_json),
            // i18n-ignore
            captain: j_opt_usize(v, "captain"),
        }
    }
}

impl PlayerSummary {
    fn from_json(v: &J) -> PlayerSummary {
        PlayerSummary {
            // i18n-ignore
            side: v.get("side").and_then(Side::from_json_opt),
            // i18n-ignore
            toon: j_str(v, "toon"),
            // i18n-ignore
            name: j_str(v, "name"),
            // i18n-ignore
            hero: j_str(v, "hero"),
            // i18n-ignore
            kills: j_u32(v, "kills"),
            // i18n-ignore
            takedowns: j_u32(v, "takedowns"),
            // i18n-ignore
            deaths: j_u32(v, "deaths"),
            // i18n-ignore
            assists: j_u32(v, "assists"),
            // i18n-ignore
            hero_damage: j_f64(v, "hero_damage"),
            // i18n-ignore
            siege_damage: j_f64(v, "siege_damage"),
            // i18n-ignore
            healing: j_f64(v, "healing"),
        }
    }
}

impl GameSummary {
    fn from_json(v: &J) -> Option<GameSummary> {
        let obj = v.as_object()?;
        // i18n-ignore
        let duration_secs = obj.get("duration_secs")?.as_f64()?;
        // i18n-ignore
        let winner = obj.get("winner").and_then(Side::from_json_opt)?;
        // i18n-ignore
        let takedowns = j_opt_pair_u32(v, "takedowns")?;
        let str_list = |elem: Option<&J>| -> Vec<String> {
            elem.and_then(J::as_array)
                .map(|a| a.iter().filter_map(J::as_str).map(str::to_owned).collect())
                .unwrap_or_default()
        };
        // i18n-ignore
        let bans = match v.get("bans").and_then(J::as_array) {
            Some(a) => (str_list(a.first()), str_list(a.get(1))),
            None => (Vec::new(), Vec::new()),
        };
        let xp_lead = v
            // i18n-ignore
            .get("xp_lead")
            .and_then(J::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|p| {
                        let a = p.as_array()?;
                        Some((a.first()?.as_f64()?, a.get(1)?.as_f64()?))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(GameSummary {
            // i18n-ignore
            map: j_opt_str(v, "map"),
            // i18n-ignore
            played_at: j_opt_str(v, "played_at"),
            duration_secs,
            winner,
            takedowns,
            // i18n-ignore
            team_level: j_opt_pair_u32(v, "team_level"),
            // i18n-ignore
            structures: j_opt_pair_u32(v, "structures"),
            // i18n-ignore
            merc_camps: j_opt_pair_u32(v, "merc_camps"),
            // i18n-ignore
            objectives: j_opt_pair_u32(v, "objectives"),
            bans,
            // i18n-ignore
            players: j_vec(v, "players", PlayerSummary::from_json),
            xp_lead,
        })
    }
}

impl Game {
    fn from_json(v: &J) -> Game {
        Game {
            // i18n-ignore
            number: j_u32(v, "number"),
            // i18n-ignore
            map: j_str(v, "map"),
            // i18n-ignore
            winner: v.get("winner").and_then(Side::from_json_opt),
            // i18n-ignore
            takedowns: j_opt_pair_u32(v, "takedowns").unwrap_or((0, 0)),
            // i18n-ignore
            summary: v.get("summary").and_then(GameSummary::from_json),
        }
    }
}

impl LineupMode {
    fn from_json(v: &J) -> LineupMode {
        match v.as_str() {
            // i18n-ignore
            Some("a") => Self::A,
            // i18n-ignore
            Some("b") => Self::B,
            _ => Self::Auto,
        }
    }
}

impl Slide {
    fn from_json(v: &J) -> Slide {
        Slide {
            // i18n-ignore
            game: v.get("game").and_then(J::as_u64).map(|n| n as u32),
            // i18n-ignore
            index: j_usize(v, "index"),
            // i18n-ignore
            auto: j_bool(v, "auto"),
            // i18n-ignore
            interval_ms: j_u64(v, "interval_ms"),
            // i18n-ignore
            since_ms: j_u64(v, "since_ms"),
        }
    }
}

impl CastSeries {
    #[must_use]
    pub fn from_json(v: &J) -> CastSeries {
        CastSeries {
            // i18n-ignore
            series_id: j_str(v, "series_id"),
            // i18n-ignore
            active: j_bool(v, "active"),
            blue: v
                // i18n-ignore
                .get("blue")
                .map(Team::from_json)
                .unwrap_or_default(),
            red: v
                // i18n-ignore
                .get("red")
                .map(Team::from_json)
                .unwrap_or_default(),
            // i18n-ignore
            bo: j_u32(v, "bo"),
            // i18n-ignore
            format: j_str(v, "format"),
            // i18n-ignore
            score_override: j_opt_pair_u32(v, "score_override"),
            // i18n-ignore
            pool: j_vec(v, "pool", PoolMap::from_json),
            // i18n-ignore
            games: j_vec(v, "games", Game::from_json),
            scene: v
                // i18n-ignore
                .get("scene")
                .map(Scene::from_json)
                .unwrap_or_default(),
            slide: v
                // i18n-ignore
                .get("slide")
                .map(Slide::from_json)
                .unwrap_or_default(),
            lineup_mode: v
                // i18n-ignore
                .get("lineup_mode")
                .map(LineupMode::from_json)
                .unwrap_or_default(),
        }
    }
}

impl CastLineup {
    #[must_use]
    pub fn from_json(v: &J) -> CastLineup {
        let side = |key: &str| {
            v.get(key)
                .and_then(J::as_array)
                .map(|rows| {
                    rows.iter()
                        .map(|row| {
                            row.as_array()
                                .map(|items| {
                                    items
                                        .iter()
                                        .map(|h| HeroCount {
                                            // i18n-ignore
                                            hero: j_str(h, "hero"),
                                            // i18n-ignore
                                            games: j_u32(h, "games"),
                                        })
                                        .collect()
                                })
                                .unwrap_or_default()
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        CastLineup {
            // i18n-ignore
            blue: side("blue"),
            // i18n-ignore
            red: side("red"),
        }
    }
}

impl DraftTeam {
    fn from_json(v: &J) -> DraftTeam {
        DraftTeam {
            // i18n-ignore
            name: j_str(v, "name"),
            // i18n-ignore
            players: j_str_vec(v, "players"),
        }
    }
}

impl DraftStep {
    fn from_json(v: &J) -> DraftStep {
        // i18n-ignore
        let order = match v.get("order").and_then(J::as_str) {
            // i18n-ignore
            Some("second") => DraftOrder::Second,
            _ => DraftOrder::First,
        };
        // i18n-ignore
        let action = match v.get("action").and_then(J::as_str) {
            // i18n-ignore
            Some("pick") => DraftAction::Pick,
            _ => DraftAction::Ban,
        };
        DraftStep { order, action }
    }
}

impl DraftReplay {
    fn from_json(v: &J) -> DraftReplay {
        DraftReplay {
            // i18n-ignore
            current: j_opt_usize(v, "current"),
            // i18n-ignore
            playing: j_bool(v, "playing"),
            // i18n-ignore
            next_at_ms: j_opt_f64(v, "next_at_ms"),
            // i18n-ignore
            interval_ms: j_f64(v, "interval_ms"),
        }
    }
}

impl DraftState {
    #[must_use]
    pub fn from_json(v: &J) -> DraftState {
        DraftState {
            // i18n-ignore
            format: j_str(v, "format"),
            first_pick: v
                // i18n-ignore
                .get("first_pick")
                .and_then(Side::from_json_opt)
                .unwrap_or_default(),
            // i18n-ignore
            map: j_str(v, "map"),
            blue: v
                // i18n-ignore
                .get("blue")
                .map(DraftTeam::from_json)
                .unwrap_or_default(),
            red: v
                // i18n-ignore
                .get("red")
                .map(DraftTeam::from_json)
                .unwrap_or_default(),
            // i18n-ignore
            score: j_opt_pair_u32(v, "score").unwrap_or((0, 0)),
            // i18n-ignore
            bo: j_u32(v, "bo"),
            // i18n-ignore
            steps: j_vec(v, "steps", DraftStep::from_json),
            // i18n-ignore
            cursor: j_usize(v, "cursor"),
            assignments: v
                // i18n-ignore
                .get("assignments")
                .and_then(J::as_array)
                .map(|arr| arr.iter().map(|x| x.as_str().map(str::to_owned)).collect())
                .unwrap_or_default(),
            // i18n-ignore
            manual_unavailable: j_str_vec(v, "manual_unavailable"),
            // i18n-ignore
            series_bans: j_str_vec(v, "series_bans"),
            replay: v
                // i18n-ignore
                .get("replay")
                .filter(|x| x.is_object())
                .map(DraftReplay::from_json),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cast_series_and_draft_state_from_json() {
        let series_json = serde_json::json!({
            "series_id": "s1",
            "active": true,
            "blue": { "name": "Blue", "record": "1-0", "players": [{ "name": "A", "tagline": "", "toon": null }], "captain": 0 },
            "red": { "name": "Red" },
            "bo": 3,
            "format": "normal",
            "score_override": [1, 0],
            "pool": [{ "name": "Cursed Hollow", "status": "picked", "by": "blue" }],
            "games": [{
                "number": 1,
                "map": "Cursed Hollow",
                "winner": "blue",
                "takedowns": [12, 4],
                "summary": {
                    "duration_secs": 900.0,
                    "winner": "blue",
                    "takedowns": [12, 4],
                    "bans": [["Valla"], ["Diablo"]],
                    "xp_lead": [[60.0, 500.0]]
                }
            }, {
                "number": 2,
                "map": "Sky Temple",
                "winner": null,
                "summary": { "bad": true }
            }],
            "scene": "draft",
            "slide": { "game": 1, "index": 2, "auto": true, "interval_ms": 5000, "since_ms": 100 },
            "lineup_mode": "b"
        });
        let via_serde: CastSeries = serde_json::from_value(series_json.clone()).unwrap();
        let via_json = CastSeries::from_json(&series_json);
        assert_eq!(via_json, via_serde);

        let draft_json = serde_json::json!({
            "format": "fearless",
            "first_pick": "red",
            "map": "Braxis Holdout",
            "blue": { "name": "B", "players": ["P1"] },
            "red": { "name": "R", "players": [] },
            "score": [2, 1],
            "bo": 5,
            "steps": [{ "order": "first", "action": "ban" }, { "order": "second", "action": "pick" }],
            "cursor": 1,
            "assignments": ["Valla", null],
            "manual_unavailable": ["Nova"],
            "series_bans": ["Diablo"],
            "replay": { "current": 0, "playing": true, "next_at_ms": 1234.0, "interval_ms": 3000.0 }
        });
        let d_serde: DraftState = serde_json::from_value(draft_json.clone()).unwrap();
        let d_json = DraftState::from_json(&draft_json);
        assert_eq!(d_json, d_serde);
    }
}
