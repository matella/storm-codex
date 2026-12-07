//! Which source a `/v2/...` URL shows, and the few query parameters the sources read (`?me=`, `?mini`, `?reveal`,
//! `?skin=`). Pure, so it is tested natively.

use crate::i18n::{t_key, Key};

/// One page of the overlay bundle (the OBS sources).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    CastOverlay,
    DraftOverlay,
    Ticker,
    Widget,
    Queue,
    Recap,
    StreamPool,
    PatchBanner,
    RecordFlash,
    Nemesis,
    Goal,
    CustomOverlay,
}

/// `/v2/ticker` -> `Ticker`. The `/v2` prefix and a trailing slash are optional; unknown paths give `None`.
pub fn page_of(pathname: &str) -> Option<Page> {
    let p = pathname.strip_prefix("/v2").unwrap_or(pathname);
    match p.trim_end_matches('/') {
        "/cast/overlay" => Some(Page::CastOverlay),
        "/draft/overlay" => Some(Page::DraftOverlay),
        "/ticker" => Some(Page::Ticker),
        "/widget" => Some(Page::Widget),
        "/queue" => Some(Page::Queue),
        "/recap" => Some(Page::Recap),
        "/stream-pool" => Some(Page::StreamPool),
        "/patch-banner" => Some(Page::PatchBanner),
        "/record-flash" => Some(Page::RecordFlash),
        "/nemesis" => Some(Page::Nemesis),
        "/goal" => Some(Page::Goal),
        "/overlay/custom" => Some(Page::CustomOverlay),
        _ => None,
    }
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' => match s
                .get(i + 1..i + 3)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                Some(v) => {
                    out.push(v);
                    i += 2;
                }
                None => out.push(b'%'),
            },
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `URLSearchParams.get`: the first value of `key`, decoded (`""` when the key has no value).
pub fn query_value(search: &str, key: &str) -> Option<String> {
    search.trim_start_matches('?').split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        (decode(k) == key).then(|| decode(v))
    })
}

/// Decoded `(key, value)` pairs of a query string, in order (`URLSearchParams` entries).
pub fn query_pairs(search: &str) -> Vec<(String, String)> {
    search
        .trim_start_matches('?')
        .split('&')
        .filter(|kv| !kv.is_empty())
        .map(|kv| {
            let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
            (decode(k), decode(v))
        })
        .collect()
}

/// `URLSearchParams.has`.
pub fn query_has(search: &str, key: &str) -> bool {
    search
        .trim_start_matches('?')
        .split('&')
        .any(|kv| decode(kv.split_once('=').map_or(kv, |(k, _)| k)) == key)
}

/// Position of the content inside the 1920x1080 frame (`OverlayFrame`): the corner with a constant `pad`, then
/// explicit `top`/`right`/`bottom`/`left` offsets (px) win over the corner. Properties keep the insertion order
/// of the React component, so the style attribute is identical.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Offsets {
    pub top: Option<f64>,
    pub right: Option<f64>,
    pub bottom: Option<f64>,
    pub left: Option<f64>,
}

pub fn frame_position(anchor: Anchor, pad: f64, o: Offsets) -> String {
    let mut pos: Vec<(&str, f64)> = vec![];
    // insert or overwrite in place (a JS object keeps the original key position)
    fn set<'a>(pos: &mut Vec<(&'a str, f64)>, k: &'a str, v: f64) {
        match pos.iter_mut().find(|(x, _)| *x == k) {
            Some(e) => e.1 = v,
            None => pos.push((k, v)),
        }
    }
    fn del(pos: &mut Vec<(&str, f64)>, k: &str) {
        pos.retain(|(x, _)| *x != k);
    }
    if matches!(anchor, Anchor::TopLeft | Anchor::TopRight) {
        set(&mut pos, "top", pad);
    } else {
        set(&mut pos, "bottom", pad);
    }
    if matches!(anchor, Anchor::TopLeft | Anchor::BottomLeft) {
        set(&mut pos, "left", pad);
    } else {
        set(&mut pos, "right", pad);
    }
    if let Some(v) = o.top {
        set(&mut pos, "top", v);
        del(&mut pos, "bottom");
    }
    if let Some(v) = o.bottom {
        set(&mut pos, "bottom", v);
        del(&mut pos, "top");
    }
    if let Some(v) = o.left {
        set(&mut pos, "left", v);
        del(&mut pos, "right");
    }
    if let Some(v) = o.right {
        set(&mut pos, "right", v);
        del(&mut pos, "left");
    }
    pos.iter()
        .map(|(k, v)| format!("{k}:{v}px"))
        .collect::<Vec<_>>()
        .join(";")
}

