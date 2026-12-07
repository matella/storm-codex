//! Pure logic of the cast control room (`/cast`): the parts of `castState.ts`, `draftReplay.ts` and the cast
//! components that the overlay does not need. The overlay's own helpers are in `logic.rs` and `scenes.rs`.

use crate::i18n::{t, t_args, t_key, tk, Key};
use crate::model::{CastSeries, DraftAction, DraftOrder, DraftStep, Scene, Side, Team};

/// Curated battleground keys for the cast rail and draft console; never shown raw — display labels
/// come from [`crate::maps::MapLabels`].
pub const CAST_MAPS: [&str; 14] = [
    // i18n-ignore
    "Alterac Pass",
    // i18n-ignore
    "Battlefield of Eternity",
    // i18n-ignore
    "Braxis Holdout",
    // i18n-ignore
    "Blackheart's Bay",
    // i18n-ignore
    "Cursed Hollow",
    // i18n-ignore
    "Dragon Shire",
    // i18n-ignore
    "Garden of Terror",
    // i18n-ignore
    "Hanamura Temple",
    // i18n-ignore
    "Infernal Shrines",
    // i18n-ignore
    "Sky Temple",
    // i18n-ignore
    "Tomb of the Spider Queen",
    // i18n-ignore
    "Towers of Doom",
    // i18n-ignore
    "Volskaya Foundry",
    // i18n-ignore
    "Warhead Junction",
];

/// `(english_key, display_label)` pairs for the curated cast maps: the key is what is stored and
/// sent over the API, and the label is what the user sees.
pub fn cast_map_options(labels: &crate::maps::MapLabels) -> Vec<(&'static str, String)> {
    CAST_MAPS.iter().map(|&m| (m, labels.label(m))).collect()
}

/// Scene tabs: `(scene, wire id, label key)`.
pub const SCENES: [(Scene, &str, Key); 5] = [
    // i18n-ignore
    (Scene::Lineups, "lineups", t_key("cast.scene_lineups")),
    // i18n-ignore
    (Scene::Series, "series", t_key("cast.scene_series")),
    // i18n-ignore
    (Scene::Draft, "draft", t_key("cast.scene_draft")),
    // i18n-ignore
    (Scene::Ingame, "ingame", t_key("cast.scene_ingame")),
    // i18n-ignore
    (Scene::Hide, "hide", t_key("cast.scene_hide")),
];

pub fn scene_id(s: Scene) -> &'static str {
    // i18n-ignore
    SCENES.iter().find(|x| x.0 == s).map_or("hide", |x| x.1)
}

pub fn scene_label(s: Scene) -> String {
    SCENES
        .iter()
        .find(|x| x.0 == s)
        .map(|x| tk(x.2))
        .unwrap_or_default()
}

pub fn side_id(s: Side) -> &'static str {
    match s {
        // i18n-ignore
        Side::Blue => "blue",
        // i18n-ignore
        Side::Red => "red",
    }
}

/// Local scene requested by `?scene=` (target of the `/draft` redirect); anything else is ignored.
pub fn scene_from_search(search: &str) -> Option<Scene> {
    let q = search.strip_prefix('?').unwrap_or(search);
    // i18n-ignore
    let v = q.split('&').find_map(|kv| kv.strip_prefix("scene="))?;
    SCENES.iter().find(|x| x.1 == v).map(|x| x.0)
}

/// Adds or removes `map` from the pool being typed, keeping the order of the others.
pub fn toggle_pool(names: &[String], map: &str) -> Vec<String> {
    if names.iter().any(|n| n == map) {
        names.iter().filter(|n| *n != map).cloned().collect()
    } else {
        let mut v = names.to_vec();
        v.push(map.to_string());
        v
    }
}

/// A winner can be set when game `n` exists and has none.
pub fn can_set_winner(s: &CastSeries, n: u32) -> bool {
    s.games
        .iter()
        .find(|g| g.number == n)
        .is_some_and(|g| g.winner.is_none())
}

/// R21: a hand-entered winner can be corrected while the game has no replay summary.
pub fn can_change_winner(s: &CastSeries, n: u32) -> bool {
    s.games
        .iter()
        .find(|g| g.number == n)
        .is_some_and(|g| g.winner.is_some() && g.summary.is_none())
}

/// R21: removable game = the last one, with neither winner nor summary.
pub fn can_remove_game(s: &CastSeries, n: u32) -> bool {
    s.games.iter().find(|g| g.number == n).is_some_and(|g| {
        !s.games.iter().any(|x| x.number > n) && g.winner.is_none() && g.summary.is_none()
    })
}

