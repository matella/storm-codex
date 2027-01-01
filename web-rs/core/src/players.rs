//! Players, Player and Synergies pages: wire types and the pure rules (search highlighting, likely alias, sorting).
//! Port of `players.ts` and the logic of `Players.tsx`, `Player.tsx`, `Synergies.tsx`.

use serde_json::Value as J;

use crate::i18n::{self, t_key, Key};
use crate::json::{
    j_bool, j_f64, j_i64, j_opt_bool, j_opt_f64, j_opt_i64, j_opt_str, j_opt_u32, j_str, j_vec,
};

/// A piece of a name, `hit` when it is the part that matched the search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub text: String,
    pub hit: bool,
}

/// `highlightSegments`: `name` cut around the first literal, case-insensitive occurrence of `q`; original case kept,
/// no empty segment. No highlight when lowercasing changes the length (rare special characters): better none than a
/// shifted one.
pub fn highlight_segments(name: &str, q: &str) -> Vec<Segment> {
    let whole = || {
        vec![Segment {
            text: name.to_string(),
            hit: false,
        }]
    };
    let needle: Vec<char> = q.trim().to_lowercase().chars().collect();
    let chars: Vec<char> = name.chars().collect();
    let lower: Vec<char> = name.to_lowercase().chars().collect();
    if needle.is_empty() || lower.len() != chars.len() {
        return whole();
    }
    let Some(at) = lower
        .windows(needle.len())
        .position(|w| w == needle.as_slice())
    else {
        return whole();
    };
    let seg = |a: usize, b: usize, hit: bool| Segment {
        text: chars[a..b].iter().collect(),
        hit,
    };
    let mut out = Vec::new();
    if at > 0 {
        out.push(seg(0, at, false));
    }
    out.push(seg(at, at + needle.len(), true));
    if at + needle.len() < chars.len() {
        out.push(seg(at + needle.len(), chars.len(), false));
    }
    out
}

/// Up to two letters or digits of a name, upper case (`?` when there is none).
pub fn name_initials(n: &str) -> String {
    let s: String = n
        .chars()
        .filter(|c| c.is_alphanumeric())
        .take(2)
        .collect::<String>()
        .to_uppercase();
    if s.is_empty() {
        "?".into()
    } else {
        s
    }
}

/// Rounded win percentage (0 without games).
pub fn pct(w: i64, g: i64) -> i64 {
    if g == 0 {
        0
    } else {
        ((100 * w) as f64 / g as f64).round() as i64
    }
}

/// Colour of a win rate in text (`hot` / `cold` / none), as in `Synergies.tsx` and the hero pool.
pub fn wr_tone(p: i64) -> &'static str {
    crate::aggregates::tone(p)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerHit {
    pub toon: String,
    pub name: Option<String>,
    pub matched_name: String,
    pub matched_old: bool,
    pub games: i64,
    pub wins: i64,
    pub roles: Vec<(String, i64)>,
    pub last_seen: Option<String>,
}

