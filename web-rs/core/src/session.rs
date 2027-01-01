//! Match list helpers of the session OBS sources (`/ticker`, `/widget`, `/queue`): wire types, mode badge,
//! awards, operator lookup, streak and the Jarvis line. Port of the helpers of `web/src/api.ts` and of the
//! computations of `Ticker.tsx`, `Widget.tsx` and `Queue.tsx`. No I/O: the operator names and the local day of
//! each game come from the caller.

use crate::i18n::{t, t_args, t_key, tk_args, Key};
use crate::json::{j_opt_i64, j_opt_str, j_opt_u32};
use serde::Deserialize;
use serde_json::Value as J;

/// One player of `GET /api/matches` (`MatchPlayer` in api.ts, only what the sources read).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct MatchPlayer {
    pub toon: Option<String>,
    pub name: Option<String>,
    pub hero: Option<String>,
    pub team: Option<i64>,
    pub win: Option<bool>,
    pub kills: Option<u32>,
    pub deaths: Option<u32>,
    pub takedowns: Option<u32>,
    pub award: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct MatchSummary {
    pub id: i64,
    pub map: Option<String>,
    pub mode: Option<i64>,
    pub played_at: Option<String>,
    /// Seconds.
    pub length: Option<f64>,
    pub winner: Option<i64>,
    pub players: Option<Vec<MatchPlayer>>,
    /// Player selected by the archive API for the account/result/MVP filters.
    pub perspective_toon: Option<String>,
}

/// `GET /api/settings`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub operator_names: Vec<String>,
    pub brief_voice: BriefVoice,
}

/// Toggle for the Jarvis butler brief (`app_settings.brief_voice`, `PUT /api/admin/settings`):
/// `On` (default; legacy `"fr"` and `"en"` rows also deserialize as `On`) renders the brief in
/// the active UI language from the `brief.*` catalog keys; `Off` disables the brief line entirely
/// (`jarvis_phrase` returns `None`, `/queue` simply omits it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BriefVoice {
    #[default]
    #[serde(alias = "fr", alias = "en")]
    On,
    Off,
}

impl MatchPlayer {
    fn from_json(v: &J) -> MatchPlayer {
        MatchPlayer {
            // i18n-ignore
            toon: j_opt_str(v, "toon"),
            // i18n-ignore
            name: j_opt_str(v, "name"),
            // i18n-ignore
            hero: j_opt_str(v, "hero"),
            // i18n-ignore
            team: j_opt_i64(v, "team"),
            // i18n-ignore
            win: v.get("win").and_then(J::as_bool),
            // i18n-ignore
            kills: j_opt_u32(v, "kills"),
            // i18n-ignore
            deaths: j_opt_u32(v, "deaths"),
            // i18n-ignore
            takedowns: j_opt_u32(v, "takedowns"),
            // i18n-ignore
            award: j_opt_str(v, "award"),
        }
    }
}

impl MatchSummary {
    #[must_use]
    pub fn from_json(v: &J) -> MatchSummary {
        MatchSummary {
            // i18n-ignore
            id: v.get("id").and_then(J::as_i64).unwrap_or(0),
            // i18n-ignore
            map: j_opt_str(v, "map"),
            // i18n-ignore
            mode: j_opt_i64(v, "mode"),
            // i18n-ignore
            played_at: j_opt_str(v, "played_at"),
            // i18n-ignore
            length: v.get("length").and_then(J::as_f64),
            // i18n-ignore
            winner: j_opt_i64(v, "winner"),
            players: v
                // i18n-ignore
                .get("players")
                .and_then(J::as_array)
                .map(|arr| arr.iter().map(MatchPlayer::from_json).collect()),
            // i18n-ignore
            perspective_toon: j_opt_str(v, "perspective_toon"),
        }
    }

    #[must_use]
    pub fn list_from_json(v: &J) -> Vec<MatchSummary> {
        v.as_array()
            .map(|arr| arr.iter().map(MatchSummary::from_json).collect())
            .unwrap_or_default()
    }
}