/// Local input of a team reconciled with the server: local edits are kept, but the server's logo (file upload) wins
/// over an older local one unless the operator typed the logo URL themselves.
pub fn reconcile_team(local: &Team, server: &Team, touched_logo: bool) -> Team {
    if touched_logo {
        local.clone()
    } else {
        Team {
            logo: server.logo.clone(),
            ..local.clone()
        }
    }
}

/// Team typed in the rail, resynchronised from the server: adopted when the local input has not diverged from the last
/// server version seen (`base`), kept otherwise.
pub fn resync_team(local: &Team, base: &Team, server: &Team) -> Team {
    if local == base {
        server.clone()
    } else {
        local.clone()
    }
}

/// Bounds (s) of the slideshow interval (R25): the range the server accepts.
pub const INTERVAL_MIN: i64 = 1;
pub const INTERVAL_MAX: i64 = 3600;

/// Interval input (s) clamped to the bounds; `None` when it is not a number.
pub fn interval_seconds(raw: &str) -> Option<i64> {
    if raw.trim().is_empty() {
        return None;
    }
    let v = raw.trim().parse::<f64>().ok().filter(|v| v.is_finite())?;
    Some((v.round() as i64).clamp(INTERVAL_MIN, INTERVAL_MAX))
}

pub const SLIDE_NAMES: [Key; 5] = [
    t_key("nav.maps"),
    t_key("stat.hero_damage"),
    t_key("stat.healing"),
    t_key("cast.slide_siege"),
    t_key("stat.takedowns"),
];

/// Slide label in the console: `(text, title)`, with the "auto" reminder while the rotation runs.
pub fn slide_label(s: &CastSeries, tick: usize) -> (String, String) {
    let n = crate::logic::slide_count(s);
    let i = crate::logic::slide_index(s, tick);
    let name = SLIDE_NAMES.get(i).copied().map(tk).unwrap_or_default();
    if s.slide.auto && n > 1 {
        let cur_s = (i + 1).to_string();
        let tot_s = n.to_string();
        let secs = ((s.slide.interval_ms as f64 / 1000.0).round() as i64).to_string();
        (
            t_args(
                "cast.slide_auto_counter",
                &[("current", cur_s.as_str()), ("total", tot_s.as_str())],
            ),
            t_args(
                "cast.slide_auto_tooltip",
                &[("name", name.as_str()), ("seconds", secs.as_str())],
            ),
        )
    } else {
        (format!("{} / {n}", i + 1), name)
    }
}

/// Note shown after an upload: a forced swap contradicts the linked players.
pub fn replay_note(forced_against_evidence: bool) -> Option<String> {
    forced_against_evidence.then(|| t("cast.replay_forced_swap"))
}

/// Import order of a batch: ascending game date, undated last, ties in drop order. Indices in import order.
pub fn replay_import_order(played_at: &[Option<String>]) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..played_at.len()).collect();
    idx.sort_by(|&a, &b| match (&played_at[a], &played_at[b]) {
        (x, y) if x == y => a.cmp(&b),
        (None, _) => std::cmp::Ordering::Greater,
        (_, None) => std::cmp::Ordering::Less,
        (Some(x), Some(y)) => x.cmp(y),
    });
    idx
}

/// Proposed assignment of a replay batch to games: each replay aims at its own map when it can still be started
/// (`candidates`) and no earlier replay took it; otherwise `None` (the operator chooses or skips it).
pub fn propose_imports(
    items: &[(Option<String>, Option<String>)],
    candidates: &[String],
) -> Vec<Option<String>> {
    let mut out: Vec<Option<String>> = vec![None; items.len()];
    let mut used: Vec<String> = Vec::new();
    let dates: Vec<Option<String>> = items.iter().map(|i| i.1.clone()).collect();
    for i in replay_import_order(&dates) {
        if let Some(m) = &items[i].0 {
            if candidates.contains(m) && !used.contains(m) {
                out[i] = Some(m.clone());
                used.push(m.clone());
            }
        }
    }
    out
}

/// Keyboard navigation of the scene bar (manual activation: arrows only move the focus). `None` = no effect.
pub fn tab_key_target(i: usize, key: &str, n: usize) -> Option<usize> {
    match key {
        "ArrowRight" => Some((i + 1) % n),
        "ArrowLeft" => Some((i + n - 1) % n),
        // i18n-ignore
        "Home" => Some(0),
        // i18n-ignore
        "End" => Some(n - 1),
        _ => None,
    }
}