impl PlayerHit {
    #[must_use]
    pub fn from_json(v: &J) -> PlayerHit {
        PlayerHit {
            // i18n-ignore
            toon: j_str(v, "toon"),
            // i18n-ignore
            name: j_opt_str(v, "name"),
            // i18n-ignore
            matched_name: j_str(v, "matched_name"),
            // i18n-ignore
            matched_old: j_bool(v, "matched_old"),
            // i18n-ignore
            games: j_i64(v, "games"),
            // i18n-ignore
            wins: j_i64(v, "wins"),
            roles: v
                // i18n-ignore
                .get("roles")
                .and_then(J::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|pair| {
                            let a = pair.as_array()?;
                            Some((a.first()?.as_str()?.to_owned(), a.get(1)?.as_i64()?))
                        })
                        .collect()
                })
                .unwrap_or_default(),
            // i18n-ignore
            last_seen: j_opt_str(v, "last_seen"),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct PlayerSearch {
    pub hits: Vec<PlayerHit>,
}

impl PlayerSearch {
    #[must_use]
    pub fn from_json(v: &J) -> PlayerSearch {
        PlayerSearch {
            // i18n-ignore
            hits: j_vec(v, "hits", PlayerHit::from_json),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerHero {
    pub hero: String,
    pub games: i64,
    pub wins: i64,
    pub avg_kills: Option<f64>,
    pub avg_deaths: Option<f64>,
    pub avg_takedowns: Option<f64>,
}

impl PlayerHero {
    fn from_json(v: &J) -> PlayerHero {
        PlayerHero {
            // i18n-ignore
            hero: j_str(v, "hero"),
            // i18n-ignore
            games: j_i64(v, "games"),
            // i18n-ignore
            wins: j_i64(v, "wins"),
            // i18n-ignore
            avg_kills: j_opt_f64(v, "avg_kills"),
            // i18n-ignore
            avg_deaths: j_opt_f64(v, "avg_deaths"),
            // i18n-ignore
            avg_takedowns: j_opt_f64(v, "avg_takedowns"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerGame {
    pub match_id: i64,
    pub hero: Option<String>,
    pub map: Option<String>,
    pub mode: Option<i64>,
    pub win: Option<bool>,
    pub kills: Option<u32>,
    pub deaths: Option<u32>,
    pub takedowns: Option<u32>,
    pub apm: Option<f64>,
    pub played_at: Option<String>,
    pub award: Option<String>,
}

impl PlayerGame {
    fn from_json(v: &J) -> PlayerGame {
        PlayerGame {
            // i18n-ignore
            match_id: j_i64(v, "match_id"),
            // i18n-ignore
            hero: j_opt_str(v, "hero"),
            // i18n-ignore
            map: j_opt_str(v, "map"),
            // i18n-ignore
            mode: j_opt_i64(v, "mode"),
            // i18n-ignore
            win: j_opt_bool(v, "win"),
            // i18n-ignore
            kills: j_opt_u32(v, "kills"),
            // i18n-ignore
            deaths: j_opt_u32(v, "deaths"),
            // i18n-ignore
            takedowns: j_opt_u32(v, "takedowns"),
            // i18n-ignore
            apm: j_opt_f64(v, "apm"),
            // i18n-ignore
            played_at: j_opt_str(v, "played_at"),
            // i18n-ignore
            award: j_opt_str(v, "award"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerSummary {
    pub toon: String,
    pub name: Option<String>,
    pub names: Vec<String>,
    pub matches: i64,
    pub wins: i64,
    pub avg_kills: Option<f64>,
    pub avg_deaths: Option<f64>,
    pub avg_takedowns: Option<f64>,
    pub avg_apm: Option<f64>,
    pub apm_games: i64,
    pub heroes: Vec<PlayerHero>,
    pub recent: Vec<PlayerGame>,
}

impl PlayerSummary {
    #[must_use]
    pub fn from_json(v: &J) -> PlayerSummary {
        PlayerSummary {
            // i18n-ignore
            toon: j_str(v, "toon"),
            // i18n-ignore
            name: j_opt_str(v, "name"),
            names: v
                // i18n-ignore
                .get("names")
                .and_then(J::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(J::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            // i18n-ignore
            matches: j_i64(v, "matches"),
            // i18n-ignore
            wins: j_i64(v, "wins"),
            // i18n-ignore
            avg_kills: j_opt_f64(v, "avg_kills"),
            // i18n-ignore
            avg_deaths: j_opt_f64(v, "avg_deaths"),
            // i18n-ignore
            avg_takedowns: j_opt_f64(v, "avg_takedowns"),
            // i18n-ignore
            avg_apm: j_opt_f64(v, "avg_apm"),
            // i18n-ignore
            apm_games: j_i64(v, "apm_games"),
            // i18n-ignore
            heroes: j_vec(v, "heroes", PlayerHero::from_json),
            // i18n-ignore
            recent: j_vec(v, "recent", PlayerGame::from_json),
        }
    }
}

/// JS number to text (`5` not `5.0`), a dash for a missing value.
pub fn num_or_dash(v: Option<f64>) -> String {
    v.map_or("—".into(), |n| n.to_string())
}

/// Empty text for a missing number (JSX prints nothing for `null`).
pub fn num_or_blank(v: Option<f64>) -> String {
    v.map(|n| n.to_string()).unwrap_or_default()
}

/// `((takedowns ?? 0) / Math.max(1, deaths ?? 0)).toFixed(1)` of the player header.
pub fn kda_ratio(takedowns: Option<f64>, deaths: Option<f64>) -> String {
    crate::session::to_fixed1(takedowns.unwrap_or(0.0) / deaths.unwrap_or(0.0).max(1.0))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LinkedName {
    pub toon: String,
    pub name: Option<String>,
}

impl LinkedName {
    fn from_json(v: &J) -> LinkedName {
        LinkedName {
            // i18n-ignore
            toon: j_str(v, "toon"),
            // i18n-ignore
            name: j_opt_str(v, "name"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reason {
    pub kind: String,
    pub text: String,
}

impl Reason {
    fn from_json(v: &J) -> Reason {
        Reason {
            // i18n-ignore
            kind: j_str(v, "kind"),
            // i18n-ignore
            text: j_str(v, "text"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Suggestion {
    pub toon: String,
    pub name: Option<String>,
    pub level: String,
    pub score: f64,
    pub reasons: Vec<Reason>,
}

impl Suggestion {
    fn from_json(v: &J) -> Suggestion {
        Suggestion {
            // i18n-ignore
            toon: j_str(v, "toon"),
            // i18n-ignore
            name: j_opt_str(v, "name"),
            // i18n-ignore
            level: j_str(v, "level"),
            // i18n-ignore
            score: j_f64(v, "score"),
            // i18n-ignore
            reasons: j_vec(v, "reasons", Reason::from_json),
        }
    }
}

/// A name (or hotkey profile) seen over a period.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NameSpan {
    pub name: String,
    pub first_seen: Option<String>,
    pub last_seen: Option<String>,
    pub games: i64,
}

impl NameSpan {
    fn from_json(v: &J) -> NameSpan {
        NameSpan {
            // i18n-ignore
            name: j_str(v, "name"),
            // i18n-ignore
            first_seen: j_opt_str(v, "first_seen"),
            // i18n-ignore
            last_seen: j_opt_str(v, "last_seen"),
            // i18n-ignore
            games: j_i64(v, "games"),
        }
    }
}

/// What the player page needs of `GET /api/players/:toon/identity`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Identity {
    pub names: Vec<NameSpan>,
    pub profiles: Vec<NameSpan>,
    pub confirmed: Vec<LinkedName>,
    pub suggestions: Vec<Suggestion>,
}

impl Identity {
    #[must_use]
    pub fn from_json(v: &J) -> Identity {
        Identity {
            // i18n-ignore
            names: j_vec(v, "names", NameSpan::from_json),
            // i18n-ignore
            profiles: j_vec(v, "profiles", NameSpan::from_json),
            // i18n-ignore
            confirmed: j_vec(v, "confirmed", LinkedName::from_json),
            // i18n-ignore
            suggestions: j_vec(v, "suggestions", Suggestion::from_json),
        }
    }
}

/// `recentNames`: the `n` most recent names and how many are left out.
pub fn recent_names(h: &[NameSpan], n: usize) -> (Vec<NameSpan>, usize) {
    (
        h.iter().take(n).cloned().collect(),
        h.len().saturating_sub(n),
    )
}

const MONTHS: [Key; 12] = [
    t_key("month.jan"),
    t_key("month.feb"),
    t_key("month.mar"),
    t_key("month.apr"),
    t_key("month.may"),
    t_key("month.jun"),
    t_key("month.jul"),
    t_key("month.aug"),
    t_key("month.sep"),
    t_key("month.oct"),
    t_key("month.nov"),
    t_key("month.dec"),
];

fn year_month(iso: &str) -> Option<(i32, usize)> {
    let y = iso.get(0..4)?.parse::<i32>().ok()?;
    let m = iso.get(5..7)?.parse::<usize>().ok()?;
    (1..=12).contains(&m).then_some((y, m - 1))
}

/// `seenRange`: `Jan 2025`, `Jan–Aug 2025`, `Nov 2024–Aug 2025` or `date unknown` (months in UTC).
pub fn seen_range(s: &NameSpan) -> String {
    let (Some(first), Some(last)) = (s.first_seen.as_deref(), s.last_seen.as_deref()) else {
        return i18n::t("player.date_unknown");
    };
    let (Some((ya, ma)), Some((yb, mb))) = (year_month(first), year_month(last)) else {
        return i18n::t("player.date_unknown");
    };
    let mon_a = i18n::tk(MONTHS[ma]);
    if ya == yb && ma == mb {
        format!("{mon_a} {ya}")
    } else if ya == yb {
        let mon_b = i18n::tk(MONTHS[mb]);
        // i18n-ignore
        format!("{mon_a}–{mon_b} {ya}")
    } else {
        let mon_b = i18n::tk(MONTHS[mb]);
        // i18n-ignore
        format!("{mon_a} {ya}–{mon_b} {yb}")
    }
}

/// `likelyAlias`: a confirmed link first, else the first high-confidence suggestion; never a low one.
pub fn likely_alias(i: &Identity) -> Option<LinkedName> {
    if let Some(c) = i.confirmed.first() {
        return Some(c.clone());
    }
    i.suggestions
        .iter()
        // i18n-ignore
        .find(|s| s.level == "high")
        .map(|s| LinkedName {
            toon: s.toon.clone(),
            name: s.name.clone(),
        })
}

#[derive(Clone, Debug, Default)]
pub struct ChatTiming {
    pub early: f64,
    pub mid: f64,
    pub late: f64,
}

impl ChatTiming {
    fn from_json(v: &J) -> ChatTiming {
        ChatTiming {
            // i18n-ignore
            early: j_f64(v, "early"),
            // i18n-ignore
            mid: j_f64(v, "mid"),
            // i18n-ignore
            late: j_f64(v, "late"),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct TopWord {
    pub word: String,
    pub count: i64,
}

impl TopWord {
    fn from_json(v: &J) -> TopWord {
        TopWord {
            // i18n-ignore
            word: j_str(v, "word"),
            // i18n-ignore
            count: j_i64(v, "count"),
        }
    }
}

/// Chat habits of an account: measures only, never the text.
#[derive(Clone, Debug, Default)]
pub struct ChatHabits {
    pub games: i64,
    pub messages: i64,
    pub per_game: f64,
    pub all_share: f64,
    pub team_share: f64,
    pub timing: ChatTiming,
    pub top_words: Vec<TopWord>,
    pub enough: bool,
}

impl ChatHabits {
    #[must_use]
    pub fn from_json(v: &J) -> ChatHabits {
        ChatHabits {
            // i18n-ignore
            games: j_i64(v, "games"),
            // i18n-ignore
            messages: j_i64(v, "messages"),
            // i18n-ignore
            per_game: j_f64(v, "per_game"),
            // i18n-ignore
            all_share: j_f64(v, "all_share"),
            // i18n-ignore
            team_share: j_f64(v, "team_share"),
            timing: v
                // i18n-ignore
                .get("timing")
                .map(ChatTiming::from_json)
                .unwrap_or_default(),
            // i18n-ignore
            top_words: j_vec(v, "top_words", TopWord::from_json),
            // i18n-ignore
            enough: j_bool(v, "enough"),
        }
    }
}

/// `Math.round(x * 100) + "%"`.
pub fn pct_share(x: f64) -> String {
    format!("{}%", (x * 100.0).round() as i64)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Teammate {
    pub name: String,
    pub games: i64,
    pub wins: i64,
}

impl Teammate {
    fn from_json(v: &J) -> Teammate {
        Teammate {
            // i18n-ignore
            name: j_str(v, "name"),
            // i18n-ignore
            games: j_i64(v, "games"),
            // i18n-ignore
            wins: j_i64(v, "wins"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Enemy {
    pub hero: String,
    pub games: i64,
    pub wins: i64,
}

impl Enemy {
    fn from_json(v: &J) -> Enemy {
        Enemy {
            // i18n-ignore
            hero: j_str(v, "hero"),
            // i18n-ignore
            games: j_i64(v, "games"),
            // i18n-ignore
            wins: j_i64(v, "wins"),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Synergies {
    pub teammates: Vec<Teammate>,
    pub enemies: Vec<Enemy>,
}

impl Synergies {
    #[must_use]
    pub fn from_json(v: &J) -> Synergies {
        Synergies {
            // i18n-ignore
            teammates: j_vec(v, "teammates", Teammate::from_json),
            // i18n-ignore
            enemies: j_vec(v, "enemies", Enemy::from_json),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SynergySort {
    WinRate,
    Games,
}

/// Order of a `(games, wins)` list: best win rate first (ties by volume), or most games first. Stable.
pub fn sort_synergies<T: Clone>(
    rows: &[T],
    by: SynergySort,
    stat: impl Fn(&T) -> (i64, i64),
) -> Vec<T> {
    let wr = |r: &T| {
        let (g, w) = stat(r);
        if g == 0 {
            0.0
        } else {
            w as f64 / g as f64
        }
    };
    let mut out = rows.to_vec();
    match by {
        SynergySort::WinRate => out.sort_by(|a, b| {
            wr(b)
                .total_cmp(&wr(a))
                .then_with(|| stat(b).0.cmp(&stat(a).0))
        }),
        SynergySort::Games => out.sort_by_key(|r| std::cmp::Reverse(stat(r).0)),
    }
    out
}

/// Filter parameters for `GET /api/players/{toon}/deep` and `GET /api/players/{toon}/talents`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerDeepFilter {
    pub mode: Option<i64>,
    pub map: String,
    pub from: String,
    pub to: String,
    pub hero: String,
}

impl PlayerDeepFilter {
    pub fn is_active(&self) -> bool {
        self.mode.is_some()
            || !self.map.is_empty()
            || !self.from.is_empty()
            || !self.to.is_empty()
            || !self.hero.is_empty()
    }

    pub fn query_string(&self) -> String {
        use crate::aggregates::form_encode;
        let mut parts: Vec<String> = Vec::new();
        if let Some(m) = self.mode {
            // i18n-ignore
            parts.push(format!("mode={m}"));
        }
        if !self.map.is_empty() {
            // i18n-ignore
            parts.push(format!("map={}", form_encode(&self.map)));
        }
        if !self.from.is_empty() {
            // i18n-ignore
            parts.push(format!("from={}", form_encode(&self.from)));
        }
        if !self.to.is_empty() {
            // i18n-ignore
            parts.push(format!("to={}", form_encode(&self.to)));
        }
        if !self.hero.is_empty() {
            // i18n-ignore
            parts.push(format!("hero={}", form_encode(&self.hero)));
        }
        parts.join("&")
    }
}

/// Compact formatter for large damage/healing/XP averages (`12345.0` → `"12.3k"`, `450.0` → `"450"`).
pub fn fmt_k_or_num(v: f64) -> String {
    if !v.is_finite() || v <= 0.0 {
        return "0".into();
    }
    if v >= 1000.0 {
        // i18n-ignore
        format!("{:.1}k", v / 1000.0)
    } else {
        format!("{}", v.round() as i64)
    }
}

/// Label key for a party/stack size (`1`..=`5`).
pub fn party_size_label(size: i64) -> String {
    match size {
        1 => i18n::t("party.solo"),
        2 => i18n::t("party.duo"),
        3 => i18n::t("party.trio"),
        4 => i18n::t("party.quad"),
        5 => i18n::t("party.five"),
        n => {
            let n_s = n.to_string();
            i18n::t_args("party.stack", &[("size", &n_s)])
        }
    }
}

/// Party/stack size breakdown row shared by `/api/players/{toon}/deep` and `/api/party-stats`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartySizeStat {
    pub party_size: i64,
    pub games: i64,
    pub wins: i64,
    pub win_rate: f64,
}

impl PartySizeStat {
    #[must_use]
    pub fn from_json(v: &J) -> PartySizeStat {
        // i18n-ignore
        let games = j_i64(v, "games");
        // i18n-ignore
        let wins = j_i64(v, "wins");
        // i18n-ignore
        let win_rate = j_opt_f64(v, "win_rate").unwrap_or_else(|| {
            if games > 0 {
                (wins as f64 * 1000.0 / games as f64).round() / 10.0
            } else {
                0.0
            }
        });
        PartySizeStat {
            // i18n-ignore
            party_size: j_i64(v, "party_size"),
            games,
            wins,
            win_rate,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerDeepSummary {
    pub games: i64,
    pub wins: i64,
    pub kills: f64,
    pub deaths: f64,
    pub assists: f64,
    pub avg_hero_dmg: f64,
    pub avg_siege_dmg: f64,
    pub avg_healing: f64,
    pub avg_xp: f64,
    pub avg_apm: Option<f64>,
    pub mvp_count: i64,
    pub mvp_rate: f64,
}

impl PlayerDeepSummary {
    fn from_json(v: &J) -> PlayerDeepSummary {
        PlayerDeepSummary {
            // i18n-ignore
            games: j_i64(v, "games"),
            // i18n-ignore
            wins: j_i64(v, "wins"),
            // i18n-ignore
            kills: j_f64(v, "kills"),
            // i18n-ignore
            deaths: j_f64(v, "deaths"),
            // i18n-ignore
            assists: j_f64(v, "assists"),
            // i18n-ignore
            avg_hero_dmg: j_f64(v, "avg_hero_dmg"),
            // i18n-ignore
            avg_siege_dmg: j_f64(v, "avg_siege_dmg"),
            // i18n-ignore
            avg_healing: j_f64(v, "avg_healing"),
            // i18n-ignore
            avg_xp: j_f64(v, "avg_xp"),
            // i18n-ignore
            avg_apm: j_opt_f64(v, "avg_apm"),
            // i18n-ignore
            mvp_count: j_i64(v, "mvp_count"),
            // i18n-ignore
            mvp_rate: j_f64(v, "mvp_rate"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerDeepRole {
    pub role: String,
    pub games: i64,
    pub wins: i64,
    pub kills: f64,
    pub deaths: f64,
    pub assists: f64,
    pub avg_hero_dmg: f64,
    pub avg_healing: f64,
    pub avg_xp: f64,
}

impl PlayerDeepRole {
    fn from_json(v: &J) -> PlayerDeepRole {
        PlayerDeepRole {
            // i18n-ignore
            role: j_str(v, "role"),
            // i18n-ignore
            games: j_i64(v, "games"),
            // i18n-ignore
            wins: j_i64(v, "wins"),
            // i18n-ignore
            kills: j_f64(v, "kills"),
            // i18n-ignore
            deaths: j_f64(v, "deaths"),
            // i18n-ignore
            assists: j_f64(v, "assists"),
            // i18n-ignore
            avg_hero_dmg: j_f64(v, "avg_hero_dmg"),
            // i18n-ignore
            avg_healing: j_f64(v, "avg_healing"),
            // i18n-ignore
            avg_xp: j_f64(v, "avg_xp"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerDeepMap {
    pub map: String,
    pub games: i64,
    pub wins: i64,
    pub kills: f64,
    pub deaths: f64,
    pub assists: f64,
    pub avg_length: Option<f64>,
}

impl PlayerDeepMap {
    fn from_json(v: &J) -> PlayerDeepMap {
        PlayerDeepMap {
            // i18n-ignore
            map: j_str(v, "map"),
            // i18n-ignore
            games: j_i64(v, "games"),
            // i18n-ignore
            wins: j_i64(v, "wins"),
            // i18n-ignore
            kills: j_f64(v, "kills"),
            // i18n-ignore
            deaths: j_f64(v, "deaths"),
            // i18n-ignore
            assists: j_f64(v, "assists"),
            // i18n-ignore
            avg_length: j_opt_f64(v, "avg_length"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerDeepPeer {
    pub toon: String,
    pub name: Option<String>,
    pub games: i64,
    pub wins: i64,
    pub last_seen: Option<String>,
}

impl PlayerDeepPeer {
    fn from_json(v: &J) -> PlayerDeepPeer {
        PlayerDeepPeer {
            // i18n-ignore
            toon: j_str(v, "toon"),
            // i18n-ignore
            name: j_opt_str(v, "name"),
            // i18n-ignore
            games: j_i64(v, "games"),
            // i18n-ignore
            wins: j_i64(v, "wins"),
            // i18n-ignore
            last_seen: j_opt_str(v, "last_seen"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerDeepAward {
    pub award: String,
    pub count: i64,
    pub rate: f64,
}

impl PlayerDeepAward {
    fn from_json(v: &J) -> PlayerDeepAward {
        PlayerDeepAward {
            // i18n-ignore
            award: j_str(v, "award"),
            // i18n-ignore
            count: j_i64(v, "count"),
            // i18n-ignore
            rate: j_f64(v, "rate"),
        }
    }
}

/// Deep analytics payload from `GET /api/players/{toon}/deep`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerDeep {
    pub summary: PlayerDeepSummary,
    pub roles: Vec<PlayerDeepRole>,
    pub maps: Vec<PlayerDeepMap>,
    pub friends: Vec<PlayerDeepPeer>,
    pub foes: Vec<PlayerDeepPeer>,
    pub awards: Vec<PlayerDeepAward>,
    pub party_sizes: Vec<PartySizeStat>,
}

impl PlayerDeep {
    #[must_use]
    pub fn from_json(v: &J) -> PlayerDeep {
        PlayerDeep {
            summary: v
                // i18n-ignore
                .get("summary")
                .map(PlayerDeepSummary::from_json)
                .unwrap_or_default(),
            // i18n-ignore
            roles: j_vec(v, "roles", PlayerDeepRole::from_json),
            // i18n-ignore
            maps: j_vec(v, "maps", PlayerDeepMap::from_json),
            // i18n-ignore
            friends: j_vec(v, "friends", PlayerDeepPeer::from_json),
            // i18n-ignore
            foes: j_vec(v, "foes", PlayerDeepPeer::from_json),
            // i18n-ignore
            awards: j_vec(v, "awards", PlayerDeepAward::from_json),
            // i18n-ignore
            party_sizes: j_vec(v, "party_sizes", PartySizeStat::from_json),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerTalentRow {
    pub tree_id: String,
    pub name: String,
    pub icon: Option<String>,
    pub picks: i64,
    pub wins: i64,
    pub pick_rate: f64,
    pub win_rate: f64,
}

impl PlayerTalentRow {
    fn from_json(v: &J) -> PlayerTalentRow {
        PlayerTalentRow {
            // i18n-ignore
            tree_id: j_str(v, "tree_id"),
            // i18n-ignore
            name: j_str(v, "name"),
            // i18n-ignore
            icon: j_opt_str(v, "icon"),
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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerTalentTier {
    pub tier: i64,
    pub total_picks: i64,
    pub talents: Vec<PlayerTalentRow>,
}

impl PlayerTalentTier {
    fn from_json(v: &J) -> PlayerTalentTier {
        PlayerTalentTier {
            // i18n-ignore
            tier: j_i64(v, "tier"),
            // i18n-ignore
            total_picks: j_i64(v, "total_picks"),
            // i18n-ignore
            talents: j_vec(v, "talents", PlayerTalentRow::from_json),
        }
    }
}

/// Per-tier talent breakdown from `GET /api/players/{toon}/talents`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerTalents {
    pub toon: String,
    pub hero: Option<String>,
    pub games: i64,
    pub wins: i64,
    pub tiers: Vec<PlayerTalentTier>,
}

impl PlayerTalents {
    #[must_use]
    pub fn from_json(v: &J) -> PlayerTalents {
        PlayerTalents {
            // i18n-ignore
            toon: j_str(v, "toon"),
            // i18n-ignore
            hero: j_opt_str(v, "hero"),
            // i18n-ignore
            games: j_i64(v, "games"),
            // i18n-ignore
            wins: j_i64(v, "wins"),
            // i18n-ignore
            tiers: j_vec(v, "tiers", PlayerTalentTier::from_json),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(t: &str, hit: bool) -> Segment {
        Segment {
            text: t.into(),
            hit,
        }
    }

    #[test]
    fn the_search_hit_is_cut_out_with_its_original_case() {
        assert_eq!(
            highlight_segments("BadSté", "ADs"),
            [seg("B", false), seg("adS", true), seg("té", false)]
        );
        assert_eq!(
            highlight_segments("matella", "mat"),
            [seg("mat", true), seg("ella", false)]
        );
        assert_eq!(
            highlight_segments("matella", "ella"),
            [seg("mat", false), seg("ella", true)]
        );
        assert_eq!(
            highlight_segments("matella", "zzz"),
            [seg("matella", false)]
        );
        assert_eq!(highlight_segments("matella", "  "), [seg("matella", false)]);
        // lowercasing changes the length: no highlight rather than a shifted one
        assert_eq!(highlight_segments("İx", "x"), [seg("İx", false)]);
    }

    #[test]
    fn initials_and_percentages() {
        assert_eq!(name_initials("[ABC] zoé"), "AB");
        assert_eq!(name_initials("--"), "?");
        assert_eq!(pct(1, 3), 33);
        assert_eq!(pct(0, 0), 0);
        assert_eq!(pct_share(0.456), "46%");
        assert_eq!(kda_ratio(Some(10.0), Some(2.0)), "5.0");
        assert_eq!(kda_ratio(None, None), "0.0");
        assert_eq!(kda_ratio(Some(3.0), Some(0.0)), "3.0");
        assert_eq!(num_or_dash(Some(5.0)), "5");
        assert_eq!(num_or_dash(Some(5.25)), "5.25");
        assert_eq!(num_or_dash(None), "—");
        assert_eq!(num_or_blank(None), "");
    }

    #[test]
    fn the_alias_is_a_confirmed_link_or_a_high_suggestion() {
        let sug = |t: &str, l: &str| Suggestion {
            toon: t.into(),
            name: Some(t.into()),
            level: l.into(),
            ..Default::default()
        };
        let mut i = Identity {
            suggestions: vec![sug("low", "low")],
            ..Default::default()
        };
        assert_eq!(likely_alias(&i), None);
        i.suggestions.push(sug("high", "high"));
        assert_eq!(likely_alias(&i).map(|a| a.toon), Some("high".into()));
        i.confirmed.push(LinkedName {
            toon: "conf".into(),
            name: None,
        });
        assert_eq!(likely_alias(&i).map(|a| a.toon), Some("conf".into()));
    }

    #[test]
    fn seen_ranges_collapse_to_the_shortest_form() {
        let span = |a: Option<&str>, b: Option<&str>| NameSpan {
            first_seen: a.map(str::to_string),
            last_seen: b.map(str::to_string),
            ..Default::default()
        };
        let d = |a, b| seen_range(&span(Some(a), Some(b)));
        assert_eq!(
            d("2025-01-03T10:00:00Z", "2025-01-28T10:00:00Z"),
            "Jan 2025"
        );
        assert_eq!(
            d("2025-01-03T10:00:00Z", "2025-08-01T10:00:00Z"),
            "Jan–Aug 2025"
        );
        assert_eq!(
            d("2024-11-03T10:00:00Z", "2025-08-01T10:00:00Z"),
            "Nov 2024–Aug 2025"
        );
        assert_eq!(seen_range(&span(None, Some("2025-01-01"))), "date unknown");
    }

    #[test]
    fn recent_names_keep_the_first_n_and_count_the_rest() {
        let names: Vec<NameSpan> = (0..5)
            .map(|i| NameSpan {
                name: i.to_string(),
                ..Default::default()
            })
            .collect();
        let (shown, hidden) = recent_names(&names, 3);
        assert_eq!((shown.len(), hidden), (3, 2));
        assert_eq!(recent_names(&names[..2], 3).1, 0);
    }

    #[test]
    fn synergies_sort_by_rate_then_volume_or_by_volume() {
        let rows = vec![
            Teammate {
                name: "a".into(),
                games: 10,
                wins: 5,
            },
            Teammate {
                name: "b".into(),
                games: 4,
                wins: 3,
            },
            Teammate {
                name: "c".into(),
                games: 8,
                wins: 4,
            },
            Teammate {
                name: "d".into(),
                games: 12,
                wins: 3,
            },
        ];
        let stat = |t: &Teammate| (t.games, t.wins);
        let names = |v: Vec<Teammate>| v.into_iter().map(|t| t.name).collect::<Vec<_>>();
        assert_eq!(
            names(sort_synergies(&rows, SynergySort::WinRate, stat)),
            ["b", "a", "c", "d"]
        );
        assert_eq!(
            names(sort_synergies(&rows, SynergySort::Games, stat)),
            ["d", "a", "c", "b"]
        );
    }

    #[test]
    fn player_wire_types_parse_from_json() {
        let search = PlayerSearch::from_json(&serde_json::json!({
            "hits": [{
                "toon": "2-Hero-1-1",
                "name": "Mat",
                "matched_name": "Mat",
                "matched_old": false,
                "games": 10,
                "wins": 6,
                "roles": [["Tank", 5], ["Healer", 2]],
                "last_seen": "2026-04-01T00:00:00Z"
            }]
        }));
        assert_eq!(search.hits.len(), 1);
        assert_eq!(
            search.hits[0].roles,
            vec![("Tank".to_string(), 5), ("Healer".to_string(), 2)]
        );

        let sum = PlayerSummary::from_json(&serde_json::json!({
            "toon": "2-Hero-1-1",
            "name": "Mat",
            "names": ["Mat"],
            "matches": 1,
            "wins": 1,
            "recent": [{ "match_id": 42, "hero": "Valla", "win": true, "kills": 7 }]
        }));
        assert_eq!(sum.recent[0].match_id, 42);
        assert_eq!(sum.recent[0].kills, Some(7));

        let syn = Synergies::from_json(&serde_json::json!({
            "teammates": [{ "name": "Ally", "games": 4, "wins": 3 }],
            "enemies": [{ "hero": "Diablo", "games": 5, "wins": 1 }]
        }));
        assert_eq!(syn.teammates[0].name, "Ally");
        assert_eq!(syn.enemies[0].hero, "Diablo");
    }

    #[test]
    fn player_deep_and_talents_parse_from_json() {
        let f = PlayerDeepFilter {
            mode: Some(50091),
            map: "Cursed Hollow".into(),
            from: "2026-01-01".into(),
            to: "".into(),
            hero: "Valla".into(),
        };
        assert!(f.is_active());
        assert_eq!(
            f.query_string(),
            "mode=50091&map=Cursed+Hollow&from=2026-01-01&hero=Valla"
        );
        assert_eq!(fmt_k_or_num(12345.0), "12.3k");
        assert_eq!(fmt_k_or_num(420.0), "420");
        assert_eq!(fmt_k_or_num(0.0), "0");

        let deep = PlayerDeep::from_json(&serde_json::json!({
            "summary": {
                "games": 10, "wins": 6, "kills": 3.5, "deaths": 2.0, "assists": 7.5,
                "avg_hero_dmg": 55000.0, "avg_siege_dmg": 40000.0, "avg_healing": 0.0,
                "avg_xp": 12000.0, "avg_apm": 110.0, "mvp_count": 2, "mvp_rate": 20.0
            },
            "roles": [{ "role": "Ranged Assassin", "games": 6, "wins": 4, "kills": 4.0, "deaths": 2.0, "assists": 8.0, "avg_hero_dmg": 62000.0, "avg_healing": 0.0, "avg_xp": 13000.0 }],
            "maps": [{ "map": "Sky Temple", "games": 5, "wins": 3, "kills": 3.0, "deaths": 2.0, "assists": 7.0, "avg_length": 1100.0 }],
            "friends": [{ "toon": "2-Hero-1-2", "name": "Buddy", "games": 4, "wins": 3, "last_seen": "2026-04-01T00:00:00Z" }],
            "foes": [{ "toon": "2-Hero-1-3", "name": "Rival", "games": 3, "wins": 1, "last_seen": "2026-04-02T00:00:00Z" }],
            "awards": [{ "award": "EndOfMatchAwardMVPBoolean", "count": 2, "rate": 20.0 }],
            "party_sizes": [{ "party_size": 2, "games": 4, "wins": 3 }]
        }));
        assert_eq!(deep.summary.games, 10);
        assert_eq!(deep.summary.mvp_count, 2);
        assert_eq!(deep.roles[0].role, "Ranged Assassin");
        assert_eq!(deep.maps[0].map, "Sky Temple");
        assert_eq!(deep.friends[0].toon, "2-Hero-1-2");
        assert_eq!(deep.foes[0].wins, 1);
        assert_eq!(deep.awards[0].count, 2);
        assert_eq!(deep.party_sizes[0].win_rate, 75.0);

        let pt = PlayerTalents::from_json(&serde_json::json!({
            "toon": "2-Hero-1-1",
            "hero": "Valla",
            "games": 8,
            "wins": 5,
            "tiers": [{
                "tier": 1,
                "total_picks": 8,
                "talents": [{
                    "tree_id": "DemonHunterCreedOfTheHunter",
                    "name": "Creed of the Hunter",
                    "icon": null,
                    "picks": 6,
                    "wins": 4,
                    "pick_rate": 75.0,
                    "win_rate": 66.7
                }]
            }]
        }));
        assert_eq!(pt.hero.as_deref(), Some("Valla"));
        assert_eq!(pt.tiers[0].talents[0].picks, 6);
    }
}