impl Settings {
    #[must_use]
    pub fn from_json(v: &J) -> Settings {
        Settings {
            operator_names: v
                // i18n-ignore
                .get("operator_names")
                .and_then(J::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(J::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            brief_voice: match v
                // i18n-ignore
                .get("brief_voice")
                .and_then(J::as_str)
            {
                // i18n-ignore
                Some("off") => BriefVoice::Off,
                _ => BriefVoice::On,
            },
        }
    }
}

/// `modeBadge`: short label and CSS class of a game mode (official storm-stats codes).
pub fn mode_badge(mode: Option<i64>) -> (&'static str, &'static str) {
    match mode {
        Some(-1) => ("CUSTOM", "b-qm"),   // i18n-ignore
        Some(50001) => ("QM", "b-qm"),    // i18n-ignore
        Some(50021) => ("VS IA", "b-qm"), // i18n-ignore
        Some(50031) => ("BRAWL", "b-qm"), // i18n-ignore
        Some(50041) => ("ENTR.", "b-qm"), // i18n-ignore
        Some(50051) => ("UD", "b-sl"),    // i18n-ignore
        Some(50061) => ("HL", "b-sl"),    // i18n-ignore
        Some(50071) => ("TL", "b-sl"),    // i18n-ignore
        Some(50091) => ("SL", "b-sl"),    // i18n-ignore
        Some(50101) => ("ARAM", "b-qm"),  // i18n-ignore
        _ => ("—", "b-qm"),               // i18n-ignore
    }
}

/// `fmtDur`: `m:ss`, a dash for a missing or zero duration.
pub fn fmt_dur(seconds: Option<f64>) -> String {
    match seconds {
        Some(s) if s != 0.0 && !s.is_nan() => {
            format!(
                "{}:{:02}",
                (s / 60.0).floor() as i64,
                (s % 60.0).floor() as i64
            )
        }
        _ => "—".into(),
    }
}

/// `mapSlug`: lower case, apostrophes dropped, whitespace runs -> `-`.
pub fn map_slug(map: &str) -> String {
    let mut out = String::new();
    let mut space = false;
    for c in map
        .to_lowercase()
        .chars()
        .filter(|c| *c != '\'' && *c != '’')
    {
        // same kept characters as the dataset's `Battleground.slug` ("Checkpoint: Hanamura")
        if !c.is_whitespace() && !crate::logic::slug_char(c) {
            continue;
        }
        if c.is_whitespace() {
            space = true;
        } else {
            if space {
                out.push('-');
                space = false;
            }
            out.push(c);
        }
    }
    if space {
        out.push('-');
    }
    out
}

/// `mapImage`: painted loading-screen art, `None` when there is no map.
pub fn map_image(map: Option<&str>) -> Option<String> {
    map.filter(|m| !m.is_empty())
        .map(|m| format!("/images/battlegrounds/{}.png", map_slug(m)))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Award {
    pub label: String,
    pub icon: &'static str,
    pub mvp: bool,
}

fn award_icon(core: &str) -> &'static str {
    match core {
        "MVP" => "👑", // i18n-ignore
        "MostHeroDamageDone" => "🗡️",
        "MostTeamfightHeroDamageDone" => "⚔️",
        "MostSiegeDamageDone" => "🏰",
        "MostHealing" => "💚",
        "MostTeamfightHealingDone" => "💗",
        "ClutchHealer" => "🚑",
        "MostDamageTaken" => "🛡️",
        "MostTeamfightDamageTaken" => "🧱",
        "MostMercCampsCaptured" => "🏕️",
        "HighestKillStreak" => "🔥",
        "HatTrick" => "🎩",
        "MostKills" => "💀",
        "MostStuns" => "💫",
        "MostSilences" => "🤐",
        "MostRoots" => "🌿",
        "MostXPContribution" => "📈",
        "MostDamageDoneToZerg" => "🐛",
        "MostAltarDamageDone" => "⛩️",
        "MostImmortalDamage" => "👹",
        "MostCurseDamageDone" => "☠️",
        "MostGemsTurnedIn" => "💎",
        "MostTimeOnPoint" => "📍",
        "MostDamageToMinions" => "🧟",
        "MostEscapes" => "🏃",
        "MostDaredevilEscapes" => "🪂",
        "MostDragonShrinesCaptured" => "🐉",
        "MostTimeInTemple" => "🛕",
        "MostVengeancesPerformed" => "😤",
        "MostProtection" => "🤝",
        "0OutnumberedDeaths" => "🧊",
        "0Deaths" => "😇", // i18n-ignore
        "MostInterruptedCageUnlocks" => "🔓",
        "MostCoinsPaid" => "🪙",
        "MostNukeDamageDone" => "☢️",
        "MostSeedsCollected" => "🌱",
        _ => "🏅",
    }
}

/// `awardLabel`: short label, emoji and MVP flag of an end-of-match award (`None` without award).
pub fn award_label(raw: Option<&str>) -> Option<Award> {
    let raw = raw.filter(|r| !r.is_empty())?;
    let core = raw.strip_prefix("EndOfMatchAward").unwrap_or(raw);
    let core = core.strip_suffix("Boolean").unwrap_or(core); // i18n-ignore
    let icon = award_icon(core);
    // i18n-ignore
    if core == "MVP" {
        return Some(Award {
            label: t("award.mvp"),
            icon,
            mvp: true,
        });
    }
    // split camel case, then shorten the verbose labels
    let mut spaced = String::new();
    let mut prev: Option<char> = None;
    for c in core.chars() {
        if prev.is_some_and(|p| p.is_ascii_lowercase()) && c.is_ascii_uppercase() {
            spaced.push(' ');
        }
        spaced.push(c);
        prev = Some(c);
    }
    let label = spaced.strip_prefix("Most ").unwrap_or(&spaced); // i18n-ignore
    let label = label.strip_suffix(" Done").unwrap_or(label); // i18n-ignore
    Some(Award {
        label: label.into(),
        icon,
        mvp: false,
    })
}

fn same_name(p: &MatchPlayer, wanted: &str) -> bool {
    p.name.as_deref().unwrap_or("").to_lowercase() == wanted
}

/// `pickOperator`: the `?me=` override first, then any configured operator name, then the first player.
pub fn pick_operator<'a>(
    players: &'a [MatchPlayer],
    over: Option<&str>,
    names: &[String],
) -> Option<&'a MatchPlayer> {
    let candidates = over
        .into_iter()
        .chain(names.iter().map(String::as_str))
        .filter(|n| !n.is_empty())
        .map(str::to_lowercase);
    for c in candidates {
        if let Some(p) = players.iter().find(|p| same_name(p, &c)) {
            return Some(p);
        }
    }
    players.first()
}

/// Like [`pick_operator`], preferring the server-resolved `perspective_toon` (standalone / confirmed
/// accounts) after an explicit `?me=` override and before manual names / first-player fallback.
pub fn pick_operator_for<'a>(
    m: &'a MatchSummary,
    over: Option<&str>,
    names: &[String],
) -> Option<&'a MatchPlayer> {
    let players = m.players.as_deref().unwrap_or(&[]);
    if let Some(wanted) = over.filter(|n| !n.is_empty()).map(str::to_lowercase) {
        if let Some(p) = players.iter().find(|p| same_name(p, &wanted)) {
            return Some(p);
        }
    }
    if let Some(toon) = m.perspective_toon.as_deref() {
        if let Some(p) = players.iter().find(|p| p.toon.as_deref() == Some(toon)) {
            return Some(p);
        }
    }
    pick_operator(players, None, names)
}

