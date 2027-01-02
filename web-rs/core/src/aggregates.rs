//! Aggregate pages (Heroes, Maps, Leagues, Patch Notes): the filter shared by the aggregates, the row types and the
//! pure rules of those pages. Port of the logic in `api.ts` (`aggParams`, `aggToSearch`, `searchToAgg`) and of
//! `Heroes.tsx`, `Maps.tsx`, `Leagues.tsx`, `Patches.tsx`.

use crate::{
    heroes::Dim,
    i18n::{self, t_key, Key},
    json::{j_bool, j_i64, j_opt_str, j_str},
    route::query_value,
};
use serde::Deserialize;
use serde_json::Value as J;

/// Filter of the aggregates (`AggFilter`): mode, own games only, account, local dates `YYYY-MM-DD`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AggFilter {
    pub mode: Option<i64>,
    pub mine: bool,
    pub account: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
}

impl AggFilter {
    /// Anything set: the "reset" pill shows.
    pub fn is_active(&self) -> bool {
        self.mode.is_some()
            || self.mine
            || self.account.is_some()
            || self.from.is_some()
            || self.to.is_some()
    }
}

/// `encodeURIComponent`-like escaping of a query value the way `URLSearchParams.toString` does it
/// (`application/x-www-form-urlencoded`: space as `+`, everything but `A-Za-z0-9*-._` as `%XX`).
pub fn form_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Query string of an aggregate request. `from_iso` / `to_iso` are the local-midnight dates already converted to ISO
/// by the browser (`to` made inclusive: the server bound is exclusive, so the caller gives the next day).
pub fn agg_query(f: &AggFilter, from_iso: Option<&str>, to_iso: Option<&str>) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(m) = f.mode {
        // i18n-ignore
        parts.push(format!("mode={m}"));
    }
    if f.mine {
        // i18n-ignore
        parts.push("mine=true".into());
    }
    if let Some(a) = f.account.as_deref().filter(|a| !a.is_empty()) {
        // i18n-ignore
        parts.push(format!("account={}", form_encode(a)));
    }
    if let Some(d) = from_iso {
        // i18n-ignore
        parts.push(format!("from={}", form_encode(d)));
    }
    if let Some(d) = to_iso {
        // i18n-ignore
        parts.push(format!("to={}", form_encode(d)));
    }
    parts.join("&")
}

/// Filter as raw URL parameters (dates `YYYY-MM-DD`), to carry the scope from a list to a detail page.
pub fn agg_to_search(f: &AggFilter) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(m) = f.mode {
        // i18n-ignore
        parts.push(format!("mode={m}"));
    }
    if f.mine {
        // i18n-ignore
        parts.push("mine=1".into());
    }
    if let Some(a) = f.account.as_deref().filter(|a| !a.is_empty()) {
        // i18n-ignore
        parts.push(format!("account={}", form_encode(a)));
    }
    if let Some(d) = f.from.as_deref().filter(|d| !d.is_empty()) {
        // i18n-ignore
        parts.push(format!("from={}", form_encode(d)));
    }
    if let Some(d) = f.to.as_deref().filter(|d| !d.is_empty()) {
        // i18n-ignore
        parts.push(format!("to={}", form_encode(d)));
    }
    parts.join("&")
}

/// Inverse of `agg_to_search`.
pub fn search_to_agg(search: &str) -> AggFilter {
    let non_empty = |k: &str| query_value(search, k).filter(|v| !v.is_empty());
    AggFilter {
        // i18n-ignore
        mode: non_empty("mode").and_then(|m| m.parse::<f64>().ok().map(|n| n as i64)),
        mine: query_value(search, "mine").as_deref() == Some("1"),
        // i18n-ignore
        account: non_empty("account"),
        // i18n-ignore
        from: non_empty("from"),
        // i18n-ignore
        to: non_empty("to"),
    }
}

/// Mode pills of the filter bar: label key, mode code (`None` = all).
pub const MODES: [(Key, Option<i64>); 6] = [
    (t_key("mode.all"), None),
    (t_key("mode.storm_league"), Some(50091)),
    (t_key("mode.aram"), Some(50101)),
    (t_key("mode.custom"), Some(-1)),
    (t_key("mode.hero_league"), Some(50061)),
    (t_key("mode.qm_short"), Some(50001)),
];

