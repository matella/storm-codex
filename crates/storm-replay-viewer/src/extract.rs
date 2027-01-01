use crate::model::*;
use crate::Error;
use std::collections::{HashMap, HashSet};
use storm_replay::{Replay, Value};

const EPS: f64 = 0.004;

pub(crate) fn loop_to_sec(gameloop: i64) -> f64 {
    (gameloop as f64 - LOOP_OFFSET as f64) / LOOPS_PER_SEC
}

pub(crate) fn build(replay: &Replay) -> Result<ViewerModel, Error> {
    Ok(build_and_toons(replay)?.0)
}

pub(crate) fn build_and_toons(replay: &Replay) -> Result<(ViewerModel, Vec<(i64, String)>), Error> {
    let tracker = replay.tracker_events()?;
    let details = replay.details()?;

    let mut slot_to_team: HashMap<i64, i64> = HashMap::new();
    let mut slot_to_toon: HashMap<i64, String> = HashMap::new();
    for p in &details.players {
        if let Some(slot) = p.working_set_slot_id {
            slot_to_team.insert(slot, p.team_id);
            slot_to_toon.insert(slot, p.toon_handle.clone());
        }
    }

    // Pass 1 over tracker: map size, unit(tagIndex)->(player, isHero), pending structures,
    // user_to_player, player_team, and playerId->toon_handle.
    let mut ms_xy: Option<(f64, f64)> = None;
    let mut unit_player: HashMap<i64, (i64, bool)> = HashMap::new();
    let mut pending_structures: Vec<(i64, &'static str, i64, i64, i64, i64)> = Vec::new();
    let mut user_to_player: HashMap<i64, i64> = HashMap::new();
    let mut player_team: HashMap<i64, i64> = HashMap::new();
    let mut toons: Vec<(i64, String)> = Vec::new();

    for e in &tracker {
        match event_name(e) {
            "SStatGameEvent" => {
                if ms_xy.is_none()
                    && e.field("m_eventName").and_then(Value::as_str) == Some("GameStart")
                {
                    ms_xy = parse_map_size(e);
                }
            }
            "SUnitBornEvent" => {
                let p = field_int(e, "m_controlPlayerId").unwrap_or(0);
                if !(1..=12).contains(&p) {
                    continue;
                }
                let type_name = e.field("m_unitTypeName").and_then(Value::as_str);
                if let Some(idx) = field_int(e, "m_unitTagIndex") {
                    let is_hero = type_name.is_some_and(|n| n.starts_with("Hero"));
                    unit_player.insert(idx, (p, is_hero));
                }
                if p == 11 || p == 12 {
                    if let Some(type_name) = type_name {
                        let is_structure = (type_name.starts_with("Town")
                            || type_name.starts_with("KingsCore")
                            || type_name.starts_with("HallOfStorms"))
                            && !type_name.contains("Destroyed");
                        if is_structure {
                            let team = if p == 11 { 0 } else { 1 };
                            let kind = if type_name.contains("Core") {
                                "core"
                            } else if type_name.starts_with("TownTownHall") {
                                "fort"
                            } else if type_name.contains("Tower") {
                                "tower"
                            } else if type_name.starts_with("TownWall") {
                                "wall"
                            } else if type_name.starts_with("TownGate") {
                                "gate"
                            } else if type_name.starts_with("TownMoonwell") {
                                "well"
                            } else {
                                "other"
                            };
                            let x = field_int(e, "m_x").unwrap_or(0);
                            let y = field_int(e, "m_y").unwrap_or(0);
                            let idx = field_int(e, "m_unitTagIndex").unwrap_or(-1);
                            let recycle = field_int(e, "m_unitTagRecycle").unwrap_or(-1);
                            pending_structures.push((team, kind, x, y, idx, recycle));
                        }
                    }
                }
            }
            "SPlayerSetupEvent" => {
                if let Some(pid) = field_int(e, "m_playerId") {
                    if (1..=10).contains(&pid) {
                        if let Some(uid) = field_int(e, "m_userId") {
                            user_to_player.insert(uid, pid);
                        }
                    }
                    if let Some(slot) = field_int(e, "m_slotId") {
                        if let Some(&team) = slot_to_team.get(&slot) {
                            player_team.insert(pid, team);
                        }
                        if let Some(toon) = slot_to_toon.get(&slot) {
                            toons.push((pid, toon.clone()));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    toons.sort_by_key(|(p, _)| *p);

    let (msx, msy) = ms_xy.ok_or(Error::Missing("MapSize"))?;
    let (map_w, map_h) = (msx / FIXED, msy / FIXED); // in tiles
    let norm_tile = |x: i64, y: i64| (x as f64 / map_w, y as f64 / map_h);
    // Game coords (TargetPoint) = tiles ×4096, msx/msy also ×4096 → the 4096 factor cancels out.
    let norm_world = |x: i64, y: i64| (x as f64 / msx, y as f64 / msy);

    // Build structures + (tagIndex, tagRecycle) lookup before Pass 2.
    let mut structures: Vec<Structure> = Vec::with_capacity(pending_structures.len());
    let mut tag_to_structure: HashMap<(i64, i64), usize> =
        HashMap::with_capacity(pending_structures.len());
    for (team, kind, x, y, idx, recycle) in pending_structures {
        let (nx, ny) = norm_tile(x, y);
        tag_to_structure.insert((idx, recycle), structures.len());
        structures.push(Structure {
            team,
            kind: kind.to_string(),
            x: q3(nx.clamp(0.0, 1.0)),
            y: q3(ny.clamp(0.0, 1.0)),
            destroyed_at: None,
        });
    }

    // Pass 2 over tracker: positions, hero life intervals, hero deaths, structure destructions,
    // camp captures, and team level-ups.
    const MINION_CAP: usize = 15000;
    const MINION_TIME_BUCKET_SEC: f64 = 2.0;
    let mut samples: HashMap<i64, Vec<Sample>> = HashMap::new();
    let mut minions: Vec<MinionSample> = Vec::new();
    let mut minion_seen: HashSet<(i64, i64, i64, i64)> = HashSet::new();
    let mut minion_seen_count: u64 = 0; // non-hero units met (before dedup), for the truncation warning
    let mut minion_truncated = false;
    let mut life: HashMap<i64, Vec<Interval>> = HashMap::new();
    let mut open_from: HashMap<i64, f64> = HashMap::new();
    let mut deaths: Vec<Death> = Vec::new();
    let mut camp_events: Vec<FeedEvent> = Vec::new();
    let mut level_first_t: HashMap<(i64, i64), f64> = HashMap::new(); // (team, level) → earliest t

    for e in &tracker {
        match event_name(e) {
            "SUnitBornEvent" | "SUnitRevivedEvent" => {
                let Some(idx) = field_int(e, "m_unitTagIndex") else {
                    continue;
                };
                if let Some(&(p, true)) = unit_player.get(&idx) {
                    let t = loop_to_sec(field_int(e, "_gameloop").unwrap_or(0));
                    open_from.entry(p).or_insert(t);
                }
            }
            "SUnitPositionsEvent" => {
                let Some(items) = e.field("m_items").and_then(Value::as_array) else {
                    continue;
                };
                let t = loop_to_sec(field_int(e, "_gameloop").unwrap_or(0));
                let mut idx = field_int(e, "m_firstUnitIndex").unwrap_or(0);
                // Fast path: all items are integers (avoid allocating Vec<i64> per event).
                if items.iter().all(|v| v.as_int().is_some()) {
                    for tri in items.as_chunks::<3>().0 {
                        let (Some(d), Some(rx), Some(ry)) =
                            (tri[0].as_int(), tri[1].as_int(), tri[2].as_int())
                        else {
                            break;
                        };
                        let Some(next_idx) = idx.checked_add(d) else {
                            break;
                        };
                        idx = next_idx;
                        match unit_player.get(&idx) {
                            Some(&(p, true)) => {
                                let (x, y) = norm_tile(rx, ry);
                                samples.entry(p).or_default().push(Sample {
                                    t,
                                    x: q3(x),
                                    y: q3(y),
                                    exact: true,
                                });
                            }
                            Some(&(p, false)) => {
                                minion_seen_count += 1;
                                if minions.len() >= MINION_CAP {
                                    minion_truncated = true;
                                    continue;
                                }
                                let team = match p {
                                    11 => 0,
                                    12 => 1,
                                    _ => -1,
                                };
                                let (x, y) = norm_tile(rx, ry);
                                let (qx, qy) = (q3(x.clamp(0.0, 1.0)), q3(y.clamp(0.0, 1.0)));
                                let gx = (qx * 64.0).floor() as i64;
                                let gy = (qy * 64.0).floor() as i64;
                                let tbucket = (t / MINION_TIME_BUCKET_SEC).floor() as i64;
                                if minion_seen.insert((gx, gy, team, tbucket)) {
                                    minions.push(MinionSample {
                                        t,
                                        x: qx,
                                        y: qy,
                                        team,
                                    });
                                }
                            }
                            None => {}
                        }
                    }
                } else {
                    let ints: Vec<i64> = items.iter().filter_map(Value::as_int).collect();
                    for tri in ints.as_chunks::<3>().0 {
                        let Some(next_idx) = idx.checked_add(tri[0]) else {
                            break;
                        };
                        idx = next_idx;
                        match unit_player.get(&idx) {
                            Some(&(p, true)) => {
                                let (x, y) = norm_tile(tri[1], tri[2]);
                                samples.entry(p).or_default().push(Sample {
                                    t,
                                    x: q3(x),
                                    y: q3(y),
                                    exact: true,
                                });
                            }
                            Some(&(p, false)) => {
                                minion_seen_count += 1;
                                if minions.len() >= MINION_CAP {
                                    minion_truncated = true;
                                    continue;
                                }
                                let team = match p {
                                    11 => 0,
                                    12 => 1,
                                    _ => -1,
                                };
                                let (x, y) = norm_tile(tri[1], tri[2]);
                                let (qx, qy) = (q3(x.clamp(0.0, 1.0)), q3(y.clamp(0.0, 1.0)));
                                let gx = (qx * 64.0).floor() as i64;
                                let gy = (qy * 64.0).floor() as i64;
                                let tbucket = (t / MINION_TIME_BUCKET_SEC).floor() as i64;
                                if minion_seen.insert((gx, gy, team, tbucket)) {
                                    minions.push(MinionSample {
                                        t,
                                        x: qx,
                                        y: qy,
                                        team,
                                    });
                                }
                            }
                            None => {}
                        }
                    }
                }
            }
            "SUnitDiedEvent" => {
                let idx_opt = field_int(e, "m_unitTagIndex");
                let recycle = field_int(e, "m_unitTagRecycle").unwrap_or(-1);
                let struct_idx = idx_opt.unwrap_or(-1);
                let mut t_cached: Option<f64> = None;
                if let Some(&i) = tag_to_structure.get(&(struct_idx, recycle)) {
                    let t = loop_to_sec(field_int(e, "_gameloop").unwrap_or(0));
                    t_cached = Some(t);
                    structures[i].destroyed_at = Some(t);
                }
                let Some(idx) = idx_opt else {
                    continue;
                };
                let Some(&(victim_player_id, true)) = unit_player.get(&idx) else {
                    continue;
                };
                let t =
                    t_cached.unwrap_or_else(|| loop_to_sec(field_int(e, "_gameloop").unwrap_or(0)));
                if let Some(from) = open_from.remove(&victim_player_id) {
                    life.entry(victim_player_id)
                        .or_default()
                        .push(Interval { from, to: t });
                }
                let x = field_int(e, "m_x").unwrap_or(0);
                let y = field_int(e, "m_y").unwrap_or(0);
                let (nx, ny) = norm_tile(x, y);
                let killer = field_int(e, "m_killerPlayerId");
                let killer_player_id = killer.filter(|k| (1..=10).contains(k));
                deaths.push(Death {
                    t,
                    x: q3(nx.clamp(0.0, 1.0)),
                    y: q3(ny.clamp(0.0, 1.0)),
                    victim_player_id,
                    killer_player_id,
                });
            }
            "SStatGameEvent" => {
                match e.field("m_eventName").and_then(Value::as_str) {
                    Some("JungleCampCapture") => {
                        let t = loop_to_sec(field_int(e, "_gameloop").unwrap_or(0));
                        // Capturing team = m_fixedData["TeamID"] in fixed-point (÷4096): 1 = blue, 2 = red.
                        // Our internal convention: 0 = blue, 1 = red → team = resolved − 1.
                        let team = fixed_data_int(e, "TeamID")
                            .map(|v| (v as f64 / FIXED).round() as i64 - 1)
                            .filter(|t| (0..=1).contains(t));
                        camp_events.push(FeedEvent {
                            t,
                            kind: "camp".to_string(),
                            team,
                            victim_player_id: None,
                            killer_player_id: None,
                            structure_kind: None,
                        });
                    }
                    Some("LevelUp") => {
                        let (Some(pid), Some(level)) =
                            (int_data_int(e, "PlayerID"), int_data_int(e, "Level"))
                        else {
                            continue;
                        };
                        let Some(&team) = player_team.get(&pid) else {
                            continue;
                        };
                        let t = loop_to_sec(field_int(e, "_gameloop").unwrap_or(0));
                        level_first_t
                            .entry((team, level))
                            .and_modify(|cur| {
                                if t < *cur {
                                    *cur = t;
                                }
                            })
                            .or_insert(t);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    minions.sort_by(|a, b| a.t.total_cmp(&b.t));
    deaths.sort_by(|a, b| a.t.total_cmp(&b.t));
    structures.sort_by(|a, b| (a.team, &a.kind).cmp(&(b.team, &b.kind)));

    // 4) densification via SCmd*/TargetPoint game events keyed by _userid → playerId.
    //    Filtered at the bitstream level across the 4 eventids that can carry
    //    SHeroTalentTreeSelectedEvent (110), m_abil (27, 76), or m_data.TargetPoint (26, 27).
    let mut cmd_samples: HashMap<i64, Vec<Sample>> = HashMap::new();
    let mut cast_times: HashMap<i64, Vec<f64>> = HashMap::new();
    let mut talent_times: HashMap<i64, Vec<f64>> = HashMap::new();
    replay.visit_game_events_filtered(
        |eid| matches!(eid, 26 | 27 | 76 | 110),
        |ev: Value| {
            let uid = ev
                .field("_userid")
                .and_then(|u| u.field("m_userId"))
                .and_then(Value::as_int);
            let p = uid.and_then(|u| user_to_player.get(&u).copied());

            if event_name(&ev) == "SHeroTalentTreeSelectedEvent" {
                if let Some(p) = p {
                    let t = loop_to_sec(field_int(&ev, "_gameloop").unwrap_or(0));
                    if t >= 0.0 {
                        talent_times.entry(p).or_default().push(t);
                    }
                }
            }

            // Ability cast: m_abil present and non-zero. Checked BEFORE the early return on
            // TargetPoint below — the same SCmdEvent can carry m_abil AND m_data.TargetPoint,
            // both must be extractable from the same event.
            let is_cast = !matches!(ev.field("m_abil"), None | Some(Value::Null));
            if is_cast {
                if let Some(p) = p {
                    let t = loop_to_sec(field_int(&ev, "_gameloop").unwrap_or(0));
                    if t >= 0.0 {
                        cast_times.entry(p).or_default().push(t);
                    }
                }
            }

            let Some(tp) = ev.field("m_data").and_then(|d| d.field("TargetPoint")) else {
                return;
            };
            let (Some(x), Some(y)) = (
                tp.field("x").and_then(Value::as_int),
                tp.field("y").and_then(Value::as_int),
            ) else {
                return;
            };
            let Some(p) = p else {
                return;
            };
            let t = loop_to_sec(field_int(&ev, "_gameloop").unwrap_or(0));
            let (nx, ny) = norm_world(x, y);
            if (0.0..=1.0).contains(&nx) && (0.0..=1.0).contains(&ny) {
                cmd_samples.entry(p).or_default().push(Sample {
                    t,
                    x: q3(nx),
                    y: q3(ny),
                    exact: false,
                });
            }
        },
    )?;

    // Sort + time dedup of the casts: a cast within the CAST_DEDUP_SEC following the
    // previous kept cast (same player) is dropped — avoids a near-continuous flash when
    // several consecutive SCmdEvents carry m_abil for the same key press.
    const CAST_DEDUP_SEC: f64 = 0.3;
    for v in cast_times.values_mut() {
        v.sort_by(|a, b| a.total_cmp(b));
        let mut kept: Vec<f64> = Vec::with_capacity(v.len());
        for &t in v.iter() {
            if kept.last().is_none_or(|&last| t - last >= CAST_DEDUP_SEC) {
                kept.push(t);
            }
        }
        *v = kept;
    }

    // Talents: sorted by increasing t, tier = pick order (1-based). talent_id stays None (V1 —
    // reference-data-free, see the field's doc in model.rs).
    let mut talents: HashMap<i64, Vec<TalentPick>> = HashMap::new();
    for (p, mut ts) in talent_times {
        ts.sort_by(|a, b| a.total_cmp(b));
        talents.insert(
            p,
            ts.into_iter()
                .enumerate()
                .map(|(i, t)| TalentPick {
                    t,
                    tier: i as i64 + 1,
                    talent_id: None,
                })
                .collect(),
        );
    }

    // 5) merge samples (exact + command), sort by increasing t, dedup of the
    //    near-stationary points (delta < EPS since the last kept one, even exact), clamp [0,1].
    let mut player_ids: Vec<i64> = unit_player
        .values()
        .filter(|(_, is_hero)| *is_hero)
        .map(|(p, _)| *p)
        .collect();
    player_ids.sort_unstable();
    player_ids.dedup();

    let mut heroes: Vec<HeroTrack> = Vec::new();
    for p in &player_ids {
        let mut merged: Vec<Sample> = samples.remove(p).unwrap_or_default();
        merged.extend(cmd_samples.remove(p).unwrap_or_default());
        merged.sort_by(|a, b| a.t.total_cmp(&b.t));

        let mut deduped: Vec<Sample> = Vec::with_capacity(merged.len());
        for s in merged {
            let clamped = Sample {
                t: s.t,
                x: s.x.clamp(0.0, 1.0),
                y: s.y.clamp(0.0, 1.0),
                exact: s.exact,
            };
            if let Some(last) = deduped.last() {
                if last.exact == clamped.exact
                    && (last.x - clamped.x).abs() < EPS
                    && (last.y - clamped.y).abs() < EPS
                {
                    continue;
                }
            }
            deduped.push(clamped);
        }

        heroes.push(HeroTrack {
            player_id: *p,
            samples: deduped,
            life: Vec::new(), // rempli ci-dessous
            casts: cast_times.remove(p).unwrap_or_default(),
            talents: talents.remove(p).unwrap_or_default(),
        });
    }

    // 6) close each hero's last open life interval at the end of the game.
    let duration_sec = loop_to_sec(replay.header.elapsed_game_loops as i64);
    for (p, from) in open_from {
        life.entry(p).or_default().push(Interval {
            from,
            to: duration_sec,
        });
    }
    for v in life.values_mut() {
        v.sort_by(|a, b| a.from.total_cmp(&b.from));
    }

    for h in &mut heroes {
        h.life = life.remove(&h.player_id).unwrap_or_default();
    }

    // 8) heroes already built in player_ids order (sorted + deduplicated) — defensive sort to
    //    guarantee the invariant on the consumer side; warnings = vec![] (US-7 later).
    heroes.sort_by_key(|h| h.player_id);

    // 10) unified feed: reuses deaths/structures/camp_events collected in Pass 2.
    let mut events: Vec<FeedEvent> =
        Vec::with_capacity(deaths.len() + structures.len() + camp_events.len());
    for d in &deaths {
        events.push(FeedEvent {
            t: d.t,
            kind: "takedown".to_string(),
            team: None,
            victim_player_id: Some(d.victim_player_id),
            killer_player_id: d.killer_player_id,
            structure_kind: None,
        });
    }
    for s in &structures {
        if let Some(t) = s.destroyed_at {
            events.push(FeedEvent {
                t,
                kind: "structure".to_string(),
                team: Some(s.team),
                victim_player_id: None,
                killer_player_id: None,
                structure_kind: Some(s.kind.clone()),
            });
        }
    }
    events.extend(camp_events);
    events.retain(|e| e.t >= 0.0);
    events.sort_by(|a, b| a.t.total_cmp(&b.t));

    // 11) levels collected in Pass 2.
    let mut levels: Vec<LevelTick> = level_first_t
        .into_iter()
        .filter(|&((_, _), t)| t >= 0.0)
        .map(|((team, level), t)| LevelTick { t, team, level })
        .collect();
    // Deterministic sort: `level_first_t` comes from a HashMap (iteration order randomised per
    // process) — tie-break by (team, level) after t.
    levels.sort_by(|a, b| {
        a.t.total_cmp(&b.t)
            .then(a.team.cmp(&b.team))
            .then(a.level.cmp(&b.level))
    });

    // 12) per-map objectives (US-21..24)
    let map_name = details.title.clone();
    let (mut objectives, obj_warnings) = crate::maps::objectives(&map_name, &tracker);
    objectives.sort_by(|a, b| a.t.total_cmp(&b.t));
    let mut warnings: Vec<String> = Vec::new();
    if minion_truncated {
        warnings.push(format!(
            "minions truncated: {}/{minion_seen_count}",
            minions.len()
        ));
    }
    warnings.extend(obj_warnings);

    let model = ViewerModel {
        meta: Meta {
            map_name,
            map_size: [map_w, map_h],
            duration_sec,
            loop_offset: LOOP_OFFSET,
            viewer_version: VIEWER_VERSION,
        },
        heroes,
        deaths,
        structures,
        events,
        levels,
        objectives,
        warnings,
        minions,
    };
    Ok((model, toons))
}

pub(crate) fn event_name(e: &Value) -> &str {
    e.field("_event")
        .and_then(Value::as_str)
        .and_then(|s| s.rsplit('.').next())
        .unwrap_or("")
}
pub(crate) fn field_int(e: &Value, k: &str) -> Option<i64> {
    e.field(k).and_then(Value::as_int)
}

// Value of an SStatGameEvent.m_fixedData by key (same key/value schema as map_size).
fn fixed_data_int(e: &Value, key: &str) -> Option<i64> {
    let fixed = e.field("m_fixedData").and_then(Value::as_array)?;
    for kv in fixed {
        if kv.field("m_key").and_then(Value::as_str) == Some(key) {
            return kv.field("m_value").and_then(Value::as_int);
        }
    }
    None
}

// Value of an SStatGameEvent.m_intData by key (same key/value schema as fixed_data_int, but
// m_value is a raw integer — not fixed-point). Used for LevelUp (PlayerID/Level).
fn int_data_int(e: &Value, key: &str) -> Option<i64> {
    let data = e.field("m_intData").and_then(Value::as_array)?;
    for kv in data {
        if kv.field("m_key").and_then(Value::as_str) == Some(key) {
            return kv.field("m_value").and_then(Value::as_int);
        }
    }
    None
}

fn parse_map_size(e: &Value) -> Option<(f64, f64)> {
    let fixed = e.field("m_fixedData").and_then(Value::as_array)?;
    let mut sx = None;
    let mut sy = None;
    for kv in fixed {
        let k = kv.field("m_key").and_then(Value::as_str);
        let v = kv.field("m_value").and_then(Value::as_int);
        match k {
            Some("MapSizeX") => sx = v,
            Some("MapSizeY") => sy = v,
            _ => {}
        }
    }
    let sx = sx? as f64;
    let sy = sy? as f64;
    if !sx.is_finite() || !sy.is_finite() || sx <= 0.0 || sy <= 0.0 {
        return None;
    }
    Some((sx, sy))
}

// Quantisation to 3 decimals (stabilises the golden + reduces the payload).
fn q3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

// playerId (1..=10) → toon_handle: SPlayerSetupEvent (m_playerId → m_slotId) cross-referenced with
// details().players[*].working_set_slot_id → toon_handle. Used by the server (Chunk 2).
pub(crate) fn player_toons(replay: &Replay) -> Result<Vec<(i64, String)>, crate::Error> {
    let tracker = replay.tracker_events()?;
    let details = replay.details()?;
    let mut slot_to_toon: HashMap<i64, String> = HashMap::new();
    for p in &details.players {
        if let Some(slot) = p.working_set_slot_id {
            slot_to_toon.insert(slot, p.toon_handle.clone());
        }
    }
    let mut out = Vec::new();
    for e in &tracker {
        if event_name(e) != "SPlayerSetupEvent" {
            continue;
        }
        let (Some(pid), Some(slot)) = (field_int(e, "m_playerId"), field_int(e, "m_slotId")) else {
            continue;
        };
        if let Some(toon) = slot_to_toon.get(&slot) {
            out.push((pid, toon.clone()));
        }
    }
    out.sort_by_key(|(p, _)| *p);
    Ok(out)
}
