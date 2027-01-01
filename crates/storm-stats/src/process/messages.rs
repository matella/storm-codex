//! Game messages (chat, pings, BM) and taunts.

use super::*;

/// Messages (parser.js:2214-2247) + BM detection via game events (2249-2346).
/// Decodes the game events (~100k/replay) only once.
#[allow(clippy::too_many_arguments)]
pub(super) fn process_messages_and_bm(
    data: &Ctx<'_>,
    match_: &mut Map<String, J>,
    players: &mut Map<String, J>,
    player_lobby_id: &HashMap<String, String>,
    player_lobby_id_i64: &HashMap<i64, String>,
    loop_game_start: f64,
    hotkey_profiles: &mut HashMap<String, String>,
    actions: &mut HashMap<String, i64>,
) -> R<()> {
    let loop_to_sec = |loop_: f64| (loop_ - loop_game_start) / 16.0;
    let team_of = |players: &Map<String, J>, handle: &str| -> J {
        players
            .get(handle)
            .and_then(|p| get(p, &["team"]).cloned())
            .unwrap_or(J::Null)
    };

    // --- messages (replay.message.events) ---
    let messages = data.replay.message_events().map_err(Abort::from)?;
    let mtype_loading = rt_int("MessageType", "LoadingProgress");
    let mtype_ping = rt_int("MessageType", "Ping");
    let mtype_chat = rt_int("MessageType", "Chat");
    let mtype_announce = rt_int("MessageType", "PlayerAnnounce");
    let mut msgs: Vec<J> = Vec::new();
    for m in &messages {
        let mtype = vget_field(m, "_eventid").and_then(SV::as_int);
        if mtype == Some(mtype_loading) {
            continue;
        }
        // `!(m_userId in playerLobbyID)` → skip non-players (observers)
        let user_key = vprop(vget(m, &["_userid", "m_userId"]));
        let Some(player) = player_lobby_id.get(&user_key) else {
            continue;
        };
        let mut msg = Map::new();
        msg.insert("type".into(), vjval_opt(vget_field(m, "_eventid")));
        msg.insert("player".into(), J::from(player.as_str()));
        msg.insert("team".into(), team_of(players, player));
        msg.insert("recipient".into(), vjval_opt(vget_field(m, "m_recipient")));
        // JS order: type, player, team, recipient, loop, time, then payload
        let loop_sv = vget_field(m, "_gameloop");
        let time = loop_to_sec(vnum(loop_sv));
        msg.insert("loop".into(), vjval_opt(loop_sv));
        msg.insert("time".into(), jnum(time));
        if mtype == Some(mtype_ping) {
            // NB: m_point.x/y follow the Blizzard decoder; hots-parser (GaryIrick port)
            // differs on the signed interpretation (documented tolerance).
            msg.insert(
                "point".into(),
                json!({
                    "x": vjval_opt(vget(m, &["m_point", "x"])),
                    "y": vjval_opt(vget(m, &["m_point", "y"])),
                }),
            );
        } else if mtype == Some(mtype_chat) {
            msg.insert("text".into(), vjval_opt(vget_field(m, "m_string")));
        } else if mtype == Some(mtype_announce) {
            msg.insert(
                "announcement".into(),
                vjval_opt(vget_field(m, "m_announcement")),
            );
        }
        msgs.push(J::Object(msg));
    }
    match_.insert("messages".into(), J::Array(msgs));

    // --- game events: b-step chains + taunts/dances (eventid 27) ---
    let build = match_
        .get("version")
        .and_then(|v| get(v, &["m_build"]))
        .and_then(J::as_f64)
        .unwrap_or(f64::NAN);
    // abilLink of the "b" action per build range (parser.js:2261-2284)
    let b_abil_link: f64 = if build < 61872.0 {
        200.0
    } else if build < 68740.0 {
        119.0
    } else if build < 70682.0 {
        116.0
    } else if build < 77525.0 {
        112.0
    } else if build < 79033.0 {
        114.0
    } else {
        115.0
    };
    let taunt_abil_link: f64 = if build < 68740.0 { 19.0 } else { 22.0 };
    const BSTEP_FRAME_THRESHOLD: f64 = 8.0;

    // Zero-allocation fast visit of `SUserOptionsEvent` (7) and `SCmdEvent` (27).
    // playerBSeq: handle → sequences of (gameloop, m_sequence)
    let mut player_bseq: HashMap<String, Vec<Vec<(f64, f64)>>> = HashMap::new();
    // Count actions by numeric `m_userId` inside the ~100k-event hot loop, then map once.
    let mut actions_by_uid: HashMap<i64, i64> = HashMap::new();
    // a "JS exception" during the visit is captured here (the closure cannot `?`)
    let mut abort: Option<Abort> = None;
    data.replay
        .visit_game_events_fast(|ev| match ev {
            storm_replay::FastGameEvent::UserOptions {
                user_id,
                hotkey_profile,
                ..
            } => {
                // SUserOptionsEvent (gameloop 0): the player's hotkey profile, outside Node parity
                // (stored separately, not in the player documents).
                if let (Some(u), Some(p)) = (user_id, hotkey_profile) {
                    if let Some(toon) = player_lobby_id_i64.get(&u) {
                        hotkey_profiles
                            .insert(toon.clone(), String::from_utf8_lossy(p).into_owned());
                    }
                }
            }
            storm_replay::FastGameEvent::Cmd {
                gameloop: gameloop_i64,
                user_id,
                abil_link,
                abil_cmd_index,
                sequence,
            } => {
                if abort.is_some() {
                    return;
                }
                // APM: every player `SCmdEvent` after the start of the game counts as an action
                // (moves, attacks, abilities, items). Counted before the `m_abil` filter below.
                if gameloop_i64 as f64 >= loop_game_start {
                    if let Some(u) = user_id {
                        *actions_by_uid.entry(u).or_default() += 1;
                    }
                }
                let Some(abil_link) = abil_link.map(|v| v as f64) else {
                    return;
                };
                if abil_link == b_abil_link {
                    // "b" chain: id = playerLobbyID[playerID] (undefined → key "undefined")
                    let gameloop = gameloop_i64 as f64;
                    let id = user_id
                        .and_then(|u| player_lobby_id_i64.get(&u))
                        .or_else(|| {
                            user_id
                                .is_none()
                                .then(|| player_lobby_id.get("undefined"))
                                .flatten()
                        })
                        .map_or("undefined", String::as_str);
                    let seq = sequence.map_or(f64::NAN, |v| v as f64);
                    let seqs = if let Some(s) = player_bseq.get_mut(id) {
                        s
                    } else {
                        player_bseq.entry(id.to_owned()).or_default()
                    };
                    if let Some(&(cur_loop, cur_sequence)) = seqs.last().and_then(|s| s.last()) {
                        if (cur_loop - gameloop).abs() <= BSTEP_FRAME_THRESHOLD
                            && (cur_sequence - seq).abs() > 1.0
                        {
                            let last = seqs.len() - 1;
                            seqs[last].push((gameloop, seq));
                        } else {
                            seqs.push(vec![(gameloop, seq)]);
                        }
                    } else {
                        seqs.push(vec![(gameloop, seq)]);
                    }
                } else if abil_link == taunt_abil_link {
                    // taunt (abilCmdIndex 4) or dance (3) — players[id] undefined → throw (JS catch)
                    let Some(id) =
                        user_id
                            .and_then(|u| player_lobby_id_i64.get(&u))
                            .or_else(|| {
                                user_id
                                    .is_none()
                                    .then(|| player_lobby_id.get("undefined"))
                                    .flatten()
                            })
                    else {
                        abort = Some(Abort::Throw("taunt/dance: player not mapped".into()));
                        return;
                    };
                    let cmd = abil_cmd_index.map_or(f64::NAN, |v| v as f64);
                    let field = if cmd == 4.0 {
                        Some("taunts")
                    } else if cmd == 3.0 {
                        Some("dances")
                    } else {
                        None
                    };
                    if let Some(field) = field {
                        let gameloop = gameloop_i64 as f64;
                        let obj = json!({
                            "loop": jnum(gameloop), "time": jnum(loop_to_sec(gameloop)),
                            "kills": 0, "deaths": 0,
                        });
                        match players
                            .get_mut(id.as_str())
                            .and_then(J::as_object_mut)
                            .and_then(|p| p.get_mut(field))
                            .and_then(J::as_array_mut)
                        {
                            Some(a) => a.push(obj),
                            None => {
                                abort =
                                    Some(Abort::Throw(format!("taunt/dance: unknown player {id}")))
                            }
                        }
                    }
                }
            }
        })
        .map_err(Abort::from)?;
    if let Some(a) = abort {
        return Err(a);
    }
    for (uid, count) in actions_by_uid {
        if let Some(toon) = player_lobby_id_i64.get(&uid) {
            *actions.entry(toon.clone()).or_default() += count;
        }
    }
    process_taunt_data(match_, players, &player_bseq)?;
    Ok(())
}

