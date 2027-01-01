//! Match detail page: pure rules over the rich storm-stats JSON (`GET /api/matches/:id`), kept as `serde_json::Value`
//! like the untyped `any` of the React page. Port of the logic of `web/src/pages/MatchDetail.tsx` and of
//! `LevelAdvantage` (`components/ds/match.tsx`).
//!
//! The object key order is the JSON order (`preserve_order`): the scoreboard lists players the way the server wrote them.

use std::collections::HashMap;

use serde_json::Value;

use crate::{
    i18n::{t, t_args, t_key, t_plural, Key},
    session::{fmt_dur, to_fixed1},
};

static NULL: Value = Value::Null;

/// `v[key]`, `null` when missing.
pub fn get<'a>(v: &'a Value, key: &str) -> &'a Value {
    v.get(key).unwrap_or(&NULL)
}

/// `v[i]` of an array or `v["i"]` of an object (the server uses both for the two teams).
pub fn idx(v: &Value, i: usize) -> &Value {
    match v {
        Value::Array(a) => a.get(i).unwrap_or(&NULL),
        Value::Object(o) => o.get(&i.to_string()).unwrap_or(&NULL),
        _ => &NULL,
    }
}

/// `num`: the number, 0 for anything else.
pub fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

/// The value as an array (empty when it is not one).
pub fn arr(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

/// A string field, `None` when missing or not a string.
pub fn text(v: &Value) -> Option<&str> {
    v.as_str()
}

/// `v === n` for a JSON number (the parser writes `0.0` for team numbers).
pub fn is_num(v: &Value, n: f64) -> bool {
    v.as_f64() == Some(n)
}

/// Present and not `null` (`!= null`).
pub fn some(v: &Value) -> bool {
    !v.is_null()
}

/// JS truthiness of a JSON value.
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// `Math.round`: halves go up.
pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// `fmtK`: `1.2k` from a thousand, the rounded number below.
pub fn fmt_k(n: f64) -> String {
    if n >= 1000.0 {
        // i18n-ignore
        format!("{}k", to_fixed1(n / 1000.0))
    } else {
        format!("{}", js_round(n))
    }
}

/// `fmtClock`: signed `m:ss` (negative times are before the start of the game).
pub fn fmt_clock(sec: f64) -> String {
    let s = sec.abs().floor() as i64;
    format!(
        "{}{}:{:02}",
        if sec < 0.0 { "−" } else { "" },
        s / 60,
        s % 60
    )
}

/// `announceLabel` of a callout message.
pub fn announce_label(a: &Value) -> String {
    match a
        .as_object()
        .and_then(|o| o.keys().next())
        .map(String::as_str)
    {
        // i18n-ignore
        Some("Ability") => t("match.announce_ability"),
        // i18n-ignore
        Some("Vitals") => t("match.announce_vitals"),
        // i18n-ignore
        Some("Behavior") => t("match.announce_behavior"),
        _ => t("match.announce_other"),
    }
}

pub const MSG_CHAT: i64 = 0;
pub const MSG_PING: i64 = 1;
pub const MSG_ANNOUNCE: i64 = 5;

/// Recipient of a chat message or ping.
pub fn target(recipient: &Value) -> Option<String> {
    match recipient.as_f64() {
        Some(0.0) => Some(t("match.target_all")),
        Some(1.0) => Some(t("match.target_allies")),
        Some(4.0) => Some(t("match.target_obs")),
        _ => None,
    }
}

/// Scoreboard column: where the value comes from and how it is shown.
pub struct Col {
    pub label: Key,
    /// Key of `gameStats` (`None` for APM, read from the player).
    pub key: Option<&'static str>,
    /// Extended columns, hidden by default.
    pub adv: bool,
    /// Summed in the "Team total" row.
    pub total: bool,
    /// Shown as a gauge relative to the maximum of the game.
    pub bar: bool,
}

pub const COLS: [Col; 11] = [
    Col {
        label: t_key("match.col_hero_dmg"),
        key: Some("HeroDamage"),
        adv: false,
        total: true,
        bar: true,
    },
    Col {
        label: t_key("match.col_siege"),
        key: Some("SiegeDamage"),
        adv: false,
        total: true,
        bar: true,
    },
    Col {
        label: t_key("stat.healing"),
        // i18n-ignore
        key: Some("Healing"),
        adv: false,
        total: true,
        bar: true,
    },
    Col {
        label: t_key("stat.xp"),
        key: Some("ExperienceContribution"),
        adv: false,
        total: true,
        bar: true,
    },
    Col {
        label: t_key("match.col_lvl"),
        // i18n-ignore
        key: Some("Level"),
        adv: false,
        total: false,
        bar: false,
    },
    Col {
        label: t_key("stat.apm"),
        key: None,
        adv: false,
        total: false,
        bar: false,
    },
    Col {
        label: t_key("match.col_spell"),
        key: Some("SpellDamage"),
        adv: true,
        total: true,
        bar: true,
    },
    Col {
        label: t_key("match.col_taken"),
        key: Some("DamageTaken"),
        adv: true,
        total: true,
        bar: true,
    },
    Col {
        label: t_key("match.col_self_heal"),
        key: Some("SelfHealing"),
        adv: true,
        total: true,
        bar: false,
    },
    Col {
        label: t_key("match.col_cc_s"),
        key: Some("TimeCCdEnemyHeroes"),
        adv: true,
        total: true,
        bar: false,
    },
    Col {
        label: t_key("match.col_mercs"),
        key: Some("MercCampCaptures"),
        adv: true,
        total: true,
        bar: false,
    },
];

/// Value of a column for a player (`gameStats` is `g`, the player itself `p`).
pub fn col_value(c: &Col, g: &Value, p: &Value) -> f64 {
    match c.key {
        Some(k) => num(get(g, k)),
        // i18n-ignore
        None => num(get(p, "apm")),
    }
}

/// Maximum of each column over the players (at least 1), for the gauges.
pub fn col_maxes(players: &[&Value]) -> Vec<f64> {
    COLS.iter()
        .map(|c| {
            players
                .iter()
                .map(|p| col_value(c, get(p, "gameStats"), p))
                .fold(1.0, f64::max)
        })
        .collect()
}

/// Width of a gauge in percent.
pub fn bar_width(v: f64, max: f64) -> f64 {
    js_round(v * 100.0 / if max == 0.0 { 1.0 } else { max })
}

/// `Assists ?? Takedowns` of the K/D/A cell.
pub fn assists(g: &Value) -> f64 {
    // i18n-ignore
    if some(get(g, "Assists")) {
        // i18n-ignore
        num(get(g, "Assists"))
    } else {
        // i18n-ignore
        num(get(g, "Takedowns"))
    }
}

/// Objective noun by map (the `objective.type` field is the map name).
fn objective_noun(map: &str) -> String {
    match map {
        // i18n-ignore
        "Dragon Shire" => t("match.obj_dragon_knight"),
        // i18n-ignore
        "Garden of Terror" => t("match.obj_garden_terror"),
        // i18n-ignore
        "Cursed Hollow" => t("match.obj_curse"),
        // i18n-ignore
        "Battlefield of Eternity" => t("match.obj_immortal"),
        // i18n-ignore
        "Tomb of the Spider Queen" => t("match.obj_webweaver"),
        // i18n-ignore
        "Sky Temple" => t("match.obj_temple"),
        // i18n-ignore
        "Towers of Doom" => t("match.obj_altar"),
        // i18n-ignore
        "Braxis Holdout" => t("match.obj_zerg_wave"),
        // i18n-ignore
        "Volskaya Foundry" => t("match.obj_triglav"),
        // i18n-ignore
        "Infernal Shrines" => t("match.obj_punisher"),
        // i18n-ignore
        "Hanamura Temple" => t("match.obj_payload"),
        // i18n-ignore
        "Blackheart's Bay" => t("match.obj_cannons"),
        // i18n-ignore
        "Alterac Pass" => t("match.obj_cavalry"),
        _ => t("match.obj_generic"),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ev {
    pub t: f64,
    pub kind: EvKind,
    /// Team that scores (opposite to the victim or to the owner of the structure).
    pub team: i64,
    pub label: String,
    pub hero: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvKind {
    Kill,
    Struct,
    Obj,
}

/// Timed objective events: `results` (Battlefield) or the `0` / `1` buckets.
fn objective_events(m: &Value) -> Vec<Ev> {
    // i18n-ignore
    let o = get(m, "objective");
    if !o.is_object() {
        return Vec::new();
    }
    // i18n-ignore
    let noun = objective_noun(text(get(o, "type")).unwrap_or(""));
    let mut out = Vec::new();
    let ev = |t: f64, team: i64| Ev {
        t,
        kind: EvKind::Obj,
        team,
        label: noun.clone(),
        hero: None,
    };
    // i18n-ignore
    for r in arr(get(o, "results")) {
        // i18n-ignore
        let w = get(r, "winner");
        // i18n-ignore
        if some(get(r, "time")) && (is_num(w, 0.0) || is_num(w, 1.0)) {
            // i18n-ignore
            out.push(ev(num(get(r, "time")), num(w) as i64));
        }
    }
    for k in ["0", "1"] {
        // i18n-ignore
        for e in arr(get(get(o, k), "events")) {
            // i18n-ignore
            if some(get(e, "time")) {
                // i18n-ignore
                out.push(ev(num(get(e, "time")), k.parse().unwrap_or(0)));
            }
        }
    }
    out
}

/// Kills, destroyed structures and objectives in time order (stable).
pub fn timeline_events(m: &Value, players: &Value) -> Vec<Ev> {
    let mut evs = Vec::new();
    // i18n-ignore
    for td in arr(get(m, "takedowns")) {
        // i18n-ignore
        let victim = get(td, "victim");
        // i18n-ignore
        let team = text(get(victim, "player")).map(|t| get(get(players, t), "team"));
        // i18n-ignore
        let killers = arr(get(td, "killers")).len();
        // i18n-ignore
        let hero = text(get(victim, "hero")).map(str::to_string);
        let mult = if killers > 1 {
            format!(" ×{killers}")
        } else {
            String::new()
        };
        evs.push(Ev {
            // i18n-ignore
            t: num(get(td, "time")),
            kind: EvKind::Kill,
            team: if team.is_some_and(|t| is_num(t, 0.0)) {
                1
            } else {
                0
            },
            label: t_args(
                "match.event_killed",
                &[
                    ("hero", hero.as_deref().unwrap_or("?")),
                    ("mult", mult.as_str()),
                ],
            ),
            hero,
        });
    }
    // i18n-ignore
    if let Some(structs) = get(m, "structures").as_object() {
        for s in structs.values() {
            // i18n-ignore
            if !some(get(s, "destroyed")) {
                continue;
            }
            // i18n-ignore
            let name = text(get(s, "name")).unwrap_or("undefined");
            evs.push(Ev {
                // i18n-ignore
                t: num(get(s, "destroyed")),
                kind: EvKind::Struct,
                // i18n-ignore
                team: if is_num(get(s, "team"), 0.0) { 1 } else { 0 },
                label: t_args("match.event_destroyed", &[("name", name)]),
                hero: None,
            });
        }
    }
    evs.extend(objective_events(m));
    evs.sort_by(|a, b| a.t.total_cmp(&b.t));
    evs
}

/// Length of the timeline axis: the game length or the last event, 1 at least.
pub fn timeline_max(length: f64, evs: &[Ev]) -> f64 {
    let m = evs.iter().map(|e| e.t).fold(length, f64::max);
    if m == 0.0 {
        1.0
    } else {
        m
    }
}

/// Team XP polylines (`points` of the blue and red team): the sum of the numeric breakdown fields that are not times.
pub fn xp_lines(data: &[Value]) -> Option<(String, String)> {
    if data.len() < 2 {
        return None;
    }
    let sum = |b: &Value| -> f64 {
        b.as_object().map_or(0.0, |o| {
            o.iter()
                // i18n-ignore
                .filter(|(k, v)| v.is_number() && !k.to_lowercase().contains("time"))
                .map(|(_, v)| num(v))
                .sum()
        })
    };
    let mut series: [Vec<(f64, f64)>; 2] = [Vec::new(), Vec::new()];
    for d in data {
        // i18n-ignore
        let t = if is_num(get(d, "team"), 0.0) { 0 } else { 1 };
        // i18n-ignore
        series[t].push((num(get(d, "time")), sum(get(d, "breakdown"))));
    }
    for s in &mut series {
        s.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    let max_xp = data
        .iter()
        // i18n-ignore
        .map(|d| sum(get(d, "breakdown")))
        .fold(1.0, f64::max);
    // i18n-ignore
    let max_t = data.iter().map(|d| num(get(d, "time"))).fold(1.0, f64::max);
    let line = |pts: &[(f64, f64)]| {
        pts.iter()
            .map(|(t, xp)| format!("{},{}", (t / max_t) * 100.0, 100.0 - (xp / max_xp) * 100.0))
            .collect::<Vec<_>>()
            .join(" ")
    };
    Some((line(&series[0]), line(&series[1])))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub t: f64,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LevelAdvSvg {
    pub w: f64,
    pub h: f64,
    pub mid: f64,
    pub d: String,
    /// `x` of the two-minute ticks.
    pub ticks: Vec<f64>,
    /// `x` of each mark and the mark.
    pub marks: Vec<(f64, Mark)>,
    /// `x`, width and tooltip of each segment.
    pub rects: Vec<(f64, f64, String)>,
    pub length: f64,
}

/// `LevelAdvantage`: the level difference as a staircase; above the line is `side` ahead (0 = blue team, the parser's
/// difference being blue minus red).
pub fn level_adv(
    timeline: &[Value],
    length: f64,
    side: i64,
    marks: &[Mark],
) -> Option<LevelAdvSvg> {
    if timeline.is_empty() || length == 0.0 {
        return None;
    }
    let (w, h) = (1000.0, 160.0);
    let mid = h / 2.0;
    let max_abs = timeline
        .iter()
        .map(|s| num(get(s, "levelDiff")).abs())
        .fold(2.0, f64::max);
    let k = (mid - 12.0) / max_abs;
    let sgn = if side == 0 { 1.0 } else { -1.0 };
    let mut pts = vec![(0.0, mid)];
    for s in timeline {
        let y = mid - sgn * num(get(s, "levelDiff")) * k;
        // i18n-ignore
        pts.push(((num(get(s, "start")) / length) * w, y));
        // i18n-ignore
        pts.push(((num(get(s, "end")) / length) * w, y));
    }
    pts.push((w, mid));
    let d = format!(
        // i18n-ignore
        "M{}",
        pts.iter()
            .map(|(x, y)| format!("{},{}", to_fixed1(*x), to_fixed1(*y)))
            .collect::<Vec<_>>()
            // i18n-ignore
            .join(" L")
    );
    let mut ticks = Vec::new();
    let mut t_mark = 120.0;
    while t_mark < length {
        ticks.push((t_mark / length) * w);
        t_mark += 120.0;
    }
    let rects = timeline
        .iter()
        .map(|s| {
            let (start, end, diff) = (
                // i18n-ignore
                num(get(s, "start")),
                // i18n-ignore
                num(get(s, "end")),
                num(get(s, "levelDiff")),
            );
            let what = if diff == 0.0 {
                t("match.level_even")
            } else {
                let abs = diff.abs();
                let count_s = abs.to_string();
                let n = abs.round() as i64;
                if sgn * diff > 0.0 {
                    t_plural("match.levels_ahead", n, &[("count", count_s.as_str())])
                } else {
                    t_plural("match.levels_behind", n, &[("count", count_s.as_str())])
                }
            };
            (
                (start / length) * w,
                (((end - start) / length) * w).max(1.0),
                format!("{}–{} · {}", fmt_dur(Some(start)), fmt_dur(Some(end)), what),
            )
        })
        .collect();
    Some(LevelAdvSvg {
        w,
        h,
        mid,
        d,
        ticks,
        marks: marks
            .iter()
            .map(|m| ((m.t / length) * w, m.clone()))
            .collect(),
        rects,
        length,
    })
}

/// One line of a scoreboard.
#[derive(Clone, Debug, PartialEq)]
pub struct ScoreRow {
    pub toon: String,
    pub hero: String,
    pub name: String,
    pub award: Option<String>,
    pub kills: f64,
    pub deaths: f64,
    pub assists: f64,
    /// Value of each column of `COLS`.
    pub vals: Vec<f64>,
    /// Talent tree ids in level order; `None` when the player has no `talents` object.
    pub talents: Option<Vec<String>>,
}

/// The players of a team as scoreboard lines, in server order.
pub fn score_rows(players: &[&Value], team: i64) -> Vec<ScoreRow> {
    players
        .iter()
        // i18n-ignore
        .filter(|p| is_num(get(p, "team"), team as f64))
        .map(|p| {
            let g = get(p, "gameStats");
            ScoreRow {
                toon: text(get(p, "ToonHandle")).unwrap_or_default().to_string(),
                // i18n-ignore
                hero: text(get(p, "hero")).unwrap_or_default().to_string(),
                // i18n-ignore
                name: text(get(p, "name")).unwrap_or_default().to_string(),
                // i18n-ignore
                award: arr(get(g, "awards"))
                    .first()
                    .and_then(|a| text(a))
                    .map(str::to_string),
                kills: num(get(g, "SoloKill")),
                // i18n-ignore
                deaths: num(get(g, "Deaths")),
                assists: assists(g),
                vals: COLS.iter().map(|c| col_value(c, g, p)).collect(),
                // i18n-ignore
                talents: some(get(p, "talents")).then(|| talent_picks(get(p, "talents"))),
            }
        })
        .collect()
}

/// Name of a draft ban (`{hero}` or a bare attribute code): the reference name when known, the code as it is
/// otherwise, `None` for an empty slot.
pub fn ban_hero(ban: &Value, attrs: &std::collections::HashMap<String, String>) -> Option<String> {
    let code = match ban {
        Value::String(s) => s.as_str(),
        // i18n-ignore
        v => text(get(v, "hero"))?,
    };
    if code.is_empty() {
        return None;
    }
    Some(attrs.get(code).cloned().unwrap_or_else(|| code.to_string()))
}

/// Phase of a ban: `MID` / `1ST` for the ordered ones, `BAN` for a bare code.
pub fn ban_phase(ban: &Value) -> String {
    if ban.is_object() {
        // i18n-ignore
        if is_num(get(ban, "order"), 2.0) {
            t("match.ban_mid")
        } else {
            t("match.ban_first")
        }
    } else {
        t("match.ban_generic")
    }
}

/// Last `Tier\d` keys of a player's talents as tree ids in level order.
pub fn talent_picks(talents: &Value) -> Vec<String> {
    let map: std::collections::BTreeMap<String, String> = talents
        .as_object()
        .map(|o| {
            o.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
        .unwrap_or_default();
    crate::herodetail::build_picks(&map)
}

/// Number of entries of an array field (0 for anything else).
pub fn count(v: &Value) -> usize {
    v.as_array().map_or(0, Vec::len)
}

/// Pings of a player in `match.messages`.
pub fn pings(messages: &Value, toon: &str) -> usize {
    arr(messages)
        .iter()
        // i18n-ignore
        .filter(|x| text(get(x, "player")) == Some(toon) && num_eq(get(x, "type"), MSG_PING))
        .count()
}

/// Chat messages (`type` 0) of `match.messages`. The header count and the section chip show it.
pub fn chat_count(messages: &Value) -> usize {
    arr(messages)
        .iter()
        // i18n-ignore
        .filter(|x| num_eq(get(x, "type"), MSG_CHAT))
        .count()
}

/// Chat messages (`type` 0) per author toon handle. Only authors who actually spoke appear, so a
/// silent player gets no badge rather than a `0`.
pub fn chat_counts_by_toon(messages: &Value) -> HashMap<String, usize> {
    let mut by: HashMap<String, usize> = HashMap::new();
    for x in arr(messages) {
        // i18n-ignore
        if num_eq(get(x, "type"), MSG_CHAT) {
            // i18n-ignore
            if let Some(t) = text(get(x, "player")) {
                *by.entry(t.to_string()).or_insert(0) += 1;
            }
        }
    }
    by
}

/// Search key of a message or a name: lower case, accents folded, so "deja" finds "déjà" and
/// "zapomnialem" finds "Zapomniałem".
///
/// `reportexport::deaccent` only strips what NFD decomposes, which leaves the Latin letters that
/// carry a stroke or are ligatures (ł, ø, ð, ß, æ…). Someone typing on an ASCII keyboard spells
/// those as plain letters, so the search folds them too. Export slugs keep `deaccent` as it is.
pub fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(crate::reportexport::deaccent)
        .flat_map(|c| match c {
            // i18n-ignore
            'ł' => Folded::from("l"),
            // i18n-ignore
            'ø' => Folded::from("o"),
            // i18n-ignore
            'đ' | 'ð' => Folded::from("d"),
            // i18n-ignore
            'ħ' => Folded::from("h"),
            // i18n-ignore
            'ı' => Folded::from("i"),
            // i18n-ignore
            'ß' => Folded::from("ss"),
            // i18n-ignore
            'æ' => Folded::from("ae"),
            // i18n-ignore
            'œ' => Folded::from("oe"),
            // i18n-ignore
            'þ' => Folded::from("th"),
            c => Folded::One(c),
        })
        .collect()
}

/// What one character folds to: itself, or the letters that spell it in ASCII.
enum Folded {
    One(char),
    Many(std::str::Chars<'static>),
}

impl From<&'static str> for Folded {
    fn from(s: &'static str) -> Self {
        Folded::Many(s.chars())
    }
}

impl Iterator for Folded {
    type Item = char;

    fn next(&mut self) -> Option<char> {
        match self {
            Folded::One(c) => {
                let c = *c;
                *self = Folded::Many("".chars());
                Some(c)
            }
            Folded::Many(it) => it.next(),
        }
    }
}

/// What the chat feed shows. `Default` = every chat message, no ping, no callout — the behaviour of
/// the feed before the filters existed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatFilter {
    /// Free text over the message body, matched folded (see `fold`).
    pub q: String,
    /// Author toon handles; empty = every author.
    pub players: Vec<String>,
    /// `0` blue / `1` red; `None` = both teams.
    pub team: Option<i64>,
    /// Recipient as `target` reads it (`0` all, `1` allies, `4` obs); `None` = any recipient.
    pub recipient: Option<i64>,
    pub pings: bool,
    pub announces: bool,
}

impl ChatFilter {
    /// Is the feed narrowed down? Drives the "showing N of M" counter, so that the operator always
    /// sees what a filter is hiding.
    pub fn narrows(&self) -> bool {
        !self.q.trim().is_empty()
            || !self.players.is_empty()
            || self.team.is_some()
            || self.recipient.is_some()
    }
}

/// Does a message of `match.messages` pass `f`?
///
/// A text search hides pings and callouts on purpose: they carry no text, so keeping them would put
/// lines that cannot match in the middle of the results.
pub fn chat_matches(msg: &Value, f: &ChatFilter) -> bool {
    // i18n-ignore
    let ty = get(msg, "type");
    let kind = num_eq(ty, MSG_CHAT)
        || (f.pings && num_eq(ty, MSG_PING))
        || (f.announces && num_eq(ty, MSG_ANNOUNCE));
    if !kind {
        return false;
    }
    // i18n-ignore
    if f.team.is_some_and(|t| !is_num(get(msg, "team"), t as f64)) {
        return false;
    }
    if !f.players.is_empty() {
        // i18n-ignore
        let who = text(get(msg, "player")).unwrap_or("");
        if !f.players.iter().any(|p| p == who) {
            return false;
        }
    }
    if f.recipient
        // i18n-ignore
        .is_some_and(|r| !is_num(get(msg, "recipient"), r as f64))
    {
        return false;
    }
    let q = f.q.trim();
    if q.is_empty() {
        return true;
    }
    let needle = fold(q);
    // i18n-ignore
    text(get(msg, "text")).is_some_and(|t| fold(t).contains(&needle))
}

/// The messages `f` shows, in game order.
pub fn chat_shown<'a>(messages: &'a Value, f: &ChatFilter) -> Vec<&'a Value> {
    let mut shown: Vec<&Value> = arr(messages)
        .iter()
        .filter(|m| chat_matches(m, f))
        .collect();
    // i18n-ignore
    shown.sort_by(|a, b| num(get(a, "loop")).total_cmp(&num(get(b, "loop"))));
    shown
}

/// One transcript line: `[12:04] Player (Samuro): text`. A ping or a callout has no text, so its
/// label stands in, in brackets.
fn transcript_line(msg: &Value, players: &Value) -> String {
    // i18n-ignore
    let toon = text(get(msg, "player")).unwrap_or("");
    let p = get(players, toon);
    // i18n-ignore
    let name = text(get(p, "name")).unwrap_or(toon);
    // i18n-ignore
    let hero = text(get(p, "hero")).unwrap_or("");
    let who = if hero.is_empty() {
        name.to_string()
    } else {
        format!("{name} ({hero})")
    };
    // i18n-ignore
    let ty = get(msg, "type");
    let body = if num_eq(ty, MSG_CHAT) {
        // i18n-ignore
        text(get(msg, "text")).unwrap_or("").to_string()
    } else if num_eq(ty, MSG_PING) {
        // i18n-ignore
        let label = match target(get(msg, "recipient")) {
            Some(to) => t_args("match.ping_target", &[("target", to.as_str())]),
            None => t("match.ping_plain"),
        };
        format!("[{}]", label)
    } else {
        // i18n-ignore
        format!("[{}]", announce_label(get(msg, "announcement")))
    };
    // i18n-ignore
    let clock = fmt_clock(num(get(msg, "time")));
    format!("[{}] {}: {}", clock, who, body)
}

/// The shown messages as a transcript to paste elsewhere (Discord, a forum, a ticket).
///
/// `header` is the one context line (map, date, counts) the lines alone do not carry. The Markdown
/// form puts the lines in a fenced block: chat is full of `*`, `_`, `#` and `>`, which a renderer
/// would otherwise eat, and a fence also keeps the clock column aligned.
pub fn chat_transcript(
    messages: &Value,
    players: &Value,
    f: &ChatFilter,
    header: &str,
    markdown: bool,
) -> String {
    let lines: Vec<String> = chat_shown(messages, f)
        .into_iter()
        .map(|m| transcript_line(m, players))
        .collect();
    if lines.is_empty() {
        return String::new();
    }
    let body = lines.join("\n");
    match markdown {
        // i18n-ignore
        true if header.is_empty() => format!("```\n{body}\n```\n"),
        // i18n-ignore
        true => format!("**{header}**\n\n```\n{body}\n```\n"),
        false if header.is_empty() => format!("{body}\n"),
        false => format!("{header}\n\n{body}\n"),
    }
}

/// `type` of a message equals `n`.
pub fn num_eq(v: &Value, n: i64) -> bool {
    is_num(v, n as f64)
}

/// Storm-stats `PlayerDeath` coordinates are fixed-point (tiles × 4096).
const DEATH_FIXED_POINT: f64 = 4096.0;

/// Party / stack size (`>= 2`) for `toon` from `GET /api/matches/{id}` (`party_sizes[toon]`).
/// Solo (`1`) and missing entries return `None`.
pub fn party_size(root: &Value, toon: &str) -> Option<i64> {
    // i18n-ignore
    let n = get(get(root, "party_sizes"), toon).as_i64()?;
    (n >= 2).then_some(n)
}

/// Local performance score (`0..=100`) for `toon` from `GET /api/matches/{id}` (`performance_scores[toon]`).
pub fn performance_score(root: &Value, toon: &str) -> Option<u8> {
    // i18n-ignore
    let n = get(get(root, "performance_scores"), toon).as_u64()?;
    u8::try_from(n).ok().filter(|&v| v <= 100)
}

/// Per-player death/globe vitals from `GET /api/matches/{id}` (`vitals[toon]`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerVitals {
    pub time_spent_dead: f64,
    pub dead_pct: f64,
    pub regen_globes: u64,
}

/// Reads `vitals[toon]` from the match detail root JSON.
pub fn player_vitals(root: &Value, toon: &str) -> Option<PlayerVitals> {
    // i18n-ignore
    let v = get(get(root, "vitals"), toon);
    if !v.is_object() {
        return None;
    }
    Some(PlayerVitals {
        // i18n-ignore
        time_spent_dead: num(get(v, "time_spent_dead")),
        // i18n-ignore
        dead_pct: num(get(v, "dead_pct")),
        // i18n-ignore
        regen_globes: get(v, "regen_globes").as_u64().unwrap_or(0),
    })
}

/// End-of-game XP totals for one team from `GET /api/matches/{id}` (`xp_breakdown.team0/team1`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TeamXpTotals {
    pub minion: f64,
    pub creep: f64,
    pub structure: f64,
    pub hero: f64,
    pub trickle: f64,
    pub total: f64,
}

impl TeamXpTotals {
    fn from_json(v: &Value) -> TeamXpTotals {
        // i18n-ignore
        let minion = num(get(v, "minion")).max(0.0);
        // i18n-ignore
        let creep = num(get(v, "creep")).max(0.0);
        // i18n-ignore
        let structure = num(get(v, "structure")).max(0.0);
        // i18n-ignore
        let hero = num(get(v, "hero")).max(0.0);
        // i18n-ignore
        let trickle = num(get(v, "trickle")).max(0.0);
        let sum = minion + creep + structure + hero + trickle;
        // i18n-ignore
        let total = num(get(v, "total")).max(sum);
        TeamXpTotals {
            minion,
            creep,
            structure,
            hero,
            trickle,
            total,
        }
    }

    /// Ordered source amounts: `(source_id, value)`.
    pub fn segments(&self) -> [(&'static str, f64); 5] {
        [
            // i18n-ignore
            ("minion", self.minion),
            // i18n-ignore
            ("creep", self.creep),
            // i18n-ignore
            ("structure", self.structure),
            // i18n-ignore
            ("hero", self.hero),
            // i18n-ignore
            ("trickle", self.trickle),
        ]
    }
}

/// Blue vs Red end-of-game XP source breakdown.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct XpBreakdown {
    pub team0: TeamXpTotals,
    pub team1: TeamXpTotals,
}

impl XpBreakdown {
    /// Reads `root["xp_breakdown"]`; returns `None` when absent or empty.
    pub fn from_root(root: &Value) -> Option<XpBreakdown> {
        // i18n-ignore
        let v = get(root, "xp_breakdown");
        if !v.is_object() {
            return None;
        }
        // i18n-ignore
        let team0 = TeamXpTotals::from_json(get(v, "team0"));
        // i18n-ignore
        let team1 = TeamXpTotals::from_json(get(v, "team1"));
        (team0.total > 0.0 || team1.total > 0.0).then_some(XpBreakdown { team0, team1 })
    }

    pub fn max_total(&self) -> f64 {
        self.team0.total.max(self.team1.total).max(1.0)
    }
}

/// One death marker in map tile coordinates (`raw / 4096.0`).
#[derive(Clone, Debug, PartialEq)]
pub struct DeathDot {
    pub x: f64,
    pub y: f64,
    pub team: i64,
    pub hero: String,
    pub time_s: f64,
}

/// Tile-space axis-aligned bounding box of death/structure coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DeathBounds {
    pub min_x: f64,
    pub max_x: f64,
    pub min_y: f64,
    pub max_y: f64,
}

impl DeathBounds {
    fn extend(&mut self, empty: &mut bool, x: f64, y: f64) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        if *empty {
            self.min_x = x;
            self.max_x = x;
            self.min_y = y;
            self.max_y = y;
            *empty = false;
        } else {
            self.min_x = self.min_x.min(x);
            self.max_x = self.max_x.max(x);
            self.min_y = self.min_y.min(y);
            self.max_y = self.max_y.max(y);
        }
    }
}

