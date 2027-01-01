//! Integration tests on the committed mini-corpus (3 replays, `tests/data/`).
//! Each replay must deliver its 7 streams with 5v5 game invariants.

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use storm_replay::{Replay, Value};

fn mini_corpus() -> Vec<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "StormReplay"))
        .collect();
    files.sort();
    assert_eq!(files.len(), 3, "mini-corpus incomplet");
    files
}

#[test]
fn seven_streams_decode_with_invariants() {
    for path in mini_corpus() {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let replay = Replay::open(&path).unwrap_or_else(|e| panic!("{name}: open: {e}"));

        // header
        assert!(
            replay.header.base_build > 90_000,
            "{name}: build {}",
            replay.header.base_build
        );
        assert!(
            replay.header.elapsed_game_loops > 0,
            "{name}: zero duration"
        );

        // details (typed view)
        let details = replay
            .details()
            .unwrap_or_else(|e| panic!("{name}: details: {e}"));
        assert!(!details.title.is_empty(), "{name}: empty map");
        assert_eq!(details.players.len(), 10, "{name}: players");
        assert_eq!(
            details.players.iter().filter(|p| p.result == 1).count(),
            5,
            "{name}: vainqueurs"
        );
        for p in &details.players {
            assert!(
                !p.name.is_empty() && !p.hero.is_empty(),
                "{name}: incomplete player"
            );
            assert!(
                p.toon_handle.contains("-Hero-"),
                "{name}: toon {}",
                p.toon_handle
            );
        }

        // initdata
        let initdata = replay
            .initdata_raw()
            .unwrap_or_else(|e| panic!("{name}: initdata: {e}"));
        assert!(
            initdata.field("m_syncLobbyState").is_some(),
            "{name}: initdata without m_syncLobbyState"
        );

        // attributes
        let attrs = replay
            .attributes()
            .unwrap_or_else(|e| panic!("{name}: attributes: {e}"));
        assert!(!attrs.scopes.is_empty(), "{name}: empty attributes");

        // tracker events
        let tracker = replay
            .tracker_events()
            .unwrap_or_else(|e| panic!("{name}: tracker: {e}"));
        assert!(
            tracker.len() > 1_000,
            "{name}: {} tracker events",
            tracker.len()
        );
        let has = |events: &[Value], suffix: &str| {
            events.iter().any(|e| {
                e.field("_event")
                    .and_then(Value::as_str_lossy)
                    .is_some_and(|n| n.ends_with(suffix))
            })
        };
        assert!(has(&tracker, "SScoreResultEvent"), "{name}: no final score");
        assert!(has(&tracker, "SStatGameEvent"), "{name}: no stat events");

        // game events (the largest stream)
        let game = replay
            .game_events()
            .unwrap_or_else(|e| panic!("{name}: game events: {e}"));
        assert!(
            game.len() > tracker.len(),
            "{name}: {} game events",
            game.len()
        );

        // message events (may be empty if nobody talked/pinged — decoding without error is enough)
        let _messages = replay
            .message_events()
            .unwrap_or_else(|e| panic!("{name}: messages: {e}"));

        // mini-corpus ⊂ builds known at generation time… unless newer than the
        // tables: the fallback must then be flagged, never silent.
        if let Some((asked, used)) = replay.protocol_fallback() {
            assert!(
                asked > used,
                "{name}: inconsistent fallback {asked}->{used}"
            );
        }
    }
}

#[test]
fn filtered_tracker_and_fast_game_events_match_full_decode() {
    for path in mini_corpus() {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let replay = Replay::open(&path).unwrap_or_else(|e| panic!("{name}: open: {e}"));

        let keep = |eid: i64| matches!(eid, 1 | 2 | 3 | 4 | 6 | 7 | 8 | 10 | 11 | 12 | 13);
        let full_tracker: Vec<Value> = replay
            .tracker_events()
            .unwrap()
            .into_iter()
            .filter(|ev| {
                ev.field("_eventid")
                    .and_then(Value::as_int)
                    .is_some_and(keep)
            })
            .collect();
        let mut fast_tracker = Vec::new();
        replay
            .visit_tracker_events_filtered(keep, |ev| fast_tracker.push(ev))
            .unwrap();
        assert_eq!(
            fast_tracker, full_tracker,
            "{name}: tracker filter mismatch"
        );

        let mut expected_game = Vec::new();
        replay
            .visit_game_events_filtered(
                |eid| eid == 7 || eid == 27,
                |ev| {
                    let eid = ev.field("_eventid").and_then(Value::as_int);
                    let gameloop = ev.field("_gameloop").and_then(Value::as_int).unwrap();
                    let user_id = ev
                        .get_path(&["_userid", "m_userId"])
                        .and_then(Value::as_int);
                    if eid == Some(7) {
                        let hk = ev
                            .field("m_hotkeyProfile")
                            .and_then(Value::as_blob)
                            .map(<[u8]>::to_vec);
                        expected_game.push((7i64, gameloop, user_id, hk, None, None, None));
                    } else {
                        let abil = ev.field("m_abil");
                        let link = abil
                            .and_then(|a| a.field("m_abilLink"))
                            .and_then(Value::as_int);
                        let cmd = abil
                            .and_then(|a| a.field("m_abilCmdIndex"))
                            .and_then(Value::as_int);
                        let seq = ev.field("m_sequence").and_then(Value::as_int);
                        expected_game.push((27i64, gameloop, user_id, None, link, cmd, seq));
                    }
                },
            )
            .unwrap();

        let mut actual_game = Vec::new();
        replay
            .visit_game_events_fast(|ev| match ev {
                storm_replay::FastGameEvent::UserOptions {
                    gameloop,
                    user_id,
                    hotkey_profile,
                } => actual_game.push((
                    7i64,
                    gameloop,
                    user_id,
                    hotkey_profile.map(<[u8]>::to_vec),
                    None,
                    None,
                    None,
                )),
                storm_replay::FastGameEvent::Cmd {
                    gameloop,
                    user_id,
                    abil_link,
                    abil_cmd_index,
                    sequence,
                } => actual_game.push((
                    27i64,
                    gameloop,
                    user_id,
                    None,
                    abil_link,
                    abil_cmd_index,
                    sequence,
                )),
            })
            .unwrap();
        assert_eq!(
            actual_game, expected_game,
            "{name}: fast game events mismatch"
        );
    }
}
