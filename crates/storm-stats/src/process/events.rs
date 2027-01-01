//! Game events: XP, player deaths, camps, level-ups, units, positions, talents.

use super::*;
use std::collections::HashSet;

/// Integer-keyed side-indexes for `UnitBorn` / `UnitRevived` / `UnitPositions` / `UnitDied`,
/// eliminating per-minion string allocations and O(players + mercs) scans while preserving
/// 100% identical JS semantics (including the `startsWith` prefix quirk in `UnitPositions`).
pub(super) struct UnitIndex {
    pub(super) cores: HashSet<(i64, i64)>,
    cores_fallback: HashSet<String>,
    mercs: HashSet<(i64, i64)>,
    mercs_fallback: HashSet<String>,
    structures: HashSet<(i64, i64)>,
    structures_fallback: HashSet<String>,
    heroes: HashMap<(i64, i64), Vec<String>>,
    heroes_fallback: HashMap<String, Vec<String>>,
    hero_uids_by_digit: [Vec<(String, String)>; 11],
    living_merc_uids_by_digit: [Vec<String>; 11],
}

impl UnitIndex {
    pub(super) fn new() -> Self {
        Self {
            cores: HashSet::new(),
            cores_fallback: HashSet::new(),
            mercs: HashSet::new(),
            mercs_fallback: HashSet::new(),
            structures: HashSet::new(),
            structures_fallback: HashSet::new(),
            heroes: HashMap::new(),
            heroes_fallback: HashMap::new(),
            hero_uids_by_digit: std::array::from_fn(|_| Vec::new()),
            living_merc_uids_by_digit: std::array::from_fn(|_| Vec::new()),
        }
    }

    #[inline]
    fn tag_pair(event: &SV) -> Option<(i64, i64)> {
        let idx = vget_field(event, "m_unitTagIndex").and_then(SV::as_int)?;
        let rtag = vget_field(event, "m_unitTagRecycle").and_then(SV::as_int)?;
        Some((idx, rtag))
    }

    pub(super) fn insert_core(&mut self, event: &SV) {
        if let Some(pair) = Self::tag_pair(event) {
            self.cores.insert(pair);
        } else {
            self.cores_fallback.insert(unit_uid(event));
        }
    }

    fn insert_merc(&mut self, event: &SV, uid: String) {
        if let Some(pair) = Self::tag_pair(event) {
            self.mercs.insert(pair);
        } else {
            self.mercs_fallback.insert(uid.clone());
        }
        let b = leading_digit_bucket(&uid);
        let bucket = &mut self.living_merc_uids_by_digit[b];
        if !bucket.iter().any(|u| u == &uid) {
            bucket.push(uid);
        }
    }

    fn remove_living_merc(&mut self, uid: &str) {
        let b = leading_digit_bucket(uid);
        if let Some(pos) = self.living_merc_uids_by_digit[b]
            .iter()
            .position(|u| u == uid)
        {
            self.living_merc_uids_by_digit[b].swap_remove(pos);
        }
    }

    fn insert_structure(&mut self, event: &SV, uid: &str) {
        if let Some(pair) = Self::tag_pair(event) {
            self.structures.insert(pair);
        } else {
            self.structures_fallback.insert(uid.to_owned());
        }
    }

    fn insert_hero(&mut self, event: &SV, uid: String, handle: String) {
        let handles = if let Some(pair) = Self::tag_pair(event) {
            self.heroes.entry(pair).or_default()
        } else {
            self.heroes_fallback.entry(uid.clone()).or_default()
        };
        if !handles.iter().any(|h| h == &handle) {
            handles.push(handle.clone());
            let b = leading_digit_bucket(&uid);
            self.hero_uids_by_digit[b].push((uid, handle));
        }
    }
}

/// `event.m_unitTagIndex + '-' + event.m_unitTagRecycle` (JS concatenation).
pub(super) fn unit_uid(event: &SV) -> String {
    format!(
        "{}-{}",
        vprop(vget_field(event, "m_unitTagIndex")),
        vprop(vget_field(event, "m_unitTagRecycle"))
    )
}

/// `xpb.breakdown`: m_fixedData → `{ m_key: m_value/4096 }` (parser.js:850-853, 874-877).
pub(super) fn xp_fixed_breakdown(event: &SV) -> R<Map<String, J>> {
    let mut breakdown = Map::new();
    // `for..in` over undefined: zero iterations, no exception
    if let Some(fd) = vget_field(event, "m_fixedData").and_then(SV::as_array) {
        for item in fd {
            if !matches!(item, SV::Struct(_)) {
                return Err(Abort::Throw("xp: m_fixedData non-objet".into()));
            }
            breakdown.insert(
                vprop(vget_field(item, "m_key")),
                jnum(vnum(vget_field(item, "m_value")) / 4096.0),
            );
        }
    }
    Ok(breakdown)
}

