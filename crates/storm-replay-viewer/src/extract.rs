use crate::model::*;
use crate::Error;
use std::collections::{HashMap, HashSet};
use storm_replay::{Replay, Value};

const EPS: f64 = 0.004;
const CAST_DEDUP_SEC: f64 = 0.3;
const HEROIC_MIN_GAP_SEC: f64 = 25.0;
const HEROIC_MAX_CASTS: usize = 12;
const HEROIC_LVL10_TOLERANCE_SEC: f64 = 1.0;
const MAX_CAST_TARGETS: usize = 4000;
const MAX_PINGS: usize = 500;
const MAX_CHAT: usize = 500;
const MAX_CHAT_CHARS: usize = 120;
const DEATH_CORRELATE_MAX_LOOPS: i64 = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum UnitKind {
    Hero,
    Minion,
    Boss,
    Merc,
    Summon,
    Ignore,
}

impl UnitKind {
    fn as_minion_kind(self) -> &'static str {
        match self {
            UnitKind::Boss => "boss",
            UnitKind::Merc => "merc",
            UnitKind::Summon => "summon",
            _ => "minion",
        }
    }

    fn disc(self) -> i64 {
        match self {
            UnitKind::Minion => 0,
            UnitKind::Boss => 1,
            UnitKind::Merc => 2,
            UnitKind::Summon => 3,
            UnitKind::Hero | UnitKind::Ignore => -1,
        }
    }
}

fn is_ignored_unit(type_name: &str) -> bool {
    type_name.starts_with("Town")
        || type_name.starts_with("KingsCore")
        || type_name.starts_with("HallOfStorms")
        || type_name.contains("Dummy")
        || type_name.contains("Blocker")
        || type_name.contains("CameraTarget")
        || type_name.contains("ArtUnit")
        || type_name.contains("ArtEndUnit")
        || type_name.contains("Collision")
        || type_name.contains("Controller")
        || type_name.contains("Visual")
        || type_name.contains("Icon")
        || type_name.contains("Beacon")
        || type_name.contains("Globe")
        || type_name.contains("PathingLine")
        || type_name.contains("Preview")
        || type_name.contains("Warning")
        || type_name.contains("Sconce")
        || type_name.contains("Indicator")
        || type_name.contains("Tribute")
        || type_name.contains("WatchTower")
}

fn is_boss_unit(type_name: &str) -> bool {
    type_name.contains("GraveGolem")
        || type_name.contains("Archangel")
        || type_name.contains("Boss")
        || type_name.contains("Punisher")
        || type_name.contains("Horseman")
}

fn is_merc_unit(type_name: &str) -> bool {
    type_name.starts_with("Merc")
        || type_name.contains("Hellbat")
        || type_name.contains("Goliath")
        || type_name.contains("TerranRaven")
        || type_name.contains("TempleDefender")
        || type_name.contains("OverwatchTurret")
        || type_name.contains("OverwatchMechanic")
        || type_name.contains("AllianceCavalry")
}

fn classify_unit(control_player_id: i64, type_name: &str) -> UnitKind {
    if type_name.starts_with("Hero") {
        return if (1..=10).contains(&control_player_id) {
            UnitKind::Hero
        } else {
            UnitKind::Ignore
        };
    }
    if is_ignored_unit(type_name) {
        return UnitKind::Ignore;
    }
    match control_player_id {
        15 => {
            if is_boss_unit(type_name) {
                UnitKind::Boss
            } else if is_merc_unit(type_name) {
                UnitKind::Merc
            } else {
                UnitKind::Ignore
            }
        }
        11 | 12 => {
            if is_boss_unit(type_name) {
                UnitKind::Boss
            } else if is_merc_unit(type_name) {
                UnitKind::Merc
            } else {
                UnitKind::Minion
            }
        }
        1..=10 => UnitKind::Summon,
        _ => UnitKind::Ignore,
    }
}

/// Engine / generic command `m_abilLink` values (move/attack-move, stop/hold, hearthstone,
/// taunt/dance/mount/common commands) observed across replays on multiple players/matches.
fn is_generic_abil_link(link: i64) -> bool {
    link < 120 || matches!(link, 168)
}

fn correlate_death_assists(
    deaths: &mut [Death],
    death_loops: &[i64],
    player_deaths: &[(i64, i64, Vec<i64>)],
) {
    let mut used = vec![false; player_deaths.len()];
    for (death, &death_loop) in deaths.iter_mut().zip(death_loops.iter()) {
        let best = player_deaths
            .iter()
            .enumerate()
            .filter(|(i, (_, victim, _))| !used[*i] && *victim == death.victim_player_id)
            .map(|(i, (pd_loop, _, _))| (i, (pd_loop - death_loop).abs()))
            .filter(|&(_, delta)| delta <= DEATH_CORRELATE_MAX_LOOPS)
            .min_by_key(|&(_, delta)| delta);
        if let Some((idx, _)) = best {
            used[idx] = true;
            let mut assists: Vec<i64> = player_deaths[idx]
                .2
                .iter()
                .copied()
                .filter(|&k| (1..=10).contains(&k))
                .filter(|&k| k != death.victim_player_id && Some(k) != death.killer_player_id)
                .collect();
            assists.sort_unstable();
            assists.dedup();
            death.assist_player_ids = assists;
        }
    }
}

