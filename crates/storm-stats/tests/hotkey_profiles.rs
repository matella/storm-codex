//! storm-codex extension: `Output::hotkey_profiles` (SUserOptionsEvent.m_hotkeyProfile per toon).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

#[test]
fn profils_de_raccourcis_extraits_par_toon() {
    let replay = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../storm-replay/tests/data/2026-06-09 20.35.02 Industrial District.StormReplay");
    assert!(
        replay.exists(),
        "committed fixture missing: {}",
        replay.display()
    );
    let out = storm_stats::process_replay(
        &replay,
        "2026-06-09 20.35.02 Industrial District.StormReplay",
    );
    assert_eq!(
        out.status,
        storm_stats::constants::status::OK,
        "replay must parse cleanly"
    );
    let players = out.players.as_ref().expect("players present");
    assert!(!out.hotkey_profiles.is_empty(), "at least one profile read");
    for toon in out.hotkey_profiles.keys() {
        assert!(
            players.contains_key(toon),
            "profile attached to a known player"
        );
    }
}
