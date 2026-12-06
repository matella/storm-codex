//! storm-codex extension: `Output::actions` (number of `SCmdEvent` commands per toon, game in progress).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

#[test]
fn commandes_comptees_par_toon_et_plausibles() {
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
    assert!(!out.actions.is_empty(), "at least one player counted");
    let length = out
        .match_
        .as_ref()
        .and_then(|m| m.get("length"))
        .and_then(serde_json::Value::as_f64)
        .expect("game duration");
    for (toon, n) in &out.actions {
        assert!(
            players.contains_key(toon),
            "count attached to a known player"
        );
        let apm = *n as f64 / (length / 60.0);
        assert!(
            (5.0..=600.0).contains(&apm),
            "plausible APM, saw {apm} for {toon}"
        );
    }
}