/// Text of a mode-A player in the preview, from the state of the recent-heroes query.
pub fn mode_a_hint(linked: bool, heroes: usize, loading: bool, error: bool) -> Option<String> {
    if !linked {
        Some(t("cast.mode_a_unlinked"))
    } else if loading {
        Some(t("common.loading"))
    } else if error {
        Some(t("cast.mode_a_error"))
    } else if heroes > 0 {
        None
    } else {
        Some(t("cast.mode_a_few_games"))
    }
}

pub struct SetupStep {
    pub id: &'static str,
    pub label: String,
    pub done: bool,
}

/// Setup steps of a series, in order (console rail).
pub fn setup_steps(s: &CastSeries) -> Vec<SetupStep> {
    let ready =
        |t: &Team| !t.name.trim().is_empty() && t.players.iter().all(|p| !p.name.trim().is_empty());
    let teams_ready = ready(&s.blue) && ready(&s.red);
    vec![
        SetupStep {
            // i18n-ignore
            id: "series",
            label: t("cast.scene_series"),
            done: s.active,
        },
        SetupStep {
            // i18n-ignore
            id: "teams",
            label: t("cast.step_teams"),
            done: s.active && teams_ready,
        },
        SetupStep {
            // i18n-ignore
            id: "games",
            label: t("cast.step_games"),
            done: !s.games.is_empty(),
        },
    ]
}

/// What is left to do, in one sentence; `None` when everything is done.
pub fn next_hint(s: &CastSeries) -> Option<String> {
    let step = setup_steps(s).into_iter().find(|x| !x.done)?;
    Some(match step.id {
        // i18n-ignore
        "series" => t("cast.hint_series"),
        // i18n-ignore
        "teams" => t("cast.hint_teams"),
        _ => t("cast.hint_games"),
    })
}

// ── draft from a replay ────────────────────────────────────────────────────────

/// A phase = block of consecutive steps with the same order role (same team).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Phase {
    pub start: usize,
    pub len: usize,
    pub action: DraftAction,
    pub order: DraftOrder,
}

pub fn phases_of(steps: &[DraftStep]) -> Vec<Phase> {
    let mut out: Vec<Phase> = Vec::new();
    for (i, s) in steps.iter().enumerate() {
        match out.last_mut() {
            Some(last) if last.order == s.order => last.len += 1,
            _ => out.push(Phase {
                start: i,
                len: 1,
                action: s.action,
                order: s.order,
            }),
        }
    }
    out
}

/// Index of the phase revealed by the next "Next" (`None` when the draft is over).
pub fn current_phase(phases: &[Phase], cursor: usize) -> Option<usize> {
    phases
        .iter()
        .position(|p| cursor >= p.start && cursor < p.start + p.len)
}

pub fn phase_label(p: &Phase) -> String {
    let a = if p.action == DraftAction::Ban {
        t("cast.action_ban_lower")
    } else {
        t("cast.action_pick_lower")
    };
    if p.len > 1 {
        format!("{} ×{}", a, p.len)
    } else {
        a
    }
}

/// Seconds left before the next auto tick (0 when there is no auto play).
pub fn seconds_left(next_at_ms: Option<f64>, now_ms: f64) -> i64 {
    next_at_ms.map_or(0, |n| ((n - now_ms) / 1000.0).ceil().max(0.0) as i64)
}

/// Line shown for a draft replay the server refused: the file name, then the error in the UI language
/// (`api_error::error_text`; a transport error is prose and is shown as written).
pub fn load_error_line(file: &str, code: &str) -> String {
    format!("{} — {}", file, crate::api_error::error_text(code, &[]))
}

// i18n-ignore
pub const OBS_SKINS: [&str; 4] = ["nexus", "glass", "tactical", "mono"];