/// Extracted deaths, tile bounding box, and optional blue/red core coordinates for a match.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MatchDeaths {
    pub dots: Vec<DeathDot>,
    pub bounds: DeathBounds,
    pub cores: Option<[(f64, f64); 2]>,
}

/// Extracts all player deaths from `players[].deaths[]` (converting raw fixed-point coords to tiles),
/// computes combined tile bounds across structures and deaths, and detects blue/red core coordinates
/// when present in `match_obj["structures"]`.
pub fn match_deaths(players: &[Value], match_obj: &Value) -> MatchDeaths {
    let mut dots = Vec::new();
    let mut bounds = DeathBounds::default();
    let mut empty = true;
    let mut blue_core: Option<(f64, f64)> = None;
    let mut red_core: Option<(f64, f64)> = None;

    // i18n-ignore
    if let Some(structs) = get(match_obj, "structures").as_object() {
        for s in structs.values() {
            // i18n-ignore
            if let (Some(x), Some(y)) = (get(s, "x").as_f64(), get(s, "y").as_f64()) {
                bounds.extend(&mut empty, x, y);
                // i18n-ignore
                let ty = text(get(s, "type")).unwrap_or("");
                // i18n-ignore
                let nm = text(get(s, "name")).unwrap_or("");
                // i18n-ignore
                let is_core = nm == "Core"
                    // i18n-ignore
                    || ty.starts_with("KingsCore")
                    // i18n-ignore
                    || ty.starts_with("Vanndar")
                    // i18n-ignore
                    || ty.starts_with("DrekThar");
                if is_core {
                    // i18n-ignore
                    if is_num(get(s, "team"), 0.0) {
                        blue_core = Some((x, y));
                    // i18n-ignore
                    } else if is_num(get(s, "team"), 1.0) {
                        red_core = Some((x, y));
                    }
                }
            }
        }
    }

    for p in players {
        // i18n-ignore
        let team = if is_num(get(p, "team"), 1.0) { 1 } else { 0 };
        // i18n-ignore
        let hero = text(get(p, "hero")).unwrap_or("").to_string();
        // i18n-ignore
        for d in arr(get(p, "deaths")) {
            // i18n-ignore
            let (Some(rx), Some(ry)) = (get(d, "x").as_f64(), get(d, "y").as_f64()) else {
                continue;
            };
            let x = rx / DEATH_FIXED_POINT;
            let y = ry / DEATH_FIXED_POINT;
            if !x.is_finite() || !y.is_finite() {
                continue;
            }
            bounds.extend(&mut empty, x, y);
            dots.push(DeathDot {
                x,
                y,
                team,
                hero: hero.clone(),
                // i18n-ignore
                time_s: num(get(d, "time")),
            });
        }
    }

    let cores = blue_core.zip(red_core).map(|(b, r)| [b, r]);
    MatchDeaths {
        dots,
        bounds,
        cores,
    }
}