fn infer_heroic_and_targets(
    raw_casts_by_abil: HashMap<(i64, i64), Vec<f64>>,
    raw_cast_targets: Vec<(f64, i64, i64, f64, f64)>,
    player_team: &HashMap<i64, i64>,
    level_first_t: &HashMap<(i64, i64), f64>,
) -> (Vec<HeroicCast>, Vec<CastTarget>) {
    let mut heroic_links: HashSet<(i64, i64)> = HashSet::new();
    let mut heroic_casts: Vec<HeroicCast> = Vec::new();

    for ((player_id, abil_link), mut ts) in raw_casts_by_abil {
        if is_generic_abil_link(abil_link) {
            continue;
        }
        let Some(&team) = player_team.get(&player_id) else {
            continue;
        };
        let Some(&t10) = level_first_t.get(&(team, 10)) else {
            continue;
        };
        ts.sort_by(|a, b| a.total_cmp(b));
        let mut dedup: Vec<f64> = Vec::with_capacity(ts.len());
        for t in ts {
            if dedup.last().is_none_or(|&last| t - last >= CAST_DEDUP_SEC) {
                dedup.push(t);
            }
        }
        if dedup.is_empty() || dedup.len() > HEROIC_MAX_CASTS {
            continue;
        }
        if dedup[0] < t10 - HEROIC_LVL10_TOLERANCE_SEC {
            continue;
        }
        let min_gap_ok = dedup.windows(2).all(|w| w[1] - w[0] >= HEROIC_MIN_GAP_SEC);
        if !min_gap_ok {
            continue;
        }
        heroic_links.insert((player_id, abil_link));
        let abil_link_u32 = u32::try_from(abil_link).ok();
        for t in dedup {
            heroic_casts.push(HeroicCast {
                t,
                player_id,
                abil_link: abil_link_u32,
            });
        }
    }

    heroic_casts.sort_by(|a, b| {
        a.t.total_cmp(&b.t)
            .then(a.player_id.cmp(&b.player_id))
            .then(a.abil_link.cmp(&b.abil_link))
    });

    let mut targets_sorted = raw_cast_targets;
    targets_sorted.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));

    let mut last_target_t: HashMap<i64, f64> = HashMap::new();
    let mut cast_targets: Vec<CastTarget> = Vec::with_capacity(targets_sorted.len());
    for (t, player_id, abil_link, tx, ty) in targets_sorted {
        let heroic = heroic_links.contains(&(player_id, abil_link));
        if !heroic
            && last_target_t
                .get(&player_id)
                .is_some_and(|&last| t - last < CAST_DEDUP_SEC)
        {
            continue;
        }
        last_target_t.insert(player_id, t);
        cast_targets.push(CastTarget {
            t,
            player_id,
            tx,
            ty,
            heroic,
        });
    }

    if cast_targets.len() > MAX_CAST_TARGETS {
        let heroic_count = cast_targets.iter().filter(|c| c.heroic).count();
        let non_heroic_budget = MAX_CAST_TARGETS.saturating_sub(heroic_count);
        let non_heroic_total = cast_targets.len().saturating_sub(heroic_count);
        let stride = if non_heroic_budget == 0 {
            usize::MAX
        } else {
            non_heroic_total.div_ceil(non_heroic_budget)
        };
        let mut seen_non_heroic = 0usize;
        cast_targets.retain(|c| {
            if c.heroic {
                return true;
            }
            let keep = seen_non_heroic.is_multiple_of(stride);
            seen_non_heroic += 1;
            keep
        });
    }

    (heroic_casts, cast_targets)
}

fn truncate_chat(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(MAX_CHAT_CHARS).collect())
}

