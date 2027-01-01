//! What the app does with each event of the `/ws` channel (`useLiveUpdates` of api.ts): which data must be re-read,
//! and the toast of the top bar. Pure, so it is tested natively.

use crate::i18n;

/// Effects of one event. Each `*_changed` flag makes the pages that show that data read it again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Effects {
    /// `match.parsed`: match lists and hero statistics.
    pub matches_changed: bool,
    /// `patch.new`: patch lists.
    pub patches_changed: bool,
    /// `draft.updated`.
    pub draft_changed: bool,
    /// `cast.updated`: the cast state and the lineups.
    pub cast_changed: bool,
    /// `live.updated`: stateless signal, the filtered view is read again by `GET /api/live`.
    pub live_changed: bool,
    /// `lobby.detected` / `lobby.updated`: the `/companion` view re-reads `GET /api/lobby`.
    pub lobby_changed: bool,
    /// The top bar shows "online" (the callback of the React hook fires for these events only).
    pub online: bool,
    /// A new patch: dot on the Patch Notes tab.
    pub new_patch: bool,
    /// Toast text (disappears after 6 s).
    pub flash: Option<String>,
    /// Optional internal route to navigate to when the toast is clicked.
    pub flash_to: Option<&'static str>,
}

/// Effects of an event of this `kind` (`map` of a parsed match, `name` of a new patch).
pub fn effects(kind: &str, map: Option<&str>, name: Option<&str>) -> Effects {
    match kind {
        // i18n-ignore
        "match.parsed" => {
            let fallback = i18n::t("live.match_fallback");
            Effects {
                matches_changed: true,
                online: true,
                flash: Some(i18n::t_args(
                    "live.toast_new_replay",
                    &[("map", map.unwrap_or(&fallback))],
                )),
                ..Effects::default()
            }
        }
        // i18n-ignore
        "patch.new" => {
            let fallback = i18n::t("live.patch_fallback");
            Effects {
                patches_changed: true,
                online: true,
                new_patch: true,
                flash: Some(i18n::t_args(
                    "live.toast_new_patch",
                    &[("name", name.unwrap_or(&fallback))],
                )),
                ..Effects::default()
            }
        }
        // React also flashed "new replay" here, by mistake: a draft change is not a replay
        // i18n-ignore
        "draft.updated" => Effects {
            draft_changed: true,
            online: true,
            ..Effects::default()
        },
        // i18n-ignore
        "cast.updated" => Effects {
            cast_changed: true,
            ..Effects::default()
        },
        // i18n-ignore
        "live.updated" => Effects {
            live_changed: true,
            ..Effects::default()
        },
        // i18n-ignore
        "lobby.detected" => Effects {
            lobby_changed: true,
            online: true,
            flash: Some(i18n::t("live.toast_lobby")),
            // i18n-ignore
            flash_to: Some("/companion"),
            ..Effects::default()
        },
        // i18n-ignore
        "lobby.updated" => Effects {
            lobby_changed: true,
            ..Effects::default()
        },
        _ => Effects::default(),
    }
}

/// After a reconnection the events missed in between are lost: matches, cast and draft are read again
/// (`reopenInvalidations`). Nothing after the first connection.
pub fn reopen_effects(had_disconnect: bool) -> Effects {
    Effects {
        matches_changed: had_disconnect,
        cast_changed: had_disconnect,
        draft_changed: had_disconnect,
        lobby_changed: had_disconnect,
        ..Effects::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_parsed_match_refreshes_lists_and_flashes_the_map() {
        let e = effects("match.parsed", Some("Cursed Hollow"), None);
        assert!(e.matches_changed && e.online);
        assert_eq!(
            e.flash.as_deref(),
            Some("● new replay — Cursed Hollow added")
        );
        assert_eq!(
            effects("match.parsed", None, None).flash.as_deref(),
            Some("● new replay — match added")
        );
    }

    #[test]
    fn a_new_patch_marks_the_tab_and_flashes_its_name() {
        let e = effects("patch.new", None, Some("2026.11 Patch"));
        assert!(e.patches_changed && e.new_patch);
        assert_eq!(e.flash.as_deref(), Some("🆕 new patch — 2026.11 Patch"));
        assert_eq!(
            effects("patch.new", None, None).flash.as_deref(),
            Some("🆕 new patch — patch notes")
        );
    }

    #[test]
    fn cast_and_live_signals_are_silent() {
        assert_eq!(
            effects("cast.updated", None, None),
            Effects {
                cast_changed: true,
                ..Effects::default()
            }
        );
        let l = effects("live.updated", None, None);
        assert!(l.live_changed && l.flash.is_none() && !l.online);
        assert_eq!(effects("poll", None, None), Effects::default());
        assert!(effects("draft.updated", None, None).flash.is_none());
    }

    #[test]
    fn lobby_events_refresh_companion_and_flash_only_on_detected() {
        let d = effects("lobby.detected", None, None);
        assert!(d.lobby_changed && d.online && d.flash.is_some());
        assert_eq!(d.flash_to, Some("/companion"));
        let u = effects("lobby.updated", None, None);
        assert!(u.lobby_changed && u.flash.is_none() && u.flash_to.is_none());
    }

    #[test]
    fn reconnect_rereads_matches_cast_and_draft_without_a_toast() {
        assert_eq!(reopen_effects(false), Effects::default());
        let e = reopen_effects(true);
        assert!(
            e.matches_changed
                && e.cast_changed
                && e.draft_changed
                && e.lobby_changed
                && e.flash.is_none()
        );
    }
}