/// Projects a map tile coordinate `(x, y)` into normalized minimap image space `[0, 1] × [0, 1]`
/// (origin top-left). Reuses `replay2d::baked_anchor` and `replay2d::solve_similarity` when a map
/// calibration is available, falling back cleanly to bounds-normalized coordinates otherwise.
pub fn project_death_point(
    x: f64,
    y: f64,
    bounds: &DeathBounds,
    map: &str,
    cores: Option<[(f64, f64); 2]>,
) -> (f64, f64) {
    let slug = crate::session::map_slug(map);
    if let Some(cal) = crate::replay2d::baked_anchor(&slug) {
        if let Some([b, r]) = cores {
            let dx = r.0 - b.0;
            let dy = r.1 - b.1;
            if dx * dx + dy * dy > 1.0 {
                let [a, bm, c, d, e, f] = crate::replay2d::solve_similarity(
                    (b.0, -b.1),
                    (r.0, -r.1),
                    (cal.blue[0], cal.blue[1]),
                    (cal.red[0], cal.red[1]),
                );
                let px = a * x + c * (-y) + e;
                let py = bm * x + d * (-y) + f;
                return (px.clamp(0.02, 0.98), py.clamp(0.02, 0.98));
            }
        }
        let span_x = bounds.max_x - bounds.min_x;
        if span_x > 1.0 {
            let pad = span_x * 0.04;
            let mid_y = (bounds.min_y + bounds.max_y) * 0.5;
            let [a, bm, c, d, e, f] = crate::replay2d::solve_similarity(
                (bounds.min_x - pad, -mid_y),
                (bounds.max_x + pad, -mid_y),
                (cal.blue[0], cal.blue[1]),
                (cal.red[0], cal.red[1]),
            );
            let px = a * x + c * (-y) + e;
            let py = bm * x + d * (-y) + f;
            return (px.clamp(0.02, 0.98), py.clamp(0.02, 0.98));
        }
    }
    let span_x = bounds.max_x - bounds.min_x;
    let span_y = bounds.max_y - bounds.min_y;
    let nx = if span_x > 0.0 {
        (x - bounds.min_x) / span_x
    } else {
        0.5
    };
    let ny = if span_y > 0.0 {
        1.0 - (y - bounds.min_y) / span_y
    } else {
        0.5
    };
    (
        0.06 + nx.clamp(0.0, 1.0) * 0.88,
        0.06 + ny.clamp(0.0, 1.0) * 0.88,
    )
}