/// `matchOperator`: strict, the operator only when a configured name matches (no fallback).
pub fn match_operator<'a>(players: &'a [MatchPlayer], names: &[String]) -> Option<&'a MatchPlayer> {
    let names: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
    players.iter().find(|p| {
        let n = p.name.as_deref().unwrap_or("").to_lowercase();
        names.contains(&n)
    })
}

/// Strict operator resolution for a match: server-resolved `perspective_toon` first, then manual names.
pub fn match_operator_for<'a>(m: &'a MatchSummary, names: &[String]) -> Option<&'a MatchPlayer> {
    let players = m.players.as_deref().unwrap_or(&[]);
    if let Some(toon) = m.perspective_toon.as_deref() {
        if let Some(p) = players.iter().find(|p| p.toon.as_deref() == Some(toon)) {
            return Some(p);
        }
    }
    match_operator(players, names)
}

fn pick_brief_key(seed: usize, base: &[Key], with_map: Option<Key>) -> Key {
    let len = base.len() + usize::from(with_map.is_some());
    let i = seed % len;
    if i < base.len() {
        base[i]
    } else {
        with_map.unwrap_or(base[0])
    }
}

/// `jarvisPhrase`: deterministic butler line, one of 10 priority-ordered trigger buckets (first
/// match wins; a game can only match one, so the order encodes "most noteworthy wins/losses
/// first"), variant picked from `takedowns + deaths` (no RNG — same inputs always produce the
/// same line, so it's testable and replayable), no I/O. Renders from the active UI language's
/// `brief.*` catalog keys. `None` when `voice` is `Off`.
///
/// Priority, highest first: MVP this game (win or loss) · beat the tracked nemesis (win) · win
/// streak >= 3 · session-best KDA tonight (win) · no-death win · >= 15-takedown win · plain win ·
/// loss streak <= -3 · high-death loss (>= 8) · plain loss. `map`, when known, is spliced into
/// roughly a third of each bucket's variants instead of being its own tier (16 maps x 10
/// categories would dilute the phrase bank for little payoff).
#[allow(clippy::too_many_arguments)]
pub fn jarvis_phrase(
    won: bool,
    hero: Option<&str>,
    deaths: u32,
    takedowns: u32,
    streak: i32,
    mvp: bool,
    beat_nemesis: bool,
    session_best_kda: bool,
    map: Option<&str>,
    voice: BriefVoice,
) -> Option<String> {
    if voice == BriefVoice::Off {
        return None;
    }
    const MVP_WIN: &[Key] = &[t_key("brief.mvp_win.1"), t_key("brief.mvp_win.2")];
    const MVP_LOSS: &[Key] = &[t_key("brief.mvp_loss.1"), t_key("brief.mvp_loss.2")];
    const NEMESIS: &[Key] = &[t_key("brief.nemesis.1"), t_key("brief.nemesis.2")];
    const STREAK_WIN: &[Key] = &[
        t_key("brief.streak_win.1"),
        t_key("brief.streak_win.2"),
        t_key("brief.streak_win.3"),
    ];
    const BEST_KDA: &[Key] = &[
        t_key("brief.best_kda.1"),
        t_key("brief.best_kda.2"),
        t_key("brief.best_kda.3"),
    ];
    const NO_DEATH: &[Key] = &[t_key("brief.no_death.1"), t_key("brief.no_death.2")];
    const BIG_TAKEDOWNS: &[Key] = &[
        t_key("brief.big_takedowns.1"),
        t_key("brief.big_takedowns.2"),
    ];
    const PLAIN_WIN: &[Key] = &[
        t_key("brief.plain_win.1"),
        t_key("brief.plain_win.2"),
        t_key("brief.plain_win.3"),
    ];
    const STREAK_LOSS: &[Key] = &[t_key("brief.streak_loss.1"), t_key("brief.streak_loss.2")];
    const HIGH_DEATH: &[Key] = &[t_key("brief.high_death.1"), t_key("brief.high_death.2")];
    const PLAIN_LOSS: &[Key] = &[
        t_key("brief.plain_loss.1"),
        t_key("brief.plain_loss.2"),
        t_key("brief.plain_loss.3"),
    ];

    let seed = (takedowns + deaths) as usize;
    let fallback_hero;
    let h = match hero {
        Some(h) => h,
        None => {
            fallback_hero = t("brief.hero_fallback");
            &fallback_hero
        }
    };
    let m = map.filter(|m| !m.is_empty());

    let (key, count) = if mvp {
        let k = if won {
            pick_brief_key(seed, MVP_WIN, m.map(|_| t_key("brief.mvp_win.map")))
        } else {
            pick_brief_key(seed, MVP_LOSS, m.map(|_| t_key("brief.mvp_loss.map")))
        };
        (k, String::new())
    } else if won {
        if beat_nemesis {
            (
                pick_brief_key(seed, NEMESIS, m.map(|_| t_key("brief.nemesis.map"))),
                String::new(),
            )
        } else if streak >= 3 {
            (
                pick_brief_key(seed, STREAK_WIN, m.map(|_| t_key("brief.streak_win.map"))),
                streak.to_string(),
            )
        } else if session_best_kda {
            (
                pick_brief_key(seed, BEST_KDA, m.map(|_| t_key("brief.best_kda.map"))),
                String::new(),
            )
        } else if deaths == 0 {
            (
                pick_brief_key(seed, NO_DEATH, m.map(|_| t_key("brief.no_death.map"))),
                String::new(),
            )
        } else if takedowns >= 15 {
            (
                pick_brief_key(
                    seed,
                    BIG_TAKEDOWNS,
                    m.map(|_| t_key("brief.big_takedowns.map")),
                ),
                takedowns.to_string(),
            )
        } else {
            (
                pick_brief_key(seed, PLAIN_WIN, m.map(|_| t_key("brief.plain_win.map"))),
                String::new(),
            )
        }
    } else if streak <= -3 {
        (
            pick_brief_key(seed, STREAK_LOSS, None),
            streak.unsigned_abs().to_string(),
        )
    } else if deaths >= 8 {
        (pick_brief_key(seed, HIGH_DEATH, None), deaths.to_string())
    } else {
        (pick_brief_key(seed, PLAIN_LOSS, None), String::new())
    };

    Some(tk_args(
        key,
        &[("hero", h), ("map", m.unwrap_or("")), ("count", &count)],
    ))
}

