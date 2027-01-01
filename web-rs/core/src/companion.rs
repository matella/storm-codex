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
    pub battletag: String,
    pub team: Option<u8>,
    pub toon_handle: Option<String>,
    pub history: Option<PlayerHistory>,
    pub party_size: Option<u8>,
    pub party_group: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SavedBuild {
    pub name: String,
    pub picks: HashMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeroBuilds {
    pub default_name: Option<String>,
    pub default_picks: HashMap<String, String>,
    pub alternates: Vec<SavedBuild>,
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

use crate::json::j_u32;

fn j_str(v: &J, key: &str) -> Option<String> {
    v.get(key)
        .and_then(J::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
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
        // i18n-ignore
        let def = v.get("default").filter(|d| !d.is_null());
        let alternates = v
            // i18n-ignore
            .get("alternates")
            .and_then(J::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|a| SavedBuild {
                        // i18n-ignore
                        name: j_str(a, "name").unwrap_or_default(),
                        // i18n-ignore
                        picks: j_picks(a.get("picks")),
                    })
                    .filter(|a| !a.picks.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        HeroBuilds {
            // i18n-ignore
            default_name: def.and_then(|d| j_str(d, "name")),
            // i18n-ignore
            default_picks: j_picks(def.and_then(|d| d.get("picks"))),
            alternates,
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
                        battletag: j_str(p, "battletag").unwrap_or_default(),
                        // i18n-ignore
                        team: p.get("team").and_then(J::as_u64).map(|t| t as u8),
                        // i18n-ignore
                        toon_handle: j_str(p, "toon_handle"),
                        // i18n-ignore
                        history: p.get("history").and_then(PlayerHistory::from_json),
                        // i18n-ignore
                        party_size: p.get("party_size").and_then(J::as_u64).map(|n| n as u8),
                        // i18n-ignore
                        party_group: j_str(p, "party_group"),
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

/// Active build picks paired with source flag (`true` = saved default/alternate, `false` = history fallback).
#[must_use]
pub fn active_build_tiers(
    build: &HeroBuilds,
    selected_alt: Option<usize>,
) -> (Vec<(u32, String)>, bool) {
    let (picks, is_saved) = match selected_alt.and_then(|i| build.alternates.get(i)) {
        Some(alt) => (&alt.picks, true),
        None if !build.default_picks.is_empty() => (&build.default_picks, true),
        None if !build.history_picks.is_empty() => (&build.history_picks, false),
        None => return (Vec::new(), false),
    };
    let rows = TIERS
        .iter()
        .filter_map(|(key, lvl)| picks.get(*key).map(|t| (*lvl, t.clone())))
        .collect();
    (rows, is_saved)
}

/// Splits `GET /api/synergies` `enemies` into `(strong, tough)` matchups (`WR >= 55%` / `<= 45%`).
#[must_use]
pub fn split_matchups(v: &J, limit: usize) -> (Vec<HeroCount>, Vec<HeroCount>) {
    let rows = v
        // i18n-ignore
        .get("enemies")
        .map(HeroCount::list_from_json)
        .unwrap_or_default();
    let rate = |h: &HeroCount| {
        if h.games > 0 {
            h.wins as f64 / h.games as f64
        } else {
            0.0
        }
    };
    let mut strong: Vec<HeroCount> = rows
        .iter()
        .filter(|h| h.games >= 3 && win_pct(h.wins, h.games).is_some_and(|p| p >= 55))
        .cloned()
        .collect();
    strong.sort_by(|a, b| {
        rate(b)
            .total_cmp(&rate(a))
            .then_with(|| b.games.cmp(&a.games))
    });
    strong.truncate(limit);

    let mut tough: Vec<HeroCount> = rows
        .into_iter()
        .filter(|h| h.games >= 3 && win_pct(h.wins, h.games).is_some_and(|p| p <= 45))
        .collect();
    tough.sort_by(|a, b| {
        rate(a)
            .total_cmp(&rate(b))
            .then_with(|| b.games.cmp(&a.games))
    });
    tough.truncate(limit);
    (strong, tough)
}

/// Reads hero-specific `(strong_against, weak_against)` from `GET /api/hero/{hero}/matchups`,
/// capped at `limit` rows each.
#[must_use]
pub fn split_hero_matchups(v: &J, limit: usize) -> (Vec<HeroCount>, Vec<HeroCount>) {
    let mut strong = v
        // i18n-ignore
        .get("strong_against")
        .map(HeroCount::list_from_json)
        .unwrap_or_default();
    strong.truncate(limit);
    let mut weak = v
        // i18n-ignore
        .get("weak_against")
        .map(HeroCount::list_from_json)
        .unwrap_or_default();
    weak.truncate(limit);
    (strong, weak)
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

/// CSS classes for a pre-game party stack pill (`A`/`B`/`C`/`D` get distinct subtle tints).
#[must_use]
pub fn party_group_class(group: Option<&str>) -> &'static str {
    match group {
        // i18n-ignore
        Some("A") => "cmp-stack cmp-stack-a",
        // i18n-ignore
        Some("B") => "cmp-stack cmp-stack-b",
        // i18n-ignore
        Some("C") => "cmp-stack cmp-stack-c",
        // i18n-ignore
        Some("D") => "cmp-stack cmp-stack-d",
        // i18n-ignore
        _ => "cmp-stack",
    }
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
    fn active_build_prefers_selected_alt_then_default_then_history() {
        let b = HeroBuilds {
            default_name: Some("Default".into()),
            default_picks: HashMap::from([("Tier1Choice".into(), "D".into())]),
            alternates: vec![SavedBuild {
                name: "Q Build".into(),
                picks: HashMap::from([("Tier1Choice".into(), "Q".into())]),
            }],
            history_picks: HashMap::from([("Tier1Choice".into(), "H".into())]),
        };
        assert_eq!(
            active_build_tiers(&b, Some(0)),
            (vec![(1, "Q".into())], true)
        );
        assert_eq!(active_build_tiers(&b, None), (vec![(1, "D".into())], true));

        let hist_only = HeroBuilds {
            history_picks: HashMap::from([("Tier1Choice".into(), "A".into())]),
            ..Default::default()
        };
        assert_eq!(
            active_build_tiers(&hist_only, None),
            (vec![(1, "A".into())], false)
        );
    }

    #[test]
    fn splits_strong_and_tough_matchups() {
        let (strong, tough) = split_matchups(
            &json!({
                "enemies": [
                    { "hero": "Valla", "games": 5, "wins": 4 },
                    { "hero": "Diablo", "games": 4, "wins": 1 },
                    { "hero": "Raynor", "games": 6, "wins": 3 },
                    { "hero": "Nova", "games": 2, "wins": 2 }
                ]
            }),
            4,
        );
        assert_eq!(strong.len(), 1);
        assert_eq!(strong[0].hero, "Valla");
        assert_eq!(tough.len(), 1);
        assert_eq!(tough[0].hero, "Diablo");
    }

    #[test]
    fn splits_hero_specific_matchups() {
        let (strong, weak) = split_hero_matchups(
            &json!({
                "strong_against": [
                    { "hero": "Diablo", "games": 5, "wins": 4 },
                    { "hero": "Muradin", "games": 4, "wins": 3 }
                ],
                "weak_against": [
                    { "hero": "Zeratul", "games": 4, "wins": 1 }
                ]
            }),
            1,
        );
        assert_eq!(strong.len(), 1);
        assert_eq!(strong[0].hero, "Diablo");
        assert_eq!(weak.len(), 1);
        assert_eq!(weak[0].hero, "Zeratul");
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
                "battletag": "Me#1234",
                "team": 0,
                "toon_handle": "2-Hero-1-1",
                "party_size": 4,
                "party_group": "B",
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
            "build": {
                "default": { "name": "AA", "picks": { "Tier1Choice": "D" } },
                "alternates": [{ "name": "Q", "picks": { "Tier1Choice": "Q" } }],
                "history_build": { "picks": { "Tier1Choice": "A" } }
            }
        }));
        assert_eq!(lv.map.as_deref(), Some("Cursed Hollow"));
        assert_eq!(lv.match_id, Some(42));
        assert_eq!(lv.players[0].battletag, "Me#1234");
        assert_eq!(lv.players[0].party_size, Some(4));
        assert_eq!(lv.players[0].party_group.as_deref(), Some("B"));
        assert_eq!(party_group_class(Some("A")), "cmp-stack cmp-stack-a");
        assert_eq!(party_group_class(Some("B")), "cmp-stack cmp-stack-b");
        assert_eq!(party_group_class(Some("C")), "cmp-stack cmp-stack-c");
        assert_eq!(party_group_class(Some("D")), "cmp-stack cmp-stack-d");
        assert_eq!(party_group_class(None), "cmp-stack");
        assert_eq!(lv.map_games, 5);
        assert_eq!(lv.map_wins, 3);
        assert_eq!(lv.map_heroes[0].hero, "Jaina");
        assert_eq!(lv.build.as_ref().unwrap().alternates[0].name, "Q");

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