/// PeriodicXPBreakdown (parser.js:831-855) → match.XPBreakdown.
pub(super) fn process_periodic_xp(
    event: &SV,
    match_: &mut Map<String, J>,
    loop_game_start: f64,
    possible_minion_xp: &[f64; 2],
) -> R<()> {
    let gameloop_sv = vget_field(event, "_gameloop");
    let gameloop = vnum(gameloop_sv);
    let mut xpb = Map::new();
    xpb.insert("loop".into(), vjval_opt(gameloop_sv));
    xpb.insert(
        "time".into(),
        jnum(loops_to_seconds(gameloop - loop_game_start)),
    );
    let d0 = vget(event, &["m_intData", "0"])
        .ok_or_else(|| Abort::Throw("xp: m_intData[0] absent".into()))?;
    // « team is 1-indexed in this event? »
    let team = vnum(vget_field(d0, "m_value")) - 1.0;
    xpb.insert("team".into(), jnum(team));
    let d1 = vget(event, &["m_intData", "1"])
        .ok_or_else(|| Abort::Throw("xp: m_intData[1] absent".into()))?;
    xpb.insert("teamLevel".into(), vjval_opt(vget_field(d1, "m_value")));
    xpb.insert("breakdown".into(), J::Object(xp_fixed_breakdown(event)?));
    xpb.insert(
        "theoreticalMinionXP".into(),
        match js_num_str(team).as_str() {
            "0" => jnum(possible_minion_xp[0]),
            "1" => jnum(possible_minion_xp[1]),
            _ => J::Null, // possibleMinionXP[team] undefined → undefined → null
        },
    );
    match_
        .get_mut("XPBreakdown")
        .and_then(J::as_array_mut)
        .ok_or_else(|| Abort::Throw("XPBreakdown absent".into()))?
        .push(J::Object(xpb));
    Ok(())
}

/// EndOfGameXPBreakdown (parser.js:856-883): caches the last breakdown of each team,
/// pushed into match.XPBreakdown after the loop (parser.js:2128-2129).
pub(super) fn process_eog_xp(
    event: &SV,
    players: &Map<String, J>,
    player_id_map: &Map<String, J>,
    loop_game_start: f64,
    possible_minion_xp: &[f64; 2],
    team_xp_end: &mut [Option<J>; 2],
) -> R<()> {
    let gameloop_sv = vget_field(event, "_gameloop");
    let gameloop = vnum(gameloop_sv);
    let mut xpb = Map::new();
    xpb.insert("loop".into(), vjval_opt(gameloop_sv));
    xpb.insert(
        "time".into(),
        jnum(loops_to_seconds(gameloop - loop_game_start)),
    );
    let d0 = vget(event, &["m_intData", "0"])
        .ok_or_else(|| Abort::Throw("xp: m_intData[0] absent".into()))?;
    let key = vprop(vget_field(d0, "m_value"));
    let handle = player_id_map
        .get(&key)
        .and_then(J::as_str)
        .ok_or_else(|| Abort::Throw(format!("xp: tracker id {key} not mapped")))?;
    let player = players
        .get(handle)
        .ok_or_else(|| Abort::Throw(format!("xp: unknown player {handle}")))?;
    let team = get(player, &["team"]).cloned().unwrap_or(J::Null);
    xpb.insert("team".into(), team.clone());
    xpb.insert(
        "theoreticalMinionXP".into(),
        match js_prop(Some(&team)).as_str() {
            "0" => jnum(possible_minion_xp[0]),
            "1" => jnum(possible_minion_xp[1]),
            _ => J::Null,
        },
    );
    xpb.insert("breakdown".into(), J::Object(xp_fixed_breakdown(event)?));
    if team.as_i64() == Some(rt_int("TeamType", "Blue")) {
        team_xp_end[0] = Some(J::Object(xpb));
    } else if team.as_i64() == Some(rt_int("TeamType", "Red")) {
        team_xp_end[1] = Some(J::Object(xpb));
    }
    Ok(())
}