/// Prefix of the app while it is served next to React (`/v2/...`). After the switch the server serves the app at `/`
/// and the base is empty; the same build handles both, decided once at startup from the location (`init_base`).
pub const V2_BASE: &str = "/v2";

static ROOT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Base of a location pathname: `/v2` for `/v2` and `/v2/...`, empty otherwise.
pub fn base_of(pathname: &str) -> &'static str {
    match pathname.strip_prefix(V2_BASE) {
        Some("") => V2_BASE,
        Some(rest) if rest.starts_with('/') => V2_BASE,
        _ => "",
    }
}

/// Decides the base from the page that was loaded (call once, before mounting).
pub fn init_base(pathname: &str) {
    ROOT.store(
        base_of(pathname).is_empty(),
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// Prefix of the app under the server: `/v2` or empty (served at the root).
pub fn app_base() -> &'static str {
    if ROOT.load(std::sync::atomic::Ordering::Relaxed) {
        ""
    } else {
        V2_BASE
    }
}

/// Real `href` of an app path (`/matches` -> `/v2/matches`, or unchanged at the root): the router only takes over
/// clicks on links inside its base, and middle-click / copy-link need the full URL.
pub fn app_href(to: &str) -> String {
    format!("{}{to}", app_base())
}

/// App path of a location pathname (`/v2/matches` -> `/matches`, `/v2` -> `/`).
pub fn app_path(pathname: &str) -> &str {
    app_path_in(app_base(), pathname)
}

/// [`app_path`] for an explicit base.
pub fn app_path_in<'a>(base: &str, pathname: &'a str) -> &'a str {
    if base.is_empty() {
        return pathname;
    }
    match pathname.strip_prefix(base) {
        Some("") => "/",
        Some(rest) if rest.starts_with('/') => rest,
        _ => pathname,
    }
}

/// Whether the app's router owns a same-origin link to `pathname` (served under `base`): inside the base, and not
/// the API, the image store, or a page of another bundle (the OBS sources of [`page_of`]). Anything else is a real
/// document the browser must load itself (an export download, a JSON view, an OBS source), never an in-app
/// navigation. A dot does not make a path a file here: hero pages such as `/hero/E.T.C.` are app routes.
pub fn is_app_route(base: &str, pathname: &str) -> bool {
    let path = if base.is_empty() {
        pathname
    } else {
        match pathname.strip_prefix(base) {
            Some("") => "/",
            Some(rest) if rest.starts_with('/') => rest,
            _ => return false,
        }
    };
    let under = |prefix: &str| {
        path.strip_prefix(prefix)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    !under("/api") && !under("/images") && page_of(path).is_none()
}

/// Startup may redirect a plain entry or a language-only link. Preserve locale overrides across reloads,
/// including when `to` already carries a query parameter (such as `/setup?step=folders`).
pub fn startup_redirect(to: &str, search: &str, hash: &str) -> Option<String> {
    if !hash.is_empty() {
        return None;
    }
    let query = search.trim_start_matches('?');
    if query.is_empty() {
        return Some(to.to_owned());
    }
    let sep = if to.contains('?') { "&" } else { "?" };
    let destination = [to, sep, query].concat();
    (crate::i18n::href_without_lang(&destination).as_deref() == Some(to)).then_some(destination)
}

/// Whether first-run setup is still pending given the presence of the new (`setup_done`) and legacy
/// (`onboarding_done`) completion flags across persistent and session storage.
pub fn first_run_pending_from(
    setup_done_local: bool,
    onboarding_done_local: bool,
    setup_done_session: bool,
    onboarding_done_session: bool,
) -> bool {
    !(setup_done_local || onboarding_done_local || setup_done_session || onboarding_done_session)
}

/// A replay clock position in a shared URL. The viewer clamps it to the available replay data.
pub fn replay_moment(search: &str) -> Option<f64> {
    query_value(search, "moment")?
        .parse::<f64>()
        .ok()
        .filter(|time| time.is_finite() && *time >= 0.0)
}

/// `encodeURIComponent`: everything but `A-Za-z0-9 - _ . ! ~ * ' ( )` is percent-encoded (UTF-8).
pub fn uri_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Top-bar tabs of the app: (path, label catalog key). Same order as `Layout.tsx`. Labels are `nav.*`
/// catalog keys marked with `t_key`, never display text: the catalog is resolved at runtime, so the render
/// site calls `t(key)`.
pub const TABS: [(&str, Key); 16] = [
    ("/", t_key("nav.session")),
    ("/live", t_key("nav.live")),
    ("/matches", t_key("nav.matches")),
    ("/chat", t_key("nav.chat")),
    ("/players", t_key("nav.players")),
    ("/heroes", t_key("nav.heroes")),
    ("/maps", t_key("nav.maps")),
    ("/records", t_key("nav.records")),
    ("/synergies", t_key("nav.synergies")),
    ("/patches", t_key("nav.patches")),
    ("/trends", t_key("nav.trends")),
    ("/leagues", t_key("nav.leagues")),
    ("/cast", t_key("nav.cast")),
    ("/scouting", t_key("nav.scouting")),
    ("/admin", t_key("nav.admin")),
    ("/overlay-builder", t_key("nav.overlay_builder")),
];

/// Section headings, direct links, and disclosures of the main navigation rail.
pub enum NavEntry {
    Section(Key),
    Top(&'static str, Key),
    Group(Key, &'static [(&'static str, Key)]),
}

