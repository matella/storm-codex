//! Local insights (spec `docs/specs/2026-11-17-local-insights-design.md`): wire models of the
//! `/api/matches/{id}/insights`, `/api/records`, `/api/maps/early-leads`, `/api/compare` and
//! `/api/players/{toon}/insights` answers, and the small pure helpers their pages use.

use serde::Deserialize;
use serde_json::Value as J;

use crate::i18n;
use crate::json::{j_bool, j_f64, j_i64, j_opt_bool, j_opt_f64, j_opt_str, j_str, j_u32, j_vec};

fn j_u8(v: &J, key: &str) -> u8 {
    v.get(key).and_then(J::as_u64).unwrap_or(0) as u8
}

fn j_opt_u8(v: &J, key: &str) -> Option<u8> {
    v.get(key)
        .and_then(J::as_u64)
        .and_then(|n| u8::try_from(n).ok())
}

fn j_pair_u32(v: &J, key: &str) -> [u32; 2] {
    v.get(key)
        .and_then(J::as_array)
        .map(|a| {
            [
                a.first().and_then(J::as_u64).unwrap_or(0) as u32,
                a.get(1).and_then(J::as_u64).unwrap_or(0) as u32,
            ]
        })
        .unwrap_or([0, 0])
}

#[derive(Debug, Clone, PartialEq)]
pub struct Death {
    pub time: f64,
    pub team: u8,
    pub victim: String,
    pub victim_hero: String,
    pub killers: Vec<String>,
}