/// PlayerDeath (parser.js:884-941): takedown object shared between match.takedowns, the
/// victim's deaths and each killer's takedowns (clones here — later correlated via `takedown_refs`
/// so `victim.killedBy` matches across all three arrays).
pub(super) fn process_player_death(
    event: &SV,
    match_: &mut Map<String, J>,
    players: &mut Map<String, J>,
    player_id_map: &Map<String, J>,
    loop_game_start: f64,
    takedown_refs: &mut Vec<TakedownRef>,
) -> R<()> {
    let gameloop_sv = vget_field(event, "_gameloop");
    let gameloop = vnum(gameloop_sv);
    let mut td = Map::new();
    td.insert("loop".into(), vjval_opt(gameloop_sv));
    td.insert(
        "time".into(),
        jnum(loops_to_seconds(gameloop - loop_game_start)),
    );
    let fd0 = vget(event, &["m_fixedData", "0"])
        .ok_or_else(|| Abort::Throw("death: m_fixedData[0] absent".into()))?;
    td.insert("x".into(), vjval_opt(vget_field(fd0, "m_value")));
    let fd1 = vget(event, &["m_fixedData", "1"])
        .ok_or_else(|| Abort::Throw("death: m_fixedData[1] absent".into()))?;
    td.insert("y".into(), vjval_opt(vget_field(fd1, "m_value")));

    let mut victim: Option<String> = None;
    let mut victim_doc: Option<J> = None;
    let mut td_killers: Vec<J> = Vec::new();
    let mut killer_handles: Vec<Option<String>> = Vec::new();
    let int_data = vget_field(event, "m_intData")
        .and_then(SV::as_array)
        .ok_or_else(|| Abort::Throw("death: m_intData absent".into()))?;
    for entry in int_data {
        let key = vget_str_cow(entry, &["m_key"]);
        if key.as_deref() == Some("PlayerID") {
            let pid = vprop(vget_field(entry, "m_value"));
            let handle = player_id_map
                .get(&pid)
                .and_then(J::as_str)
                .map(str::to_owned);
            // players[playerIDMap[id]].hero: unmapped id → players[undefined].hero throws
            let hero = match &handle {
                Some(h) => get(
                    players
                        .get(h)
                        .ok_or_else(|| Abort::Throw(format!("death: unknown player {h}")))?,
                    &["hero"],
                )
                .cloned()
                .unwrap_or(J::Null),
                None => return Err(Abort::Throw(format!("death: victim {pid} not mapped"))),
            };
            victim_doc = Some(json!({
                "player": handle.as_deref().map_or(J::Null, J::from),
                "hero": hero,
            }));
            victim = handle;
        } else if key.as_deref() == Some("KillingPlayer") {
            let pid = vprop(vget_field(entry, "m_value"));
            let handle = player_id_map
                .get(&pid)
                .and_then(J::as_str)
                .map(str::to_owned);
            let tdo = match &handle {
                // « this poor person died to a creep »
                None => json!({"player": "0", "hero": "Nexus Forces"}),
                Some(h) => {
                    let hero = get(
                        players
                            .get(h)
                            .ok_or_else(|| Abort::Throw(format!("death: unknown killer {h}")))?,
                        &["hero"],
                    )
                    .cloned()
                    .unwrap_or(J::Null);
                    json!({"player": h.as_str(), "hero": hero})
                }
            };
            killer_handles.push(handle); // undefined pushed as is in JS, filtered below
            td_killers.push(tdo);
        }
    }
    td.insert("killers".into(), J::Array(td_killers));
    if let Some(v) = victim_doc {
        td.insert("victim".into(), v);
    }
    let td = J::Object(td);

    // players[victim].team: no PlayerID → players[undefined] throws
    let victim = victim.ok_or_else(|| Abort::Throw("death: no PlayerID".into()))?;
    let vteam = players
        .get(&victim)
        .and_then(|p| get(p, &["team"]))
        .and_then(J::as_i64);
    let counter = if vteam == Some(rt_int("TeamType", "Blue")) {
        Some("team1Takedowns")
    } else if vteam == Some(rt_int("TeamType", "Red")) {
        Some("team0Takedowns")
    } else {
        None
    };
    if let Some(c) = counter {
        let n = match_.get(c).and_then(J::as_i64).unwrap_or(0) + 1;
        match_.insert(c.into(), J::from(n));
    }
    match_
        .get_mut("takedowns")
        .and_then(J::as_array_mut)
        .ok_or_else(|| Abort::Throw("takedowns absent".into()))?
        .push(td.clone());
    let victim_deaths = players
        .get_mut(&victim)
        .and_then(J::as_object_mut)
        .and_then(|p| p.get_mut("deaths"))
        .and_then(J::as_array_mut)
        .ok_or_else(|| Abort::Throw("death: deaths absent".into()))?;
    let victim_death_idx = victim_deaths.len();
    victim_deaths.push(td.clone());
    let mut killer_refs = Vec::new();
    for h in killer_handles.into_iter().flatten() {
        let killer_tds = players
            .get_mut(&h)
            .and_then(J::as_object_mut)
            .and_then(|p| p.get_mut("takedowns"))
            .and_then(J::as_array_mut)
            .ok_or_else(|| Abort::Throw(format!("death: unknown killer {h}")))?;
        let k_idx = killer_tds.len();
        killer_tds.push(td.clone());
        killer_refs.push((h, k_idx));
    }
    takedown_refs.push(TakedownRef {
        victim,
        victim_death_idx,
        killers: killer_refs,
    });
    Ok(())
}