/// True when the most recent game (`games[0]`) has personal KDA (same formula as
/// `session_totals`: assists = takedowns - kills, KDA = (K+A)/D, else K+A when deathless)
/// strictly better than or equal to every other game already played this session — "session-best
/// KDA tonight" for the Jarvis brief. Requires at least one earlier game to compare against
/// (`false` for a session's first game: nothing yet to call it "best" against).
#[must_use]
pub fn is_session_best_kda(games: &[OpGame]) -> bool {
    if games.len() < 2 {
        return false;
    }
    let Some(first) = games.first() else {
        return false;
    };
    fn kda_of(me: &MatchPlayer) -> f64 {
        let (k, a, d) = kad(me);
        let ka = (k + a) as f64;
        if d > 0 {
            ka / d as f64
        } else {
            ka
        }
    }
    let best = kda_of(first.me);
    games[1..].iter().all(|g| kda_of(g.me) <= best)
}

/// Toon-set intersection: did the operator just beat the tracked nemesis this game — the same
/// opponent-resolution logic as `nemesis::enemy_toons` (did the enemy roster contain the one toon
/// currently flagged as a grudge match), applied to an already-finished game instead of a live
/// lobby. `false` without a win, without a tracked nemesis, or when the nemesis wasn't in this
/// game's enemy roster.
#[must_use]
pub fn beat_nemesis(won: bool, enemy_toons: &[String], nemesis_toon: Option<&str>) -> bool {
    let Some(nemesis) = nemesis_toon else {
        return false;
    };
    won && enemy_toons.iter().any(|t| t == nemesis)
}

/// One game of the operator, most recent first in every list.
#[derive(Clone, Debug, PartialEq)]
pub struct OpGame<'a> {
    pub m: &'a MatchSummary,
    pub me: &'a MatchPlayer,
    pub won: bool,
    /// Local calendar day `YYYY-MM-DD`.
    pub day: String,
}

/// The operator's games (any configured account), dropping matches without a date or without the operator.
/// `day_of` turns the ISO date into the local day (browser time zone).
pub fn operator_games<'a>(
    matches: &'a [MatchSummary],
    names: &[String],
    day_of: impl Fn(&str) -> String,
) -> Vec<OpGame<'a>> {
    matches
        .iter()
        .filter_map(|m| {
            let me = match_operator_for(m, names)?;
            let at = m.played_at.as_deref()?;
            Some(OpGame {
                m,
                me,
                won: me.team.is_some() && m.winner == me.team,
                day: day_of(at),
            })
        })
        .collect()
}

/// The session: today's games, else the last day played. Returns `(games, is_today)`.
pub fn session_games<'a>(all: &[OpGame<'a>], today: &str) -> (Vec<OpGame<'a>>, bool) {
    let todays: Vec<OpGame> = all.iter().filter(|g| g.day == today).cloned().collect();
    if !todays.is_empty() {
        return (todays, true);
    }
    match all.first() {
        Some(first) => (
            all.iter().filter(|g| g.day == first.day).cloned().collect(),
            false,
        ),
        None => (vec![], false),
    }
}

/// `currentStreak`: +n wins / -n losses in a row from the most recent game.
pub fn current_streak(won: &[bool]) -> i32 {
    let Some(&first) = won.first() else { return 0 };
    let n = won.iter().take_while(|w| **w == first).count() as i32;
    if first {
        n
    } else {
        -n
    }
}

/// `streakLabel` of the queue panel.
pub fn streak_label(s: i32) -> String {
    match s {
        0 => t("obs.no_streak"),
        s if s > 0 => {
            let count = s.to_string();
            t_args("obs.streak_win", &[("count", &count)])
        }
        s => {
            let count = (-s).to_string();
            t_args("obs.streak_loss", &[("count", &count)])
        }
    }
}

/// The milestones the ticker's streak flash celebrates (absolute length).
pub const STREAK_MILESTONES: [i32; 4] = [3, 5, 7, 10];

/// Milestone just reached by `streak` (its absolute value exactly matches one), if any — the ticker flashes a
/// caption on these exact lengths, not every game of a longer streak.
pub fn streak_milestone(streak: i32) -> Option<i32> {
    STREAK_MILESTONES.into_iter().find(|m| streak.abs() == *m)
}

/// Caption of the milestone flash: `"5-game win streak"` / `"3-game loss streak"`.
pub fn streak_milestone_caption(streak: i32) -> Option<String> {
    streak_milestone(streak).map(|m| {
        let count = m.to_string();
        if streak > 0 {
            t_args("obs.milestone_win", &[("count", &count)])
        } else {
            t_args("obs.milestone_loss", &[("count", &count)])
        }
    })
}