const NAV_STATS: [(&str, Key); 7] = [
    ("/chat", t_key("nav.chat")),
    ("/heroes", t_key("nav.heroes")),
    ("/records", t_key("nav.records")),
    ("/synergies", t_key("nav.synergies")),
    ("/patches", t_key("nav.patches")),
    ("/trends", t_key("nav.trends")),
    ("/leagues", t_key("nav.leagues")),
];

/// Main destinations in the rail. Secondary research pages share a disclosure.
pub const NAV: [NavEntry; 13] = [
    NavEntry::Section(t_key("nexus.analysis")),
    NavEntry::Top("/", t_key("nav.session")),
    NavEntry::Top("/live", t_key("nav.live")),
    NavEntry::Top("/matches", t_key("nav.matches")),
    NavEntry::Top("/players", t_key("nav.players")),
    NavEntry::Top("/maps", t_key("nav.maps")),
    NavEntry::Group(t_key("nav.stats"), &NAV_STATS),
    NavEntry::Section(t_key("nexus.broadcast")),
    NavEntry::Top("/scouting", t_key("nav.scouting")),
    NavEntry::Top("/cast", t_key("nav.cast")),
    NavEntry::Top("/overlay-builder", t_key("nav.overlay_builder")),
    NavEntry::Section(t_key("nexus.application")),
    NavEntry::Top("/admin", t_key("nav.admin")),
];

/// `NavLink` active rule: the home tab only on `/`, every other tab on its path and below (`/matches`,
/// `/matches/...`, not `/matchesx`). `pathname` is the app path, without the `/v2` prefix.
pub fn tab_active(pathname: &str, to: &str) -> bool {
    let p = pathname.trim_end_matches('/');
    if to == "/" {
        return p.is_empty();
    }
    p == to || p.strip_prefix(to).is_some_and(|r| r.starts_with('/'))
}

/// A rail link can represent a detail family while retaining the stable index URL.
pub fn rail_active(pathname: &str, to: &str) -> bool {
    let family = match to {
        "/matches" => "/match/",
        "/players" => "/player/",
        "/heroes" => "/hero/",
        "/patches" => "/patch/",
        _ => return tab_active(pathname, to),
    };
    tab_active(pathname, to) || pathname.starts_with(family)
}

/// A6: per-route `document.title` (was always "Storm Codex"). Matches a top-bar tab first (longest
/// prefix wins, so `/match/:id` under `/matches` still resolves to its own label below), then a few
/// sub-routes that have no tab of their own. Returns a catalog [`Key`] (`nav.*`), not display text.
pub fn page_title(pathname: &str) -> Key {
    let p = pathname.trim_end_matches('/');
    if p.is_empty() {
        return t_key("nav.session");
    }
    for (prefix, title) in [
        ("/match/", t_key("nav.match")),
        ("/player/", t_key("nav.player")),
        ("/hero/", t_key("nav.hero")),
        ("/patch/", t_key("nav.patch")),
        ("/scouting/", t_key("nav.scouting_report")),
    ] {
        if p.starts_with(prefix) {
            return title;
        }
    }
    match p {
        "/compare" => return t_key("nav.compare"),
        "/welcome" | "/setup" => return t_key("nav.setup"),
        "/overlay-builder" => return t_key("nav.overlay_builder"),
        _ => {}
    }
    TABS.iter()
        .filter(|(to, _)| *to != "/" && (p == *to || p.starts_with(&format!("{to}/"))))
        .max_by_key(|(to, _)| to.len())
        .map(|(_, label)| *label)
        .unwrap_or(t_key("nav.storm_codex"))
}