/// CampCapture (parser.js:1127-1158) — mercs + branche Towers of Doom (boss → match.objective).
pub(super) fn process_camp_capture(
    event: &SV,
    match_: &mut Map<String, J>,
    loop_game_start: f64,
) -> R<()> {
    let gameloop_sv = vget_field(event, "_gameloop");
    let gameloop = vnum(gameloop_sv);
    let gameloop_j = vjval_opt(gameloop_sv);
    let sd0 = vget(event, &["m_stringData", "0"])
        .ok_or_else(|| Abort::Throw("camp: m_stringData[0] absent".into()))?;
    let fd0 = vget(event, &["m_fixedData", "0"])
        .ok_or_else(|| Abort::Throw("camp: m_fixedData[0] absent".into()))?;
    let team = vnum(vget_field(fd0, "m_value")) / 4096.0 - 1.0;
    let time = loops_to_seconds(gameloop - loop_game_start);
    let mut cap = Map::new();
    cap.insert("loop".into(), gameloop_j.clone());
    cap.insert("type".into(), vjval_opt(vget_field(sd0, "m_value")));
    cap.insert("team".into(), jnum(team));
    cap.insert("time".into(), jnum(time));
    match_
        .get_mut("mercs")
        .and_then(J::as_object_mut)
        .and_then(|m| m.get_mut("captures"))
        .and_then(J::as_array_mut)
        .ok_or_else(|| Abort::Throw("mercs.captures absent".into()))?
        .push(J::Object(cap));
    // Towers of Doom: boss → match.objective (parser.js:1138-1151)
    if is_map(match_, "TowersOfDoom")
        && vget_str_cow(sd0, &["m_value"]).as_deref() == Some("Boss Camp")
    {
        let slot = obj_slot_mut(match_, &js_num_str(team))?;
        slot_events_mut(slot)?.push(json!({
            "team": jnum(team), "loop": gameloop_j, "time": jnum(time),
            "type": "boss", "damage": 4,
        }));
        js_incr(slot, "damage", 4.0);
        js_incr(slot, "count", 1.0);
    }
    Ok(())
}

/// LevelUp (parser.js:1190-1200) → match.levelTimes[team][level].
pub(super) fn process_level_up(
    event: &SV,
    match_: &mut Map<String, J>,
    players: &Map<String, J>,
    player_id_map: &Map<String, J>,
    loop_game_start: f64,
) -> R<()> {
    let d1 = vget(event, &["m_intData", "1"])
        .ok_or_else(|| Abort::Throw("levelup: m_intData[1] absent".into()))?;
    let level = vjval_opt(vget_field(d1, "m_value"));
    let d0 = vget(event, &["m_intData", "0"])
        .ok_or_else(|| Abort::Throw("levelup: m_intData[0] absent".into()))?;
    let key = vprop(vget_field(d0, "m_value"));
    let handle = player_id_map
        .get(&key)
        .and_then(J::as_str)
        .ok_or_else(|| Abort::Throw(format!("levelup: tracker id {key} not mapped")))?;
    let player = players
        .get(handle)
        .ok_or_else(|| Abort::Throw(format!("levelup: unknown player {handle}")))?;
    let team = get(player, &["team"]).cloned().unwrap_or(J::Null);
    let gameloop_sv = vget_field(event, "_gameloop");
    let gameloop = vnum(gameloop_sv);
    let lobj = json!({
        "loop": vjval_opt(gameloop_sv),
        "level": level,
        "team": team,
        "time": jnum(loops_to_seconds(gameloop - loop_game_start)),
    });
    let team_key = js_prop(Some(&team));
    let bucket = match_
        .get_mut("levelTimes")
        .and_then(J::as_object_mut)
        .and_then(|lt| lt.get_mut(&team_key))
        .and_then(J::as_object_mut)
        .ok_or_else(|| Abort::Throw(format!("levelTimes[{team_key}] absent")))?;
    bucket.insert(js_prop(Some(&level)), lobj);
    Ok(())
}