/// JS `toFixed(1)` for a non-negative number. Rust rounds an exact tie to even (`2.25 -> "2.2"`), JS rounds it
/// up (`"2.3"`). With one decimal an exact tie is a number whose fraction is `.25` or `.75`: the only ones
/// exactly representable in binary (a x4 is exact, so the test has no rounding of its own).
pub fn to_fixed1(x: f64) -> String {
    let tie = (x * 4.0).fract() == 0.0 && (x * 2.0).fract() != 0.0;
    if tie {
        format!("{:.1}", (x * 10.0).round() / 10.0)
    } else {
        format!("{x:.1}")
    }
}

/// K/A/D of a player: assists = takedowns - kills (never negative).
pub fn kad(p: &MatchPlayer) -> (u32, u32, u32) {
    let k = p.kills.unwrap_or(0);
    let td = p.takedowns.unwrap_or(0);
    (k, td.saturating_sub(k), p.deaths.unwrap_or(0))
}

/// Kill participation of `me` in `m`: takedowns / opposing deaths, capped at 100. `None` without opponent deaths.
pub fn kill_participation(players: &[MatchPlayer], me: &MatchPlayer) -> Option<u32> {
    let team_kills: u32 = players
        .iter()
        .filter(|p| me.team.is_some() && p.team.is_some() && p.team != me.team)
        .map(|p| p.deaths.unwrap_or(0))
        .sum();
    if team_kills == 0 {
        return None;
    }
    let td = me.takedowns.unwrap_or(0) as f64;
    Some(((td / team_kills as f64 * 100.0).round() as u32).min(100))
}

/// Win-loss record per key, in order of first appearance sorted by games played (stable, descending).
pub fn record_by<K: Clone + PartialEq>(
    games: &[OpGame],
    key: impl Fn(&OpGame) -> K,
) -> Vec<(K, u32, u32)> {
    let mut out: Vec<(K, u32, u32)> = vec![];
    for g in games {
        let k = key(g);
        let i = match out.iter().position(|(x, _, _)| *x == k) {
            Some(i) => i,
            None => {
                out.push((k, 0, 0));
                out.len() - 1
            }
        };
        if g.won {
            out[i].1 += 1;
        } else {
            out[i].2 += 1;
        }
    }
    out.sort_by_key(|(_, w, l)| std::cmp::Reverse(w + l));
    out
}

/// Aggregates of the session block of the queue panel.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionTotals {
    pub kills: u32,
    pub assists: u32,
    pub deaths: u32,
    pub takedowns: u32,
    pub kda: f64,
    pub avg_len: Option<f64>,
}

