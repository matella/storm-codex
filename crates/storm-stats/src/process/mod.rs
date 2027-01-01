//! Port of `processReplay` (hots-parser/parser.js) — phase by phase, identical semantics
//! (bugs included: any deliberate deviation is a documented tolerance of the harness).

use crate::constants::{hero_attribute, replay_types, rt_int, rt_str, status};
use crate::convert::jval;
use serde_json::{json, Map, Value as J};
use std::collections::HashMap;
use std::path::Path;
use storm_replay::Replay;

mod draft;
mod events;
mod js;
mod messages;
mod objectives;
mod teams;
use draft::*;
use events::*;
use js::*;
use messages::*;
use objectives::*;
use teams::*;

/// Result of processReplay: `{match, players, status}` (or `{status}` on rejection).
pub struct Output {
    pub status: i64,
    pub match_: Option<Map<String, J>>,
    pub players: Option<Map<String, J>>,
    /// `toon_handle → m_hotkeyProfile` (SUserOptionsEvent). Outside `to_json`: storm-codex extension,
    /// not compared by the Node parity harness.
    pub hotkey_profiles: HashMap<String, String>,
    /// `toon_handle → number of `SCmdEvent`s` (commands) issued during the game (loading excluded);
    /// basis of the APM. Outside `to_json`, like `hotkey_profiles`.
    pub actions: HashMap<String, i64>,
}

impl Output {
    fn rejected(status: i64) -> Output {
        Output {
            status,
            match_: None,
            players: None,
            hotkey_profiles: HashMap::new(),
            actions: HashMap::new(),
        }
    }

    pub fn to_json(&self) -> J {
        let mut o = Map::new();
        if let Some(m) = &self.match_ {
            o.insert("match".into(), J::Object(m.clone()));
        }
        if let Some(p) = &self.players {
            o.insert("players".into(), J::Object(p.clone()));
        }
        o.insert("status".into(), J::from(self.status));
        J::Object(o)
    }
}

/// Equivalent of processReplay's `try/catch`: any "exception" of the port → Failure status.
enum Abort {
    /// Explicit `return { status: X }` of parser.js.
    Status(i64),
    /// JS exception (undefined access, etc.) → catch → Failure. The message is only used for
    /// local debugging (hots-parser does not output it either).
    Throw(#[allow(dead_code)] String),
}

impl From<storm_replay::Error> for Abort {
    fn from(e: storm_replay::Error) -> Abort {
        Abort::Throw(e.to_string())
    }
}

type R<T> = Result<T, Abort>;

/// Recent (single-lane) ARAM maps: included in `hots-parser 7.56.1` `MapType` and
/// `ARAMMaps`. These maps have no PvE objectives (`match.objective = {type, events: []}`),
/// so the objective handlers are no-ops (guarded by `objective_less_map`).
const ARAM_MAPS: [&str; 4] = [
    "Lost Cavern",
    "Silver City",
    "Braxis Outpost",
    "Industrial District",
];

/// `match.map` is an ARAM map without PvE objectives → the objective handlers are no-ops.
fn objective_less_map(match_: &Map<String, J>) -> bool {
    match_
        .get("map")
        .and_then(J::as_str)
        .is_some_and(|m| ARAM_MAPS.contains(&m))
}

/// Coordinates of the three copies of a takedown object (in JS, `match.takedowns`,
/// `players[victim].deaths`, and `players[killer].takedowns` share the same object reference).
pub(super) struct TakedownRef {
    pub(super) victim: String,
    pub(super) victim_death_idx: usize,
    pub(super) killers: Vec<(String, usize)>,
}

/// `getBattletags(buffer, playerList)` — regex over the raw battlelobby.
fn get_battletags(buffer: &[u8], player_list: &[SV]) -> Vec<J> {
    // XRegExp('(\\p{L}|\\d){3,24}#\\d{4,10}[zØ]?', 'g') over buffer.toString()
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"[\p{L}\d]{3,24}#\d{4,10}[zØ]?").unwrap_or_else(|e| panic!("{e}"))
    });
    let text = String::from_utf8_lossy(buffer);
    let mut tag_map = Vec::new();
    let mut i = 0usize;
    for m in re.find_iter(&text) {
        let full = m.as_str();
        let Some(hash) = full.find('#') else { continue };
        let (name, tag) = (&full[..hash], &full[hash + 1..]);
        let Some(p) = player_list.get(i) else { break };
        if vget_str_cow(p, &["m_name"]).as_deref() == Some(name) {
            let toon = format!(
                "{}-{}-{}-{}",
                vget(p, &["m_toon", "m_region"])
                    .and_then(SV::as_int)
                    .unwrap_or_default(),
                vget_str_cow(p, &["m_toon", "m_programId"]).unwrap_or_default(),
                vget(p, &["m_toon", "m_realm"])
                    .and_then(SV::as_int)
                    .unwrap_or_default(),
                vget(p, &["m_toon", "m_id"])
                    .and_then(SV::as_int)
                    .unwrap_or_default(),
            );
            tag_map.push(json!({"tag": tag, "name": name, "full": full, "ToonHandle": toon}));
            i += 1;
        }
    }
    tag_map
}

/// Data decoded once (equivalent of `parse(file, AllReplayData)`).
pub(crate) struct Ctx<'a> {
    pub details: SV,
    pub initdata: SV,
    pub attributes: J,
    pub tracker: Vec<SV>,
    pub tags: Vec<J>,
    // game/message events decoded on demand (large streams)
    pub replay: &'a Replay,
}

fn attributes_json(a: &storm_replay::Attributes) -> J {
    let mut scopes = Map::new();
    for (scope, attrs) in &a.scopes {
        let mut inner = Map::new();
        for (attrid, values) in attrs {
            inner.insert(
                attrid.to_string(),
                J::Array(
                    values
                        .iter()
                        .map(|v| {
                            json!({
                                "namespace": v.namespace,
                                "attrid": v.attrid,
                                "value": String::from_utf8_lossy(&v.value).into_owned(),
                            })
                        })
                        .collect(),
                ),
            );
        }
        scopes.insert(scope.to_string(), J::Object(inner));
    }
    json!({"source": a.source, "mapNamespace": a.map_namespace, "scopes": scopes})
}

pub fn process_replay(path: &Path, filename: &str) -> Output {
    let replay = match Replay::open(path) {
        Ok(r) => r,
        Err(e) => {
            if std::env::var_os("STORM_STATS_DEBUG").is_some() {
                eprintln!("throw: {e}");
            }
            return Output::rejected(status::FAILURE);
        }
    };
    process_open_replay(&replay, filename)
}

/// Processes an already-opened [`Replay`] without re-opening the MPQ archive.
pub fn process_open_replay(replay: &Replay, filename: &str) -> Output {
    let (out, _) = process_open_replay_inner(replay, filename, false);
    out
}

/// Opens and processes a replay in a single MPQ open, returning the raw
/// `replay.server.battlelobby` bytes alongside [`Output`] so callers (e.g. party extraction)
/// never re-open the archive or decompress `battlelobby` a second time.
pub fn process_replay_with_battlelobby(path: &Path, filename: &str) -> (Output, Option<Vec<u8>>) {
    let replay = match Replay::open(path) {
        Ok(r) => r,
        Err(e) => {
            if std::env::var_os("STORM_STATS_DEBUG").is_some() {
                eprintln!("throw: {e}");
            }
            return (Output::rejected(status::FAILURE), None);
        }
    };
    process_open_replay_inner(&replay, filename, true)
}