/// UnitBorn (parser.js:1239-1540): theoretical minion XP, objective units per map,
/// mercs, structures, hero units.
#[allow(clippy::too_many_arguments)]
pub(super) fn process_unit_born(
    event: &SV,
    match_: &mut Map<String, J>,
    players: &mut Map<String, J>,
    player_id_map: &Map<String, J>,
    loop_game_start: f64,
    possible_minion_xp: &mut [f64; 2],
    st: &mut ObjState,
    unit_index: &mut UnitIndex,
) -> R<()> {
    let rt = replay_types();
    let unit_type_cow = vget_str_cow(event, &["m_unitTypeName"]);
    let unit_type = unit_type_cow.as_deref();
    let in_group =
        |g: &str| unit_type.is_some_and(|t| rt[g].as_object().is_some_and(|o| o.contains_key(t)));
    let gameloop_sv = vget_field(event, "_gameloop");
    let gameloop = vnum(gameloop_sv);
    if in_group("MinionXP") {
        // parser.js:1245-1261 — theoretical XP per elapsed minute (capped at 30)
        let t = unit_type.unwrap_or_default();
        let secs = loops_to_seconds(gameloop - loop_game_start);
        let mut mins = js_parse_int_num(secs / 60.0);
        if mins > 30.0 {
            mins = 30.0;
        }
        let table = if match_.get("map").and_then(J::as_str) == Some(rt_str("MapType", "Crypts")) {
            get(rt, &["TombMinionXP", t])
        } else {
            get(rt, &["MinionXP", t])
        }
        .ok_or_else(|| Abort::Throw(format!("minion XP table missing for {t}")))?;
        // out-of-bounds/negative/NaN index → undefined → NaN accumulation, as in JS
        let xp = if mins.is_finite() && mins >= 0.0 {
            table
                .as_array()
                .and_then(|a| a.get(mins as usize))
                .map_or(f64::NAN, |v| js_number(Some(v)))
        } else {
            get(table, &[js_num_str(mins).as_str()]).map_or(f64::NAN, |v| js_number(Some(v)))
        };
        let upkeep = vget_field(event, "m_upkeepPlayerId").and_then(SV::as_int);
        if upkeep == Some(11) {
            possible_minion_xp[0] += xp;
        } else if upkeep == Some(12) {
            possible_minion_xp[1] += xp;
        }
    } else if unit_type.is_some_and(is_map_objective_unit_born) {
        // golems, tributs, sanctuaires, terreurs, vagues Braxis… (parser.js:1262-1475)
        obj_unit_born(event, match_, st, players, player_id_map, loop_game_start)?;
    } else if in_group("MercUnitType") {
        // parser.js:1476-1500
        let mut unit = Map::new();
        unit.insert("loop".into(), vjval_opt(gameloop_sv));
        unit.insert(
            "team".into(),
            jnum(vnum(vget_field(event, "m_controlPlayerId")) - 11.0),
        );
        unit.insert(
            "type".into(),
            vjval_opt(vget_field(event, "m_unitTypeName")),
        );
        unit.insert(
            "locations".into(),
            json!([{
                "x": vjval_opt(vget_field(event, "m_x")),
                "y": vjval_opt(vget_field(event, "m_y")),
            }]),
        );
        unit.insert(
            "time".into(),
            jnum(loops_to_seconds(gameloop - loop_game_start)),
        );
        let uid = unit_uid(event);
        unit_index.insert_merc(event, uid.clone());
        match_
            .get_mut("mercs")
            .and_then(J::as_object_mut)
            .and_then(|m| m.get_mut("units"))
            .and_then(J::as_object_mut)
            .ok_or_else(|| Abort::Throw("mercs.units absent".into()))?
            .insert(uid, J::Object(unit));
    } else if in_group("StructureStrings") {
        // parser.js:1501-1512
        let t = unit_type.unwrap_or_default();
        let mut s = Map::new();
        s.insert("type".into(), J::from(t));
        s.insert("name".into(), rt["StructureStrings"][t].clone());
        s.insert("tag".into(), vjval_opt(vget_field(event, "m_unitTagIndex")));
        s.insert(
            "rtag".into(),
            vjval_opt(vget_field(event, "m_unitTagRecycle")),
        );
        s.insert("x".into(), vjval_opt(vget_field(event, "m_x")));
        s.insert("y".into(), vjval_opt(vget_field(event, "m_y")));
        s.insert(
            "team".into(),
            jnum(vnum(vget_field(event, "m_controlPlayerId")) - 11.0),
        );
        let uid = unit_uid(event);
        unit_index.insert_structure(event, &uid);
        match_
            .get_mut("structures")
            .and_then(J::as_object_mut)
            .ok_or_else(|| Abort::Throw("structures absent".into()))?
            .insert(uid, J::Object(s));
    } else if unit_type
        .ok_or_else(|| Abort::Throw("UnitBorn without m_unitTypeName".into()))?
        .starts_with("Hero")
    {
        // parser.js:1513-1539 — "see: lost vikings", the TLV controller is not a unit
        let t = unit_type.unwrap_or_default();
        if t != "HeroLostVikingsController" {
            let key = vprop(vget_field(event, "m_controlPlayerId"));
            if let Some(handle) = player_id_map.get(&key).and_then(J::as_str) {
                let born = loops_to_seconds(gameloop - loop_game_start);
                let life = json!({
                    "born": jnum(born),
                    "locations": [{
                        "x": vjval_opt(vget_field(event, "m_x")),
                        "y": vjval_opt(vget_field(event, "m_y")),
                        "time": jnum(born),
                    }],
                });
                let uid = unit_uid(event);
                unit_index.insert_hero(event, uid.clone(), handle.to_owned());
                players
                    .get_mut(handle)
                    .and_then(J::as_object_mut)
                    .and_then(|p| p.get_mut("units"))
                    .and_then(J::as_object_mut)
                    .ok_or_else(|| Abort::Throw(format!("born: unknown player {handle}")))?
                    .insert(uid, json!({"lives": [life], "name": t}));
            }
        }
    }
    Ok(())
}