pub fn session_totals(games: &[OpGame]) -> SessionTotals {
    let sum = |f: fn(&MatchPlayer) -> u32| games.iter().map(|g| f(g.me)).sum::<u32>();
    let kills = sum(|p| p.kills.unwrap_or(0));
    let deaths = sum(|p| p.deaths.unwrap_or(0));
    let takedowns = sum(|p| p.takedowns.unwrap_or(0));
    let assists = takedowns.saturating_sub(kills);
    let ka = (kills + assists) as f64;
    let kda = if deaths > 0 { ka / deaths as f64 } else { ka };
    let lengths: Vec<f64> = games.iter().filter_map(|g| g.m.length).collect();
    let avg_len = (!lengths.is_empty()).then(|| lengths.iter().sum::<f64>() / lengths.len() as f64);
    SessionTotals {
        kills,
        assists,
        deaths,
        takedowns,
        kda,
        avg_len,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(name: &str, team: i64, hero: &str, k: u32, td: u32, d: u32) -> MatchPlayer {
        MatchPlayer {
            toon: None,
            name: Some(name.into()),
            hero: Some(hero.into()),
            team: Some(team),
            kills: Some(k),
            takedowns: Some(td),
            deaths: Some(d),
            award: None,
            win: None,
        }
    }

    fn m(id: i64, day: &str, winner: i64, me: MatchPlayer) -> MatchSummary {
        MatchSummary {
            id,
            map: Some("Cursed Hollow".into()),
            mode: Some(50091),
            played_at: Some(day.into()),
            length: Some(600.0),
            winner: Some(winner),
            players: Some(vec![me, p("enemy", 1, "Zeratul", 3, 5, 6)]),
            perspective_toon: None,
        }
    }

    #[test]
    fn small_formatters_match_the_react_ones() {
        assert_eq!(fmt_dur(Some(754.4)), "12:34");
        assert_eq!(fmt_dur(Some(0.0)), "—");
        assert_eq!(fmt_dur(None), "—");
        assert_eq!(mode_badge(Some(50091)), ("SL", "b-sl"));
        assert_eq!(mode_badge(Some(7)), ("—", "b-qm"));
        assert_eq!(mode_badge(None), ("—", "b-qm"));
        assert_eq!(
            map_image(Some("Garden of Terror")).as_deref(),
            Some("/images/battlegrounds/garden-of-terror.png")
        );
        assert_eq!(map_slug("Dragon  Shire's"), "dragon-shires");
        assert_eq!(map_slug("Checkpoint: Hanamura"), "checkpoint-hanamura");
        assert_eq!(map_image(None), None);
    }

    #[test]
    fn awards_are_decamelised_and_mvp_is_flagged() {
        let mvp = award_label(Some("EndOfMatchAwardMVPBoolean")).unwrap();
        assert!(mvp.mvp && mvp.label == "MVP" && mvp.icon == "👑");
        let a = award_label(Some("EndOfMatchAwardMostHeroDamageDoneBoolean")).unwrap();
        assert_eq!(
            (a.label.as_str(), a.icon, a.mvp),
            ("Hero Damage", "🗡️", false)
        );
        let z = award_label(Some("EndOfMatchAward0DeathsBoolean")).unwrap();
        assert_eq!((z.label.as_str(), z.icon), ("0Deaths", "😇"));
        assert_eq!(award_label(None), None);
        assert_eq!(award_label(Some("")), None);
        assert_eq!(
            award_label(Some("EndOfMatchAwardNewThingBoolean"))
                .unwrap()
                .icon,
            "🏅"
        );
    }

    #[test]
    fn operator_lookup_prefers_the_override_then_names_then_first() {
        let ps = vec![p("Alpha", 0, "A", 0, 0, 0), p("Matella", 1, "B", 0, 0, 0)];
        let names = vec!["matella".to_string()];
        assert_eq!(
            pick_operator(&ps, Some("alpha"), &names)
                .unwrap()
                .hero
                .as_deref(),
            Some("A")
        );
        assert_eq!(
            pick_operator(&ps, None, &names).unwrap().hero.as_deref(),
            Some("B")
        );
        assert_eq!(
            pick_operator(&ps, Some("nobody"), &[])
                .unwrap()
                .hero
                .as_deref(),
            Some("A")
        );
        assert_eq!(match_operator(&ps, &[]), None); // strict: no fallback
        assert!(match_operator(&ps, &names).is_some());
    }

    fn set_en() {
        crate::i18n::set_active(crate::i18n::Locale::En, None);
    }

    fn set_fr() {
        let cat = crate::i18n::Catalog::from_json(include_str!("../../i18n/fr.json")).unwrap();
        crate::i18n::set_active(crate::i18n::Locale::Fr, Some(cat));
    }

    #[test]
    fn brief_voice_deserializes_on_off_and_legacy_locales() {
        assert_eq!(
            serde_json::from_str::<Settings>(r#"{}"#)
                .unwrap()
                .brief_voice,
            BriefVoice::On
        );
        for raw in ["on", "fr", "en"] {
            let s: Settings =
                serde_json::from_str(&format!(r#"{{"brief_voice":"{raw}"}}"#)).unwrap();
            assert_eq!(s.brief_voice, BriefVoice::On, "{raw}");
        }
        let s: Settings = serde_json::from_str(r#"{"brief_voice":"off"}"#).unwrap();
        assert_eq!(s.brief_voice, BriefVoice::Off);
    }

    #[test]
    fn jarvis_is_deterministic_and_follows_the_context_in_english() {
        set_en();
        assert_eq!(
            jarvis_phrase(
                true,
                Some("Valla"),
                0,
                4,
                0,
                false,
                false,
                false,
                None,
                BriefVoice::On
            ),
            Some("No deaths. A masterclass, sir.".to_string())
        );
        assert_eq!(
            jarvis_phrase(
                true,
                Some("Valla"),
                0,
                5,
                0,
                false,
                false,
                false,
                None,
                BriefVoice::On
            ),
            Some("Zero deaths — cleanly done.".to_string())
        );
        assert_eq!(
            jarvis_phrase(
                true,
                None,
                3,
                15,
                0,
                false,
                false,
                false,
                None,
                BriefVoice::On
            ),
            Some("Dominant. that hero was unstoppable.".to_string())
        );
        assert_eq!(
            jarvis_phrase(
                true,
                None,
                3,
                4,
                4,
                false,
                false,
                false,
                None,
                BriefVoice::On
            ),
            Some("4-game streak. Hard to top that.".to_string())
        );
        assert_eq!(
            jarvis_phrase(
                false,
                None,
                9,
                3,
                0,
                false,
                false,
                false,
                None,
                BriefVoice::On
            ),
            Some("Too many deaths, sir. Let's breathe before the next one.".to_string())
        );
        assert_eq!(
            jarvis_phrase(
                false,
                Some("Valla"),
                1,
                3,
                -3,
                false,
                false,
                false,
                None,
                BriefVoice::On
            ),
            Some("A rough stretch, sir. Let's keep a clear head.".to_string())
        );
        assert_eq!(
            jarvis_phrase(
                false,
                Some("Valla"),
                1,
                2,
                0,
                false,
                false,
                false,
                None,
                BriefVoice::On
            ),
            Some("Close loss. Valla deserved better.".to_string())
        );
    }

    #[test]
    fn jarvis_mvp_outranks_every_other_win_or_loss_trigger() {
        set_en();
        // win, streak >= 3 AND mvp: mvp wins
        let won = jarvis_phrase(
            true,
            Some("Valla"),
            0,
            4,
            5,
            true,
            false,
            false,
            None,
            BriefVoice::On,
        );
        assert!(won.unwrap().contains("MVP"));
        // loss, mvp still produces a line (worth noting even in defeat)
        let lost = jarvis_phrase(
            false,
            Some("Valla"),
            1,
            2,
            0,
            true,
            false,
            false,
            None,
            BriefVoice::On,
        );
        assert!(lost.unwrap().to_lowercase().contains("mvp"));
    }

    #[test]
    fn jarvis_beat_nemesis_outranks_streak_but_needs_a_win() {
        set_en();
        let line = jarvis_phrase(
            true,
            Some("Valla"),
            1,
            4,
            5,
            false,
            true,
            false,
            None,
            BriefVoice::On,
        )
        .unwrap();
        assert!(line.to_lowercase().contains("nemesis"));
        // beat_nemesis ignored on a loss: falls through to the usual loss buckets
        assert_eq!(
            jarvis_phrase(
                false,
                Some("Valla"),
                1,
                2,
                0,
                false,
                true,
                false,
                None,
                BriefVoice::On
            ),
            Some("Close loss. Valla deserved better.".to_string())
        );
    }

    #[test]
    fn jarvis_session_best_kda_outranks_no_death_and_takedowns_but_needs_a_win() {
        set_en();
        let line = jarvis_phrase(
            true,
            Some("Valla"),
            1,
            4,
            0,
            false,
            false,
            true,
            None,
            BriefVoice::On,
        )
        .unwrap();
        assert!(line.contains("session") || line.contains("night") || line.contains("best"));
        // ignored on a loss
        assert_eq!(
            jarvis_phrase(
                false,
                Some("Valla"),
                1,
                2,
                0,
                false,
                false,
                true,
                None,
                BriefVoice::On
            ),
            Some("Close loss. Valla deserved better.".to_string())
        );
    }

    #[test]
    fn jarvis_map_is_spliced_into_one_variant_per_bucket_when_known() {
        set_en();
        // plain win: 3 variants with no map, a 4th (map-aware) appended when the map is known —
        // seed 3 lands on that appended slot (`3 % 4 == 3`) without disturbing the no-map indices
        // (`3 % 3 == 0`, still the original first variant).
        let line = jarvis_phrase(
            true,
            Some("Valla"),
            3,
            0,
            0,
            false,
            false,
            false,
            Some("Cursed Hollow"),
            BriefVoice::On,
        )
        .unwrap();
        assert!(line.contains("Cursed Hollow"));
        let no_map = jarvis_phrase(
            true,
            Some("Valla"),
            3,
            0,
            0,
            false,
            false,
            false,
            None,
            BriefVoice::On,
        )
        .unwrap();
        assert!(!no_map.contains("Cursed Hollow"));
        // empty map string treated as absent (same as no map: 3 variants, index 0)
        let empty_map = jarvis_phrase(
            true,
            Some("Valla"),
            3,
            0,
            0,
            false,
            false,
            false,
            Some(""),
            BriefVoice::On,
        )
        .unwrap();
        assert_eq!(empty_map, no_map);
    }

    #[test]
    fn jarvis_off_voice_is_always_none() {
        set_en();
        assert_eq!(
            jarvis_phrase(
                true,
                Some("Valla"),
                0,
                20,
                5,
                true,
                true,
                true,
                Some("Braxis"),
                BriefVoice::Off
            ),
            None
        );
        assert_eq!(
            jarvis_phrase(
                false,
                None,
                10,
                0,
                -5,
                false,
                false,
                false,
                None,
                BriefVoice::Off
            ),
            None
        );
    }

    #[test]
    fn jarvis_follows_active_locale_catalog_in_french() {
        set_fr();
        assert_eq!(
            jarvis_phrase(
                true,
                Some("Valla"),
                0,
                4,
                0,
                false,
                false,
                false,
                None,
                BriefVoice::On,
            ),
            Some("Aucune mort. Une partie de maître, monsieur.".to_string())
        );
        assert_eq!(
            jarvis_phrase(
                true,
                None,
                3,
                15,
                0,
                false,
                false,
                false,
                None,
                BriefVoice::On,
            ),
            Some("Démonstration. ce héros était intenable.".to_string())
        );
        set_en();
    }

    #[test]
    fn session_best_kda_needs_a_comparison_and_the_top_game() {
        let names = vec!["me".to_string()];
        // first game of the session: nothing to compare against yet
        let ms = vec![m(1, "2026-11-10", 0, p("me", 0, "A", 10, 20, 0))];
        let all = operator_games(&ms, &names, |s| s.to_string());
        assert!(!is_session_best_kda(&all));

        // two games, the most recent (first in the list) has the better KDA
        let ms2 = vec![
            m(2, "2026-11-10", 0, p("me", 0, "A", 10, 20, 1)), // KDA 20
            m(1, "2026-11-10", 0, p("me", 0, "A", 1, 2, 1)),   // KDA 2
        ];
        let all2 = operator_games(&ms2, &names, |s| s.to_string());
        assert!(is_session_best_kda(&all2));

        // the most recent is worse than an earlier game: not the session best
        let ms3 = vec![
            m(2, "2026-11-10", 0, p("me", 0, "A", 1, 2, 1)), // KDA 2
            m(1, "2026-11-10", 0, p("me", 0, "A", 10, 20, 1)), // KDA 20
        ];
        let all3 = operator_games(&ms3, &names, |s| s.to_string());
        assert!(!is_session_best_kda(&all3));
    }

    #[test]
    fn beat_nemesis_needs_a_win_and_a_tracked_toon_in_the_enemy_roster() {
        let enemies = vec!["foe-a".to_string(), "foe-b".to_string()];
        assert!(beat_nemesis(true, &enemies, Some("foe-a")));
        assert!(!beat_nemesis(false, &enemies, Some("foe-a"))); // loss: no credit
        assert!(!beat_nemesis(true, &enemies, Some("foe-z"))); // not in this roster
        assert!(!beat_nemesis(true, &enemies, None)); // no tracked nemesis
    }

    #[test]
    fn session_is_today_else_the_last_day_played() {
        let names = vec!["me".to_string()];
        let ms = vec![
            m(3, "2026-11-10T20:00:00Z", 0, p("me", 0, "A", 5, 8, 2)),
            m(2, "2026-11-10T19:00:00Z", 1, p("me", 0, "B", 1, 2, 6)),
            m(1, "2026-11-09T19:00:00Z", 0, p("me", 0, "C", 0, 0, 0)),
            m(0, "2026-11-09T18:00:00Z", 0, p("someone", 0, "C", 0, 0, 0)), // not the operator
        ];
        let day = |s: &str| s[..10].to_string();
        let all = operator_games(&ms, &names, day);
        assert_eq!(all.len(), 3);
        assert!(all[0].won && !all[1].won);
        let (today, is_today) = session_games(&all, "2026-11-10");
        assert!(is_today && today.len() == 2);
        let (last, is_today) = session_games(&all, "2026-11-12");
        assert!(!is_today && last.len() == 2 && last[0].day == "2026-11-10");
        assert_eq!(session_games(&[], "2026-11-12"), (vec![], false));
    }

    #[test]
    fn streaks_records_and_totals() {
        assert_eq!(current_streak(&[]), 0);
        assert_eq!(current_streak(&[true, true, false, true]), 2);
        assert_eq!(current_streak(&[false, false, false, true]), -3);
        assert_eq!(streak_label(0), "no streak");
        assert_eq!(streak_label(2), "W2 streak ▲");
        assert_eq!(streak_label(-3), "L3 streak ▼");

        let names = vec!["me".to_string()];
        let ms = vec![
            m(3, "2026-11-10", 0, p("me", 0, "A", 5, 8, 2)),
            m(2, "2026-11-10", 1, p("me", 0, "B", 1, 2, 6)),
            m(1, "2026-11-10", 0, p("me", 0, "A", 4, 6, 0)),
        ];
        let all = operator_games(&ms, &names, |s| s.to_string());
        let heroes = record_by(&all, |g| g.me.hero.clone().unwrap_or_default());
        assert_eq!(
            heroes,
            vec![("A".to_string(), 2, 0), ("B".to_string(), 0, 1)]
        );
        let t = session_totals(&all);
        assert_eq!((t.kills, t.assists, t.deaths, t.takedowns), (10, 6, 8, 16));
        assert!((t.kda - 2.0).abs() < 1e-9);
        assert_eq!(t.avg_len, Some(600.0));
    }

    #[test]
    fn to_fixed1_rounds_ties_up_like_javascript() {
        assert_eq!(to_fixed1(2.25), "2.3");
        assert_eq!(to_fixed1(0.15), "0.1"); // below the tie in binary
        assert_eq!(to_fixed1(2.0), "2.0");
        assert_eq!(to_fixed1(2.5), "2.5");
        assert_eq!(to_fixed1(3.46), "3.5");
        assert_eq!(to_fixed1(0.0), "0.0");
        assert_eq!(to_fixed1(12.75), "12.8");
        assert_eq!(to_fixed1(0.125), "0.1"); // not a tie at one decimal
    }

    #[test]
    fn kad_and_kill_participation() {
        let me = p("me", 0, "A", 3, 10, 2);
        assert_eq!(kad(&me), (3, 7, 2));
        assert_eq!(kad(&p("x", 0, "A", 5, 3, 1)), (5, 0, 1)); // never negative
        let ps = vec![
            me.clone(),
            p("e1", 1, "B", 0, 0, 8),
            p("e2", 1, "C", 0, 0, 4),
        ];
        assert_eq!(kill_participation(&ps, &me), Some(83));
        assert_eq!(kill_participation(&ps[..1], &me), None);
        let big = p("me", 0, "A", 3, 40, 2);
        assert_eq!(kill_participation(&ps, &big), Some(100));
    }

    #[test]
    fn streak_milestones_fire_only_on_the_exact_lengths() {
        assert_eq!(streak_milestone(0), None);
        assert_eq!(streak_milestone(2), None);
        assert_eq!(streak_milestone(3), Some(3));
        assert_eq!(streak_milestone(-3), Some(3));
        assert_eq!(streak_milestone(5), Some(5));
        assert_eq!(streak_milestone(7), Some(7));
        assert_eq!(streak_milestone(10), Some(10));
        assert_eq!(streak_milestone(-10), Some(10));
        // past the last milestone and between milestones: no flash
        assert_eq!(streak_milestone(4), None);
        assert_eq!(streak_milestone(11), None);
        assert_eq!(
            streak_milestone_caption(5).as_deref(),
            Some("5-game win streak")
        );
        assert_eq!(
            streak_milestone_caption(-7).as_deref(),
            Some("7-game loss streak")
        );
        assert_eq!(streak_milestone_caption(4), None);
    }

    #[test]
    fn perspective_toon_resolves_operator_without_manual_names() {
        let mut ally = p("Ally", 0, "Muradin", 1, 2, 1);
        ally.toon = Some("2-Hero-1-1".into());
        let mut op = p("StandaloneOp", 0, "Jaina", 6, 12, 1);
        op.toon = Some("2-Hero-1-42".into());
        let summary = MatchSummary {
            id: 7,
            map: Some("Sky Temple".into()),
            mode: Some(50071),
            played_at: Some("2026-11-10T20:00:00Z".into()),
            length: Some(900.0),
            winner: Some(0),
            perspective_toon: Some("2-Hero-1-42".into()),
            players: Some(vec![ally, op]),
        };
        let list = [summary.clone()];
        let games = operator_games(&list, &[], |s| s[..10].to_string());
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].me.name.as_deref(), Some("StandaloneOp"));
        assert!(games[0].won);
        assert_eq!(
            pick_operator_for(&summary, None, &[]).and_then(|p| p.name.as_deref()),
            Some("StandaloneOp")
        );
        // Explicit `?me=` override still wins over perspective_toon.
        assert_eq!(
            pick_operator_for(&summary, Some("Ally"), &[]).and_then(|p| p.name.as_deref()),
            Some("Ally")
        );
    }
}
