//! ARAM maps (supported in hots-parser 7.56.1+ via `ARAMMaps` and `MapType`):
//! validate sound structural invariants alongside field-by-field parity.

#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::Path;

#[test]
fn aram_map_parses_with_sane_structure() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/silver-city-aram.StormReplay");
    let out = storm_stats::process_replay(&path, "silver-city-aram.StormReplay");
    assert_eq!(out.status, 1, "ARAM map rejected (status {})", out.status);
    let json = out.to_json();

    let m = &json["match"];
    assert_eq!(m["map"], "Silver City", "map wrongly resolved");
    // ARAM = no PvE objective: `{type, events: []}`, firstObjective null
    assert_eq!(
        m["objective"],
        serde_json::json!({"type": "Silver City", "events": []})
    );
    assert!(
        m["firstObjective"].is_null(),
        "ARAM must not have a firstObjective"
    );
    let tds = m["takedowns"].as_array().expect("takedowns array");
    assert!(!tds.is_empty(), "takedowns absents");
    for td in tds {
        assert!(
            td["victim"]["killedBy"]["player"].is_string(),
            "victim.killedBy.player missing"
        );
        assert!(
            td["victim"]["killedBy"]["hero"].is_string(),
            "victim.killedBy.hero missing"
        );
    }
    assert!(m["teams"]["0"]["stats"].is_object(), "team stats missing");

    let players = m["winner"].as_i64();
    assert!(
        players == Some(0) || players == Some(1),
        "vainqueur invalide"
    );

    let ps = json["players"].as_object().expect("players");
    assert_eq!(ps.len(), 10, "expected 10 players");
    let wins = ps.values().filter(|p| p["win"] == true).count();
    assert_eq!(wins, 5, "attendu 5 vainqueurs");
    let mut saw_killer_loop = false;
    for p in ps.values() {
        assert!(!p["hero"].as_str().unwrap_or("").is_empty(), "empty hero");
        // the full score screen must be present (universal path)
        assert!(p["gameStats"]["Takedowns"].is_number(), "gameStats absent");
        if let Some(units) = p["units"].as_object() {
            for u in units.values() {
                if let Some(lives) = u["lives"].as_array() {
                    for life in lives {
                        if life.get("died").is_some_and(|v| v.is_number())
                            && life.get("killerLoop").is_some_and(|v| v.is_number())
                        {
                            saw_killer_loop = true;
                        }
                    }
                }
            }
        }
    }
    assert!(
        saw_killer_loop,
        "dead hero unit life must include killerLoop"
    );
}