/// UnitRevived (parser.js:1541-1559): new life for the matching hero unit.
pub(super) fn process_unit_revived(
    event: &SV,
    players: &mut Map<String, J>,
    unit_index: &UnitIndex,
    loop_game_start: f64,
) -> R<()> {
    let handles = if let Some(pair) = UnitIndex::tag_pair(event) {
        let Some(h) = unit_index.heroes.get(&pair) else {
            return Ok(());
        };
        h
    } else if !unit_index.heroes_fallback.is_empty() {
        let uid = unit_uid(event);
        let Some(h) = unit_index.heroes_fallback.get(&uid) else {
            return Ok(());
        };
        h
    } else {
        return Ok(());
    };
    let uid = unit_uid(event);
    let born = loops_to_seconds(vnum(vget_field(event, "_gameloop")) - loop_game_start);
    let x = vjval_opt(vget_field(event, "m_x"));
    let y = vjval_opt(vget_field(event, "m_y"));
    let born_j = jnum(born);
    for handle in handles {
        let units = players
            .get_mut(handle)
            .and_then(J::as_object_mut)
            .and_then(|p| p.get_mut("units"))
            .and_then(J::as_object_mut)
            .ok_or_else(|| Abort::Throw(format!("revive: unknown player {handle}")))?;
        if let Some(lives) = units
            .get_mut(&uid)
            .and_then(J::as_object_mut)
            .and_then(|u| u.get_mut("lives"))
            .and_then(J::as_array_mut)
        {
            lives.push(json!({
                "born": born_j.clone(),
                "locations": [{
                    "x": x.clone(),
                    "y": y.clone(),
                    "time": born_j.clone(),
                }],
            }));
        }
    }
    Ok(())
}