fn process_open_replay_inner(
    replay: &Replay,
    filename: &str,
    return_lobby: bool,
) -> (Output, Option<Vec<u8>>) {
    let mut lobby_out: Option<Vec<u8>> = None;
    let res = process_inner(replay, filename, return_lobby, &mut lobby_out);
    match res {
        Ok(out) => (out, lobby_out),
        Err(Abort::Status(s)) => (Output::rejected(s), lobby_out),
        Err(Abort::Throw(msg)) => {
            if std::env::var_os("STORM_STATS_DEBUG").is_some() {
                eprintln!("throw: {msg}");
            }
            (Output::rejected(status::FAILURE), lobby_out)
        }
    }
}

fn load<'a>(replay: &'a Replay, return_lobby: bool, lobby_out: &mut Option<Vec<u8>>) -> R<Ctx<'a>> {
    let details = replay.details_raw()?;
    let initdata = replay.initdata_raw()?;
    let attributes = attributes_json(&replay.attributes()?);

    // Skip unused tracker event types (`UnitInit`, `UnitDone`, `UnitTypeChange`,
    // `Upgrade`, `PlayerSetup`, `HeroBanned`) directly in the bitstream, and keep
    // all remaining tracker events as `storm_replay::Value` (zero `jval()` conversion).
    let keep_born = rt_int("TrackerEvent", "UnitBorn");
    let keep_died = rt_int("TrackerEvent", "UnitDied");
    let keep_owner = rt_int("TrackerEvent", "UnitOwnerChange");
    let keep_pos = rt_int("TrackerEvent", "UnitPositions");
    let keep_stat = rt_int("TrackerEvent", "Stat");
    let keep_score = rt_int("TrackerEvent", "Score");
    let keep_revived = rt_int("TrackerEvent", "UnitRevived");
    let keep_picked = rt_int("TrackerEvent", "HeroPicked");
    let keep_swapped = rt_int("TrackerEvent", "HeroSwapped");
    let mut tracker = Vec::with_capacity(4096);
    replay.visit_tracker_events_filtered(
        |x| {
            x == keep_born
                || x == keep_died
                || x == keep_owner
                || x == keep_pos
                || x == keep_stat
                || x == keep_score
                || x == keep_revived
                || x == keep_picked
                || x == keep_swapped
        },
        |ev| tracker.push(ev),
    )?;

    let lobby = replay.battlelobby_raw()?;
    let empty: &[SV] = &[];
    let player_list = vget_field(&details, "m_playerList")
        .and_then(SV::as_array)
        .unwrap_or(empty);
    let tags = get_battletags(&lobby, player_list);
    if return_lobby {
        *lobby_out = Some(lobby);
    }
    Ok(Ctx {
        details,
        initdata,
        attributes,
        tracker,
        tags,
        replay,
    })
}