/// Kills/deaths context of the bsteps/taunts/voiceLines/sprays/dances (parser.js:2460-2592).
/// Faithfully reproduces the bug: the `dances` loop is nested in the `sprays` loop,
/// so the dances only get their context if the player has ≥ 1 spray, and the accumulation
/// is repeated `sprays.length` times.
pub(super) fn process_taunt_data(
    match_: &Map<String, J>,
    players: &mut Map<String, J>,
    player_bseq: &HashMap<String, Vec<Vec<(f64, f64)>>>,
) -> R<()> {
    // pre-extracted takedowns: (loop, victim.player, [killer.player])
    let takedowns: Vec<(f64, J, Vec<J>)> = match_
        .get("takedowns")
        .and_then(J::as_array)
        .map(|arr| {
            arr.iter()
                .map(|td| {
                    let loop_ = js_number(get(td, &["loop"]));
                    let victim = get(td, &["victim", "player"]).cloned().unwrap_or(J::Null);
                    let killers = get(td, &["killers"])
                        .and_then(J::as_array)
                        .map(|ks| {
                            ks.iter()
                                .map(|k| get(k, &["player"]).cloned().unwrap_or(J::Null))
                                .collect()
                        })
                        .unwrap_or_default();
                    (loop_, victim, killers)
                })
                .collect()
        })
        .unwrap_or_default();

    // counts (deaths, kills) in a [min, max] window for a given player
    let context = |min: f64, max: f64, id: &str| -> (i64, i64) {
        let idj = J::from(id);
        let (mut kills, mut deaths) = (0i64, 0i64);
        for (time, victim, killers) in &takedowns {
            if min <= *time && *time <= max {
                if js_strict_eq(Some(victim), Some(&idj)) {
                    deaths += 1;
                }
                if killers.iter().any(|k| js_strict_eq(Some(k), Some(&idj))) {
                    kills += 1;
                }
            }
        }
        (kills, deaths)
    };

    // bsteps (id order has no effect: each id writes into a distinct player)
    for (id, seqs) in player_bseq {
        for seq in seqs {
            if seq.len() > 2 {
                let start = seq[0].0;
                let stop = seq[seq.len() - 1].0;
                let (kills, deaths) = context(start - 80.0, stop + 80.0, id);
                let bstep = json!({
                    "start": jnum(start), "stop": jnum(stop), "duration": jnum(stop - start),
                    "kills": kills, "deaths": deaths,
                });
                players
                    .get_mut(id)
                    .and_then(J::as_object_mut)
                    .and_then(|p| p.get_mut("bsteps"))
                    .and_then(J::as_array_mut)
                    .ok_or_else(|| Abort::Throw(format!("bsteps: unknown player {id}")))?
                    .push(bstep);
            }
        }
    }

    // taunts / voiceLines / sprays(+nested dances) — player insertion order
    let order: Vec<String> = players.keys().cloned().collect();
    for id in &order {
        // collect the loops per category (immutable borrow first, write afterwards)
        let (taunt_loops, voice_loops, spray_loops, dance_loops) = {
            let p = players.get(id).and_then(J::as_object);
            let loops = |p: Option<&Map<String, J>>, field: &str| -> Vec<f64> {
                p.and_then(|p| p.get(field))
                    .and_then(J::as_array)
                    .map(|a| a.iter().map(|e| js_number(get(e, &["loop"]))).collect())
                    .unwrap_or_default()
            };
            (
                loops(p, "taunts"),
                loops(p, "voiceLines"),
                loops(p, "sprays"),
                loops(p, "dances"),
            )
        };

        let apply = |players: &mut Map<String, J>, field: &str, i: usize, k: i64, d: i64| {
            if let Some(ev) = players
                .get_mut(id)
                .and_then(J::as_object_mut)
                .and_then(|p| p.get_mut(field))
                .and_then(J::as_array_mut)
                .and_then(|a| a.get_mut(i))
                .and_then(J::as_object_mut)
            {
                if let Some(kn) = ev.get("kills").and_then(J::as_i64) {
                    ev.insert("kills".into(), J::from(kn + k));
                }
                if let Some(dn) = ev.get("deaths").and_then(J::as_i64) {
                    ev.insert("deaths".into(), J::from(dn + d));
                }
            }
        };

        for (i, &t) in taunt_loops.iter().enumerate() {
            let (k, d) = context(t - 80.0, t + 80.0, id); // |x|<=80 ⇔ symmetric window
                                                          // parser.js uses Math.abs(tauntTime - time) <= 80 (same window)
            apply(players, "taunts", i, k, d);
        }
        for (i, &t) in voice_loops.iter().enumerate() {
            let (k, d) = context(t - 80.0, t + 80.0, id);
            apply(players, "voiceLines", i, k, d);
        }
        for (i, &s) in spray_loops.iter().enumerate() {
            let (k, d) = context(s - 80.0, s + 80.0, id);
            apply(players, "sprays", i, k, d);
            // BUG reproduced: nested dances loop → runs for EACH spray
            for (j, &dl) in dance_loops.iter().enumerate() {
                let (k, d) = context(dl - 80.0, dl + 80.0, id);
                apply(players, "dances", j, k, d);
            }
        }
    }
    Ok(())
}