/// UnitPositions (parser.js:1560-1595): trace of the heroes (current life) and of the living mercs.
pub(super) fn process_unit_positions(
    event: &SV,
    match_: &mut Map<String, J>,
    players: &mut Map<String, J>,
    unit_index: &UnitIndex,
    loop_game_start: f64,
) -> R<()> {
    let items = vget_field(event, "m_items")
        .and_then(SV::as_array)
        .ok_or_else(|| Abort::Throw("positions: m_items absent".into()))?;
    let mut unit_idx = vnum(vget_field(event, "m_firstUnitIndex"));
    let time = jnum(loops_to_seconds(
        vnum(vget_field(event, "_gameloop")) - loop_game_start,
    ));
    let mut prefix_buf = [0u8; 32];
    let mut i = 0usize;
    while i < items.len() {
        unit_idx += vnum(items.get(i));
        // BUG parser.js:1573/1588 reproduced: startsWith(index) — "12" also matches "120-0"
        let prefix = js_num_to_buf(unit_idx, &mut prefix_buf);
        let bucket = leading_digit_bucket(prefix);
        let hero_bucket = &unit_index.hero_uids_by_digit[bucket];
        let merc_bucket = &unit_index.living_merc_uids_by_digit[bucket];
        if !hero_bucket.is_empty() || !merc_bucket.is_empty() {
            let x = items.get(i + 1);
            let y = items.get(i + 2);
            for (uid, handle) in hero_bucket {
                if uid.starts_with(prefix) {
                    players
                        .get_mut(handle)
                        .and_then(J::as_object_mut)
                        .and_then(|p| p.get_mut("units"))
                        .and_then(J::as_object_mut)
                        .ok_or_else(|| Abort::Throw(format!("positions: unknown player {handle}")))?
                        .get_mut(uid)
                        .and_then(J::as_object_mut)
                        .and_then(|u| u.get_mut("lives"))
                        .and_then(J::as_array_mut)
                        .and_then(|l| l.last_mut())
                        .and_then(J::as_object_mut)
                        .and_then(|l| l.get_mut("locations"))
                        .and_then(J::as_array_mut)
                        .ok_or_else(|| Abort::Throw("positions: vie courante absente".into()))?
                        .push(json!({"x": vjval_opt(x), "y": vjval_opt(y), "time": time.clone()}));
                }
            }
            // mercs: matching index AND living unit (removed from index when duration is JS-truthy)
            if merc_bucket.iter().any(|uid| uid.starts_with(prefix)) {
                let mercs = match_
                    .get_mut("mercs")
                    .and_then(J::as_object_mut)
                    .and_then(|m| m.get_mut("units"))
                    .and_then(J::as_object_mut)
                    .ok_or_else(|| Abort::Throw("mercs.units absent".into()))?;
                for uid in merc_bucket {
                    if uid.starts_with(prefix) {
                        if let Some(unit) = mercs.get_mut(uid) {
                            let unit = unit
                                .as_object_mut()
                                .ok_or_else(|| Abort::Throw("positions: merc non-objet".into()))?;
                            if !js_truthy(unit.get("duration")) {
                                unit.get_mut("locations")
                                    .and_then(J::as_array_mut)
                                    .ok_or_else(|| {
                                        Abort::Throw("positions: locations absent".into())
                                    })?
                                    .push(json!({"x": vjval_opt(x), "y": vjval_opt(y)}));
                            }
                        }
                    }
                }
            }
        }
        i += 3;
    }
    Ok(())
}

/// UnitDied (parser.js:1596-1653): cores (real end of game), mercs, structures,
/// hero lives; the per-map branches (golems, terrors, dragon…) follow in
/// `obj_unit_died`, called right after by the main loop.
pub(super) fn process_unit_died(
    event: &SV,
    match_: &mut Map<String, J>,
    players: &mut Map<String, J>,
    unit_index: &mut UnitIndex,
    loop_game_start: f64,
) -> R<()> {
    let (is_core, is_merc, is_structure, is_hero) = if let Some(pair) = UnitIndex::tag_pair(event) {
        (
            unit_index.cores.contains(&pair),
            unit_index.mercs.contains(&pair),
            unit_index.structures.contains(&pair),
            unit_index.heroes.contains_key(&pair),
        )
    } else {
        let uid = unit_uid(event);
        (
            unit_index.cores_fallback.contains(&uid),
            unit_index.mercs_fallback.contains(&uid),
            unit_index.structures_fallback.contains(&uid),
            unit_index.heroes_fallback.contains_key(&uid),
        )
    };
    // 99% of dead units are lane minions — zero-allocation fast exit.
    if !is_core && !is_merc && !is_structure && !is_hero {
        return Ok(());
    }
    let uid = unit_uid(event);
    let gameloop_sv = vget_field(event, "_gameloop");
    let gameloop_j = vjval_opt(gameloop_sv);
    let gameloop = vnum(gameloop_sv);
    // core death → match.loopLength + match.length reassigned (parser.js:1602-1606)
    if is_core {
        match_.insert("loopLength".into(), gameloop_j.clone());
        match_.insert(
            "length".into(),
            jnum(loops_to_seconds(gameloop - loop_game_start)),
        );
    }
    // mercs (parser.js:1608-1619)
    if is_merc {
        let mercs = match_
            .get_mut("mercs")
            .and_then(J::as_object_mut)
            .and_then(|m| m.get_mut("units"))
            .and_then(J::as_object_mut)
            .ok_or_else(|| Abort::Throw("mercs.units absent".into()))?;
        if let Some(unit) = mercs.get_mut(&uid).and_then(J::as_object_mut) {
            let duration = loops_to_seconds(gameloop - js_number(unit.get("loop")));
            let duration_j = jnum(duration);
            if js_truthy(Some(&duration_j)) {
                unit_index.remove_living_merc(&uid);
            }
            unit.insert("duration".into(), duration_j);
            unit.get_mut("locations")
                .and_then(J::as_array_mut)
                .ok_or_else(|| Abort::Throw("died: locations absent".into()))?
                .push(json!({
                    "x": vjval_opt(vget_field(event, "m_x")),
                    "y": vjval_opt(vget_field(event, "m_y")),
                }));
        }
    }
    // structures (parser.js:1621-1635)
    if is_structure {
        if let Some(s) = match_
            .get_mut("structures")
            .and_then(J::as_object_mut)
            .and_then(|o| o.get_mut(&uid))
            .and_then(J::as_object_mut)
        {
            s.insert("destroyedLoop".into(), gameloop_j.clone());
            s.insert(
                "destroyed".into(),
                jnum(loops_to_seconds(gameloop - loop_game_start)),
            );
        }
    }
    // hero units (parser.js:1637-1660)
    if is_hero {
        let handles = if let Some(pair) = UnitIndex::tag_pair(event) {
            unit_index.heroes.get(&pair)
        } else {
            unit_index.heroes_fallback.get(&uid)
        };
        if let Some(handles) = handles {
            let died = loops_to_seconds(gameloop - loop_game_start);
            for handle in handles {
                let units = players
                    .get_mut(handle)
                    .and_then(J::as_object_mut)
                    .and_then(|p| p.get_mut("units"))
                    .and_then(J::as_object_mut)
                    .ok_or_else(|| Abort::Throw(format!("died: unknown player {handle}")))?;
                if let Some(last) = units
                    .get_mut(&uid)
                    .and_then(J::as_object_mut)
                    .and_then(|u| u.get_mut("lives"))
                    .and_then(J::as_array_mut)
                    .and_then(|l| l.last_mut())
                    .and_then(J::as_object_mut)
                {
                    let born = js_number(last.get("born"));
                    last.insert("died".into(), jnum(died));
                    last.insert("duration".into(), jnum(died - born));
                    last.insert(
                        "killerPlayerId".into(),
                        vjval_opt(vget_field(event, "m_killerPlayerId")),
                    );
                    last.insert("killerLoop".into(), gameloop_j.clone());
                    last.get_mut("locations")
                        .and_then(J::as_array_mut)
                        .ok_or_else(|| Abort::Throw("died: locations absent".into()))?
                        .push(json!({
                            "x": vjval_opt(vget_field(event, "m_x")),
                            "y": vjval_opt(vget_field(event, "m_y")),
                            "time": jnum(died),
                        }));
                }
            }
        }
    }
    Ok(())
}