/// URL of the OBS browser source for an origin and a skin.
pub fn obs_overlay_url(origin: &str, skin: &str) -> String {
    // i18n-ignore
    format!("{origin}/cast/overlay?skin={skin}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_from_the_query_string() {
        assert_eq!(scene_from_search("?scene=draft"), Some(Scene::Draft));
        assert_eq!(scene_from_search("?x=1&scene=hide"), Some(Scene::Hide));
        assert_eq!(scene_from_search("?scene=nope"), None);
        assert_eq!(scene_from_search(""), None);
    }

    #[test]
    fn the_pool_toggles_without_reordering() {
        let p = vec!["A".to_string(), "B".to_string()];
        assert_eq!(toggle_pool(&p, "A"), vec!["B".to_string()]);
        assert_eq!(
            toggle_pool(&p, "C"),
            vec!["A".to_string(), "B".to_string(), "C".to_string()]
        );
    }

    #[test]
    fn interval_input_is_clamped() {
        assert_eq!(interval_seconds(""), None);
        assert_eq!(interval_seconds("abc"), None);
        assert_eq!(interval_seconds("0.2"), Some(1));
        assert_eq!(interval_seconds("9999"), Some(3600));
        assert_eq!(interval_seconds("12.6"), Some(13));
    }

    #[test]
    fn import_order_is_by_date_then_drop_order() {
        let d = |s: &str| Some(s.to_string());
        let order = replay_import_order(&[None, d("2026-02"), d("2026-01"), d("2026-02")]);
        assert_eq!(order, vec![2, 1, 3, 0]);
    }

    #[test]
    fn imports_take_their_own_map_once() {
        let items = vec![
            (
                Some("Sky Temple".to_string()),
                Some("2026-01-02".to_string()),
            ),
            (
                Some("Sky Temple".to_string()),
                Some("2026-01-01".to_string()),
            ),
            (Some("Cursed Hollow".to_string()), None),
        ];
        let cand = vec!["Sky Temple".to_string()];
        assert_eq!(
            propose_imports(&items, &cand),
            vec![None, Some("Sky Temple".to_string()), None]
        );
    }

    #[test]
    fn tab_keys_only_move_the_focus() {
        assert_eq!(tab_key_target(0, "ArrowLeft", 5), Some(4));
        assert_eq!(tab_key_target(4, "ArrowRight", 5), Some(0));
        assert_eq!(tab_key_target(2, "Home", 5), Some(0));
        assert_eq!(tab_key_target(2, "End", 5), Some(4));
        assert_eq!(tab_key_target(2, "Enter", 5), None);
    }

    #[test]
    fn phases_group_consecutive_steps_of_one_role() {
        let st = |o, a| DraftStep {
            order: o,
            action: a,
        };
        use DraftAction::*;
        use DraftOrder::*;
        let steps = [
            st(First, Ban),
            st(Second, Ban),
            st(Second, Ban),
            st(First, Pick),
        ];
        let ph = phases_of(&steps);
        assert_eq!(ph.len(), 3);
        assert_eq!(phase_label(&ph[1]), "ban ×2");
        assert_eq!(current_phase(&ph, 2), Some(1));
        assert_eq!(current_phase(&ph, 4), None);
    }

    #[test]
    fn a_refused_draft_replay_names_the_file_and_the_translated_error() {
        crate::i18n::set_active(crate::i18n::Locale::En, None);
        assert_eq!(
            load_error_line("a.StormReplay", "no_draft"),
            "a.StormReplay — No draft was found in this replay."
        );
        assert_eq!(
            load_error_line("a.StormReplay", "not_custom"),
            "a.StormReplay — Only Custom games can be read from a replay."
        );
        assert_eq!(
            load_error_line("b.StormReplay", "http_413"),
            "b.StormReplay — Request failed (HTTP 413)"
        );
        // A transport error is prose: shown as written.
        assert_eq!(
            load_error_line("c.StormReplay", "Failed to fetch"),
            "c.StormReplay — Failed to fetch"
        );
    }

    #[test]
    fn seconds_left_never_goes_negative() {
        assert_eq!(seconds_left(None, 5.0), 0);
        assert_eq!(seconds_left(Some(10_500.0), 10_000.0), 1);
        assert_eq!(seconds_left(Some(1_000.0), 10_000.0), 0);
    }

    #[test]
    fn cast_maps_are_the_curated_fourteen() {
        assert_eq!(CAST_MAPS.len(), 14);
        assert!(CAST_MAPS.contains(&"Hanamura Temple"));
        assert!(!CAST_MAPS.contains(&"Checkpoint: Hanamura"));
    }

    #[test]
    fn cast_map_options_keep_english_keys_with_translated_labels() {
        let raw = r#"{"Alterac Pass":{"slug":"alterac-pass","displayName":"La passe d’Alterac"}}"#;
        let labels = crate::maps::MapLabels::new(serde_json::from_str(raw).unwrap());
        let opts = cast_map_options(&labels);
        assert_eq!(opts.len(), 14);
        assert_eq!(opts[0], ("Alterac Pass", "La passe d’Alterac".to_string()));
        assert_eq!(
            opts[1],
            (
                "Battlefield of Eternity",
                "Battlefield of Eternity".to_string()
            )
        );
        // Toggling a map stores the English key, never the translated label.
        let pool = toggle_pool(&[], opts[0].0);
        assert_eq!(pool, vec!["Alterac Pass".to_string()]);
    }
}