fn process_inner(
    replay: &Replay,
    filename: &str,
    return_lobby: bool,
    lobby_out: &mut Option<Vec<u8>>,
) -> R<Output> {
    let data = load(replay, return_lobby, lobby_out)?;
    let mut match_ = Map::new();
    let mut players = Map::new();

    // ===== Identity phase (parser.js:256-465) =====
    match_.insert(
        "version".into(),
        vjval_opt(vget_field(&replay.header_raw, "m_version")),
    );
    // (no MAX_SUPPORTED_BUILD check: we are always in overrideVerifiedBuild)
    match_.insert(
        "type".into(),
        vjval_opt(vget_field(&replay.header_raw, "m_type")),
    );
    match_.insert(
        "loopLength".into(),
        vjval_opt(vget_field(&replay.header_raw, "m_elapsedGameLoops")),
    );
    match_.insert("filename".into(), J::from(filename));

    let mut mode = vjval_opt(vget(
        &data.initdata,
        &[
            "m_syncLobbyState",
            "m_gameDescription",
            "m_gameOptions",
            "m_ammId",
        ],
    ));
    if mode.is_null() {
        mode = J::from(-1);
    }
    match_.insert("mode".into(), mode.clone());

    // internal map via EndOfGameTalentChoices
    let stat_eventid = rt_int("TrackerEvent", "Stat");
    let eog_talent_choices = rt_str("StatEventType", "EndOfGameTalentChoices");
    for event in &data.tracker {
        if vget_field(event, "_eventid").and_then(SV::as_int) == Some(stat_eventid)
            && vget_str_cow(event, &["m_eventName"]).as_deref() == Some(eog_talent_choices)
        {
            let internal_cow = vget_str_cow(event, &["m_stringData", "2", "m_value"]);
            let internal = internal_cow.as_deref().unwrap_or("");
            match replay_types()["MapType"].get(internal) {
                Some(pretty) => {
                    match_.insert("map".into(), pretty.clone());
                }
                // BUG parser.js:312 reproduced: `ReplayStats` (undefined) → throw → Failure
                None => return Err(Abort::Throw(format!("unknown internal map {internal}"))),
            }
            break;
        }
    }

    // non-ARAM Brawls remain unsupported (parser.js:320-324: ReplayTypes.isBrawl)
    if mode.as_i64() == Some(rt_int("GameMode", "Brawl")) && !objective_less_map(&match_) {
        return Err(Abort::Status(status::UNSUPPORTED));
    }

    let time_utc = vget_field(&data.details, "m_timeUTC")
        .and_then(SV::as_f64)
        .ok_or_else(|| Abort::Throw("m_timeUTC absent".into()))?;
    match_.insert("date".into(), J::from(win_file_time_to_date(time_utc)));
    match_.insert(
        "rawDate".into(),
        vjval_opt(vget_field(&data.details, "m_timeUTC")),
    );

    // preliminary players
    let empty: &[SV] = &[];
    let player_details = vget_field(&data.details, "m_playerList")
        .and_then(SV::as_array)
        .unwrap_or(empty);
    let mut player_ids: Vec<J> = Vec::new();
    for (i, pdata) in player_details.iter().enumerate() {
        let mut pdoc = Map::new();
        let mut hero = vjval_opt(vget_field(pdata, "m_hero"));
        if hero.as_str() == Some("Lúcio") {
            hero = J::from("Lucio");
        }
        pdoc.insert("hero".into(), hero);
        pdoc.insert("name".into(), vjval_opt(vget_field(pdata, "m_name")));
        pdoc.insert("uuid".into(), vjval_opt(vget(pdata, &["m_toon", "m_id"])));
        pdoc.insert(
            "region".into(),
            vjval_opt(vget(pdata, &["m_toon", "m_region"])),
        );
        pdoc.insert(
            "realm".into(),
            vjval_opt(vget(pdata, &["m_toon", "m_realm"])),
        );
        let toon = format!(
            "{}-{}-{}-{}",
            vget(pdata, &["m_toon", "m_region"])
                .and_then(SV::as_int)
                .unwrap_or_default(),
            vget_str_cow(pdata, &["m_toon", "m_programId"]).unwrap_or_default(),
            vget(pdata, &["m_toon", "m_realm"])
                .and_then(SV::as_int)
                .unwrap_or_default(),
            vget(pdata, &["m_toon", "m_id"])
                .and_then(SV::as_int)
                .unwrap_or_default(),
        );
        pdoc.insert("ToonHandle".into(), J::from(toon.clone()));

        // tag: forward search in data.tags from index i
        for tag in data.tags.iter().skip(i) {
            if get_str(tag, &["ToonHandle"]) == Some(toon.as_str()) {
                if let Some(t) = get_str(tag, &["tag"]).and_then(js_parse_int) {
                    pdoc.insert("tag".into(), J::from(t));
                }
                break;
            }
        }

        match_.insert(
            "region".into(),
            vjval_opt(vget(pdata, &["m_toon", "m_region"])),
        );
        pdoc.insert("team".into(), vjval_opt(vget_field(pdata, "m_teamId")));

        pdoc.insert("gameStats".into(), json!({"awards": []}));
        pdoc.insert("talents".into(), json!({}));
        pdoc.insert("takedowns".into(), json!([]));
        pdoc.insert("deaths".into(), json!([]));
        pdoc.insert("bsteps".into(), json!([]));
        pdoc.insert("voiceLines".into(), json!([]));
        pdoc.insert("sprays".into(), json!([]));
        pdoc.insert("taunts".into(), json!([]));
        pdoc.insert("dances".into(), json!([]));
        pdoc.insert("units".into(), json!({}));
        pdoc.insert("votes".into(), J::from(0));
        pdoc.insert("rawDate".into(), match_["rawDate"].clone());
        pdoc.insert("map".into(), match_.get("map").cloned().unwrap_or(J::Null));
        pdoc.insert("date".into(), match_["date"].clone());
        pdoc.insert(
            "build".into(),
            vjval_opt(vget(&replay.header_raw, &["m_version", "m_build"])),
        );
        pdoc.insert("mode".into(), match_["mode"].clone());
        pdoc.insert("version".into(), match_["version"].clone());
        pdoc.insert("globes".into(), json!({"count": 0, "events": []}));

        players.insert(toon.clone(), J::Object(pdoc));
        player_ids.push(J::from(toon));
    }
    match_.insert("playerIDs".into(), J::Array(player_ids));
    match_.insert("heroes".into(), json!([]));
    match_.insert("levelTimes".into(), json!({"0": {}, "1": {}}));

    // playerIDMap (PlayerInit) + GatesOpen + hero/heroLevel from attributes
    // + core detection (parser.js:424-479): their death gives the real end of game (T4)
    let mut player_id_map: Map<String, J> = Map::new();
    let mut unit_index = UnitIndex::new();
    match_.insert("loopGameStart".into(), J::from(0));
    let player_init = rt_str("StatEventType", "PlayerInit");
    let gates_open = rt_str("StatEventType", "GatesOpen");
    let unit_born_eventid = rt_int("TrackerEvent", "UnitBorn");
    for event in &data.tracker {
        let eid = vget_field(event, "_eventid").and_then(SV::as_int);
        if eid == Some(unit_born_eventid) {
            let t_cow = vget_str_cow(event, &["m_unitTypeName"]);
            let t = t_cow.as_deref();
            if t == Some(rt_str("UnitType", "KingsCore"))
                || t == Some(rt_str("UnitType", "VanndarStormpike"))
                || t == Some(rt_str("UnitType", "DrekThar"))
            {
                unit_index.insert_core(event);
            }
            continue;
        }
        if eid != Some(stat_eventid) {
            continue;
        }
        let name_cow = vget_str_cow(event, &["m_eventName"]);
        let name = name_cow.as_deref().unwrap_or("");
        if name == player_init {
            if vget_str_cow(event, &["m_stringData", "0", "m_value"]).as_deref() == Some("Computer")
            {
                return Err(Abort::Status(status::COMPUTER_PLAYER_FOUND));
            }
            let tracker_id = vget(event, &["m_intData", "0", "m_value"])
                .and_then(SV::as_int)
                .ok_or_else(|| Abort::Throw("PlayerInit without id".into()))?;
            let handle = vget_str_cow(event, &["m_stringData", "1", "m_value"])
                .ok_or_else(|| Abort::Throw("PlayerInit without handle".into()))?
                .into_owned();
            player_id_map.insert(tracker_id.to_string(), J::from(handle.clone()));

            let scope_path = tracker_id.to_string();
            let attr_name = get_str(
                &data.attributes,
                &["scopes", &scope_path, "4002", "0", "value"],
            )
            .ok_or_else(|| Abort::Throw("attribut 4002 absent".into()))?
            .to_owned();
            let hero_level = get_str(
                &data.attributes,
                &["scopes", &scope_path, "4008", "0", "value"],
            )
            .and_then(js_parse_int)
            .ok_or_else(|| Abort::Throw("attribut 4008 absent".into()))?;

            let pdoc = players
                .get_mut(&handle)
                .and_then(J::as_object_mut)
                .ok_or_else(|| Abort::Throw(format!("unknown player {handle}")))?;
            pdoc.insert("heroLevel".into(), J::from(hero_level));
            let hero = hero_attribute().get(&attr_name).cloned().unwrap_or(J::Null);
            pdoc.insert("hero".into(), hero.clone());
            if let Some(heroes) = match_.get_mut("heroes").and_then(J::as_array_mut) {
                heroes.push(hero);
            }
        } else if name == gates_open {
            match_.insert(
                "loopGameStart".into(),
                vget_field(event, "_gameloop").map_or_else(|| J::from(0), jval),
            );
        }
    }
    // ===== Length + lobby cosmetics (parser.js:482-536) =====
    // match.length will be reassigned on the core's death (parser.js:1604-1605, T4); the value
    // set here (header) is the one copied into players.*.length (parser.js:507).
    let length_secs = {
        let ll = match_
            .get("loopLength")
            .and_then(J::as_f64)
            .unwrap_or(f64::NAN);
        let gs = match_
            .get("loopGameStart")
            .and_then(J::as_f64)
            .unwrap_or(f64::NAN);
        (ll - gs) / 16.0
    };
    match_.insert("length".into(), jnum(length_secs));

    let slots = vget(
        &data.initdata,
        &["m_syncLobbyState", "m_lobbyState", "m_slots"],
    )
    .and_then(SV::as_array)
    .ok_or_else(|| Abort::Throw("m_slots absent".into()))?;
    // playerLobbyID: m_userId (JS property key) → ToonHandle
    let mut player_lobby_id: HashMap<String, String> = HashMap::new();
    let mut player_lobby_id_i64: HashMap<i64, String> = HashMap::new();
    for p in slots {
        let Some(id) = vget_str_cow(p, &["m_toonHandle"]).map(|s| s.into_owned()) else {
            continue;
        };
        if id.is_empty() || !players.contains_key(&id) {
            continue;
        }
        let pdoc = players
            .get_mut(&id)
            .and_then(J::as_object_mut)
            .ok_or_else(|| Abort::Throw("non-object player".into()))?;
        // JS assignment of a missing field → undefined → null on stringify ≡ missing key
        for (src, dst) in [
            ("m_skin", "skin"),
            ("m_announcerPack", "announcer"),
            ("m_mount", "mount"),
            ("m_hasSilencePenalty", "silenced"),
        ] {
            if let Some(v) = vget_field(p, src) {
                pdoc.insert(dst.into(), jval(v));
            }
        }
        if let Some(v) = vget_field(p, "m_hasVoiceSilencePenalty") {
            pdoc.insert("voiceSilenced".into(), jval(v));
        }
        pdoc.insert("length".into(), jnum(length_secs));
        let uid_v = vget_field(p, "m_userId");
        if let Some(uid_i) = uid_v.and_then(SV::as_int) {
            player_lobby_id_i64.insert(uid_i, id.clone());
        }
        player_lobby_id.insert(vprop(uid_v), id);
    }

    // playerWorkingSlotID (parser.js:510-534) — NB: 'Hero' hard-coded (not m_programId)
    let mut slot_to_toon: HashMap<String, String> = HashMap::new();
    for pl in player_details {
        let toon_obj =
            vget_field(pl, "m_toon").ok_or_else(|| Abort::Throw("m_toon absent".into()))?;
        let toon = format!(
            "{}-Hero-{}-{}",
            vprop(vget_field(toon_obj, "m_region")),
            vprop(vget_field(toon_obj, "m_realm")),
            vprop(vget_field(toon_obj, "m_id"))
        );
        slot_to_toon.insert(vprop(vget_field(pl, "m_workingSetSlotId")), toon);
    }
    if slot_to_toon.contains_key("null") {
        // fallback: rebuilt from m_slots via playerLobbyID
        slot_to_toon.clear();
        for slot in slots {
            if let Some(toon) = player_lobby_id.get(&vprop(vget_field(slot, "m_userId"))) {
                slot_to_toon.insert(vprop(vget_field(slot, "m_workingSetSlotId")), toon.clone());
            }
        }
    }

    // ===== Draft: bans + picks + turn (parser.js:538-691) =====
    process_draft(&data, &mut match_, &mut players, &slot_to_toon)?;

    // ===== Containers of the unit pipeline (parser.js:693-700) =====
    match_.insert("XPBreakdown".into(), json!([]));
    match_.insert("takedowns".into(), json!([]));
    match_.insert("mercs".into(), json!({"captures": [], "units": {}}));
    match_.insert("team0Takedowns".into(), J::from(0));
    match_.insert("team1Takedowns".into(), J::from(0));
    match_.insert("structures".into(), json!({}));

    // ===== match.objective + hoisted per-map state (parser.js:702-784) =====
    // Missing map → TooOld (parser.js:777); map outside the list → UnsupportedMap (parser.js:783).
    let mut ost = ObjState::default();
    {
        let m = |k: &str| match_.get("map").and_then(J::as_str) == Some(rt_str("MapType", k));
        let mut obj = Map::new();
        obj.insert("type".into(), match_.get("map").cloned().unwrap_or(J::Null));
        if m("ControlPoints") {
            obj.insert("0".into(), json!({"count": 0, "damage": 0, "events": []}));
            obj.insert("1".into(), json!({"count": 0, "damage": 0, "events": []}));
        } else if m("TowersOfDoom") {
            obj.insert("sixTowerEvents".into(), json!([]));
            obj.insert("structures".into(), json!([]));
            obj.insert("0".into(), json!({"count": 0, "damage": 0, "events": []}));
            obj.insert("1".into(), json!({"count": 0, "damage": 0, "events": []}));
        } else if m("CursedHollow") {
            obj.insert("tributes".into(), json!([]));
            obj.insert("0".into(), json!({"count": 0, "events": []}));
            obj.insert("1".into(), json!({"count": 0, "events": []}));
        } else if m("DragonShire") {
            ost.moon = Some(json!({}));
            ost.sun = Some(json!({}));
            // `var dragon = null`: null ≡ undefined in our port (same effects)
            obj.insert("shrines".into(), json!({"moon": [], "sun": []}));
            obj.insert("0".into(), json!({"count": 0, "events": []}));
            obj.insert("1".into(), json!({"count": 0, "events": []}));
        } else if m("HauntedWoods") {
            ost.current_terror = Some(json!({"0": {}, "1": {}}));
            obj.insert("0".into(), json!({"count": 0, "events": [], "units": []}));
            obj.insert("1".into(), json!({"count": 0, "events": [], "units": []}));
        } else if m("HauntedMines") {
            ost.golems = Some(json!({"0": null, "1": null}));
            obj.insert("0".into(), json!([]));
            obj.insert("1".into(), json!([]));
        } else if m("BattlefieldOfEternity") {
            ost.immortal = Some(json!({}));
            obj.insert("results".into(), json!([]));
        } else if m("Shrines") {
            obj.insert("shrines".into(), json!([]));
            obj.insert("0".into(), json!({"count": 0, "events": []}));
            obj.insert("1".into(), json!({"count": 0, "events": []}));
        } else if m("Crypts") {
            ost.current_spiders = Some(Spiders::default());
            obj.insert("0".into(), json!({"count": 0, "events": []}));
            obj.insert("1".into(), json!({"count": 0, "events": []}));
        } else if m("Volskaya") {
            ost.current_protector = Some(json!({"active": false}));
            obj.insert("0".into(), json!({"count": 0, "events": []}));
            obj.insert("1".into(), json!({"count": 0, "events": []}));
        } else if m("Warhead Junction") {
            ost.nukes = Some(json!({}));
            obj.insert("0".into(), json!({"count": 0, "success": 0, "events": []}));
            obj.insert("1".into(), json!({"count": 0, "success": 0, "events": []}));
            obj.insert("warheads".into(), json!([]));
        } else if m("AlteracPass") {
            obj.insert("0".into(), json!({"events": []}));
            obj.insert("1".into(), json!({"events": []}));
        } else if m("BraxisHoldout") {
            ost.wave_units = Some(json!({"0": {}, "1": {}}));
            ost.wave_id = Some(-1.0);
            ost.beacons = Some(json!({}));
            obj.insert("beacons".into(), json!([]));
            obj.insert("waves".into(), json!([]));
        } else if m("BlackheartsBay") {
            obj.insert("0".into(), json!({"count": 0, "events": []}));
            obj.insert("1".into(), json!({"count": 0, "events": []}));
        } else if m("Hanamura") {
            // match.objective reassigned whole: no `type` field (parser.js:776)
            obj = Map::new();
            obj.insert("events".into(), json!([]));
        } else if objective_less_map(&match_) {
            // ARAM maps without a PvE objective → `{type, events: []}` (parser.js:785-786).
            obj.insert("events".into(), json!([]));
        } else if match_.get("map").is_none() {
            return Err(Abort::Status(status::TOO_OLD));
        } else {
            return Err(Abort::Status(status::UNSUPPORTED_MAP));
        }
        match_.insert("objective".into(), J::Object(obj));
    }

    // ===== Tracker loop, parts T3 + T4: score screen + talents + votes + globes
    // (parser.js:794-830, 1201-1213, 2421-2458) + unit pipeline (parser.js:831-1979) =====
    let score_eventid = rt_int("TrackerEvent", "Score");
    let upvote = rt_str("StatEventType", "Upvote");
    let regen_globe = rt_str("StatEventType", "RegenGlobePickedUp");
    let periodic_xp = rt_str("StatEventType", "PeriodicXPBreakdown");
    let eog_xp = rt_str("StatEventType", "EndOfGameXPBreakdown");
    let player_death = rt_str("StatEventType", "PlayerDeath");
    let loot_spray = rt_str("StatEventType", "LootSprayUsed");
    let loot_voice_line = rt_str("StatEventType", "LootVoiceLineUsed");
    let camp_capture = rt_str("StatEventType", "CampCapture");
    let level_up = rt_str("StatEventType", "LevelUp");
    let unit_died_eventid = rt_int("TrackerEvent", "UnitDied");
    let unit_owner_change_eventid = rt_int("TrackerEvent", "UnitOwnerChange");
    let unit_positions_eventid = rt_int("TrackerEvent", "UnitPositions");
    let unit_revived_eventid = rt_int("TrackerEvent", "UnitRevived");
    let mut team_xp_end: [Option<J>; 2] = [None, None];
    let mut possible_minion_xp = [0.0f64, 0.0];
    let mut takedown_refs: Vec<TakedownRef> = Vec::new();
    let loop_game_start = match_
        .get("loopGameStart")
        .and_then(J::as_f64)
        .unwrap_or(f64::NAN);
    for event in &data.tracker {
        let eid = vget_field(event, "_eventid").and_then(SV::as_int);
        if eid == Some(score_eventid) {
            let instances = vget_field(event, "m_instanceList")
                .and_then(SV::as_array)
                .ok_or_else(|| Abort::Throw("m_instanceList absent".into()))?;
            process_score_array(instances, &mut players, &player_id_map)?;
        } else if eid == Some(stat_eventid) {
            let name_cow = vget_str_cow(event, &["m_eventName"]);
            let name = name_cow.as_deref().unwrap_or("");
            if name == eog_talent_choices {
                process_talent_choices(event, &mut players, &player_id_map)?;
            } else if name == periodic_xp {
                process_periodic_xp(event, &mut match_, loop_game_start, &possible_minion_xp)?;
            } else if name == eog_xp {
                process_eog_xp(
                    event,
                    &players,
                    &player_id_map,
                    loop_game_start,
                    &possible_minion_xp,
                    &mut team_xp_end,
                )?;
            } else if name == player_death {
                process_player_death(
                    event,
                    &mut match_,
                    &mut players,
                    &player_id_map,
                    loop_game_start,
                    &mut takedown_refs,
                )?;
            } else if name == loot_spray || name == loot_voice_line {
                // T6 (BM): players.*.sprays / players.*.voiceLines (parser.js:942-973).
                // Identical structures; only the target array differs.
                let id = vget_str_cow(event, &["m_stringData", "1", "m_value"])
                    .ok_or_else(|| Abort::Throw("loot: m_stringData[1] absent".into()))?;
                let kind = vjval_opt(vget(event, &["m_stringData", "2", "m_value"]));
                let x = vjval_opt(vget(event, &["m_fixedData", "0", "m_value"]));
                let y = vjval_opt(vget(event, &["m_fixedData", "1", "m_value"]));
                let gameloop_sv = vget_field(event, "_gameloop");
                let time = (vnum(gameloop_sv) - loop_game_start) / 16.0;
                let obj = json!({
                    "kind": kind, "x": x, "y": y, "loop": vjval_opt(gameloop_sv),
                    "time": jnum(time), "kills": 0, "deaths": 0,
                });
                let field = if name == loot_spray {
                    "sprays"
                } else {
                    "voiceLines"
                };
                players
                    .get_mut(id.as_ref())
                    .and_then(J::as_object_mut)
                    .and_then(|p| p.get_mut(field))
                    .and_then(J::as_array_mut)
                    .ok_or_else(|| Abort::Throw(format!("loot: unknown player {id}")))?
                    .push(obj);
            } else if is_map_objective_stat_event(name) {
                // per-map objectives (parser.js:974-1189, 1214-1238)
                obj_stat_event(name, event, &mut match_, &mut ost, loop_game_start)?;
            } else if name == camp_capture {
                process_camp_capture(event, &mut match_, loop_game_start)?;
            } else if name == level_up {
                process_level_up(
                    event,
                    &mut match_,
                    &players,
                    &player_id_map,
                    loop_game_start,
                )?;
            } else if name == upvote {
                // parser.js:1201-1203 — direct assignment: the last event wins
                let key = vprop(vget(event, &["m_intData", "0", "m_value"]));
                let handle = player_id_map
                    .get(&key)
                    .and_then(J::as_str)
                    .ok_or_else(|| Abort::Throw(format!("votes: tracker id {key} not mapped")))?;
                // m_intData[2] missing → undefined.m_value throws (JS catch)
                let d2 = vget(event, &["m_intData", "2"])
                    .ok_or_else(|| Abort::Throw("votes: m_intData[2] absent".into()))?;
                let pdoc = players
                    .get_mut(handle)
                    .and_then(J::as_object_mut)
                    .ok_or_else(|| Abort::Throw(format!("votes: unknown player {handle}")))?;
                pdoc.insert("votes".into(), vjval_opt(vget_field(d2, "m_value")));
            } else if name == regen_globe {
                // parser.js:1205-1213
                let gameloop_sv = vget_field(event, "_gameloop");
                let time =
                    (gameloop_sv.and_then(SV::as_f64).unwrap_or(f64::NAN) - loop_game_start) / 16.0;
                let globe = json!({
                    "loop": vjval_opt(gameloop_sv),
                    "time": jnum(time),
                });
                let key = vprop(vget(event, &["m_intData", "0", "m_value"]));
                let handle = player_id_map
                    .get(&key)
                    .and_then(J::as_str)
                    .ok_or_else(|| Abort::Throw(format!("globes: tracker id {key} not mapped")))?;
                let globes = players
                    .get_mut(handle)
                    .and_then(J::as_object_mut)
                    .and_then(|p| p.get_mut("globes"))
                    .and_then(J::as_object_mut)
                    .ok_or_else(|| Abort::Throw(format!("globes: unknown player {handle}")))?;
                let count = globes.get("count").and_then(J::as_i64).unwrap_or(0) + 1;
                globes.insert("count".into(), J::from(count));
                globes
                    .get_mut("events")
                    .and_then(J::as_array_mut)
                    .ok_or_else(|| Abort::Throw("globes: events absent".into()))?
                    .push(globe);
            }
        } else if eid == Some(unit_born_eventid) {
            process_unit_born(
                event,
                &mut match_,
                &mut players,
                &player_id_map,
                loop_game_start,
                &mut possible_minion_xp,
                &mut ost,
                &mut unit_index,
            )?;
        } else if eid == Some(unit_revived_eventid) {
            process_unit_revived(event, &mut players, &unit_index, loop_game_start)?;
        } else if eid == Some(unit_positions_eventid) {
            process_unit_positions(
                event,
                &mut match_,
                &mut players,
                &unit_index,
                loop_game_start,
            )?;
        } else if eid == Some(unit_died_eventid) {
            process_unit_died(
                event,
                &mut match_,
                &mut players,
                &mut unit_index,
                loop_game_start,
            )?;
            // per-map branches of UnitDied (parser.js:1655-1896)
            obj_unit_died(event, &mut match_, &mut ost, loop_game_start)?;
        } else if eid == Some(unit_owner_change_eventid) {
            // shrines/terreurs/beacons/payload (parser.js:1897-1979)
            obj_unit_owner_change(
                event,
                &mut match_,
                &mut ost,
                &player_id_map,
                loop_game_start,
            )?;
        }
    }

    // ===== Post-loop cleanup of the per-map objectives (parser.js:1982-2109) =====
    obj_cleanup(&mut match_, &mut ost, loop_game_start)?;

    // ===== Cleanup of the hero lives (parser.js:2111-2124) =====
    let final_loop_len_secs =
        loops_to_seconds(js_number(match_.get("loopLength")) - loop_game_start);
    for pid in js_for_in_keys(&player_id_map) {
        let handle = player_id_map
            .get(&pid)
            .and_then(J::as_str)
            .unwrap_or_default()
            .to_owned();
        let units = players
            .get_mut(&handle)
            .and_then(J::as_object_mut)
            .and_then(|p| p.get_mut("units"))
            .and_then(J::as_object_mut)
            .ok_or_else(|| Abort::Throw("cleanup: units absent".into()))?;
        let uids: Vec<String> = units.keys().cloned().collect();
        for uid in uids {
            let last = units
                .get_mut(&uid)
                .and_then(J::as_object_mut)
                .and_then(|u| u.get_mut("lives"))
                .and_then(J::as_array_mut)
                .and_then(|l| l.last_mut())
                .and_then(J::as_object_mut)
                .ok_or_else(|| Abort::Throw("cleanup: vie absente".into()))?;
            // « won't record death time? didn't technically die »
            if !js_truthy(last.get("died")) {
                let born = js_number(last.get("born"));
                last.insert("duration".into(), jnum(final_loop_len_secs - born));
            }
        }
    }

    // ===== End-of-game XP (parser.js:2126-2129): undefined → null on stringify =====
    {
        let xpb = match_
            .get_mut("XPBreakdown")
            .and_then(J::as_array_mut)
            .ok_or_else(|| Abort::Throw("XPBreakdown absent".into()))?;
        xpb.push(team_xp_end[0].clone().unwrap_or(J::Null));
        xpb.push(team_xp_end[1].clone().unwrap_or(J::Null));
    }

    // ===== Passe finale (parser.js:2140-2210) =====
    // match.length/team0Takedowns/team1Takedowns are now final (core death +
    // PlayerDeath, T4); match.teams (ids/names/heroes/tags/level) remains T7.
    let final_length = js_number(match_.get("length"));
    let team_takedowns = [
        js_number(match_.get("team0Takedowns")),
        js_number(match_.get("team1Takedowns")),
    ];
    let order: Vec<String> = match_
        .get("playerIDs")
        .and_then(J::as_array)
        .map(|a| a.iter().filter_map(J::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    let mut team_ids: [Vec<J>; 2] = [Vec::new(), Vec::new()];
    let mut winner: Option<usize> = None;
    for handle in &order {
        let pdoc = players
            .get_mut(handle)
            .and_then(J::as_object_mut)
            .ok_or_else(|| Abort::Throw("missing player".into()))?;
        let team = pdoc.get("team").and_then(J::as_i64);
        let win = matches!(pdoc.get("win"), Some(J::Bool(true)));
        let gs = pdoc
            .get_mut("gameStats")
            .and_then(J::as_object_mut)
            .ok_or_else(|| Abort::Throw("gameStats absent".into()))?;
        let num = |k: &str| gs.get(k).and_then(J::as_f64).unwrap_or(f64::NAN);
        let (takedowns, deaths) = (num("Takedowns"), num("Deaths"));
        let (hero_damage, damage_taken) = (num("HeroDamage"), num("DamageTaken"));
        let healing = num("Healing") + num("SelfHealing") + num("ProtectionGivenToAllies");
        let xp_contribution = num("ExperienceContribution");
        gs.insert("KDA".into(), jnum(takedowns / js_max(deaths, 1.0)));
        gs.insert(
            "damageDonePerDeath".into(),
            jnum(hero_damage / js_max(1.0, deaths)),
        );
        gs.insert(
            "damageTakenPerDeath".into(),
            jnum(damage_taken / js_max(1.0, deaths)),
        );
        gs.insert(
            "healingDonePerDeath".into(),
            jnum(healing / js_max(1.0, deaths)),
        );
        gs.insert("DPM".into(), jnum(hero_damage / (final_length / 60.0)));
        gs.insert("HPM".into(), jnum(healing / (final_length / 60.0)));
        gs.insert("XPM".into(), jnum(xp_contribution / (final_length / 60.0)));
        if team == Some(rt_int("TeamType", "Blue")) {
            gs.insert(
                "KillParticipation".into(),
                jnum(takedowns / team_takedowns[0]),
            );
            gs.insert("length".into(), jnum(final_length));
            team_ids[0].push(J::from(handle.as_str()));
            if win {
                winner = Some(0);
            }
        } else if team == Some(rt_int("TeamType", "Red")) {
            gs.insert(
                "KillParticipation".into(),
                jnum(takedowns / team_takedowns[1]),
            );
            gs.insert("length".into(), jnum(final_length));
            team_ids[1].push(J::from(handle.as_str()));
            if win {
                winner = Some(1);
            }
        }
    }
    // match without a winner = incomplete (parser.js:2205-2208)
    let Some(w) = winner else {
        return Err(Abort::Status(status::INCOMPLETE));
    };
    match_.insert("winner".into(), J::from(w as i64));
    match_.insert("winningPlayers".into(), J::Array(team_ids[w].clone()));

    // ===== messages + BM (taunts/dances/bsteps) — parser.js:2214-2346 =====
    // (with/against depend on the complete match.teams → T7)
    let mut hotkey_profiles: HashMap<String, String> = HashMap::new();
    let mut actions: HashMap<String, i64> = HashMap::new();
    process_messages_and_bm(
        &data,
        &mut match_,
        &mut players,
        &player_lobby_id,
        &player_lobby_id_i64,
        loop_game_start,
        &mut hotkey_profiles,
        &mut actions,
    )?;

    // ===== collectTeamStats, structures part (parser.js:2659+, 2704-2729) =====
    // Internal, consumed by getFirstFortTeam/getFirstKeepTeam: per team, structure name →
    // `first` (time of the first destruction on the opponent's side, init match.length).
    // The rest (mercUptime, team KDA, PPK, totals…) goes into match.teams[].stats: T7.
    let team_structures: [HashMap<String, f64>; 2] = {
        let empty = Map::new();
        let structs = match_
            .get("structures")
            .and_then(J::as_object)
            .unwrap_or(&empty);
        let mut out = [HashMap::new(), HashMap::new()];
        for (t, slot) in out.iter_mut().enumerate() {
            let other = 1 - t;
            for s in structs.values() {
                let name = js_prop(get(s, &["name"]));
                let entry = slot.entry(name).or_insert(final_length);
                // `'destroyed' in structure` — presence of the key, even null
                if get(s, &["destroyed"]).is_some() && js_number(get(s, &["team"])) == other as f64
                {
                    *entry = js_min(*entry, js_number(get(s, &["destroyed"])));
                }
            }
        }
        out
    };

    // ===== computeLevelDiff (parser.js:2973-3045) =====
    // NB: mutates match.levelTimes — each entry gets team = "0"/"1" (string, for..in key),
    // visible in the serialised output.
    let mut adv: Vec<(String, f64, f64)> = Vec::new(); // (team, time, level)
    {
        let lt = match_
            .get_mut("levelTimes")
            .and_then(J::as_object_mut)
            .ok_or_else(|| Abort::Throw("levelTimes absent".into()))?;
        for t in js_for_in_keys(lt) {
            let bucket = lt
                .get_mut(&t)
                .and_then(J::as_object_mut)
                .ok_or_else(|| Abort::Throw("levelTimes: non-object team".into()))?;
            let keys = js_for_in_keys(bucket);
            for k in &keys {
                let lobj = bucket
                    .get_mut(k)
                    .and_then(J::as_object_mut)
                    .ok_or_else(|| Abort::Throw("levelTimes: non-object entry".into()))?;
                lobj.insert("team".into(), J::from(t.as_str()));
                adv.push((
                    t.clone(),
                    js_number(lobj.get("time")),
                    js_number(lobj.get("level")),
                ));
            }
            // final level at time match.length; team without LevelUp →
            // levelTimes[t][undefined].level throws (JS catch)
            let last = keys
                .last()
                .ok_or_else(|| Abort::Throw("levelTimes: empty team".into()))?;
            let level = js_number(bucket.get(last).and_then(|l| get(l, &["level"])));
            adv.push((t.clone(), final_length, level));
        }
    }
    adv.sort_by(|a, b| js_cmp(a.1, b.1));
    let mut start = 0.0f64;
    let mut current_diff = 0.0f64;
    let (mut blue_level, mut red_level) = (1.0f64, 1.0f64);
    let mut timeline: Vec<(f64, f64, f64)> = Vec::new(); // (start, end, levelDiff)
    for (team, time, level) in &adv {
        if team == "0" {
            blue_level = *level;
        } else {
            red_level = *level;
        }
        let new_diff = blue_level - red_level;
        // JS `!==`: NaN ≠ NaN too — f64 `!=` has the same truth table
        if new_diff != current_diff {
            timeline.push((start, *time, current_diff));
            start = *time;
            current_diff = new_diff;
        }
    }
    timeline.push((start, final_length, blue_level - red_level));
    match_.insert(
        "levelAdvTimeline".into(),
        J::Array(
            timeline
                .iter()
                .map(|(s, e, d)| {
                    json!({"start": jnum(*s), "end": jnum(*e), "levelDiff": jnum(*d),
                           "length": jnum(e - s)})
                })
                .collect(),
        ),
    );

    // ===== analyzeLevelAdv (parser.js:3047-3080) — part copied into gameStats =====
    // (maxLevelAdv/avgLevelAdv only go into match.teams[].stats: T7)
    let mut level_adv_time = [0.0f64, 0.0];
    for (s, e, d) in &timeline {
        if *d > 0.0 {
            level_adv_time[0] += e - s;
        } else if *d < 0.0 {
            level_adv_time[1] += e - s;
        }
    }
    let level_adv_pct = [
        level_adv_time[0] / final_length,
        level_adv_time[1] / final_length,
    ];

    // ===== analyzeUptime, lifespan part (parser.js:2793-2795 + 2831-2847) =====
    // (team uptime/wipes/aces: T7)
    for handle in &order {
        let pdoc = players
            .get_mut(handle)
            .and_then(J::as_object_mut)
            .ok_or_else(|| Abort::Throw("lifespan: missing player".into()))?;
        let length = js_number(pdoc.get("length"));
        let mut intervals: Vec<(f64, f64)> = Vec::new();
        if let Some(units) = pdoc.get("units").and_then(J::as_object) {
            for unit in units.values() {
                if let Some(lives) = get(unit, &["lives"]).and_then(J::as_array) {
                    for life in lives {
                        let born = js_number(get(life, &["born"]));
                        if js_truthy(get(life, &["died"])) {
                            intervals.push((born, js_number(get(life, &["died"]))));
                        } else {
                            intervals.push((born, length));
                        }
                    }
                }
            }
        }
        let spans = combine_intervals(intervals);
        pdoc.insert(
            "lifespan".into(),
            J::Array(
                spans
                    .iter()
                    .map(|(a, b)| json!([jnum(*a), jnum(*b)]))
                    .collect(),
            ),
        );
    }

    // ===== Passive XP (parser.js:2355-2375): throws if an EndOfGameXPBreakdown is missing =====
    let trickle = [
        js_number(get(
            team_xp_end[0]
                .as_ref()
                .ok_or_else(|| Abort::Throw("team0XPEnd absent".into()))?,
            &["breakdown", "TrickleXP"],
        )),
        js_number(get(
            team_xp_end[1]
                .as_ref()
                .ok_or_else(|| Abort::Throw("team1XPEnd absent".into()))?,
            &["breakdown", "TrickleXP"],
        )),
    ];
    let baseline_passive = 20.0 * final_length; // « normal rate is 20 xp/s »
    let passive_rate = [trickle[0] / final_length, trickle[1] / final_length];
    let passive_diff = [trickle[0] / baseline_passive, trickle[1] / baseline_passive];
    let passive_gain = [trickle[0] - baseline_passive, trickle[1] - baseline_passive];

    // ===== Team stats copies → gameStats (parser.js:2379-2391), T4 part =====
    // passiveXP* and levelAdv* (computed directly); aces/wipes/timeWithHeroAdv/
    // pctWithHeroAdv are copied from match.teams[].stats by build_teams (T7).
    for handle in &order {
        let pdoc = players
            .get_mut(handle)
            .and_then(J::as_object_mut)
            .ok_or_else(|| Abort::Throw("teamStats: missing player".into()))?;
        let t = match pdoc.get("team").and_then(J::as_i64) {
            Some(0) => 0usize,
            Some(1) => 1usize,
            // match.teams[team] undefined → .stats throws (JS catch)
            _ => return Err(Abort::Throw("teamStats: invalid team".into())),
        };
        let gs = pdoc
            .get_mut("gameStats")
            .and_then(J::as_object_mut)
            .ok_or_else(|| Abort::Throw("teamStats: gameStats absent".into()))?;
        gs.insert("passiveXPRate".into(), jnum(passive_rate[t]));
        gs.insert("passiveXPDiff".into(), jnum(passive_diff[t]));
        gs.insert("passiveXPGain".into(), jnum(passive_gain[t]));
        gs.insert("levelAdvTime".into(), jnum(level_adv_time[t]));
        gs.insert("levelAdvPct".into(), jnum(level_adv_pct[t]));
    }

    // ===== match.teams + collectTeamStats + analyzeLevelAdv + analyzeUptime (T7) =====
    // (parser.js:2132-2191, 2348-2391, 2659-2926) — populates match.teams[].stats then copies
    // aces/wipes/timeWithHeroAdv/pctWithHeroAdv into gameStats.
    build_teams(
        &mut match_,
        &mut players,
        &order,
        final_length,
        &passive_rate,
        &passive_diff,
        &passive_gain,
    )?;

    // ===== with/against (parser.js:2194-2203) — complete match.teams: reference to the team =====
    for handle in &order {
        let team = players
            .get(handle)
            .and_then(|p| get(p, &["team"]).and_then(J::as_i64))
            .ok_or_else(|| Abort::Throw("with/against: missing team".into()))?;
        let with = match_
            .get("teams")
            .and_then(|t| get(t, &[team.to_string().as_str()]))
            .cloned()
            .unwrap_or(J::Null);
        let against = match_
            .get("teams")
            .and_then(|t| get(t, &[(1 - team).to_string().as_str()]))
            .cloned()
            .unwrap_or(J::Null);
        let pdoc = players
            .get_mut(handle)
            .and_then(J::as_object_mut)
            .ok_or_else(|| Abort::Throw("with/against: missing player".into()))?;
        pdoc.insert("with".into(), with);
        // against assigned only for team 0/1 (parser.js:2198-2202) — always the case here
        pdoc.insert("against".into(), against);
    }

    // Correlate takedowns with exact killer from hero unit died events (parser.js:2407-2442)
    correlate_takedown_killers(&mut match_, &mut players, &player_id_map, &takedown_refs);

    // firstPickWin (parser.js:2397-2403): picks.first === winner; no draft (QM) → false.
    let first_pick_win = match match_.get("picks") {
        Some(p) => get(p, &["first"]).and_then(J::as_i64) == Some(w as i64),
        None => false,
    };
    match_.insert("firstPickWin".into(), J::from(first_pick_win));

    // ===== firstObjective/firstObjectiveWin (parser.js:2405-2406, 3116-3302) =====
    let first_objective = get_first_objective_team(&match_);
    let first_objective_win = js_strict_eq(Some(&J::from(w as i64)), Some(&first_objective));
    match_.insert("firstObjective".into(), first_objective);
    match_.insert("firstObjectiveWin".into(), J::from(first_objective_win));

    // ===== firstFort / firstKeep (parser.js:2407-2410 + 3304-3328) =====
    let first_fort: i64 = {
        // no Fort → undefined.first throws (JS catch)
        let t0 = team_structures[0]
            .get("Fort")
            .copied()
            .ok_or_else(|| Abort::Throw("structures.Fort missing (team 0)".into()))?;
        let t1 = team_structures[1]
            .get("Fort")
            .copied()
            .ok_or_else(|| Abort::Throw("structures.Fort missing (team 1)".into()))?;
        if t0 > t1 {
            1
        } else if t0 < t1 {
            0
        } else {
            -1 // same time (or NaN)
        }
    };
    // "towers of doom has keeps but they upgrade from forts": missing → -2
    let first_keep: i64 = match (
        team_structures[0].get("Keep"),
        team_structures[1].get("Keep"),
    ) {
        (Some(t0), Some(t1)) => {
            if t0 > t1 {
                1
            } else if t0 < t1 {
                0
            } else {
                -1
            }
        }
        _ => -2,
    };
    match_.insert("firstFort".into(), J::from(first_fort));
    match_.insert("firstKeep".into(), J::from(first_keep));
    match_.insert("firstFortWin".into(), J::from(w as i64 == first_fort));
    match_.insert("firstKeepWin".into(), J::from(w as i64 == first_keep));

    Ok(Output {
        status: status::OK,
        match_: Some(match_),
        players: Some(players),
        hotkey_profiles,
        actions,
    })
}

/// Correlates each takedown with the exact killing player from hero `UnitDied` lives
/// (`parser.js:2407-2442`), writing `victim.killedBy` on `match.takedowns` and the shared
/// `players[victim].deaths` / `players[killer].takedowns` entries.
fn correlate_takedown_killers(
    match_: &mut Map<String, J>,
    players: &mut Map<String, J>,
    player_id_map: &Map<String, J>,
    takedown_refs: &[TakedownRef],
) {
    let Some(tds) = match_.get("takedowns").and_then(J::as_array) else {
        return;
    };
    let mut updates: Vec<(usize, J)> = Vec::new();
    for (idx, td) in tds.iter().enumerate() {
        let Some(victim_handle) = get_str(td, &["victim", "player"]) else {
            continue;
        };
        let Some(victim_units) = players
            .get(victim_handle)
            .and_then(|p| get(p, &["units"]))
            .and_then(J::as_object)
        else {
            continue;
        };
        let td_loop = js_number(get(td, &["loop"]));
        let mut matched_killer_pid: Option<J> = None;
        for uid in js_for_in_keys(victim_units) {
            let Some(lives) = victim_units
                .get(&uid)
                .and_then(|u| get(u, &["lives"]))
                .and_then(J::as_array)
            else {
                continue;
            };
            if let Some(life) = lives.iter().rev().find(|l| {
                js_truthy(get(l, &["killerLoop"]))
                    && (js_number(get(l, &["killerLoop"])) - td_loop).abs() <= 16.0
            }) {
                matched_killer_pid =
                    Some(get(life, &["killerPlayerId"]).cloned().unwrap_or(J::Null));
                break;
            }
        }
        let killed_by = match matched_killer_pid {
            Some(ref pid) if !pid.is_null() => {
                if let Some(k_handle) = player_id_map.get(&js_prop(Some(pid))).and_then(J::as_str) {
                    let hero = players
                        .get(k_handle)
                        .and_then(|p| get(p, &["hero"]))
                        .cloned()
                        .unwrap_or(J::Null);
                    Some(json!({ "player": k_handle, "hero": hero }))
                } else {
                    get(td, &["killers", "0"]).cloned()
                }
            }
            _ => get(td, &["killers", "0"]).cloned(),
        };
        if let Some(kb) = killed_by {
            updates.push((idx, kb));
        }
    }

    let set_kb = |entry: &mut J, kb: &J| {
        if let Some(v) = entry.get_mut("victim").and_then(J::as_object_mut) {
            v.insert("killedBy".into(), kb.clone());
        }
    };
    let Some(match_tds) = match_.get_mut("takedowns").and_then(J::as_array_mut) else {
        return;
    };
    for (idx, kb) in updates {
        if let Some(entry) = match_tds.get_mut(idx) {
            set_kb(entry, &kb);
        }
        let Some(tref) = takedown_refs.get(idx) else {
            continue;
        };
        if let Some(entry) = players
            .get_mut(&tref.victim)
            .and_then(|p| p.get_mut("deaths"))
            .and_then(J::as_array_mut)
            .and_then(|a| a.get_mut(tref.victim_death_idx))
        {
            set_kb(entry, &kb);
        }
        for (kh, k_idx) in &tref.killers {
            if let Some(entry) = players
                .get_mut(kh)
                .and_then(|p| p.get_mut("takedowns"))
                .and_then(J::as_array_mut)
                .and_then(|a| a.get_mut(*k_idx))
            {
                set_kb(entry, &kb);
            }
        }
    }
}