/// EndOfGameTalentChoices (parser.js:801-830): win, internalHeroName, Tier* talents.
pub(super) fn process_talent_choices(
    event: &SV,
    players: &mut Map<String, J>,
    player_id_map: &Map<String, J>,
) -> R<()> {
    // event.m_intData[0].m_value: missing → JS exception somewhere before the write
    let key = vprop(vget(event, &["m_intData", "0", "m_value"]));
    let handle = player_id_map
        .get(&key)
        .and_then(J::as_str)
        .ok_or_else(|| Abort::Throw(format!("talents: tracker id {key} not mapped")))?;
    let sd = vget_field(event, "m_stringData")
        .and_then(SV::as_array)
        .ok_or_else(|| Abort::Throw("talents: m_stringData absent".into()))?;
    let sd1 = sd
        .get(1)
        .ok_or_else(|| Abort::Throw("talents: m_stringData[1] absent".into()))?;
    let win = vget_str_cow(sd1, &["m_value"]).as_deref() == Some("Win");
    let sd0 = sd
        .first()
        .ok_or_else(|| Abort::Throw("talents: m_stringData[0] absent".into()))?;
    let internal = vget_field(sd0, "m_value").map(jval);
    let pdoc = players
        .get_mut(handle)
        .and_then(J::as_object_mut)
        .ok_or_else(|| Abort::Throw(format!("talents: unknown player {handle}")))?;
    pdoc.insert("win".into(), J::from(win));
    if let Some(v) = internal {
        pdoc.insert("internalHeroName".into(), v);
    }
    let talents = pdoc
        .get_mut("talents")
        .and_then(J::as_object_mut)
        .ok_or_else(|| Abort::Throw("talents: objet absent".into()))?;
    for item in sd {
        // m_key missing → undefined.startsWith throws
        let k = vget_str_cow(item, &["m_key"])
            .ok_or_else(|| Abort::Throw("talents: m_key absent".into()))?;
        if k.starts_with("Tier") {
            // legacyTalentKeys=false (default): key without spaces
            if let Some(v) = vget_field(item, "m_value") {
                talents.insert(js_strip_ws(&k), jval(v));
            }
        }
    }
    Ok(())
}