/// Input for [`format_match_summary`], holding already-localized display labels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MatchSummaryText<'a> {
    pub map: &'a str,
    pub mode: Option<&'a str>,
    pub duration: &'a str,
    pub verdict: &'a str,
    pub rank: Option<(&'a str, Option<i64>)>,
    pub hero: Option<&'a str>,
    pub score: Option<u8>,
    pub kda: Option<(i64, i64, i64)>,
    pub hero_dmg: Option<f64>,
    pub siege_dmg: Option<f64>,
    pub healing: Option<f64>,
    pub xp: Option<f64>,
}

/// Formats a crisp Markdown/Discord-ready match recap.
pub fn format_match_summary(s: &MatchSummaryText<'_>) -> String {
    let mut head = format!("**{}**", s.map);
    if let Some(mode) = s.mode.filter(|m| !m.is_empty()) {
        head.push_str(" · ");
        head.push_str(mode);
    }
    if !s.duration.is_empty() {
        head.push_str(" · ");
        head.push_str(s.duration);
    }
    if !s.verdict.is_empty() {
        head.push_str(" — ");
        head.push_str(s.verdict);
    }
    if let Some((rank, delta)) = s.rank {
        if !rank.is_empty() {
            head.push_str(" (");
            head.push_str(rank);
            if let Some(d) = delta {
                head.push(' ');
                if d >= 0 {
                    head.push('+');
                }
                head.push_str(&d.to_string());
            }
            head.push(')');
        }
    }
    let mut lines = vec![head];
    let mut hero_parts = Vec::new();
    if let Some(h) = s.hero.filter(|h| !h.is_empty()) {
        hero_parts.push(h.to_string());
    }
    if let Some(sc) = s.score {
        // i18n-ignore
        hero_parts.push(format!("{sc}/100"));
    }
    if let Some((k, d, a)) = s.kda {
        hero_parts.push(format!("{k}/{d}/{a}"));
    }
    if !hero_parts.is_empty() {
        lines.push(hero_parts.join(" · "));
    }
    let mut stats = Vec::new();
    if let Some(v) = s.hero_dmg {
        stats.push(format!("{} {}", t("match.col_hero_dmg"), fmt_k(v)));
    }
    if let Some(v) = s.siege_dmg {
        stats.push(format!("{} {}", t("match.col_siege"), fmt_k(v)));
    }
    if let Some(v) = s.healing.filter(|v| *v > 0.0) {
        stats.push(format!("{} {}", t("stat.healing"), fmt_k(v)));
    }
    if let Some(v) = s.xp {
        stats.push(format!("{} {}", t("stat.xp"), fmt_k(v)));
    }
    if !stats.is_empty() {
        lines.push(stats.join(" · "));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_print_like_the_react_page() {
        assert_eq!(fmt_k(999.4), "999");
        assert_eq!(fmt_k(1250.0), "1.3k");
        assert_eq!(fmt_k(0.5), "1");
        assert_eq!(fmt_clock(-51.0), "−0:51");
        assert_eq!(fmt_clock(75.9), "1:15");
        assert_eq!(bar_width(50.0, 200.0), 25.0);
        assert_eq!(bar_width(1.0, 3.0), 33.0);
    }

    #[test]
    fn timeline_scores_for_the_team_that_did_not_lose() {
        let players = json!({"a": {"team": 0}, "b": {"team": 1}});
        let m = json!({
            "takedowns": [
                {"time": 20.0, "victim": {"hero": "Zarya", "player": "a"}, "killers": [{}, {}]},
                {"time": 5.0, "victim": {"hero": "Nova", "player": "b"}, "killers": [{}]}
            ],
            "structures": {"x": {"destroyed": 100.0, "team": 1.0, "name": "Fort"}, "y": {"team": 0.0}},
            "objective": {"type": "Sky Temple", "0": {"events": [{"time": 60.0}]}}
        });
        let evs = timeline_events(&m, &players);
        let line: Vec<_> = evs
            .iter()
            .map(|e| (e.t, e.team, e.label.as_str()))
            .collect();
        assert_eq!(
            line,
            [
                (5.0, 0, "Nova killed"),
                (20.0, 1, "Zarya killed ×2"),
                (60.0, 0, "Temple"),
                (100.0, 0, "Fort destroyed"),
            ]
        );
        assert_eq!(timeline_max(90.0, &evs), 100.0);
        assert_eq!(timeline_max(0.0, &[]), 1.0);
    }

    #[test]
    fn team_xp_skips_the_time_fields() {
        let data = [
            json!({"team": 0.0, "time": 60.0, "breakdown": {"HeroXP": 100.0, "GameTime": 60.0}}),
            json!({"team": 1.0, "time": 60.0, "breakdown": {"MinionXP": 50.0}}),
        ];
        let (blue, red) = xp_lines(&data).unwrap();
        assert_eq!(blue, "100,0");
        assert_eq!(red, "100,50");
        assert!(xp_lines(&data[..1]).is_none());
    }

    #[test]
    fn the_level_staircase_goes_up_for_the_side_that_is_ahead() {
        let tl = [
            json!({"start": 0.0, "end": 60.0, "levelDiff": 0.0}),
            json!({"start": 60.0, "end": 120.0, "levelDiff": 1.0}),
        ];
        let blue = level_adv(&tl, 240.0, 0, &[]).unwrap();
        assert_eq!(
            blue.d,
            "M0.0,80.0 L0.0,80.0 L250.0,80.0 L250.0,46.0 L500.0,46.0 L1000.0,80.0"
        );
        let red = level_adv(&tl, 240.0, 1, &[]).unwrap();
        assert!(red.d.contains("250.0,114.0"));
        assert_eq!(blue.ticks, [500.0]);
        assert_eq!(blue.rects[1].2, "1:00–2:00 · 1 level ahead");
        assert_eq!(red.rects[1].2, "1:00–2:00 · 1 level behind");
        assert!(level_adv(&[], 240.0, 0, &[]).is_none());
        assert!(level_adv(&tl, 0.0, 0, &[]).is_none());
    }

    #[test]
    fn bans_resolve_through_the_attribute_codes() {
        let attrs = [("Crus".to_string(), "Johanna".to_string())]
            .into_iter()
            .collect();
        assert_eq!(ban_hero(&json!("Crus"), &attrs).as_deref(), Some("Johanna"));
        assert_eq!(
            ban_hero(&json!({"hero": "XXXX", "order": 2}), &attrs).as_deref(),
            Some("XXXX")
        );
        assert_eq!(ban_hero(&json!({"hero": ""}), &attrs), None);
        assert_eq!(ban_hero(&json!({}), &attrs), None);
        assert_eq!(ban_phase(&json!({"order": 2})), "MID");
        assert_eq!(ban_phase(&json!({"order": 1})), "1ST");
        assert_eq!(ban_phase(&json!("Crus")), "BAN");
    }

    #[test]
    fn the_two_team_containers_are_read_by_index_or_key() {
        assert_eq!(idx(&json!(["a", "b"]), 1), &json!("b"));
        assert_eq!(idx(&json!({"0": "a", "1": "b"}), 1), &json!("b"));
        assert_eq!(idx(&json!(null), 1), &Value::Null);
        assert_eq!(
            announce_label(&json!({"Vitals": {}})),
            "vitals callout (help)"
        );
        assert_eq!(target(&json!(4)).as_deref(), Some("obs"));
        assert_eq!(target(&json!(9)), None);
    }

    #[test]
    fn score_rows_follow_the_team_and_the_server_order() {
        let a = json!({"team": 0.0, "ToonHandle": "t1", "hero": "Zarya", "name": "A", "apm": 100.0,
            "gameStats": {"SoloKill": 3, "Deaths": 1, "Takedowns": 7, "HeroDamage": 500.0, "awards": ["EndOfMatchAwardMVPBoolean"]},
            "talents": {"Tier2Choice": "b", "Tier1Choice": "a"}});
        let b = json!({"team": 1.0, "ToonHandle": "t2", "hero": "Nova", "name": "B"});
        let c = json!({"team": 0.0, "ToonHandle": "t3", "hero": "Tracer", "name": "C", "gameStats": {}});
        let rows = score_rows(&[&a, &b, &c], 0);
        assert_eq!(
            rows.iter().map(|r| r.toon.as_str()).collect::<Vec<_>>(),
            ["t1", "t3"]
        );
        assert_eq!(
            (rows[0].kills, rows[0].deaths, rows[0].assists),
            (3.0, 1.0, 7.0)
        );
        assert_eq!(rows[0].vals[0], 500.0);
        assert_eq!(rows[0].vals[5], 100.0);
        assert_eq!(rows[0].award.as_deref(), Some("EndOfMatchAwardMVPBoolean"));
        assert_eq!(rows[0].talents, Some(vec!["a".into(), "b".into()]));
        assert_eq!(rows[1].talents, None);
        assert_eq!(col_maxes(&[&a, &b])[0], 500.0);
        assert_eq!(col_maxes(&[&b])[0], 1.0);
    }

    #[test]
    fn assists_fall_back_to_takedowns_only_when_missing() {
        assert_eq!(assists(&json!({"Assists": 0, "Takedowns": 5})), 0.0);
        assert_eq!(assists(&json!({"Takedowns": 5})), 5.0);
    }

    /// Blue "Zapomniałem" (t1) and red "Kid" (t2) talk; a ping, a callout and a silent player.
    fn msgs() -> Value {
        json!([
            {"type": 0.0, "player": "t1", "team": 0.0, "recipient": 0.0, "loop": 300.0, "time": 18.0, "text": "lets do 4-1 ?"},
            {"type": 1.0, "player": "t2", "team": 1.0, "recipient": 1.0, "loop": 400.0, "time": 24.0},
            {"type": 0.0, "player": "t2", "team": 1.0, "recipient": 1.0, "loop": 500.0, "time": 30.0, "text": "I,M OFFLANE"},
            {"type": 5.0, "player": "t1", "team": 0.0, "loop": 600.0, "time": 36.0, "announcement": {"Vitals": {}}},
            {"type": 0.0, "player": "t1", "team": 0.0, "recipient": 0.0, "loop": 200.0, "time": 12.0, "text": "déjà vu"}
        ])
    }

    fn roster() -> Value {
        json!({
            "t1": {"name": "Zapomniałem", "hero": "Tassadar"},
            "t2": {"name": "Kid", "hero": "Alarak"}
        })
    }

    #[test]
    fn chat_counts_only_real_messages_and_only_speakers() {
        let m = msgs();
        assert_eq!(chat_count(&m), 3);
        let by = chat_counts_by_toon(&m);
        assert_eq!(by.get("t1"), Some(&2));
        assert_eq!(by.get("t2"), Some(&1));
        // the silent player and the ping-only author get no entry at all
        assert_eq!(by.get("t3"), None);
        assert_eq!(by.len(), 2);
        assert_eq!(chat_count(&Value::Null), 0);
        assert!(chat_counts_by_toon(&Value::Null).is_empty());
    }

    #[test]
    fn folding_ignores_case_and_accents() {
        assert_eq!(fold("Déjà Vu"), "deja vu");
        // a stroke letter is not an accent for NFD, but a searcher types it as a plain `l`
        assert_eq!(fold("Zapomniałem"), "zapomnialem");
        assert_eq!(fold("Grüße"), "grusse");
        assert_eq!(fold("Ørn"), "orn");
        // anything else is left alone, Cyrillic and CJK included
        assert_eq!(fold("Привет"), "привет");
    }

    #[test]
    fn the_default_filter_is_todays_feed() {
        let m = msgs();
        let f = ChatFilter::default();
        assert!(!f.narrows());
        // chat only, in game order, pings and callouts left out
        let shown = chat_shown(&m, &f);
        assert_eq!(
            shown
                .iter()
                .map(|x| text(get(x, "text")).unwrap_or(""))
                .collect::<Vec<_>>(),
            ["déjà vu", "lets do 4-1 ?", "I,M OFFLANE"]
        );
    }

    #[test]
    fn pings_and_callouts_join_only_when_asked() {
        let m = msgs();
        let f = ChatFilter {
            pings: true,
            announces: true,
            ..Default::default()
        };
        assert_eq!(chat_shown(&m, &f).len(), 5);
        // enabling them is not a filter: the counter stays quiet
        assert!(!f.narrows());
    }

    #[test]
    fn team_player_and_recipient_narrow_the_feed() {
        let m = msgs();
        let team = ChatFilter {
            team: Some(1),
            ..Default::default()
        };
        assert_eq!(chat_shown(&m, &team).len(), 1);
        assert!(team.narrows());
        let who = ChatFilter {
            players: vec!["t1".into()],
            ..Default::default()
        };
        assert_eq!(chat_shown(&m, &who).len(), 2);
        let allies = ChatFilter {
            recipient: Some(1),
            ..Default::default()
        };
        assert_eq!(chat_shown(&m, &allies).len(), 1);
        // a player who said nothing hides everything rather than showing everything
        let nobody = ChatFilter {
            players: vec!["t3".into()],
            ..Default::default()
        };
        assert!(chat_shown(&m, &nobody).is_empty());
    }

    #[test]
    fn search_ignores_case_and_accents_and_drops_textless_lines() {
        let m = msgs();
        let f = |q: &str| ChatFilter {
            q: q.into(),
            pings: true,
            announces: true,
            ..Default::default()
        };
        assert_eq!(chat_shown(&m, &f("DEJA")).len(), 1);
        assert_eq!(chat_shown(&m, &f("offlane")).len(), 1);
        assert_eq!(chat_shown(&m, &f("nothing here")).len(), 0);
        // a ping has no text: a search must not keep it just because pings are on
        assert_eq!(chat_shown(&m, &f("")).len(), 5);
        assert_eq!(
            chat_shown(&m, &f("4-1"))
                .iter()
                .map(|x| num(get(x, "loop")))
                .collect::<Vec<_>>(),
            [300.0]
        );
        // blanks only are not a search
        assert!(!f("   ").narrows());
        assert_eq!(chat_shown(&m, &f("   ")).len(), 5);
    }

    #[test]
    fn the_transcript_is_paste_ready() {
        let (m, r) = (msgs(), roster());
        let f = ChatFilter {
            pings: true,
            announces: true,
            ..Default::default()
        };
        let plain = chat_transcript(&m, &r, &f, "Volskaya Foundry", false);
        let lines: Vec<&str> = plain.lines().collect();
        assert_eq!(lines[0], "Volskaya Foundry");
        assert_eq!(lines[1], "");
        assert_eq!(lines[2], "[0:12] Zapomniałem (Tassadar): déjà vu");
        assert_eq!(lines[3], "[0:18] Zapomniałem (Tassadar): lets do 4-1 ?");
        // a ping and a callout show their label instead of a body
        assert_eq!(lines[4], "[0:24] Kid (Alarak): [ping allies]");
        assert_eq!(
            lines[6],
            "[0:36] Zapomniałem (Tassadar): [vitals callout (help)]"
        );
        // Markdown fences the lines so the chat is not re-interpreted
        let md = chat_transcript(&m, &r, &f, "Volskaya Foundry", true);
        assert!(md.starts_with("**Volskaya Foundry**\n\n```\n"));
        assert!(md.ends_with("```\n"));
        // an unknown author falls back to the toon handle, never to an empty name
        let orphan = json!([{"type": 0.0, "player": "t9", "team": 0.0, "loop": 1.0, "time": 0.0, "text": "hi"}]);
        assert_eq!(
            chat_transcript(&orphan, &r, &ChatFilter::default(), "", false).trim(),
            "[0:00] t9: hi"
        );
        // Empty selection yields empty string even with a header (triggers "nothing to copy")
        let no_match = ChatFilter {
            q: "zzzz-no-hit".into(),
            ..Default::default()
        };
        assert_eq!(
            chat_transcript(&m, &r, &no_match, "Volskaya Foundry", false),
            ""
        );
        assert_eq!(
            chat_transcript(&m, &r, &no_match, "Volskaya Foundry", true),
            ""
        );
    }

    #[test]
    fn enrichments_read_party_score_vitals_and_xp_breakdown() {
        let root = json!({
            "party_sizes": {"t1": 3, "t2": 1},
            "performance_scores": {"t1": 84, "t2": 120},
            "vitals": {"t1": {"time_spent_dead": 45.5, "dead_pct": 4.2, "regen_globes": 18}},
            "xp_breakdown": {
                "team0": {"minion": 30000, "creep": 4000, "structure": 8000, "hero": 12000, "trickle": 20000, "total": 74000},
                "team1": {"minion": 25000, "creep": 2000, "structure": 4000, "hero": 9000, "trickle": 20000, "total": 60000}
            }
        });
        assert_eq!(party_size(&root, "t1"), Some(3));
        assert_eq!(party_size(&root, "t2"), None);
        assert_eq!(performance_score(&root, "t1"), Some(84));
        assert_eq!(performance_score(&root, "t2"), None);
        let v = player_vitals(&root, "t1").unwrap();
        assert_eq!(
            (v.time_spent_dead, v.dead_pct, v.regen_globes),
            (45.5, 4.2, 18)
        );
        assert_eq!(player_vitals(&root, "t2"), None);
        let xp = XpBreakdown::from_root(&root).unwrap();
        assert_eq!(xp.max_total(), 74000.0);
        assert_eq!(xp.team0.segments()[0], ("minion", 30000.0));
        assert_eq!(xp.team1.total, 60000.0);
        assert!(XpBreakdown::from_root(&json!({})).is_none());
    }

    #[test]
    fn match_deaths_converts_fixed_point_and_projects_points() {
        let players = vec![
            json!({"team": 0.0, "hero": "Jaina", "deaths": [{"x": 409600.0, "y": 204800.0, "time": 120.5}]}),
            json!({"team": 1.0, "hero": "Muradin", "deaths": [{"x": 204800.0, "y": 102400.0, "time": 180.0}]}),
        ];
        let m = json!({
            "structures": {
                "a": {"x": 20.0, "y": 50.0, "team": 0.0, "name": "Keep"},
                "b": {"x": 180.0, "y": 50.0, "team": 1.0, "name": "Keep"}
            }
        });
        let md = match_deaths(&players, &m);
        assert_eq!(md.dots.len(), 2);
        assert_eq!(
            (md.dots[0].x, md.dots[0].y, md.dots[0].team),
            (100.0, 50.0, 0)
        );
        assert!(md.cores.is_none());
        assert_eq!((md.bounds.min_x, md.bounds.max_x), (20.0, 180.0));

        // Calibrated map reuses baked anchors: midpoint (100, 37.5) lands on the anchor centreline (0.40),
        // and y = 50 (above mid_y) lands strictly higher on screen (smaller y).
        let (mx, my) = project_death_point(100.0, 37.5, &md.bounds, "Sky Temple", None);
        assert!((mx - 0.495).abs() < 0.01 && (my - 0.40).abs() < 0.01);
        let (cx, cy) = project_death_point(100.0, 50.0, &md.bounds, "Sky Temple", None);
        assert!((0.02..=0.98).contains(&cx) && (0.02..=0.98).contains(&cy));
        assert!(cy < my);

        // Uncalibrated map falls back to bounds-normalized [0.06, 0.94] (y flipped: max_y -> 0.06)
        let (ux, uy) = project_death_point(20.0, 50.0, &md.bounds, "Lost Cavern", None);
        assert!((ux - 0.06).abs() < 1e-6);
        assert!((uy - 0.06).abs() < 1e-6);
    }

    #[test]
    fn format_match_summary_renders_full_and_minimal_recaps() {
        let full = format_match_summary(&MatchSummaryText {
            map: "Sky Temple",
            mode: Some("Storm League"),
            duration: "18:42",
            verdict: "Victory",
            rank: Some(("Gold 2", Some(200))),
            hero: Some("Jaina"),
            score: Some(84),
            kda: Some((6, 2, 12)),
            hero_dmg: Some(68_400.0),
            siege_dmg: Some(112_000.0),
            healing: Some(0.0),
            xp: Some(18_200.0),
        });
        assert_eq!(
            full,
            "**Sky Temple** · Storm League · 18:42 — Victory (Gold 2 +200)\nJaina · 84/100 · 6/2/12\nHero dmg 68.4k · Siege 112.0k · XP 18.2k"
        );
        let minimal = format_match_summary(&MatchSummaryText {
            map: "Lost Cavern",
            duration: "14:05",
            verdict: "Blue wins",
            ..Default::default()
        });
        assert_eq!(minimal, "**Lost Cavern** · 14:05 — Blue wins");
    }
}