/// Colour class of a win rate: hot from 55 %, cold under 45 %.
pub fn tone(p: i64) -> &'static str {
    if p >= 55 {
        // i18n-ignore
        "hot"
    } else if p < 45 {
        // i18n-ignore
        "cold"
    } else {
        ""
    }
}

/// Class of the thin bar under a rate.
pub fn bar_class(tone: &str) -> &'static str {
    match tone {
        // i18n-ignore
        "hot" => "ds-bar win",
        // i18n-ignore
        "cold" => "ds-bar loss",
        // i18n-ignore
        _ => "ds-bar ",
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeroStat {
    pub hero: String,
    pub games: i64,
    pub wins: i64,
}

impl HeroStat {
    #[must_use]
    pub fn from_json(v: &J) -> HeroStat {
        HeroStat {
            // i18n-ignore
            hero: j_str(v, "hero"),
            // i18n-ignore
            games: j_i64(v, "games"),
            // i18n-ignore
            wins: j_i64(v, "wins"),
        }
    }

    #[must_use]
    pub fn list_from_json(v: &J) -> Vec<HeroStat> {
        v.as_array()
            .map(|arr| arr.iter().map(HeroStat::from_json).collect())
            .unwrap_or_default()
    }
}

/// Win rate of a hero tile (`Math.round(100 * (wins / games))`; the order of the operations matters at `.5`).
pub fn hero_pct(h: &HeroStat) -> i64 {
    if h.games == 0 {
        0
    } else {
        (100.0 * (h.wins as f64 / h.games as f64)).round() as i64
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeroSort {
    Games,
    WinRate,
}

/// Roles present in the list, sorted, without the multi-role entries (`a,b`).
pub fn hero_roles(rows: &[HeroStat], dim: &Dim) -> Vec<String> {
    let mut roles: Vec<String> = rows
        .iter()
        .filter_map(|h| dim.role(&h.hero))
        .filter(|r| !r.contains(','))
        .map(str::to_string)
        .collect();
    roles.sort();
    roles.dedup();
    roles
}

/// Rows of the hero wall: filtered by role, then most played or best win rate first (stable).
pub fn hero_rows(rows: &[HeroStat], dim: &Dim, role: &str, sort: HeroSort) -> Vec<HeroStat> {
    let wr = |h: &HeroStat| {
        if h.games == 0 {
            0.0
        } else {
            h.wins as f64 / h.games as f64
        }
    };
    let mut out: Vec<HeroStat> = rows
        .iter()
        .filter(|h| role.is_empty() || dim.role(&h.hero) == Some(role))
        .cloned()
        .collect();
    match sort {
        HeroSort::Games => out.sort_by_key(|h| std::cmp::Reverse(h.games)),
        HeroSort::WinRate => out.sort_by(|a, b| wr(b).total_cmp(&wr(a))),
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapStat {
    pub map: String,
    pub games: i64,
    pub blue_wins: i64,
    pub avg_length: Option<f64>,
    pub my_games: i64,
    pub my_wins: i64,
}

impl MapStat {
    #[must_use]
    pub fn from_json(v: &J) -> MapStat {
        MapStat {
            // i18n-ignore
            map: j_str(v, "map"),
            // i18n-ignore
            games: j_i64(v, "games"),
            // i18n-ignore
            blue_wins: j_i64(v, "blue_wins"),
            // i18n-ignore
            avg_length: v.get("avg_length").and_then(J::as_f64),
            // i18n-ignore
            my_games: j_i64(v, "my_games"),
            // i18n-ignore
            my_wins: j_i64(v, "my_wins"),
        }
    }

    #[must_use]
    pub fn list_from_json(v: &J) -> Vec<MapStat> {
        v.as_array()
            .map(|arr| arr.iter().map(MapStat::from_json).collect())
            .unwrap_or_default()
    }
}

/// `Math.round((100 * wins) / games)` of the Maps page (0 without games).
pub fn map_pct(wins: i64, games: i64) -> i64 {
    if games == 0 {
        0
    } else {
        ((100 * wins) as f64 / games as f64).round() as i64
    }
}

/// The tile's rate: the operator's when he played the map, else the blue side's.
pub fn map_rate(m: &MapStat) -> (bool, i64) {
    let mine = m.my_games > 0;
    (
        mine,
        if mine {
            map_pct(m.my_wins, m.my_games)
        } else {
            map_pct(m.blue_wins, m.games)
        },
    )
}

/// Maps with an in-game minimap (ARAM maps have none): slugs of `assets/minimaps`.
const HAS_MINIMAP: [&str; 15] = [
    // i18n-ignore
    "alterac-pass",
    // i18n-ignore
    "battlefield-of-eternity",
    // i18n-ignore
    "blackhearts-bay",
    // i18n-ignore
    "braxis-holdout",
    // i18n-ignore
    "cursed-hollow",
    // i18n-ignore
    "dragon-shire",
    // i18n-ignore
    "garden-of-terror",
    // i18n-ignore
    "hanamura-temple",
    // i18n-ignore
    "haunted-mines",
    // i18n-ignore
    "infernal-shrines",
    // i18n-ignore
    "sky-temple",
    // i18n-ignore
    "tomb-of-the-spider-queen",
    // i18n-ignore
    "towers-of-doom",
    // i18n-ignore
    "volskaya-foundry",
    // i18n-ignore
    "warhead-junction",
];

pub fn has_map_art(map: &str) -> bool {
    !map.is_empty() && HAS_MINIMAP.contains(&crate::session::map_slug(map).as_str())
}

/// Minimap image of a map, `/images/minimaps/<slug>.jpg`.
pub fn minimap_image(map: &str) -> String {
    format!("/images/minimaps/{}.jpg", crate::session::map_slug(map))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Team {
    pub id: i64,
    pub name: String,
    pub roster: Option<Vec<String>>,
    pub league: Option<String>,
}

impl Team {
    #[must_use]
    pub fn from_json(v: &J) -> Team {
        Team {
            // i18n-ignore
            id: j_i64(v, "id"),
            // i18n-ignore
            name: j_str(v, "name"),
            roster: v
                // i18n-ignore
                .get("roster")
                .and_then(J::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(J::as_str)
                        .map(str::to_owned)
                        .collect()
                }),
            // i18n-ignore
            league: j_opt_str(v, "league"),
        }
    }

    #[must_use]
    pub fn list_from_json(v: &J) -> Vec<Team> {
        v.as_array()
            .map(|arr| arr.iter().map(Team::from_json).collect())
            .unwrap_or_default()
    }
}

/// Teams grouped by league (trimmed name, localised `Unassigned` when empty), leagues alphabetical and
/// `Unassigned` last. Team order inside a league is the server's. The alphabetical order is case-insensitive
/// (an approximation of `localeCompare`).
pub fn group_leagues(teams: &[Team]) -> Vec<(String, Vec<&Team>)> {
    let unassigned = i18n::t("leagues.unassigned");
    let mut groups: Vec<(String, Vec<&Team>)> = Vec::new();
    for t in teams {
        let key = t
            .league
            .as_deref()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map_or_else(|| unassigned.clone(), str::to_string);
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push(t),
            None => groups.push((key, vec![t])),
        }
    }
    groups.sort_by(|a, b| match (a.0 == unassigned, b.0 == unassigned) {
        (true, _) => std::cmp::Ordering::Greater,
        (_, true) => std::cmp::Ordering::Less,
        _ => {
            a.0.to_lowercase()
                .cmp(&b.0.to_lowercase())
                .then_with(|| a.0.cmp(&b.0))
        }
    });
    groups
}

/// `1 team` / `3 teams`.
pub fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PatchItem {
    #[serde(default)]
    pub internal_id: String,
    #[serde(default)]
    pub patch_name: String,
    #[serde(default)]
    pub patch_type: String,
    #[serde(default)]
    pub live_date: Option<String>,
    #[serde(default)]
    pub hero_count: i64,
    #[serde(default)]
    pub map_count: i64,
    /// Only community sources (dataset rule): labelled "Community notes", never presented as official.
    #[serde(default)]
    pub community_only: bool,
    #[serde(default)]
    pub channel: Option<String>,
}

impl PatchItem {
    #[must_use]
    pub fn from_json(v: &J) -> PatchItem {
        PatchItem {
            // i18n-ignore
            internal_id: j_str(v, "internalId"),
            // i18n-ignore
            patch_name: j_str(v, "patchName"),
            // i18n-ignore
            patch_type: j_str(v, "patchType"),
            // i18n-ignore
            live_date: j_opt_str(v, "liveDate"),
            // i18n-ignore
            hero_count: j_i64(v, "heroCount"),
            // i18n-ignore
            map_count: j_i64(v, "mapCount"),
            // i18n-ignore
            community_only: j_bool(v, "communityOnly"),
            // i18n-ignore
            channel: j_opt_str(v, "channel"),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct PatchList {
    #[serde(default)]
    pub items: Vec<PatchItem>,
}

impl PatchList {
    #[must_use]
    pub fn from_json(v: &J) -> PatchList {
        PatchList {
            items: v
                // i18n-ignore
                .get("items")
                .and_then(J::as_array)
                .map(|arr| arr.iter().map(PatchItem::from_json).collect())
                .unwrap_or_default(),
        }
    }
}

/// Patch types present, in order of first appearance, without the empty one.
pub fn patch_types(items: &[PatchItem]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in items.iter().map(|p| p.patch_type.as_str()) {
        if !t.is_empty() && !out.iter().any(|o| o == t) {
            out.push(t.to_string());
        }
    }
    out
}

/// `12 heroes · 3 maps ›` of a patch row (only what is non-zero).
pub fn patch_counts(p: &PatchItem) -> String {
    let mut s = String::new();
    if p.hero_count > 0 {
        let count = p.hero_count.to_string();
        s += &i18n::t_plural("patch.heroes_count", p.hero_count, &[("count", &count)]);
    }
    if p.hero_count > 0 && p.map_count > 0 {
        s += " · ";
    }
    if p.map_count > 0 {
        let count = p.map_count.to_string();
        s += &i18n::t_plural("patch.maps_count", p.map_count, &[("count", &count)]);
    }
    s + " ›"
}

const PATCH_BANNER_WINDOW_MS: f64 = 7.0 * 24.0 * 60.0 * 60.0 * 1000.0;

/// `/patch-banner`: show the banner for the latest patch when it is at most 7 real-world days old and its id
/// differs from the last one the widget has already displayed (`last_seen_id`, the widget's own localStorage —
/// showing it once is the acknowledgment, there is no dismiss button). `now_ms`/`live_date_ms` are epoch
/// milliseconds; an unknown live date never shows the banner (nothing to measure the window against).
pub fn patch_banner_visible(
    latest_id: &str,
    live_date_ms: Option<f64>,
    now_ms: f64,
    last_seen_id: Option<&str>,
) -> bool {
    if last_seen_id == Some(latest_id) {
        return false;
    }
    let Some(live) = live_date_ms else {
        return false;
    };
    let age = now_ms - live;
    age <= PATCH_BANNER_WINDOW_MS
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heroes::DimHero;

    fn stat(h: &str, games: i64, wins: i64) -> HeroStat {
        HeroStat {
            hero: h.into(),
            games,
            wins,
        }
    }

    #[test]
    fn query_strings_match_urlsearchparams() {
        let f = AggFilter {
            mode: Some(50091),
            mine: true,
            account: Some("Bad Sté".into()),
            from: Some("2026-11-01".into()),
            to: Some("2026-11-09".into()),
        };
        assert_eq!(
            agg_query(&f, Some("2026-10-31T23:00:00.000Z"), Some("2026-11-09T23:00:00.000Z")),
            "mode=50091&mine=true&account=Bad+St%C3%A9&from=2026-10-31T23%3A00%3A00.000Z&to=2026-11-09T23%3A00%3A00.000Z"
        );
        assert_eq!(agg_query(&AggFilter::default(), None, None), "");
        assert_eq!(
            agg_to_search(&f),
            "mode=50091&mine=1&account=Bad+St%C3%A9&from=2026-11-01&to=2026-11-09"
        );
    }

    #[test]
    fn the_scope_survives_the_trip_through_the_url() {
        let f = AggFilter {
            mode: Some(-1),
            mine: true,
            account: Some("A&B".into()),
            from: Some("2026-11-01".into()),
            to: None,
        };
        assert_eq!(search_to_agg(&agg_to_search(&f)), f);
        assert_eq!(search_to_agg("?mode=&mine=true"), AggFilter::default());
        assert!(f.is_active() && !AggFilter::default().is_active());
    }

    #[test]
    fn rates_round_like_the_react_pages() {
        // the two pages do not compute the percentage in the same order
        assert_eq!(hero_pct(&stat("x", 0, 0)), 0);
        assert_eq!(hero_pct(&stat("x", 8, 3)), 38);
        assert_eq!(map_pct(3, 8), 38);
        assert_eq!(map_pct(0, 0), 0);
        assert_eq!(
            (tone(55), tone(54), tone(44), tone(45)),
            ("hot", "", "cold", "")
        );
        assert_eq!(bar_class("hot"), "ds-bar win");
        assert_eq!(bar_class(""), "ds-bar ");
    }

    #[test]
    fn the_hero_wall_sorts_and_filters_by_role() {
        let mut m = std::collections::HashMap::new();
        for (h, r) in [
            ("Tank1", "Tank"),
            ("Heal1", "Support"),
            ("Multi", "Tank,Bruiser"),
        ] {
            m.insert(
                h.to_string(),
                DimHero {
                    icon: None,
                    universe: None,
                    role: Some(r.into()),
                    hyperlink_id: None,
                    display_name: None,
                },
            );
        }
        let dim = Dim::new(m);
        let rows = vec![
            stat("Tank1", 10, 4),
            stat("Heal1", 20, 12),
            stat("Multi", 5, 5),
            stat("Nobody", 5, 1),
        ];
        assert_eq!(hero_roles(&rows, &dim), vec!["Support", "Tank"]);
        let by_games: Vec<_> = hero_rows(&rows, &dim, "", HeroSort::Games)
            .into_iter()
            .map(|h| h.hero)
            .collect();
        assert_eq!(by_games, ["Heal1", "Tank1", "Multi", "Nobody"]);
        let by_wr: Vec<_> = hero_rows(&rows, &dim, "", HeroSort::WinRate)
            .into_iter()
            .map(|h| h.hero)
            .collect();
        assert_eq!(by_wr, ["Multi", "Heal1", "Tank1", "Nobody"]);
        let tanks = hero_rows(&rows, &dim, "Tank", HeroSort::Games);
        assert_eq!(tanks.len(), 1);
    }

    #[test]
    fn a_map_tile_shows_my_rate_else_the_blue_side() {
        let mut m = MapStat {
            map: "Cursed Hollow".into(),
            games: 10,
            blue_wins: 6,
            my_games: 4,
            my_wins: 3,
            ..MapStat::default()
        };
        assert_eq!(map_rate(&m), (true, 75));
        m.my_games = 0;
        assert_eq!(map_rate(&m), (false, 60));
        assert!(has_map_art("Cursed Hollow") && has_map_art("Blackheart's Bay"));
        assert!(!has_map_art("Lost Cavern") && !has_map_art(""));
        assert_eq!(
            minimap_image("Dragon Shire"),
            "/images/minimaps/dragon-shire.jpg"
        );
    }

    #[test]
    fn leagues_are_alphabetical_with_unassigned_last() {
        let t = |id, league: Option<&str>| Team {
            id,
            name: format!("T{id}"),
            roster: None,
            league: league.map(str::to_string),
        };
        let teams = vec![
            t(1, None),
            t(2, Some("  beta ")),
            t(3, Some("Alpha")),
            t(4, Some("beta")),
            t(5, Some(" ")),
        ];
        let g = group_leagues(&teams);
        let names: Vec<_> = g.iter().map(|(k, v)| (k.as_str(), v.len())).collect();
        assert_eq!(names, [("Alpha", 1), ("beta", 2), ("Unassigned", 2)]);
        assert_eq!(plural(1, "team", "teams"), "1 team");
        assert_eq!(plural(0, "league", "leagues"), "0 leagues");
    }

    #[test]
    fn patch_rows_list_types_and_counts() {
        let p = |t: &str, h, m| PatchItem {
            patch_type: t.into(),
            hero_count: h,
            map_count: m,
            ..PatchItem::default()
        };
        let items = vec![p("PTR", 0, 0), p("Live", 4, 0), p("PTR", 1, 2), p("", 0, 0)];
        assert_eq!(patch_types(&items), ["PTR", "Live"]);
        assert_eq!(patch_counts(&items[0]), " ›");
        assert_eq!(patch_counts(&items[1]), "4 heroes ›");
        assert_eq!(patch_counts(&items[2]), "1 hero · 2 maps ›");
    }

    #[test]
    fn patch_banner_shows_once_per_patch_within_the_week() {
        const DAY: f64 = 24.0 * 60.0 * 60.0 * 1000.0;
        let live = 1_000_000.0;
        // fresh, never seen: visible
        assert!(patch_banner_visible("live:2", Some(live), live + DAY, None));
        // right at the 7-day edge: still visible
        assert!(patch_banner_visible(
            "live:2",
            Some(live),
            live + 7.0 * DAY,
            None
        ));
        // past 7 days: hidden
        assert!(!patch_banner_visible(
            "live:2",
            Some(live),
            live + 7.0 * DAY + 1.0,
            None
        ));
        // already displayed (last_seen matches): hidden even within the window
        assert!(!patch_banner_visible(
            "live:2",
            Some(live),
            live + DAY,
            Some("live:2")
        ));
        // a different previously-seen id does not suppress a new patch
        assert!(patch_banner_visible(
            "live:2",
            Some(live),
            live + DAY,
            Some("live:1")
        ));
        // unknown live date: never shown
        assert!(!patch_banner_visible("live:2", None, live, None));
        // a patch that "arrives" before now (clock skew) is treated as just-published, not hidden
        assert!(patch_banner_visible("live:2", Some(live), live - 1.0, None));
    }

    #[test]
    fn aggregate_rows_parse_from_json() {
        let heroes = HeroStat::list_from_json(&serde_json::json!([
            { "hero": "Valla", "games": 10, "wins": 6 }
        ]));
        assert_eq!(heroes, vec![stat("Valla", 10, 6)]);

        let maps = MapStat::list_from_json(&serde_json::json!([
            { "map": "Cursed Hollow", "games": 8, "blue_wins": 5, "avg_length": 1120.5, "my_games": 3, "my_wins": 2 }
        ]));
        assert_eq!(maps.len(), 1);
        assert_eq!(maps[0].map, "Cursed Hollow");
        assert_eq!(maps[0].avg_length, Some(1120.5));
        assert_eq!(maps[0].my_wins, 2);

        let teams = Team::list_from_json(&serde_json::json!([
            { "id": 7, "name": "Alpha", "roster": ["A", "B"], "league": "Div 1" },
            { "id": 8, "name": "Beta" }
        ]));
        assert_eq!(teams.len(), 2);
        assert_eq!(
            teams[0].roster.as_deref(),
            Some(&["A".to_string(), "B".to_string()][..])
        );
        assert_eq!(teams[1].roster, None);
        assert_eq!(teams[1].league, None);

        let patches = PatchList::from_json(&serde_json::json!({
            "items": [{
                "internalId": "live:1",
                "patchName": "2.55",
                "patchType": "Balance",
                "liveDate": "2026-04-20",
                "heroCount": 12,
                "mapCount": 2,
                "communityOnly": true,
                "channel": "live"
            }]
        }));
        assert_eq!(patches.items.len(), 1);
        assert_eq!(patches.items[0].internal_id, "live:1");
        assert_eq!(patches.items[0].patch_name, "2.55");
        assert!(patches.items[0].community_only);
        assert_eq!(patches.items[0].channel.as_deref(), Some("live"));
    }
}
