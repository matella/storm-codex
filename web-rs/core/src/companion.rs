//! Pure view helpers and JSON readers for the minimalist `/companion` page.

use std::collections::HashMap;

use serde_json::Value as J;

/// HotS talent tier keys (`match_players.data->'talents'`) paired with their unlock level.
pub const TIERS: [(&str, u32); 7] = [
    // i18n-ignore
    ("Tier1Choice", 1),
    // i18n-ignore
    ("Tier2Choice", 4),
    // i18n-ignore
    ("Tier3Choice", 7),
    // i18n-ignore
    ("Tier4Choice", 10),
    // i18n-ignore
    ("Tier5Choice", 13),
    // i18n-ignore
    ("Tier6Choice", 16),
    // i18n-ignore
    ("Tier7Choice", 20),
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeroCount {
    pub hero: String,
    pub games: u32,
    pub wins: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerHistory {
    pub games_with: u32,
    pub wins_with: u32,
    pub games_against: u32,
    pub wins_against: u32,
    pub top_heroes: Vec<HeroCount>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LobbyPlayer {
    pub name: String,
    pub team: Option<u8>,
    pub toon_handle: Option<String>,
    pub history: Option<PlayerHistory>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeroBuilds {
    pub default_picks: HashMap<String, String>,
    pub history_picks: HashMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LobbyView {
    pub players: Vec<LobbyPlayer>,
    pub map: Option<String>,
    pub hero: Option<String>,
    pub me: Option<usize>,
    pub build: Option<HeroBuilds>,
    pub map_heroes: Vec<HeroCount>,
    pub map_games: u32,
    pub map_wins: u32,
    pub match_id: Option<i64>,
    pub status: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScoutHit {
    pub toon: String,
    pub name: String,
    pub history: Option<PlayerHistory>,
}

fn j_str(v: &J, key: &str) -> Option<String> {
    v.get(key)
        .and_then(J::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn j_u32(v: &J, key: &str) -> u32 {
    v.get(key).and_then(J::as_u64).unwrap_or(0) as u32
}

fn j_picks(v: Option<&J>) -> HashMap<String, String> {
    let mut out = HashMap::new();
    if let Some(obj) = v.and_then(J::as_object) {
        for (k, val) in obj {
            if let Some(s) = val.as_str() {
                out.insert(k.clone(), s.to_owned());
            }
        }
    }
    out
}

impl HeroCount {
    #[must_use]
    pub fn list_from_json(v: &J) -> Vec<HeroCount> {
        v.as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        // i18n-ignore
                        let hero = j_str(item, "hero")?;
                        Some(HeroCount {
                            hero,
                            // i18n-ignore
                            games: j_u32(item, "games"),
                            // i18n-ignore
                            wins: j_u32(item, "wins"),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl PlayerHistory {
    fn from_json(v: &J) -> Option<PlayerHistory> {
        if v.is_null() {
            return None;
        }
        Some(PlayerHistory {
            // i18n-ignore
            games_with: j_u32(v, "games_with"),
            // i18n-ignore
            wins_with: j_u32(v, "wins_with"),
            // i18n-ignore
            games_against: j_u32(v, "games_against"),
            // i18n-ignore
            wins_against: j_u32(v, "wins_against"),
            top_heroes: v
                // i18n-ignore
                .get("top_heroes")
                .map(HeroCount::list_from_json)
                .unwrap_or_default(),
        })
    }
}

impl HeroBuilds {
    #[must_use]
    pub fn from_json(v: &J) -> HeroBuilds {
        HeroBuilds {
            // i18n-ignore
            default_picks: j_picks(v.get("default").and_then(|d| d.get("picks"))),
            // i18n-ignore
            history_picks: j_picks(v.get("history_build").and_then(|h| h.get("picks"))),
        }
    }
}

impl LobbyView {
    #[must_use]
    pub fn from_json(v: &J) -> LobbyView {
        let players = v
            // i18n-ignore
            .get("players")
            .and_then(J::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|p| LobbyPlayer {
                        // i18n-ignore
                        name: j_str(p, "name").unwrap_or_default(),
                        // i18n-ignore
                        team: p.get("team").and_then(J::as_u64).map(|t| t as u8),
                        // i18n-ignore
                        toon_handle: j_str(p, "toon_handle"),
                        // i18n-ignore
                        history: p.get("history").and_then(PlayerHistory::from_json),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let me_stats = v.get("me_stats"); // i18n-ignore
        LobbyView {
            players,
            // i18n-ignore
            map: j_str(v, "map"),
            // i18n-ignore
            hero: j_str(v, "hero"),
            // i18n-ignore
            me: v.get("me").and_then(J::as_u64).map(|i| i as usize),
            build: v
                // i18n-ignore
                .get("build")
                .filter(|b| !b.is_null())
                .map(HeroBuilds::from_json),
            map_heroes: me_stats
                // i18n-ignore
                .and_then(|m| m.get("map_heroes"))
                .map(HeroCount::list_from_json)
                .unwrap_or_default(),
            // i18n-ignore
            map_games: me_stats.map(|m| j_u32(m, "map_games")).unwrap_or(0),
            // i18n-ignore
            map_wins: me_stats.map(|m| j_u32(m, "map_wins")).unwrap_or(0),
            // i18n-ignore
            match_id: v.get("match_id").and_then(J::as_i64),
            // i18n-ignore
            status: j_str(v, "status"),
        }
    }
}

impl ScoutHit {
    #[must_use]
    pub fn list_from_json(v: &J) -> Vec<ScoutHit> {
        v.get("players") // i18n-ignore
            .and_then(J::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|p| ScoutHit {
                        // i18n-ignore
                        toon: j_str(p, "toon").unwrap_or_default(),
                        // i18n-ignore
                        name: j_str(p, "name")
                            // i18n-ignore
                            .or_else(|| j_str(p, "matched_name"))
                            .unwrap_or_default(),
                        // i18n-ignore
                        history: p.get("history").and_then(PlayerHistory::from_json),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// Active build picks paired with source flag (`true` = pinned default, `false` = history fallback).
#[must_use]
pub fn active_build_tiers(build: &HeroBuilds) -> (Vec<(u32, String)>, bool) {
    let (picks, is_pinned) = if !build.default_picks.is_empty() {
        (&build.default_picks, true)
    } else if !build.history_picks.is_empty() {
        (&build.history_picks, false)
    } else {
        return (Vec::new(), false);
    };
    let rows = TIERS
        .iter()
        .filter_map(|(key, lvl)| picks.get(*key).map(|t| (*lvl, t.clone())))
        .collect();
    (rows, is_pinned)
}

pub type IndexedPlayer<'a> = (usize, &'a LobbyPlayer);

/// Splits lobby players into `(allies, enemies)` relative to the operator's team (or team 0 vs 1).
#[must_use]
pub fn split_lobby_teams(lobby: &LobbyView) -> (Vec<IndexedPlayer<'_>>, Vec<IndexedPlayer<'_>>) {
    let ally_team = lobby
        .me
        .and_then(|i| lobby.players.get(i))
        .and_then(|p| p.team)
        .unwrap_or(0);
    let mut allies = Vec::new();
    let mut enemies = Vec::new();
    for (i, p) in lobby.players.iter().enumerate() {
        if p.team == Some(ally_team) || (p.team.is_none() && i < 5) {
            allies.push((i, p));
        } else {
            enemies.push((i, p));
        }
    }
    (allies, enemies)
}

/// Ranks operator heroes for a map: favors volume (≥2 games) and win rate, capped at `limit`.
#[must_use]
pub fn rank_map_heroes(mut rows: Vec<HeroCount>, limit: usize) -> Vec<HeroCount> {
    rows.sort_by(|a, b| {
        let a_ok = a.games >= 2;
        let b_ok = b.games >= 2;
        b_ok.cmp(&a_ok)
            .then_with(|| {
                let aw = if a.games > 0 {
                    a.wins as f64 / a.games as f64
                } else {
                    0.0
                };
                let bw = if b.games > 0 {
                    b.wins as f64 / b.games as f64
                } else {
                    0.0
                };
                bw.total_cmp(&aw)
            })
            .then_with(|| b.games.cmp(&a.games))
            .then_with(|| a.hero.cmp(&b.hero))
    });
    rows.truncate(limit);
    rows
}

/// Human-readable fallback for a raw talent tree ID, reusing `herodetail::decamelize`,
/// replacing `_` with spaces, and stripping a redundant leading `"{hero} "` prefix.
#[must_use]
pub fn talent_fallback_label(hero: &str, tid: &str) -> String {
    let spaced = crate::herodetail::decamelize(&tid.replace('_', " "));
    if !hero.is_empty() {
        let prefix = format!("{hero} ");
        if spaced.len() > prefix.len()
            && spaced
                .get(..prefix.len())
                .is_some_and(|p| p.eq_ignore_ascii_case(&prefix))
        {
            return spaced[prefix.len()..].to_owned();
        }
    }
    spaced
}

/// CSS tone class for a win-rate percentage (`"win"`, `"loss"`, or `""`).
#[must_use]
pub fn wr_class(pct: u32) -> &'static str {
    if pct >= 55 {
        // i18n-ignore
        "win"
    } else if pct <= 45 {
        // i18n-ignore
        "loss"
    } else {
        ""
    }
}

/// Integer win-rate percentage (0..=100), or `None` when `games == 0`.
#[must_use]
pub fn win_pct(wins: u32, games: u32) -> Option<u32> {
    (games > 0).then(|| ((wins as f64 / games as f64) * 100.0).round() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ranks_sample_size_before_one_offs() {
        let ranked = rank_map_heroes(
            vec![
                HeroCount {
                    hero: "Nova".into(),
                    games: 1,
                    wins: 1,
                },
                HeroCount {
                    hero: "Valla".into(),
                    games: 4,
                    wins: 3,
                },
                HeroCount {
                    hero: "Muradin".into(),
                    games: 5,
                    wins: 3,
                },
            ],
            2,
        );
        assert_eq!(ranked[0].hero, "Valla");
        assert_eq!(ranked[1].hero, "Muradin");
        assert_eq!(ranked.len(), 2);
    }

    #[test]
    fn active_build_prefers_default_then_history() {
        let b = HeroBuilds {
            default_picks: HashMap::new(),
            history_picks: HashMap::from([
                ("Tier1Choice".into(), "A".into()),
                ("Tier2Choice".into(), "B".into()),
            ]),
        };
        let (tiers, pinned) = active_build_tiers(&b);
        assert!(!pinned);
        assert_eq!(tiers, vec![(1, "A".into()), (4, "B".into())]);
    }

    #[test]
    fn splits_allies_and_enemies_from_me_team() {
        let p = |name: &str, team: u8| LobbyPlayer {
            name: name.into(),
            team: Some(team),
            ..Default::default()
        };
        let lobby = LobbyView {
            me: Some(1),
            players: vec![p("foe", 0), p("me", 1), p("ally", 1)],
            ..Default::default()
        };
        let (allies, enemies) = split_lobby_teams(&lobby);
        assert_eq!(allies.len(), 2);
        assert_eq!(enemies.len(), 1);
        assert_eq!(enemies[0].1.name, "foe");
    }

    #[test]
    fn formats_talent_fallback_and_strips_hero_prefix() {
        assert_eq!(
            talent_fallback_label("Valla", "VallaHotPursuit"),
            "Hot Pursuit"
        );
        assert_eq!(
            talent_fallback_label("Valla", "VallaFarflightQuiver"),
            "Farflight Quiver"
        );
        assert_eq!(talent_fallback_label("Valla", "Tier_1_Pick"), "Tier 1 Pick");
        assert_eq!(wr_class(67), "win");
        assert_eq!(wr_class(50), "");
        assert_eq!(wr_class(33), "loss");
    }

    #[test]
    fn parses_lobby_view_and_scout_hits_from_json() {
        let lv = LobbyView::from_json(&json!({
            "map": "Cursed Hollow",
            "hero": "Valla",
            "me": 0,
            "match_id": 42,
            "players": [{
                "name": "Me",
                "team": 0,
                "toon_handle": "2-Hero-1-1",
                "history": {
                    "games_against": 3,
                    "wins_against": 1,
                    "top_heroes": [{ "hero": "Valla", "games": 5, "wins": 3 }]
                }
            }],
            "me_stats": {
                "map_games": 5,
                "map_wins": 3,
                "map_heroes": [{ "hero": "Jaina", "games": 4, "wins": 2 }]
            },
            "build": { "history_build": { "picks": { "Tier1Choice": "A" } } }
        }));
        assert_eq!(lv.map.as_deref(), Some("Cursed Hollow"));
        assert_eq!(lv.match_id, Some(42));
        assert_eq!(lv.map_games, 5);
        assert_eq!(lv.map_wins, 3);
        assert_eq!(lv.map_heroes[0].hero, "Jaina");
        assert_eq!(lv.players[0].history.as_ref().unwrap().games_against, 3);
        assert_eq!(
            lv.build.as_ref().unwrap().history_picks.get("Tier1Choice"),
            Some(&"A".into())
        );

        let hits = ScoutHit::list_from_json(&json!({
            "players": [{
                "toon": "2-Hero-1-9",
                "matched_name": "Foe",
                "history": { "games_against": 2, "wins_against": 1, "top_heroes": [] }
            }]
        }));
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "Foe");
        assert_eq!(hits[0].toon, "2-Hero-1-9");
    }
}