fn extract_messages(
    replay: &Replay,
    user_to_player: &HashMap<i64, i64>,
    player_team: &HashMap<i64, i64>,
    norm_world: &impl Fn(i64, i64) -> (f64, f64),
    duration_sec: f64,
) -> (Vec<MapPing>, Vec<ChatBubble>, Option<String>) {
    let messages = match replay.message_events() {
        Ok(m) => m,
        Err(e) => {
            return (
                Vec::new(),
                Vec::new(),
                Some(format!("messages unavailable: {e}")),
            )
        }
    };

    let mut pings: Vec<MapPing> = Vec::new();
    let mut chat: Vec<ChatBubble> = Vec::new();

    for ev in &messages {
        let uid = ev
            .field("_userid")
            .and_then(|u| u.field("m_userId"))
            .and_then(Value::as_int);
        let Some(player_id) = uid.and_then(|u| user_to_player.get(&u).copied()) else {
            continue;
        };
        let Some(team) = player_team
            .get(&player_id)
            .copied()
            .filter(|t| (0..=1).contains(t))
            .map(|t| t as u8)
        else {
            continue;
        };
        let t = loop_to_sec(field_int(ev, "_gameloop").unwrap_or(0));
        if t < 0.0 || t > duration_sec {
            continue;
        }
        match event_name(ev) {
            "SPingMessage" => {
                if pings.len() >= MAX_PINGS {
                    continue;
                }
                let Some(pt) = ev.field("m_point") else {
                    continue;
                };
                let (Some(x), Some(y)) = (
                    pt.field("x").and_then(Value::as_int),
                    pt.field("y").and_then(Value::as_int),
                ) else {
                    continue;
                };
                let (nx, ny) = norm_world(x, y);
                if (0.0..=1.0).contains(&nx) && (0.0..=1.0).contains(&ny) {
                    pings.push(MapPing {
                        t,
                        player_id,
                        team,
                        x: q3(nx),
                        y: q3(ny),
                        kind: "ping".to_string(),
                    });
                }
            }
            "SChatMessage" => {
                if chat.len() >= MAX_CHAT {
                    continue;
                }
                let Some(raw) = ev.field("m_string").and_then(Value::as_str_lossy) else {
                    continue;
                };
                if let Some(text) = truncate_chat(&raw) {
                    chat.push(ChatBubble {
                        t,
                        player_id,
                        team,
                        text,
                    });
                }
            }
            _ => {}
        }
    }

    pings.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.player_id.cmp(&b.player_id)));
    chat.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.player_id.cmp(&b.player_id)));
    (pings, chat, None)
}

pub(crate) fn loop_to_sec(gameloop: i64) -> f64 {
    (gameloop as f64 - LOOP_OFFSET as f64) / LOOPS_PER_SEC
}

pub(crate) fn build(replay: &Replay) -> Result<ViewerModel, Error> {
    Ok(build_and_toons(replay)?.0)
}