/// Old pages absorbed by the cast control room (`legacyRoutes.ts`): path -> destination.
pub const LEGACY_REDIRECTS: [(&str, &str); 2] = [
    ("/draft", "/cast?scene=draft"),
    ("/draft/replay", "/cast?scene=draft"),
];

/// Where an old path redirects to, if it is one.
pub fn legacy_redirect(pathname: &str) -> Option<&'static str> {
    let p = pathname.trim_end_matches('/');
    LEGACY_REDIRECTS
        .iter()
        .find(|(f, _)| *f == p)
        .map(|(_, t)| *t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_and_builder_route_contract() {
        for path in ["/overlay/custom", "/v2/overlay/custom/"] {
            assert_eq!(page_of(path), Some(Page::CustomOverlay));
        }
        assert_eq!(
            page_title("/overlay-builder").as_str(),
            "nav.overlay_builder"
        );
    }

    #[test]
    fn pages_are_found_with_or_without_the_prefix() {
        assert_eq!(page_of("/v2/ticker"), Some(Page::Ticker));
        assert_eq!(page_of("/v2/draft/overlay/"), Some(Page::DraftOverlay));
        assert_eq!(page_of("/cast/overlay"), Some(Page::CastOverlay));
        assert_eq!(page_of("/v2/queue"), Some(Page::Queue));
        assert_eq!(page_of("/v2/widget"), Some(Page::Widget));
        assert_eq!(page_of("/v2/recap"), Some(Page::Recap));
        assert_eq!(page_of("/v2/stream-pool"), Some(Page::StreamPool));
        assert_eq!(page_of("/v2/patch-banner/"), Some(Page::PatchBanner));
        assert_eq!(page_of("/record-flash"), Some(Page::RecordFlash));
        assert_eq!(page_of("/v2/nemesis/"), Some(Page::Nemesis));
        assert_eq!(page_of("/unknown"), None);
        assert_eq!(page_of("/v2/goal"), Some(Page::Goal));
        assert_eq!(page_of("/goal/"), Some(Page::Goal));
        assert_eq!(page_of("/v2/"), None);
        assert_eq!(page_of("/v2/matches"), None);
    }

    #[test]
    fn query_parameters_read_like_urlsearchparams() {
        assert_eq!(
            query_value("?me=matella&x=1", "me").as_deref(),
            Some("matella")
        );
        assert_eq!(
            query_value("?me=Jean%20Luc+X", "me").as_deref(),
            Some("Jean Luc X")
        );
        assert_eq!(query_value("?mini", "mini").as_deref(), Some(""));
        assert_eq!(query_value("?a=1", "me"), None);
        assert_eq!(query_value("", "me"), None);
        assert!(query_has("?mini&reveal", "reveal"));
        assert!(query_has("?reveal=1", "reveal"));
        assert!(!query_has("?minimal", "mini"));
        assert!(!query_has("", "mini"));
        assert_eq!(query_value("?me=100%", "me").as_deref(), Some("100%"));
    }

    #[test]
    fn frame_position_follows_the_react_component() {
        let none = Offsets::default();
        assert_eq!(
            frame_position(Anchor::TopLeft, 28.0, none),
            "top:28px;left:28px"
        );
        assert_eq!(
            frame_position(Anchor::TopRight, 36.0, none),
            "top:36px;right:36px"
        );
        assert_eq!(
            frame_position(Anchor::BottomLeft, 10.0, none),
            "bottom:10px;left:10px"
        );
        // explicit top replaces the pad in place
        let top = Offsets {
            top: Some(250.0),
            ..none
        };
        assert_eq!(
            frame_position(Anchor::TopRight, 28.0, top),
            "top:250px;right:28px"
        );
        // explicit top on a bottom anchor drops the bottom and appends
        assert_eq!(
            frame_position(Anchor::BottomRight, 28.0, top),
            "right:28px;top:250px"
        );
        // explicit left drops right
        let left = Offsets {
            left: Some(5.5),
            ..none
        };
        assert_eq!(
            frame_position(Anchor::TopRight, 28.0, left),
            "top:28px;left:5.5px"
        );
    }

    #[test]
    fn startup_redirects_preserve_only_language_entries_and_respect_fragments() {
        assert_eq!(
            startup_redirect("/setup", "", ""),
            Some("/setup".to_owned())
        );
        for query in ["lang=fr", "?lang=fr"] {
            assert_eq!(
                startup_redirect("/setup", query, "").as_deref(),
                Some("/setup?lang=fr")
            );
        }
        assert_eq!(startup_redirect("/welcome", "s=1&lang=fr", ""), None);
        assert_eq!(startup_redirect("/setup", "", "#main"), None);
    }

    #[test]
    fn shared_replay_moments_accept_only_finite_positive_or_zero_seconds() {
        assert_eq!(replay_moment("?review=7&moment=42.5"), Some(42.5));
        assert_eq!(replay_moment("?moment=0"), Some(0.0));
        for search in [
            "",
            "?moment=-8",
            "?moment=NaN",
            "?moment=1e999",
            "?moment=now",
        ] {
            assert_eq!(replay_moment(search), None);
        }
    }

    #[test]
    fn app_routes_exclude_the_api_images_and_other_bundles() {
        for base in ["", "/v2"] {
            let at = |p: &str| format!("{base}{p}");
            for page in [
                "/",
                "/matches",
                "/players",
                "/scouting/3",
                "/overlay-builder",
                "/setup",
                "/hero/E.T.C.",
                "/apiary",
            ] {
                assert!(is_app_route(base, &at(page)), "{base} {page}");
            }
            for other in [
                "/api",
                "/api/matches.csv",
                "/api/matches",
                "/api/scouting/3/pack.md",
                "/images/heroes/abathur.png",
                "/cast/overlay",
                "/ticker",
                "/overlay/custom",
            ] {
                assert!(!is_app_route(base, &at(other)), "{base} {other}");
            }
        }
        assert!(is_app_route("/v2", "/v2"));
        // outside the `/v2` base: the API (or any page) at the root is not the router's
        assert!(!is_app_route("/v2", "/api/matches.csv"));
        assert!(!is_app_route("/v2", "/matches"));
        assert!(!is_app_route("/v2", "/v2x/matches"));
    }

    #[test]
    fn tabs_are_active_on_their_path_and_below() {
        assert!(tab_active("/", "/"));
        assert!(!tab_active("/matches", "/"));
        assert!(tab_active("/matches", "/matches"));
        assert!(tab_active("/matches/", "/matches"));
        assert!(!tab_active("/match/12", "/matches"));
        assert!(tab_active("/scouting/7", "/scouting"));
        assert!(!tab_active("/scoutingx", "/scouting"));
    }

    #[test]
    fn page_titles_cover_tabs_and_sub_routes() {
        assert_eq!(page_title("/").as_str(), "nav.session");
        assert_eq!(page_title("/matches").as_str(), "nav.matches");
        assert_eq!(page_title("/matches/").as_str(), "nav.matches");
        assert_eq!(page_title("/match/2746").as_str(), "nav.match");
        assert_eq!(page_title("/player/matella#1234").as_str(), "nav.player");
        assert_eq!(page_title("/hero/Li-Ming").as_str(), "nav.hero");
        assert_eq!(page_title("/patch/abc").as_str(), "nav.patch");
        assert_eq!(page_title("/scouting/3").as_str(), "nav.scouting_report");
        assert_eq!(page_title("/scouting").as_str(), "nav.scouting");
        assert_eq!(page_title("/compare").as_str(), "nav.compare");
        assert_eq!(page_title("/welcome").as_str(), "nav.setup");
        assert_eq!(page_title("/setup").as_str(), "nav.setup");
        assert_eq!(page_title("/unknown").as_str(), "nav.storm_codex");
    }

    #[test]
    fn every_nav_and_title_key_is_in_the_english_catalog() {
        // The tables hold catalog keys; `t` falls back to the key itself, so a key missing from en.json
        // would silently render as "nav.xyz". Fail here instead.
        let mut keys: Vec<Key> = TABS.iter().map(|(_, k)| *k).collect();
        for entry in &NAV {
            match entry {
                NavEntry::Top(_, k) | NavEntry::Section(k) => keys.push(*k),
                NavEntry::Group(k, items) => {
                    keys.push(*k);
                    keys.extend(items.iter().map(|(_, k)| *k));
                }
            }
        }
        for path in [
            "/",
            "/match/1",
            "/player/x",
            "/hero/x",
            "/patch/x",
            "/scouting/1",
            "/compare",
            "/welcome",
            "/overlay-builder",
            "/unknown",
        ] {
            keys.push(page_title(path));
        }
        for key in keys {
            assert_ne!(
                crate::i18n::tk(key),
                key.as_str(),
                "{} missing from en.json",
                key.as_str()
            );
        }
    }

    #[test]
    fn group_dom_ids_are_stable_ascii_slugs() {
        let ids: Vec<String> = NAV
            .iter()
            .filter_map(|e| match e {
                NavEntry::Group(k, _) => Some(format!("ds-navgroup-{}", k.dom_slug())),
                NavEntry::Top(..) | NavEntry::Section(_) => None,
            })
            .collect();
        assert_eq!(ids, ["ds-navgroup-stats"]);
        for key in TABS
            .iter()
            .map(|(_, k)| *k)
            .chain([t_key("nav.scouting_report")])
        {
            let slug = key.dom_slug();
            assert!(!slug.is_empty() && slug.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
        }
    }

    #[test]
    fn nav_covers_every_tab_exactly_once() {
        let mut flattened: Vec<(&str, Key)> = vec![];
        for entry in &NAV {
            match entry {
                NavEntry::Top(to, label) => flattened.push((*to, *label)),
                NavEntry::Section(_) => {}
                NavEntry::Group(_, items) => flattened.extend(items.iter().copied()),
            }
        }
        let mut flattened_sorted = flattened.clone();
        flattened_sorted.sort_unstable();
        let mut tabs_sorted = TABS.to_vec();
        tabs_sorted.sort_unstable();
        assert_eq!(
            flattened_sorted, tabs_sorted,
            "the grouped nav must cover every TABS entry exactly once"
        );
        assert_eq!(flattened.len(), TABS.len());
    }

    #[test]
    fn legacy_paths_redirect_to_the_cast_room() {
        assert_eq!(legacy_redirect("/draft"), Some("/cast?scene=draft"));
        assert_eq!(legacy_redirect("/draft/replay/"), Some("/cast?scene=draft"));
        assert_eq!(legacy_redirect("/cast"), None);
    }

    #[test]
    fn links_and_locations_convert_with_the_base() {
        assert_eq!(app_href("/matches"), "/v2/matches");
        assert_eq!(app_href("/cast?scene=draft"), "/v2/cast?scene=draft");
        assert_eq!(app_path("/v2/matches"), "/matches");
        assert_eq!(app_path("/v2"), "/");
        assert_eq!(app_path("/v2/"), "/");
        assert_eq!(app_path("/v2x/a"), "/v2x/a");
        // served at the root: nothing to strip
        assert_eq!(app_path_in("", "/matches"), "/matches");
        assert_eq!(app_path_in("", "/"), "/");
        assert_eq!(base_of("/v2/cast"), "/v2");
        assert_eq!(base_of("/v2"), "/v2");
        assert_eq!(base_of("/v2x"), "");
        assert_eq!(base_of("/cast"), "");
    }

    #[test]
    fn uri_components_are_encoded_like_the_browser_does() {
        assert_eq!(uri_component("Li-Ming"), "Li-Ming");
        assert_eq!(uri_component("E.T.C."), "E.T.C.");
        assert_eq!(uri_component("The Lost Vikings"), "The%20Lost%20Vikings");
        assert_eq!(uri_component("Blackheart's Bay"), "Blackheart's%20Bay");
        assert_eq!(uri_component("Lúcio#1/2"), "L%C3%BAcio%231%2F2");
    }

    #[test]
    fn startup_redirect_preserves_lang_even_when_target_has_query() {
        assert_eq!(startup_redirect("/setup", "", ""), Some("/setup".into()));
        assert_eq!(
            startup_redirect("/setup", "?lang=fr", ""),
            Some("/setup?lang=fr".into())
        );
        assert_eq!(
            startup_redirect("/setup?step=folders", "", ""),
            Some("/setup?step=folders".into())
        );
        assert_eq!(
            startup_redirect("/setup?step=folders", "?lang=fr", ""),
            Some("/setup?step=folders&lang=fr".into())
        );
        assert_eq!(startup_redirect("/setup?step=folders", "?s=1", ""), None);
        assert_eq!(
            startup_redirect("/setup?step=folders", "?lang=fr", "#msg-1"),
            None
        );
    }

    #[test]
    fn first_run_accepts_new_or_legacy_completion_flag() {
        assert!(first_run_pending_from(false, false, false, false));
        assert!(!first_run_pending_from(true, false, false, false));
        assert!(!first_run_pending_from(false, true, false, false));
        assert!(!first_run_pending_from(false, false, true, false));
        assert!(!first_run_pending_from(false, false, false, true));
    }
}