impl Death {
    fn from_json(v: &J) -> Death {
        Death {
            // i18n-ignore
            time: j_f64(v, "time"),
            // i18n-ignore
            team: j_u8(v, "team"),
            // i18n-ignore
            victim: j_str(v, "victim"),
            // i18n-ignore
            victim_hero: j_str(v, "victim_hero"),
            killers: v
                // i18n-ignore
                .get("killers")
                .and_then(J::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(J::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Fight {
    pub start: f64,
    pub end: f64,
    pub lost: [u32; 2],
    pub winner: Option<u8>,
    pub deaths: Vec<Death>,
    pub structures_after: [u32; 2],
    pub camps_after: [u32; 2],
    pub objectives_after: [u32; 2],
}

impl Fight {
    fn from_json(v: &J) -> Fight {
        Fight {
            // i18n-ignore
            start: j_f64(v, "start"),
            // i18n-ignore
            end: j_f64(v, "end"),
            // i18n-ignore
            lost: j_pair_u32(v, "lost"),
            // i18n-ignore
            winner: j_opt_u8(v, "winner"),
            // i18n-ignore
            deaths: j_vec(v, "deaths", Death::from_json),
            // i18n-ignore
            structures_after: j_pair_u32(v, "structures_after"),
            // i18n-ignore
            camps_after: j_pair_u32(v, "camps_after"),
            // i18n-ignore
            objectives_after: j_pair_u32(v, "objectives_after"),
        }
    }
}

#[cfg(test)]
impl<'de> serde::Deserialize<'de> for Fight {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let v = J::deserialize(deserializer)?;
        Ok(Self::from_json(&v))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Camp {
    pub time: f64,
    pub team: u8,
    pub kind: String,
    pub reason: String,
}

impl Camp {
    fn from_json(v: &J) -> Camp {
        Camp {
            // i18n-ignore
            time: j_f64(v, "time"),
            // i18n-ignore
            team: j_u8(v, "team"),
            // i18n-ignore
            kind: j_str(v, "type"),
            // i18n-ignore
            reason: j_str(v, "reason"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlayerWindow {
    pub toon: String,
    pub takedowns: u32,
    pub deaths: u32,
}

impl PlayerWindow {
    fn from_json(v: &J) -> PlayerWindow {
        PlayerWindow {
            // i18n-ignore
            toon: j_str(v, "toon"),
            // i18n-ignore
            takedowns: j_u32(v, "takedowns"),
            // i18n-ignore
            deaths: j_u32(v, "deaths"),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TeamWindow {
    pub level_from: u32,
    pub level_to: u32,
    pub xp: Option<f64>,
    pub structures: u32,
    pub camps: u32,
    pub objectives: u32,
}

impl TeamWindow {
    fn from_json(v: &J) -> TeamWindow {
        TeamWindow {
            // i18n-ignore
            level_from: j_u32(v, "level_from"),
            // i18n-ignore
            level_to: j_u32(v, "level_to"),
            // i18n-ignore
            xp: j_opt_f64(v, "xp"),
            // i18n-ignore
            structures: j_u32(v, "structures"),
            // i18n-ignore
            camps: j_u32(v, "camps"),
            // i18n-ignore
            objectives: j_u32(v, "objectives"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    pub from: f64,
    pub to: f64,
    pub xp_from: Option<f64>,
    pub xp_to: Option<f64>,
    pub players: Vec<PlayerWindow>,
    pub teams: [TeamWindow; 2],
}

impl Window {
    fn from_json(v: &J) -> Window {
        // i18n-ignore
        let teams = match v.get("teams").and_then(J::as_array) {
            Some(a) => [
                a.first().map(TeamWindow::from_json).unwrap_or_default(),
                a.get(1).map(TeamWindow::from_json).unwrap_or_default(),
            ],
            None => [TeamWindow::default(), TeamWindow::default()],
        };
        Window {
            // i18n-ignore
            from: j_f64(v, "from"),
            // i18n-ignore
            to: j_f64(v, "to"),
            // i18n-ignore
            xp_from: j_opt_f64(v, "xp_from"),
            // i18n-ignore
            xp_to: j_opt_f64(v, "xp_to"),
            // i18n-ignore
            players: j_vec(v, "players", PlayerWindow::from_json),
            teams,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TeamfightTotal {
    pub toon: String,
    pub hero_damage: Option<f64>,
    pub damage_taken: Option<f64>,
    pub healing: Option<f64>,
}

impl TeamfightTotal {
    fn from_json(v: &J) -> TeamfightTotal {
        TeamfightTotal {
            // i18n-ignore
            toon: j_str(v, "toon"),
            // i18n-ignore
            hero_damage: j_opt_f64(v, "hero_damage"),
            // i18n-ignore
            damage_taken: j_opt_f64(v, "damage_taken"),
            // i18n-ignore
            healing: j_opt_f64(v, "healing"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MatchInsights {
    pub fights: Vec<Fight>,
    pub camps: Vec<Camp>,
    pub isolated_deaths: Vec<Death>,
    pub window: Option<Window>,
    pub teamfight_totals: Vec<TeamfightTotal>,
}

impl MatchInsights {
    #[must_use]
    pub fn from_json(v: &J) -> MatchInsights {
        MatchInsights {
            // i18n-ignore
            fights: j_vec(v, "fights", Fight::from_json),
            // i18n-ignore
            camps: j_vec(v, "camps", Camp::from_json),
            // i18n-ignore
            isolated_deaths: j_vec(v, "isolated_deaths", Death::from_json),
            window: v
                // i18n-ignore
                .get("window")
                .filter(|x| x.is_object())
                .map(Window::from_json),
            // i18n-ignore
            teamfight_totals: j_vec(v, "teamfight_totals", TeamfightTotal::from_json),
        }
    }
}

/// Choose the clearest takedown swing, using the earliest fight to break ties.
pub fn featured_fight(insights: &MatchInsights) -> Option<&Fight> {
    insights
        .fights
        .iter()
        .filter(|fight| fight.start.is_finite() && fight.start >= 0.0 && fight.lost != [0, 0])
        .max_by(|a, b| {
            let impact = |fight: &Fight| {
                (
                    fight.lost[0].abs_diff(fight.lost[1]),
                    u64::from(fight.lost[0]) + u64::from(fight.lost[1]),
                )
            };
            impact(a)
                .cmp(&impact(b))
                .then_with(|| b.start.total_cmp(&a.start))
        })
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct RecordRow {
    pub value: f64,
    pub toon: String,
    pub name: Option<String>,
    pub hero: Option<String>,
    pub map: Option<String>,
    pub played_at: Option<String>,
    pub match_id: i64,
    #[serde(default)]
    pub mine: bool,
}

impl RecordRow {
    fn from_json(v: &J) -> RecordRow {
        RecordRow {
            // i18n-ignore
            value: j_f64(v, "value"),
            // i18n-ignore
            toon: j_str(v, "toon"),
            // i18n-ignore
            name: j_opt_str(v, "name"),
            // i18n-ignore
            hero: j_opt_str(v, "hero"),
            // i18n-ignore
            map: j_opt_str(v, "map"),
            // i18n-ignore
            played_at: j_opt_str(v, "played_at"),
            // i18n-ignore
            match_id: j_i64(v, "match_id"),
            // i18n-ignore
            mine: j_bool(v, "mine"),
        }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct RecordStat {
    pub key: String,
    pub label: String,
    pub rows: Vec<RecordRow>,
}

impl RecordStat {
    fn from_json(v: &J) -> RecordStat {
        RecordStat {
            // i18n-ignore
            key: j_str(v, "key"),
            // i18n-ignore
            label: j_str(v, "label"),
            // i18n-ignore
            rows: j_vec(v, "rows", RecordRow::from_json),
        }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Records {
    pub stats: Vec<RecordStat>,
}

impl Records {
    #[must_use]
    pub fn from_json(v: &J) -> Records {
        Records {
            // i18n-ignore
            stats: j_vec(v, "stats", RecordStat::from_json),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Lead {
    pub key: String,
    pub label: String,
    pub games: u32,
    pub wins: u32,
    pub my_games: u32,
    pub my_wins: u32,
}

impl Lead {
    fn from_json(v: &J) -> Lead {
        Lead {
            // i18n-ignore
            key: j_str(v, "key"),
            // i18n-ignore
            label: j_str(v, "label"),
            // i18n-ignore
            games: j_u32(v, "games"),
            // i18n-ignore
            wins: j_u32(v, "wins"),
            // i18n-ignore
            my_games: j_u32(v, "my_games"),
            // i18n-ignore
            my_wins: j_u32(v, "my_wins"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MapLeads {
    pub map: String,
    pub games: u32,
    pub leads: Vec<Lead>,
}

impl MapLeads {
    fn from_json(v: &J) -> MapLeads {
        MapLeads {
            // i18n-ignore
            map: j_str(v, "map"),
            // i18n-ignore
            games: j_u32(v, "games"),
            // i18n-ignore
            leads: j_vec(v, "leads", Lead::from_json),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct EarlyLeads {
    pub games: u32,
    pub leads: Vec<Lead>,
    pub maps: Vec<MapLeads>,
}

impl EarlyLeads {
    #[must_use]
    pub fn from_json(v: &J) -> EarlyLeads {
        EarlyLeads {
            // i18n-ignore
            games: j_u32(v, "games"),
            // i18n-ignore
            leads: j_vec(v, "leads", Lead::from_json),
            // i18n-ignore
            maps: j_vec(v, "maps", MapLeads::from_json),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct HeroCount {
    pub hero: String,
    pub games: u32,
    pub wins: u32,
}

impl HeroCount {
    fn from_json(v: &J) -> HeroCount {
        HeroCount {
            // i18n-ignore
            hero: j_str(v, "hero"),
            // i18n-ignore
            games: j_u32(v, "games"),
            // i18n-ignore
            wins: j_u32(v, "wins"),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Card {
    pub toon: String,
    pub name: Option<String>,
    pub games: u32,
    pub wins: u32,
    pub kills: Option<f64>,
    pub deaths: Option<f64>,
    pub assists: Option<f64>,
    pub heroes: Vec<HeroCount>,
}

impl Card {
    fn from_json(v: &J) -> Card {
        Card {
            // i18n-ignore
            toon: j_str(v, "toon"),
            // i18n-ignore
            name: j_opt_str(v, "name"),
            // i18n-ignore
            games: j_u32(v, "games"),
            // i18n-ignore
            wins: j_u32(v, "wins"),
            // i18n-ignore
            kills: j_opt_f64(v, "kills"),
            // i18n-ignore
            deaths: j_opt_f64(v, "deaths"),
            // i18n-ignore
            assists: j_opt_f64(v, "assists"),
            // i18n-ignore
            heroes: j_vec(v, "heroes", HeroCount::from_json),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Together {
    pub games: u32,
    pub wins: u32,
}

impl Together {
    fn from_json(v: &J) -> Together {
        Together {
            // i18n-ignore
            games: j_u32(v, "games"),
            // i18n-ignore
            wins: j_u32(v, "wins"),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Against {
    pub games: u32,
    pub a_wins: u32,
}

impl Against {
    fn from_json(v: &J) -> Against {
        Against {
            // i18n-ignore
            games: j_u32(v, "games"),
            // i18n-ignore
            a_wins: j_u32(v, "a_wins"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SharedGame {
    pub match_id: i64,
    pub map: Option<String>,
    pub played_at: Option<String>,
    pub together: bool,
    pub a_hero: Option<String>,
    pub b_hero: Option<String>,
    pub a_win: Option<bool>,
}

impl SharedGame {
    fn from_json(v: &J) -> SharedGame {
        SharedGame {
            // i18n-ignore
            match_id: j_i64(v, "match_id"),
            // i18n-ignore
            map: j_opt_str(v, "map"),
            // i18n-ignore
            played_at: j_opt_str(v, "played_at"),
            // i18n-ignore
            together: j_bool(v, "together"),
            // i18n-ignore
            a_hero: j_opt_str(v, "a_hero"),
            // i18n-ignore
            b_hero: j_opt_str(v, "b_hero"),
            // i18n-ignore
            a_win: j_opt_bool(v, "a_win"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Compare {
    pub a: Card,
    pub b: Card,
    pub together: Together,
    pub against: Against,
    pub shared: Vec<SharedGame>,
}

impl Compare {
    #[must_use]
    pub fn from_json(v: &J) -> Compare {
        Compare {
            // i18n-ignore
            a: v.get("a").map(Card::from_json).unwrap_or_default(),
            // i18n-ignore
            b: v.get("b").map(Card::from_json).unwrap_or_default(),
            together: v
                // i18n-ignore
                .get("together")
                .map(Together::from_json)
                .unwrap_or_default(),
            against: v
                // i18n-ignore
                .get("against")
                .map(Against::from_json)
                .unwrap_or_default(),
            // i18n-ignore
            shared: j_vec(v, "shared", SharedGame::from_json),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Nemesis {
    pub toon: String,
    pub name: Option<String>,
    pub kills: u32,
    pub games: u32,
}

impl Nemesis {
    fn from_json(v: &J) -> Nemesis {
        Nemesis {
            // i18n-ignore
            toon: j_str(v, "toon"),
            // i18n-ignore
            name: j_opt_str(v, "name"),
            // i18n-ignore
            kills: j_u32(v, "kills"),
            // i18n-ignore
            games: j_u32(v, "games"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ranked {
    pub name: String,
    pub games: u32,
    pub wins: u32,
    pub pct: f64,
}

impl Ranked {
    fn from_json(v: &J) -> Ranked {
        Ranked {
            // i18n-ignore
            name: j_str(v, "name"),
            // i18n-ignore
            games: j_u32(v, "games"),
            // i18n-ignore
            wins: j_u32(v, "wins"),
            // i18n-ignore
            pct: j_f64(v, "pct"),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Count {
    pub losses: u32,
    pub wins: u32,
    pub count: u32,
}

impl Count {
    fn from_json(v: &J) -> Count {
        Count {
            // i18n-ignore
            losses: j_u32(v, "losses"),
            // i18n-ignore
            wins: j_u32(v, "wins"),
            // i18n-ignore
            count: j_u32(v, "count"),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DeathCount {
    pub total: u32,
    pub isolated: u32,
}

impl DeathCount {
    fn from_json(v: &J) -> DeathCount {
        DeathCount {
            // i18n-ignore
            total: j_u32(v, "total"),
            // i18n-ignore
            isolated: j_u32(v, "isolated"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlayerInsights {
    pub games: u32,
    pub small_sample: bool,
    pub nemesis: Vec<Nemesis>,
    pub thrown: Count,
    pub comebacks: Count,
    pub deaths: DeathCount,
    pub maps: Vec<Ranked>,
    pub heroes: Vec<Ranked>,
}

impl PlayerInsights {
    #[must_use]
    pub fn from_json(v: &J) -> PlayerInsights {
        PlayerInsights {
            // i18n-ignore
            games: j_u32(v, "games"),
            // i18n-ignore
            small_sample: j_bool(v, "small_sample"),
            // i18n-ignore
            nemesis: j_vec(v, "nemesis", Nemesis::from_json),
            thrown: v
                // i18n-ignore
                .get("thrown")
                .map(Count::from_json)
                .unwrap_or_default(),
            comebacks: v
                // i18n-ignore
                .get("comebacks")
                .map(Count::from_json)
                .unwrap_or_default(),
            deaths: v
                // i18n-ignore
                .get("deaths")
                .map(DeathCount::from_json)
                .unwrap_or_default(),
            // i18n-ignore
            maps: j_vec(v, "maps", Ranked::from_json),
            // i18n-ignore
            heroes: j_vec(v, "heroes", Ranked::from_json),
        }
    }
}

/// Rounded percentage, 0 when there is nothing to divide.
pub fn pct(n: u32, d: u32) -> u32 {
    if d == 0 {
        0
    } else {
        ((n as f64) * 100.0 / d as f64).round() as u32
    }
}

/// `m:ss` of game seconds (negative = before the gates, shown as 0:00).
pub fn clock(s: f64) -> String {
    let s = s.max(0.0).floor() as i64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Parses `m:ss`, `mm:ss` or plain seconds. `None` for anything else.
pub fn parse_clock(s: &str) -> Option<f64> {
    let s = s.trim();
    match s.split_once(':') {
        Some((m, sec)) => {
            let m: u32 = m.parse().ok()?;
            let sec: u32 = sec.parse().ok()?;
            (sec < 60).then_some((m * 60 + sec) as f64)
        }
        None => s.parse::<u32>().ok().map(f64::from),
    }
}

/// Plain words for a camp reason code of the API.
pub fn camp_reason_label(code: &str) -> String {
    match code {
        // i18n-ignore
        "traded_for_objective" => i18n::t("insights.camp_traded"),
        // i18n-ignore
        "before_objective" => i18n::t("insights.camp_before_obj"),
        // i18n-ignore
        "after_won_fight" => i18n::t("insights.camp_after_fight"),
        _ => i18n::t("insights.camp_quiet"),
    }
}

/// Camp reasons in display order, with the count per team.
pub fn camp_table(camps: &[Camp]) -> Vec<(String, [u32; 2])> {
    [
        // i18n-ignore
        "traded_for_objective",
        // i18n-ignore
        "before_objective",
        // i18n-ignore
        "after_won_fight",
        // i18n-ignore
        "quiet",
    ]
    .iter()
    .map(|code| {
        let mut c = [0, 0];
        for x in camps.iter().filter(|x| x.reason == *code) {
            c[x.team as usize % 2] += 1;
        }
        (camp_reason_label(code), c)
    })
    .collect()
}

/// Big numbers as `12.3k`, small ones as is.
pub fn short_num(v: f64) -> String {
    if v.abs() >= 1000.0 {
        // i18n-ignore
        format!("{:.1}k", v / 1000.0)
    } else {
        format!("{}", v.round() as i64)
    }
}

/// First stat whose top row is `match_id` (`rows` is sorted best-first by the server): the
/// `/record-flash` source's "did the newest game set a record" check. `records?mine=true` already
/// restricts every row to the operator, so no extra ownership check is needed here.
#[must_use]
pub fn new_personal_record(stats: &[RecordStat], match_id: i64) -> Option<(String, f64)> {
    stats.iter().find_map(|s| {
        let top = s.rows.first()?;
        (top.match_id == match_id).then(|| (s.label.clone(), top.value))
    })
}

/// Query string of `/api/records`.
pub fn records_query(
    mode: Option<i64>,
    map: Option<&str>,
    hero: Option<&str>,
    mine: bool,
) -> String {
    let mut q = Vec::new();
    if let Some(m) = mode {
        // i18n-ignore
        q.push(format!("mode={m}"));
    }
    if let Some(m) = map.filter(|m| !m.is_empty()) {
        // i18n-ignore
        q.push(format!("map={}", crate::route::uri_component(m)));
    }
    if let Some(h) = hero.filter(|h| !h.is_empty()) {
        // i18n-ignore
        q.push(format!("hero={}", crate::route::uri_component(h)));
    }
    if mine {
        // i18n-ignore
        q.push("mine=true".into());
    }
    q.join("&")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn clock_round_trips() {
        assert_eq!(clock(75.9), "1:15");
        assert_eq!(clock(-30.0), "0:00");
        assert_eq!(parse_clock("1:15"), Some(75.0));
        assert_eq!(parse_clock(" 12:05 "), Some(725.0));
        assert_eq!(parse_clock("90"), Some(90.0));
        assert_eq!(parse_clock("1:75"), None);
        assert_eq!(parse_clock("abc"), None);
    }

    #[test]
    fn camp_table_counts_per_reason_and_team() {
        let c = |team, reason: &str| Camp {
            time: 0.0,
            team,
            kind: "Siege Camp".into(),
            reason: reason.into(),
        };
        let t = camp_table(&[c(0, "quiet"), c(1, "quiet"), c(1, "before_objective")]);
        assert_eq!(t[1], ("Before an objective".to_string(), [0, 1]));
        assert_eq!(t[3], ("Quiet moment".to_string(), [1, 1]));
    }

    #[test]
    fn small_helpers() {
        assert_eq!(pct(1, 3), 33);
        assert_eq!(pct(1, 0), 0);
        assert_eq!(short_num(12345.0), "12.3k");
        assert_eq!(short_num(999.4), "999");
        assert_eq!(
            records_query(Some(50091), Some("Sky Temple"), None, true),
            "mode=50091&map=Sky%20Temple&mine=true"
        );
        assert_eq!(records_query(None, None, None, false), "");
    }

    #[test]
    fn new_personal_record_finds_the_first_matching_stat() {
        let row = |match_id, value| RecordRow {
            value,
            toon: "t".into(),
            name: None,
            hero: None,
            map: None,
            played_at: None,
            match_id,
            mine: true,
        };
        let stats = vec![
            RecordStat {
                key: "kills".into(),
                label: "Most kills".into(),
                rows: vec![row(10, 12.0)],
            },
            RecordStat {
                key: "takedowns".into(),
                label: "Most takedowns".into(),
                rows: vec![row(11, 20.0)],
            },
        ];
        assert_eq!(
            new_personal_record(&stats, 11),
            Some(("Most takedowns".to_string(), 20.0))
        );
        assert_eq!(new_personal_record(&stats, 999), None);
        assert_eq!(
            new_personal_record(
                &[RecordStat {
                    key: "k".into(),
                    label: "L".into(),
                    rows: vec![]
                }],
                1
            ),
            None
        );
    }

    #[test]
    fn parses_the_match_insights_answer() {
        let j = r#"{"fights":[{"start":1.0,"end":2.0,"lost":[2,1],"winner":1,"deaths":[],
            "structures_after":[0,1],"camps_after":[0,0],"objectives_after":[0,0]}],
            "camps":[{"time":3.0,"team":0,"type":"Siege Camp","reason":"quiet"}],
            "isolated_deaths":[],"window":null,
            "teamfight_totals":[{"toon":"t","hero_damage":10.0,"damage_taken":null,"healing":null}]}"#;
        let m = MatchInsights::from_json(&serde_json::from_str::<J>(j).unwrap());
        assert_eq!(m.fights[0].winner, Some(1));
        assert_eq!(m.fights[0].lost, [2, 1]);
        assert_eq!(m.camps[0].kind, "Siege Camp");
        assert_eq!(m.teamfight_totals[0].hero_damage, Some(10.0));
    }
}