pub(crate) fn build_and_toons(replay: &Replay) -> Result<(ViewerModel, Vec<(i64, String)>), Error> {
    let tracker = replay.tracker_events()?;
    let details = replay.details()?;
    let ResolvedPlayers {
        user_to_player,
        player_team,
        toons,
    } = resolve_players(&tracker, &details);

    // Pass 1 over tracker: map size, unit(tagIndex)->(player, kind), pending structures.
    let mut ms_xy: Option<(f64, f64)> = None;
    let mut unit_player: HashMap<i64, (i64, UnitKind)> = HashMap::new();
    let mut pending_structures: Vec<(i64, &'static str, i64, i64, i64, i64)> = Vec::new();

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
                if !(1..=12).contains(&p) && p != 15 {
                    continue;
                }
                let type_name = e.field("m_unitTypeName").and_then(Value::as_str);
                if let Some(idx) = field_int(e, "m_unitTagIndex") {
                    let kind = type_name
                        .map(|n| classify_unit(p, n))
                        .unwrap_or(UnitKind::Ignore);
                    unit_player.insert(idx, (p, kind));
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
            _ => {}
        }
    }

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
    let mut minion_seen: HashSet<(i64, i64, i64, i64, i64)> = HashSet::new();
    let mut minion_seen_count: u64 = 0; // non-hero units met (before dedup), for the truncation warning
    let mut minion_truncated = false;
    let mut life: HashMap<i64, Vec<Interval>> = HashMap::new();
    let mut open_from: HashMap<i64, f64> = HashMap::new();
    let mut deaths: Vec<Death> = Vec::new();
    let mut death_loops: Vec<i64> = Vec::new();
    let mut player_deaths: Vec<(i64, i64, Vec<i64>)> = Vec::new();
    let mut camp_events: Vec<FeedEvent> = Vec::new();
    let mut level_first_t: HashMap<(i64, i64), f64> = HashMap::new(); // (team, level) → earliest t

    for e in &tracker {
        match event_name(e) {
            "SUnitBornEvent" | "SUnitRevivedEvent" => {
                let Some(idx) = field_int(e, "m_unitTagIndex") else {
                    continue;
                };
                if let Some(&(p, UnitKind::Hero)) = unit_player.get(&idx) {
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
                let mut record_pos = |d: i64, rx: i64, ry: i64| -> bool {
                    let Some(next_idx) = idx.checked_add(d) else {
                        return false;
                    };
                    idx = next_idx;
                    match unit_player.get(&idx) {
                        Some(&(p, UnitKind::Hero)) => {
                            let (x, y) = norm_tile(rx, ry);
                            samples.entry(p).or_default().push(Sample {
                                t,
                                x: q3(x),
                                y: q3(y),
                                exact: true,
                            });
                        }
                        Some(&(_, UnitKind::Ignore)) | None => {}
                        Some(&(p, kind)) => {
                            minion_seen_count += 1;
                            if minions.len() >= MINION_CAP {
                                minion_truncated = true;
                                return true;
                            }
                            let team = match p {
                                11 => 0,
                                12 => 1,
                                1..=10 => player_team.get(&p).copied().unwrap_or(-1),
                                _ => -1,
                            };
                            let (x, y) = norm_tile(rx, ry);
                            let (qx, qy) = (q3(x.clamp(0.0, 1.0)), q3(y.clamp(0.0, 1.0)));
                            let gx = (qx * 64.0).floor() as i64;
                            let gy = (qy * 64.0).floor() as i64;
                            let tbucket = (t / MINION_TIME_BUCKET_SEC).floor() as i64;
                            if minion_seen.insert((gx, gy, team, kind.disc(), tbucket)) {
                                minions.push(MinionSample {
                                    t,
                                    x: qx,
                                    y: qy,
                                    team,
                                    kind: kind.as_minion_kind().to_string(),
                                });
                            }
                        }
                    }
                    true
                };
                // Fast path: all items are integers (avoid allocating Vec<i64> per event).
                if items.iter().all(|v| v.as_int().is_some()) {
                    for tri in items.as_chunks::<3>().0 {
                        let (Some(d), Some(rx), Some(ry)) =
                            (tri[0].as_int(), tri[1].as_int(), tri[2].as_int())
                        else {
                            break;
                        };
                        if !record_pos(d, rx, ry) {
                            break;
                        }
                    }
                } else {
                    let ints: Vec<i64> = items.iter().filter_map(Value::as_int).collect();
                    for tri in ints.as_chunks::<3>().0 {
                        if !record_pos(tri[0], tri[1], tri[2]) {
                            break;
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
                let Some(&(victim_player_id, UnitKind::Hero)) = unit_player.get(&idx) else {
                    continue;
                };
                let gameloop = field_int(e, "_gameloop").unwrap_or(0);
                let t = t_cached.unwrap_or_else(|| loop_to_sec(gameloop));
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
                    assist_player_ids: Vec::new(),
                });
                death_loops.push(gameloop);
            }
            "SStatGameEvent" => {
                match e.field("m_eventName").and_then(Value::as_str) {
                    Some("PlayerDeath") => {
                        let Some(victim) =
                            int_data_int(e, "PlayerID").filter(|v| (1..=10).contains(v))
                        else {
                            continue;
                        };
                        let killers: Vec<i64> = e
                            .field("m_intData")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .filter(|kv| {
                                kv.field("m_key").and_then(Value::as_str) == Some("KillingPlayer")
                            })
                            .filter_map(|kv| kv.field("m_value").and_then(Value::as_int))
                            .collect();
                        let gameloop = field_int(e, "_gameloop").unwrap_or(0);
                        player_deaths.push((gameloop, victim, killers));
                    }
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
    correlate_death_assists(&mut deaths, &death_loops, &player_deaths);
    minions.sort_by(|a, b| a.t.total_cmp(&b.t));
    deaths.sort_by(|a, b| a.t.total_cmp(&b.t));
    structures.sort_by(|a, b| (a.team, &a.kind).cmp(&(b.team, &b.kind)));

    // 4) densification via SCmd*/TargetPoint game events keyed by _userid → playerId.
    //    Filtered at the bitstream level across the 4 eventids that can carry
    //    SHeroTalentTreeSelectedEvent (110), m_abil (27, 76), or m_data.TargetPoint (26, 27).
    let mut cmd_samples: HashMap<i64, Vec<Sample>> = HashMap::new();
    let mut cast_times: HashMap<i64, Vec<f64>> = HashMap::new();
    let mut raw_casts_by_abil: HashMap<(i64, i64), Vec<f64>> = HashMap::new();
    let mut raw_cast_targets: Vec<(f64, i64, i64, f64, f64)> = Vec::new();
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
            let abil_opt = ev.field("m_abil").filter(|v| !matches!(v, Value::Null));
            let abil_link = abil_opt
                .and_then(|a| a.field("m_abilLink"))
                .and_then(Value::as_int);
            let t = loop_to_sec(field_int(&ev, "_gameloop").unwrap_or(0));
            if abil_opt.is_some() {
                if let Some(p) = p {
                    if t >= 0.0 {
                        cast_times.entry(p).or_default().push(t);
                        if let Some(link) = abil_link.filter(|&l| !is_generic_abil_link(l)) {
                            raw_casts_by_abil.entry((p, link)).or_default().push(t);
                        }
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
            let (nx, ny) = norm_world(x, y);
            if (0.0..=1.0).contains(&nx) && (0.0..=1.0).contains(&ny) {
                let (qx, qy) = (q3(nx), q3(ny));
                cmd_samples.entry(p).or_default().push(Sample {
                    t,
                    x: qx,
                    y: qy,
                    exact: false,
                });
                if t >= 0.0 {
                    if let Some(link) = abil_link.filter(|&l| !is_generic_abil_link(l)) {
                        raw_cast_targets.push((t, p, link, qx, qy));
                    }
                }
            }
        },
    )?;

    // Sort + time dedup of the casts: a cast within the CAST_DEDUP_SEC following the
    // previous kept cast (same player) is dropped — avoids a near-continuous flash when
    // several consecutive SCmdEvents carry m_abil for the same key press.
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
        .filter(|(_, kind)| *kind == UnitKind::Hero)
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

    // 11) heroic casts & skillshot target vectors (inferred using team level 10 + min gap).
    let (heroic_casts, cast_targets) = infer_heroic_and_targets(
        raw_casts_by_abil,
        raw_cast_targets,
        &player_team,
        &level_first_t,
    );

    // 12) levels collected in Pass 2.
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

    // 13) best-effort pings and chat bubbles from replay.message.events.
    let (pings, chat, msg_warning) = extract_messages(
        replay,
        &user_to_player,
        &player_team,
        &norm_world,
        duration_sec,
    );

    // 14) per-map objectives (US-21..24)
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
    if let Some(w) = msg_warning {
        warnings.push(w);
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
        cast_targets,
        heroic_casts,
        pings,
        chat,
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

// Value of an SStatGameEvent.m_stringData by key (same key/value schema as int_data_int).
fn string_data_str<'a>(e: &'a Value, key: &str) -> Option<&'a str> {
    let data = e.field("m_stringData").and_then(Value::as_array)?;
    for kv in data {
        if kv.field("m_key").and_then(Value::as_str) == Some(key) {
            return kv.field("m_value").and_then(Value::as_str);
        }
    }
    None
}

struct ResolvedPlayers {
    user_to_player: HashMap<i64, i64>,
    player_team: HashMap<i64, i64>,
    toons: Vec<(i64, String)>,
}

/// Resolves `(user_to_player, player_team, toons)` for tracker players `1..=10`.
///
/// Primary source is `SStatGameEvent` `"PlayerInit"` (`PlayerID`, `Team`, `ToonHandle`), which
/// stays accurate even in custom games with observers where `details.players[*].working_set_slot_id`
/// skips observer slots while `SPlayerSetupEvent.m_slotId` remains a dense 0-based index into
/// `details.players`. Falls back to `details.players[m_slotId]` (then `working_set_slot_id`) for
/// players missing from `PlayerInit` (e.g. AI or older replays).
fn resolve_players(tracker: &[Value], details: &storm_replay::ReplayDetails) -> ResolvedPlayers {
    let mut toon_to_team: HashMap<&str, i64> = HashMap::new();
    let mut wslot_to_player: HashMap<i64, (&str, i64)> = HashMap::new();
    for p in &details.players {
        if !p.toon_handle.is_empty() {
            toon_to_team.insert(p.toon_handle.as_str(), p.team_id);
        }
        if let Some(slot) = p.working_set_slot_id {
            wslot_to_player.insert(slot, (p.toon_handle.as_str(), p.team_id));
        }
    }

    let mut user_to_player: HashMap<i64, i64> = HashMap::new();
    let mut player_team: HashMap<i64, i64> = HashMap::new();
    let mut pid_to_toon: HashMap<i64, String> = HashMap::new();
    let mut setup_slots: Vec<(i64, i64)> = Vec::new();

    for e in tracker {
        match event_name(e) {
            "SStatGameEvent"
                if e.field("m_eventName").and_then(Value::as_str) == Some("PlayerInit") =>
            {
                let Some(pid) = int_data_int(e, "PlayerID").filter(|p| (1..=10).contains(p)) else {
                    continue;
                };
                let team_opt = int_data_int(e, "Team")
                    .map(|t| t - 1)
                    .filter(|t| (0..=1).contains(t));
                let toon_opt = string_data_str(e, "ToonHandle").filter(|s| !s.is_empty());
                if let Some(toon) = toon_opt {
                    pid_to_toon.insert(pid, toon.to_string());
                }
                if let Some(team) = toon_opt
                    .and_then(|t| toon_to_team.get(t).copied())
                    .or(team_opt)
                {
                    player_team.insert(pid, team);
                }
            }
            "SPlayerSetupEvent" => {
                if let Some(pid) = field_int(e, "m_playerId").filter(|p| (1..=10).contains(p)) {
                    if let Some(uid) = field_int(e, "m_userId") {
                        user_to_player.insert(uid, pid);
                    }
                    if let Some(slot) = field_int(e, "m_slotId") {
                        setup_slots.push((pid, slot));
                    }
                }
            }
            _ => {}
        }
    }

    for (pid, slot) in setup_slots {
        if pid_to_toon.contains_key(&pid) && player_team.contains_key(&pid) {
            continue;
        }
        let resolved = usize::try_from(slot)
            .ok()
            .and_then(|i| details.players.get(i))
            .map(|p| (p.toon_handle.as_str(), p.team_id))
            .or_else(|| wslot_to_player.get(&slot).copied());
        if let Some((toon, team)) = resolved {
            if !toon.is_empty() {
                pid_to_toon.entry(pid).or_insert_with(|| toon.to_string());
            }
            player_team.entry(pid).or_insert(team);
        }
    }

    let mut toons: Vec<(i64, String)> = pid_to_toon.into_iter().collect();
    toons.sort_by_key(|(p, _)| *p);
    ResolvedPlayers {
        user_to_player,
        player_team,
        toons,
    }
}

// playerId (1..=10) → toon_handle: authoritative `PlayerInit` stat event with
// `SPlayerSetupEvent` (`details.players[m_slotId]`, then `working_set_slot_id`) fallback.
pub(crate) fn player_toons(replay: &Replay) -> Result<Vec<(i64, String)>, crate::Error> {
    let tracker = replay.tracker_events()?;
    let details = replay.details()?;
    Ok(resolve_players(&tracker, &details).toons)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn unit_classification_covers_boss_merc_summon_minion_and_ignore() {
        // Bosses (neutral defender p=15 and captured laner p=11/12)
        for (p, name) in [
            (15, "JungleGraveGolemDefender"),
            (11, "JungleGraveGolemLaner"),
            (15, "TerranArchangelDefender"),
            (12, "TerranArchangelLaner"),
            (15, "TempleGuardianBoss"),
            (15, "MercHorsemanDefender"),
            (11, "BossDuelLanerHell"),
            (12, "MercPunisherLaner"),
        ] {
            assert_eq!(classify_unit(p, name), UnitKind::Boss, "{p} {name}");
        }

        // Mercs
        for (p, name) in [
            (15, "MercDefenderMeleeKnight"),
            (15, "MercDefenderSiegeGiant"),
            (11, "MercLanerSiegeGiant"),
            (12, "MercSiegeTrooperLaner"),
            (15, "MercSiegeTrooperDefender"),
            (11, "TerranHellbat"),
            (15, "TerranGoliathDefender"),
            (11, "TerranRaven"),
            (15, "TempleDefenderRanged"),
            (15, "OverwatchTurret"),
            (11, "AllianceCavalry"),
        ] {
            assert_eq!(classify_unit(p, name), UnitKind::Merc, "{p} {name}");
        }

        // Player-owned summons
        for name in [
            "WitchDoctorGargantuan",
            "WitchDoctorCorpseSpider",
            "AbathurToxicNest",
            "RehgarEarthbindTotem",
            "FirebatBunkerDropBunkerUnit",
            "JunkratRIPTire",
        ] {
            assert_eq!(classify_unit(3, name), UnitKind::Summon, "{name}");
        }

        // Lane minions
        for name in [
            "FootmanMinion",
            "RangedMinion",
            "WizardMinion",
            "CatapultMinion",
        ] {
            assert_eq!(classify_unit(11, name), UnitKind::Minion, "{name}");
        }

        // Ignored noise/dummies/structures
        for (p, name) in [
            (11, "TownTowerL2"),
            (11, "KingsCore"),
            (11, "ExperienceGlobeMinion"),
            (12, "RegenGlobe"),
            (15, "MercCoweringDefenderOrientDummy"),
            (3, "DeadUnitCameraTarget"),
            (3, "TassadarForceWallArtUnitCenter"),
            (3, "LeoricEntombCollision"),
            (3, "AmazonBallLightningController"),
            (0, "StormGameStartPathingBlocker"),
        ] {
            assert_eq!(classify_unit(p, name), UnitKind::Ignore, "{p} {name}");
        }

        // Hero only for players 1..=10
        assert_eq!(classify_unit(1, "HeroJaina"), UnitKind::Hero);
        assert_eq!(classify_unit(15, "HeroFake"), UnitKind::Ignore);
    }

    #[test]
    fn death_assist_correlation_excludes_victim_and_killer_and_dedups() {
        let mut deaths = vec![
            Death {
                t: 100.0,
                x: 0.5,
                y: 0.5,
                victim_player_id: 8,
                killer_player_id: Some(2),
                assist_player_ids: Vec::new(),
            },
            Death {
                t: 200.0,
                x: 0.4,
                y: 0.4,
                victim_player_id: 6,
                killer_player_id: None,
                assist_player_ids: Vec::new(),
            },
        ];
        let death_loops = vec![2210, 3810];
        let player_deaths = vec![
            (2211, 8, vec![5, 2, 1, 8, 5, 3, 15]),
            (4000, 6, vec![1, 2]), // outside loop window
        ];
        correlate_death_assists(&mut deaths, &death_loops, &player_deaths);
        assert_eq!(deaths[0].assist_player_ids, vec![1, 3, 5]);
        assert!(deaths[1].assist_player_ids.is_empty());
    }

    #[test]
    fn heroic_inference_and_target_cap_behave_cleanly() {
        let mut player_team = HashMap::new();
        player_team.insert(1, 0);
        let mut level_first_t = HashMap::new();
        level_first_t.insert((0, 10), 400.0);

        let mut raw_casts: HashMap<(i64, i64), Vec<f64>> = HashMap::new();
        // Real heroic: after lv10, 3 casts, >= 25s apart
        raw_casts.insert((1, 530), vec![410.0, 410.1, 500.0, 595.0]);
        // Pre-10 basic ability: excluded
        raw_casts.insert((1, 520), vec![50.0, 100.0, 420.0]);
        // Generic hearthstone/common: excluded
        raw_casts.insert((1, 115), vec![420.0, 500.0]);
        raw_casts.insert((1, 168), vec![450.0]);
        // Too-short cooldown: excluded
        raw_casts.insert((1, 540), vec![420.0, 430.0, 460.0]);

        let raw_targets = vec![
            (410.0, 1, 530, 0.5, 0.5),
            (410.05, 1, 520, 0.6, 0.6), // basic right after heroic
            (420.0, 1, 520, 0.7, 0.7),
            (420.1, 1, 530, 0.8, 0.8), // heroic right after basic must NOT be dropped
        ];
        // Add enough non-heroic targets to exercise cap
        let mut many_targets = raw_targets;
        for i in 0..MAX_CAST_TARGETS + 100 {
            many_targets.push((600.0 + i as f64 * 0.5, 1, 520, 0.3, 0.3));
        }

        let (heroics, targets) =
            infer_heroic_and_targets(raw_casts, many_targets, &player_team, &level_first_t);
        assert_eq!(heroics.len(), 3);
        assert!(heroics.iter().all(|h| h.abil_link == Some(530)));
        assert!(targets.len() <= MAX_CAST_TARGETS);
        assert_eq!(targets.iter().filter(|c| c.heroic).count(), 2);
    }

    #[test]
    fn truncate_chat_trims_rejects_empty_and_caps_unicode() {
        assert_eq!(truncate_chat("   \t\n  "), None);
        assert_eq!(truncate_chat("  gg wp  "), Some("gg wp".to_string()));
        let long = "é".repeat(150);
        let cut = truncate_chat(&long).unwrap();
        assert_eq!(cut.chars().count(), MAX_CHAT_CHARS);
    }

    #[test]
    fn serde_omits_defaults_and_roundtrips_v7_json() {
        let m = MinionSample {
            t: 1.0,
            x: 0.5,
            y: 0.5,
            team: 0,
            kind: "minion".to_string(),
        };
        let mj = serde_json::to_value(&m).unwrap();
        assert!(mj.get("kind").is_none(), "default minion kind must omit");
        let m_back: MinionSample = serde_json::from_value(mj).unwrap();
        assert_eq!(m_back.kind, "minion");

        let boss = MinionSample {
            t: 2.0,
            x: 0.3,
            y: 0.4,
            team: -1,
            kind: "boss".to_string(),
        };
        assert_eq!(serde_json::to_value(&boss).unwrap()["kind"], "boss");

        let d = Death {
            t: 10.0,
            x: 0.5,
            y: 0.5,
            victim_player_id: 1,
            killer_player_id: Some(6),
            assist_player_ids: Vec::new(),
        };
        let dj = serde_json::to_value(&d).unwrap();
        assert!(
            dj.get("assistPlayerIds").is_none(),
            "empty assistPlayerIds must omit"
        );
        let d_back: Death = serde_json::from_value(dj).unwrap();
        assert!(d_back.assist_player_ids.is_empty());

        let hc = HeroicCast {
            t: 400.0,
            player_id: 2,
            abil_link: None,
        };
        assert!(serde_json::to_value(&hc).unwrap().get("abilLink").is_none());
    }

    fn observer_shifted_details() -> storm_replay::ReplayDetails {
        let rows = [
            ("matella", "Thrall", 0, 0, "2-Hero-1-2844614"),
            ("Ubi", "Genji", 0, 1, "2-Hero-1-13362372"),
            ("Dynouh", "Orphea", 0, 2, "2-Hero-1-11511212"),
            ("Rehgar", "Rehgar", 0, 3, "2-Hero-1-12969702"),
            ("Undead", "Muradin", 1, 5, "2-Hero-1-1465396"),
            ("Harkness2", "Mal'Ganis", 0, 6, "2-Hero-1-12542619"),
            ("Arunas", "Alarak", 1, 7, "2-Hero-1-577276"),
            ("Yulia", "Anduin", 1, 8, "2-Hero-1-175325"),
            ("ruini", "Falstad", 1, 9, "2-Hero-1-5931531"),
            ("Epixors", "Arthas", 1, 10, "2-Hero-1-527738"),
        ];
        storm_replay::ReplayDetails {
            title: "Dragon Shire".to_string(),
            time_utc: 0,
            time_local_offset: 0,
            players: rows
                .into_iter()
                .map(
                    |(name, hero, team_id, wslot, toon)| storm_replay::PlayerDetails {
                        name: name.to_string(),
                        hero: hero.to_string(),
                        team_id,
                        result: 1,
                        working_set_slot_id: Some(wslot),
                        toon_handle: toon.to_string(),
                    },
                )
                .collect(),
        }
    }

    fn setup_event(pid: i64, uid: i64, slot: i64) -> Value {
        Value::Struct(vec![
            (
                "_event".into(),
                Value::Str("NNet.Replay.Tracker.SPlayerSetupEvent".into()),
            ),
            ("m_playerId".into(), Value::Int(pid)),
            ("m_userId".into(), Value::Int(uid)),
            ("m_slotId".into(), Value::Int(slot)),
        ])
    }

    fn player_init_event(pid: i64, team: i64, toon: &str) -> Value {
        Value::Struct(vec![
            (
                "_event".into(),
                Value::Str("NNet.Replay.Tracker.SStatGameEvent".into()),
            ),
            ("m_eventName".into(), Value::Str("PlayerInit".into())),
            (
                "m_intData".into(),
                Value::Array(vec![
                    Value::Struct(vec![
                        ("m_key".into(), Value::Str("PlayerID".into())),
                        ("m_value".into(), Value::Int(pid)),
                    ]),
                    Value::Struct(vec![
                        ("m_key".into(), Value::Str("Team".into())),
                        ("m_value".into(), Value::Int(team)),
                    ]),
                ]),
            ),
            (
                "m_stringData".into(),
                Value::Array(vec![
                    Value::Struct(vec![
                        ("m_key".into(), Value::Str("Controller".into())),
                        ("m_value".into(), Value::Str("User".into())),
                    ]),
                    Value::Struct(vec![
                        ("m_key".into(), Value::Str("ToonHandle".into())),
                        ("m_value".into(), Value::Str(toon.into())),
                    ]),
                ]),
            ),
        ])
    }

    #[test]
    fn resolve_players_handles_observer_shifted_slots_with_player_init() {
        let details = observer_shifted_details();
        let mut tracker = Vec::new();
        for (i, p) in details.players.iter().enumerate() {
            let pid = i as i64 + 1;
            let uid = if pid <= 4 { pid - 1 } else { pid };
            tracker.push(setup_event(pid, uid, i as i64));
            tracker.push(player_init_event(pid, p.team_id + 1, &p.toon_handle));
        }

        let ResolvedPlayers {
            user_to_player,
            player_team,
            toons,
        } = resolve_players(&tracker, &details);
        assert_eq!(toons.len(), 10);
        let toon_map: HashMap<i64, &str> = toons.iter().map(|(p, t)| (*p, t.as_str())).collect();
        assert_eq!(toon_map[&5], "2-Hero-1-1465396"); // Muradin
        assert_eq!(player_team[&5], 1);
        assert_eq!(toon_map[&6], "2-Hero-1-12542619"); // Mal'Ganis
        assert_eq!(player_team[&6], 0);
        assert_eq!(toon_map[&10], "2-Hero-1-527738"); // Arthas
        assert_eq!(player_team[&10], 1);
        assert_eq!(user_to_player[&5], 5);
        assert_eq!(user_to_player[&10], 10);
    }

    #[test]
    fn resolve_players_falls_back_to_details_index_without_player_init() {
        let details = observer_shifted_details();
        let mut tracker = Vec::new();
        for i in 0..details.players.len() {
            let pid = i as i64 + 1;
            let uid = if pid <= 4 { pid - 1 } else { pid };
            tracker.push(setup_event(pid, uid, i as i64));
        }

        let ResolvedPlayers {
            player_team, toons, ..
        } = resolve_players(&tracker, &details);
        assert_eq!(toons.len(), 10);
        let toon_map: HashMap<i64, &str> = toons.iter().map(|(p, t)| (*p, t.as_str())).collect();
        assert_eq!(toon_map[&5], "2-Hero-1-1465396"); // Muradin
        assert_eq!(player_team[&5], 1);
        assert_eq!(toon_map[&6], "2-Hero-1-12542619"); // Mal'Ganis
        assert_eq!(player_team[&6], 0);
        assert_eq!(toon_map[&10], "2-Hero-1-527738"); // Arthas
        assert_eq!(player_team[&10], 1);
    }
}
