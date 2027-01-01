//! In-memory corpus for the insights that scan every game (records, early leads, personal insights).
//!
//! Reading a stat out of `match_players.data` detoasts the whole JSON (~8 kB a row): one pass over the box's
//! 35k rows takes ~1 s, so computing records per request took 12 s. The corpus extracts what those endpoints
//! need once and keeps it in memory. Each request first reads a cheap version of `matches` (count, max id, sum
//! of parser versions; no JSON). When it changed, the corpus is diffed against `matches` by `(id,
//! parser_version)`: games gone or re-processed are dropped, missing ones are loaded. Out-of-order ids,
//! deletions and re-uploads are all handled the same way, and only the changed games are read. Games are
//! shared (`Arc`) between successive corpora, so a refresh copies pointers, not games. Nothing is written.

use super::logic::{Death, EarlyLeads, MatchFacts};
use chrono::{DateTime, Utc};
use serde::de::{self, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::Deserialize;
use sqlx::PgPool;
use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, OnceLock};
use tokio::sync::Mutex;

/// Stats kept per player row, in `RECORD_STATS` order (see `api.rs`).
pub const N_STATS: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Version {
    pub count: i64,
    pub max_id: i64,
    pub parser_sum: i64,
}

#[derive(Debug, Clone)]
pub struct PlayerRow {
    /// index into `Corpus::toons`
    pub toon: u32,
    /// index into `Corpus::names`
    pub name: Option<u32>,
    /// index into `Corpus::heroes`
    pub hero: Option<u16>,
    /// first end-of-game award, an index into `Corpus::awards`
    pub award: Option<u16>,
    pub team: Option<u8>,
    pub win: bool,
    /// stats in `RECORD_STATS` order; `f32::NAN` represents `None` (exact 24-bit integer
    /// precision up to 16,777,216 — well above any HotS match stat).
    pub stats: [f32; N_STATS],
}

impl PlayerRow {
    #[inline]
    pub fn stat(&self, i: usize) -> Option<f64> {
        let v = *self.stats.get(i)?;
        (!v.is_nan()).then(|| f64::from(v))
    }
}

/// A death, compact: toons are indices into `Corpus::toons` (full `MatchFacts` cost ~10× the memory).
#[derive(Debug, Clone)]
pub struct SlimDeath {
    pub time: f64,
    pub x: f32,
    pub y: f32,
    pub team: u8,
    pub victim: u32,
    pub killers: Box<[u32]>,
}

#[derive(Debug, Clone)]
pub struct Game {
    pub id: i64,
    pub parser_version: i32,
    /// index into `Corpus::maps`
    pub map: Option<u16>,
    pub mode: Option<i32>,
    pub played_at: Option<DateTime<Utc>>,
    pub winner: Option<u8>,
    /// seconds
    pub length: Option<f64>,
    pub leads: EarlyLeads,
    pub deaths: Box<[SlimDeath]>,
    /// level lead of team 0: `(start, end, diff)`
    pub level_adv: Box<[(f32, f32, f32)]>,
    pub players: Box<[PlayerRow]>,
}

#[derive(Debug, Default, Clone)]
pub struct Corpus {
    pub version: Version,
    pub games: HashMap<i64, Arc<Game>>,
    /// interned toons of `SlimDeath` and `PlayerRow::toon` (append-only, `Arc<str>` avoids deep clones on reload)
    pub toons: Vec<Arc<str>>,
    toon_ids: HashMap<Arc<str>, u32>,
    /// interned nicknames of `PlayerRow::name` (append-only, `Arc<str>` avoids deep clones on reload)
    pub names: Vec<Arc<str>>,
    name_ids: HashMap<Arc<str>, u32>,
    /// interned hero names of `PlayerRow::hero` (append-only, ~90 entries)
    pub heroes: Vec<String>,
    /// interned map names of `Game::map` (append-only, ~15 entries)
    pub maps: Vec<String>,
    /// interned award ids of `PlayerRow::award` (append-only, a few dozen)
    pub awards: Vec<String>,
}

impl Corpus {
    pub(crate) fn intern(&mut self, toon: &str) -> u32 {
        if let Some(&i) = self.toon_ids.get(toon) {
            return i;
        }
        let i = self.toons.len() as u32;
        let s: Arc<str> = Arc::from(toon);
        self.toons.push(Arc::clone(&s));
        self.toon_ids.insert(s, i);
        i
    }

    pub(crate) fn intern_name(&mut self, name: &str) -> u32 {
        if let Some(&i) = self.name_ids.get(name) {
            return i;
        }
        let i = self.names.len() as u32;
        let s: Arc<str> = Arc::from(name);
        self.names.push(Arc::clone(&s));
        self.name_ids.insert(s, i);
        i
    }

    pub(crate) fn intern_hero(&mut self, hero: &str) -> Option<u16> {
        if let Some(i) = self.heroes.iter().position(|h| h == hero) {
            return u16::try_from(i).ok();
        }
        let i = u16::try_from(self.heroes.len()).ok()?;
        self.heroes.push(hero.to_string());
        Some(i)
    }

    pub(crate) fn intern_map(&mut self, map: &str) -> Option<u16> {
        if let Some(i) = self.maps.iter().position(|m| m == map) {
            return u16::try_from(i).ok();
        }
        let i = u16::try_from(self.maps.len()).ok()?;
        self.maps.push(map.to_string());
        Some(i)
    }

    fn intern_award(&mut self, award: &str) -> Option<u16> {
        if let Some(i) = self.awards.iter().position(|a| a == award) {
            return u16::try_from(i).ok();
        }
        let i = u16::try_from(self.awards.len()).ok()?;
        self.awards.push(award.to_string());
        Some(i)
    }

    /// The player's toon handle string.
    #[inline]
    pub fn toon_str(&self, p: &PlayerRow) -> &str {
        self.toons.get(p.toon as usize).map_or("", AsRef::as_ref)
    }

    /// The player's nickname in this match.
    #[inline]
    pub fn name(&self, p: &PlayerRow) -> Option<&str> {
        p.name
            .and_then(|i| self.names.get(i as usize))
            .map(AsRef::as_ref)
    }

    /// The player's hero name.
    #[inline]
    pub fn hero(&self, p: &PlayerRow) -> Option<&str> {
        p.hero
            .and_then(|i| self.heroes.get(usize::from(i)))
            .map(String::as_str)
    }

    /// The game's battleground name.
    #[inline]
    pub fn map(&self, g: &Game) -> Option<&str> {
        g.map
            .and_then(|i| self.maps.get(usize::from(i)))
            .map(String::as_str)
    }

    /// The raw award id of a row (`EndOfMatchAwardMVPBoolean`…).
    #[inline]
    pub fn award(&self, p: &PlayerRow) -> Option<&str> {
        p.award
            .and_then(|i| self.awards.get(usize::from(i)))
            .map(String::as_str)
    }

    fn toon(&self, i: u32) -> String {
        self.toons
            .get(i as usize)
            .map(|s| s.to_string())
            .unwrap_or_default()
    }

    /// The game's facts as `logic` reads them (deaths and level lead only).
    pub fn facts(&self, g: &Game) -> MatchFacts {
        MatchFacts {
            deaths: g
                .deaths
                .iter()
                .map(|d| Death {
                    time: d.time,
                    x: f64::from(d.x),
                    y: f64::from(d.y),
                    team: d.team,
                    victim: self.toon(d.victim),
                    victim_hero: String::new(),
                    killers: d.killers.iter().map(|&k| self.toon(k)).collect(),
                })
                .collect(),
            level_adv: g
                .level_adv
                .iter()
                .map(|&(a, b, d)| (f64::from(a), f64::from(b), f64::from(d)))
                .collect(),
            ..Default::default()
        }
    }

    /// Every player row with its game.
    pub fn rows(&self) -> impl Iterator<Item = (&PlayerRow, &Game)> {
        self.games
            .values()
            .flat_map(|g| g.players.iter().map(move |p| (p, g.as_ref())))
    }
}

/// Team index 0/1, anything else = unknown.
pub fn team(v: Option<i32>) -> Option<u8> {
    v.and_then(|t| u8::try_from(t).ok()).filter(|t| *t < 2)
}

#[cfg(test)]
tokio::task_local! {
    /// Test seam: a task scoped with a barrier waits on it at the top of `version()`, so a test can
    /// prove two cache hits are inside the version check at the same time (not serialised).
    /// One-shot: only the first `version()` of the task waits.
    static VERSION_GATE: std::cell::Cell<Option<Arc<tokio::sync::Barrier>>>;
    /// Test seam: a task scoped with `(entered, release)` signals `entered` at the top of `load()`
    /// and waits for `release`, once per task (a retried reload runs unblocked).
    static LOAD_GATE: std::cell::Cell<Option<TestGate>>;
    /// Same seam between the guarded snapshot and the version recheck.
    static RECHECK_GATE: std::cell::Cell<Option<TestGate>>;
}

#[cfg(test)]
type TestGate = (Arc<tokio::sync::Notify>, Arc<tokio::sync::Notify>);

#[cfg(test)]
async fn pause_at(gate: &'static tokio::task::LocalKey<std::cell::Cell<Option<TestGate>>>) {
    if let Ok(Some((entered, release))) = gate.try_with(std::cell::Cell::take) {
        entered.notify_one();
        release.notified().await;
    }
}

async fn version(db: &PgPool) -> Result<Version, sqlx::Error> {
    #[cfg(test)]
    if let Ok(Some(b)) = VERSION_GATE.try_with(std::cell::Cell::take) {
        b.wait().await;
    }
    let (count, max_id, parser_sum): (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*), COALESCE(max(id), 0), COALESCE(sum(parser_version), 0)::bigint FROM matches",
    )
    .fetch_one(db)
    .await?;
    Ok(Version {
        count,
        max_id,
        parser_sum,
    })
}

/// Storm-stats takedown positions are fixed point (matching `logic::FIXED_POINT`).
const FIXED_POINT: f64 = 4096.0;

/// Stack-inline toon handle buffer (HotS handles like `"1-Hero-1-1234567"` are ~16–20 bytes,
/// fitting inline with zero heap allocation; longer strings fall back transparently to `Heap`).
enum ToonBuf {
    Inline { len: u8, buf: [u8; 30] },
    Heap(String),
}

impl ToonBuf {
    #[inline]
    fn from_str(s: &str) -> Self {
        if s.len() <= 30 {
            let mut buf = [0u8; 30];
            buf[..s.len()].copy_from_slice(s.as_bytes());
            Self::Inline {
                len: s.len() as u8,
                buf,
            }
        } else {
            Self::Heap(s.to_owned())
        }
    }

    #[inline]
    fn as_str(&self) -> &str {
        match self {
            Self::Inline { len, buf } => {
                // SAFETY: `from_str` only copies valid UTF-8 `&str` bytes.
                std::str::from_utf8(&buf[..usize::from(*len)]).unwrap_or("")
            }
            Self::Heap(s) => s.as_str(),
        }
    }
}

/// Deserializes a JSON number or numeric string identically to `json_num` (non-finite or
/// unexpected JSON types deserialize cleanly to `None` without failing the row).
struct OptJsonNum(Option<f64>);

impl<'de> Deserialize<'de> for OptJsonNum {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = OptJsonNum;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a number, numeric string, or ignored JSON value")
            }

            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
                Ok(OptJsonNum(Some(v as f64)))
            }

            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
                Ok(OptJsonNum(Some(v as f64)))
            }

            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
                Ok(OptJsonNum(v.is_finite().then_some(v)))
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(OptJsonNum(v.parse::<f64>().ok().filter(|x| x.is_finite())))
            }

            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(OptJsonNum(None))
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(OptJsonNum(None))
            }

            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(OptJsonNum(None))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(OptJsonNum(None))
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(OptJsonNum(None))
            }
        }
        d.deserialize_any(V)
    }
}

/// Deserializes a JSON string into `Option<ToonBuf>` (non-strings become `None`).
struct OptToonBuf(Option<ToonBuf>);

impl<'de> Deserialize<'de> for OptToonBuf {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = OptToonBuf;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a string or ignored JSON value")
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(OptToonBuf(Some(ToonBuf::from_str(v))))
            }

            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(OptToonBuf(None))
            }

            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(OptToonBuf(None))
            }

            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(OptToonBuf(None))
            }

            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(OptToonBuf(None))
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(OptToonBuf(None))
            }

            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(OptToonBuf(None))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(OptToonBuf(None))
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(OptToonBuf(None))
            }
        }
        d.deserialize_any(V)
    }
}

/// Extracts only `"player"` from a takedown victim/killer object without allocating a `Map`.
struct RawPlayerRef(Option<ToonBuf>);

impl<'de> Deserialize<'de> for RawPlayerRef {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(PlayerRefVisitor)
    }
}

enum PlayerRefField {
    Player,
    Other,
}

impl<'de> Deserialize<'de> for PlayerRefField {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = PlayerRefField;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a player object field name")
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(if v == "player" {
                    PlayerRefField::Player
                } else {
                    PlayerRefField::Other
                })
            }
        }
        d.deserialize_identifier(V)
    }
}

struct PlayerRefVisitor;

impl<'de> Visitor<'de> for PlayerRefVisitor {
    type Value = RawPlayerRef;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a player object or ignored JSON value")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut player = None;
        while let Some(key) = map.next_key::<PlayerRefField>()? {
            match key {
                PlayerRefField::Player => player = map.next_value::<OptToonBuf>()?.0,
                PlayerRefField::Other => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(RawPlayerRef(player))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        while seq.next_element::<IgnoredAny>()?.is_some() {}
        Ok(RawPlayerRef(None))
    }

    fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
        Ok(RawPlayerRef(None))
    }

    fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
        Ok(RawPlayerRef(None))
    }

    fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
        Ok(RawPlayerRef(None))
    }

    fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
        Ok(RawPlayerRef(None))
    }

    fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
        Ok(RawPlayerRef(None))
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(RawPlayerRef(None))
    }

    fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(RawPlayerRef(None))
    }
}

struct RawKillers(Vec<ToonBuf>);

impl<'de> Deserialize<'de> for RawKillers {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = RawKillers;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a killers array or ignored JSON value")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut out = Vec::new();
                while let Some(k) = seq.next_element::<RawPlayerRef>()? {
                    if let Some(p) = k.0 {
                        out.push(p);
                    }
                }
                Ok(RawKillers(out))
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(RawKillers(Vec::new()))
            }

            fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(RawKillers(Vec::new()))
            }

            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(RawKillers(Vec::new()))
            }

            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(RawKillers(Vec::new()))
            }

            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(RawKillers(Vec::new()))
            }

            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(RawKillers(Vec::new()))
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(RawKillers(Vec::new()))
            }

            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(RawKillers(Vec::new()))
            }
        }
        d.deserialize_any(V)
    }
}

struct RawTakedown {
    time: f64,
    x: f32,
    y: f32,
    victim: ToonBuf,
    killers: Vec<ToonBuf>,
}

enum TakedownField {
    Time,
    X,
    Y,
    Victim,
    Killers,
    Other,
}

impl<'de> Deserialize<'de> for TakedownField {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = TakedownField;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a takedown field name")
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(match v {
                    "time" => TakedownField::Time,
                    "x" => TakedownField::X,
                    "y" => TakedownField::Y,
                    "victim" => TakedownField::Victim,
                    "killers" => TakedownField::Killers,
                    _ => TakedownField::Other,
                })
            }
        }
        d.deserialize_identifier(V)
    }
}

struct RawTakedownOpt(Option<RawTakedown>);

impl<'de> Deserialize<'de> for RawTakedownOpt {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = RawTakedownOpt;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a takedown object or ignored JSON value")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut time = None;
                let mut x = None;
                let mut y = None;
                let mut victim = None;
                let mut killers = Vec::new();
                while let Some(key) = map.next_key::<TakedownField>()? {
                    match key {
                        TakedownField::Time => time = map.next_value::<OptJsonNum>()?.0,
                        TakedownField::X => x = map.next_value::<OptJsonNum>()?.0,
                        TakedownField::Y => y = map.next_value::<OptJsonNum>()?.0,
                        TakedownField::Victim => victim = map.next_value::<RawPlayerRef>()?.0,
                        TakedownField::Killers => killers = map.next_value::<RawKillers>()?.0,
                        TakedownField::Other => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                let (Some(time), Some(victim)) = (time, victim) else {
                    return Ok(RawTakedownOpt(None));
                };
                Ok(RawTakedownOpt(Some(RawTakedown {
                    time,
                    x: (x.unwrap_or(0.0) / FIXED_POINT) as f32,
                    y: (y.unwrap_or(0.0) / FIXED_POINT) as f32,
                    victim,
                    killers,
                })))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(RawTakedownOpt(None))
            }

            fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(RawTakedownOpt(None))
            }

            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(RawTakedownOpt(None))
            }

            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(RawTakedownOpt(None))
            }

            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(RawTakedownOpt(None))
            }

            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(RawTakedownOpt(None))
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(RawTakedownOpt(None))
            }

            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(RawTakedownOpt(None))
            }
        }
        d.deserialize_any(V)
    }
}

struct RawTakedowns(Vec<RawTakedown>);

impl<'de> Deserialize<'de> for RawTakedowns {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = RawTakedowns;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a takedowns array or ignored JSON value")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut out = Vec::new();
                while let Some(item) = seq.next_element::<RawTakedownOpt>()? {
                    if let Some(td) = item.0 {
                        out.push(td);
                    }
                }
                Ok(RawTakedowns(out))
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(RawTakedowns(Vec::new()))
            }

            fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(RawTakedowns(Vec::new()))
            }

            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(RawTakedowns(Vec::new()))
            }

            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(RawTakedowns(Vec::new()))
            }

            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(RawTakedowns(Vec::new()))
            }

            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(RawTakedowns(Vec::new()))
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(RawTakedowns(Vec::new()))
            }

            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(RawTakedowns(Vec::new()))
            }
        }
        d.deserialize_any(V)
    }
}

enum LevelAdvField {
    Start,
    End,
    LevelDiff,
    Other,
}

impl<'de> Deserialize<'de> for LevelAdvField {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = LevelAdvField;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a levelAdvTimeline field name")
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(match v {
                    "start" => LevelAdvField::Start,
                    "end" => LevelAdvField::End,
                    "levelDiff" => LevelAdvField::LevelDiff,
                    _ => LevelAdvField::Other,
                })
            }
        }
        d.deserialize_identifier(V)
    }
}

struct RawLevelAdvEntry(Option<(f32, f32, f32)>);

impl<'de> Deserialize<'de> for RawLevelAdvEntry {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = RawLevelAdvEntry;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a levelAdvTimeline entry or ignored JSON value")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut start = None;
                let mut end = None;
                let mut diff = None;
                while let Some(key) = map.next_key::<LevelAdvField>()? {
                    match key {
                        LevelAdvField::Start => start = map.next_value::<OptJsonNum>()?.0,
                        LevelAdvField::End => end = map.next_value::<OptJsonNum>()?.0,
                        LevelAdvField::LevelDiff => diff = map.next_value::<OptJsonNum>()?.0,
                        LevelAdvField::Other => {
                            map.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                let entry = match (start, end, diff) {
                    (Some(s), Some(e), Some(d)) => Some((s as f32, e as f32, d as f32)),
                    _ => None,
                };
                Ok(RawLevelAdvEntry(entry))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(RawLevelAdvEntry(None))
            }

            fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(RawLevelAdvEntry(None))
            }

            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(RawLevelAdvEntry(None))
            }

            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(RawLevelAdvEntry(None))
            }

            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(RawLevelAdvEntry(None))
            }

            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(RawLevelAdvEntry(None))
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(RawLevelAdvEntry(None))
            }

            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(RawLevelAdvEntry(None))
            }
        }
        d.deserialize_any(V)
    }
}

struct RawLevelAdv(Vec<(f32, f32, f32)>);

impl<'de> Deserialize<'de> for RawLevelAdv {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = RawLevelAdv;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a levelAdvTimeline array or ignored JSON value")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut out = Vec::new();
                while let Some(item) = seq.next_element::<RawLevelAdvEntry>()? {
                    if let Some(triple) = item.0 {
                        out.push(triple);
                    }
                }
                Ok(RawLevelAdv(out))
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(RawLevelAdv(Vec::new()))
            }

            fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(RawLevelAdv(Vec::new()))
            }

            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(RawLevelAdv(Vec::new()))
            }

            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(RawLevelAdv(Vec::new()))
            }

            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(RawLevelAdv(Vec::new()))
            }

            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(RawLevelAdv(Vec::new()))
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(RawLevelAdv(Vec::new()))
            }

            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(RawLevelAdv(Vec::new()))
            }
        }
        d.deserialize_any(V)
    }
}

#[inline]
fn player_team(players: &[PlayerRow], toon_id: u32) -> Option<u8> {
    players.iter().find(|p| p.toon == toon_id)?.team
}

#[inline]
fn parse_opt_num(s: Option<&str>) -> Option<f64> {
    s?.trim().parse::<f64>().ok().filter(|x| x.is_finite())
}

#[inline]
fn first_to_level(a: Option<&str>, b: Option<&str>) -> Option<u8> {
    match (parse_opt_num(a), parse_opt_num(b)) {
        (Some(a), Some(b)) if a < b => Some(0),
        (Some(a), Some(b)) if b < a => Some(1),
        (Some(_), None) => Some(0),
        (None, Some(_)) => Some(1),
        _ => None,
    }
}

#[derive(sqlx::FromRow)]
struct PRow {
    match_id: i64,
    toon_handle: String,
    name: Option<String>,
    hero: Option<String>,
    team: Option<i32>,
    win: Option<bool>,
    kills: Option<f64>,
    takedowns: Option<f64>,
    assists: Option<f64>,
    deaths: Option<f64>,
    hero_damage: Option<f64>,
    siege_damage: Option<f64>,
    healing: Option<f64>,
    self_healing: Option<f64>,
    damage_taken: Option<f64>,
    experience: Option<f64>,
    camps: Option<f64>,
    cc: Option<f64>,
    award: Option<String>,
}

#[derive(sqlx::FromRow)]
struct GRow {
    id: i64,
    map: Option<String>,
    mode: Option<i32>,
    played_at: Option<DateTime<Utc>>,
    winner: Option<i32>,
    first_fort: Option<i32>,
    parser_version: i32,
    length: Option<f64>,
    lt0_10: Option<String>,
    lt1_10: Option<String>,
    lt0_20: Option<String>,
    lt1_20: Option<String>,
    takedowns: Option<sqlx::types::Json<RawTakedowns>>,
    level_adv: Option<sqlx::types::Json<RawLevelAdv>>,
}

/// Games read per concurrent batch round trip: slimmed `grows` and flat `prows` keep RSS low while
/// cutting 2,000-match cold loads from 200 sequential round trips down to ~20 concurrent batches.
const BATCH: usize = 100;

/// Loads the games `ids` into `c`, `BATCH` games at a time, fetching game and player rows concurrently.
async fn load(db: &PgPool, c: &mut Corpus, ids: &[i64]) -> Result<(), sqlx::Error> {
    #[cfg(test)]
    pause_at(&LOAD_GATE).await;
    for chunk in ids.chunks(BATCH) {
        let grows_fut = sqlx::query_as::<_, GRow>(
            // Single `LATERAL jsonb_to_record(m.data)` detoasts `matches.data` once per row
            // (`matches.data` is NOT NULL and always a JSON object; avoid `jsonb_typeof(m.data)`
            // which would force a second detoast). Return raw `d.takedowns` so Rust projects
            // `SlimDeath` directly without SQL `jsonb_array_elements`/`jsonb_build_object` CPU overhead.
            "SELECT m.id, m.map, m.mode, m.played_at, m.winner, m.first_fort,
                    COALESCE(m.parser_version, 0) AS parser_version, m.length,
                    d.\"levelTimes\" #>> '{0,10,time}' AS lt0_10,
                    d.\"levelTimes\" #>> '{1,10,time}' AS lt1_10,
                    d.\"levelTimes\" #>> '{0,20,time}' AS lt0_20,
                    d.\"levelTimes\" #>> '{1,20,time}' AS lt1_20,
                    d.takedowns AS takedowns,
                    d.\"levelAdvTimeline\" AS level_adv
             FROM matches m
             LEFT JOIN LATERAL jsonb_to_record(m.data)
                 AS d(takedowns jsonb, \"levelTimes\" jsonb, \"levelAdvTimeline\" jsonb) ON true
             WHERE m.id = ANY($1)",
        )
        .bind(chunk)
        .fetch_all(db);
        let prows_fut = sqlx::query_as::<_, PRow>(
            // Typed columns only (migration 0029): zero `match_players.data` TOAST detoasts.
            "SELECT mp.match_id, mp.toon_handle, mp.name, mp.hero, mp.team, mp.win,
                    mp.kills::float8 AS kills,
                    mp.takedowns::float8 AS takedowns,
                    mp.assists,
                    mp.deaths::float8 AS deaths,
                    mp.hero_damage::float8 AS hero_damage,
                    mp.siege_damage,
                    mp.healing::float8 AS healing,
                    mp.self_healing,
                    mp.damage_taken,
                    mp.experience::float8 AS experience,
                    mp.merc_captures AS camps,
                    mp.cc_time AS cc,
                    mp.first_award AS award
             FROM match_players mp
             WHERE mp.match_id = ANY($1)
             ORDER BY mp.match_id, mp.team, mp.id",
        )
        .bind(chunk)
        .fetch_all(db);
        let (grows, prows) = tokio::try_join!(grows_fut, prows_fut)?;
        add(c, prows, grows);
    }
    Ok(())
}

fn add(c: &mut Corpus, prows: Vec<PRow>, grows: Vec<GRow>) {
    let mut by_match: HashMap<i64, Vec<PlayerRow>> = HashMap::with_capacity(grows.len());
    for r in prows {
        let raw = [
            r.kills,
            r.takedowns,
            r.assists,
            r.deaths,
            r.hero_damage,
            r.siege_damage,
            r.healing,
            r.self_healing,
            r.damage_taken,
            r.experience,
            r.camps,
            r.cc,
        ];
        let mut stats = [f32::NAN; N_STATS];
        for (i, v) in raw.into_iter().enumerate() {
            if let Some(val) = v.filter(|x| x.is_finite()) {
                stats[i] = val as f32;
            }
        }
        let toon_id = c.intern(&r.toon_handle);
        let name_id = r.name.as_deref().map(|n| c.intern_name(n));
        let hero_id = r.hero.as_deref().and_then(|h| c.intern_hero(h));
        let award_id = r.award.as_deref().and_then(|a| c.intern_award(a));
        by_match
            .entry(r.match_id)
            .or_insert_with(|| Vec::with_capacity(10))
            .push(PlayerRow {
                toon: toon_id,
                name: name_id,
                hero: hero_id,
                award: award_id,
                team: team(r.team),
                win: r.win.unwrap_or(false),
                stats,
            });
    }
    for g in grows {
        let players: Box<[PlayerRow]> = by_match
            .remove(&g.id)
            .unwrap_or_default()
            .into_boxed_slice();
        let mut deaths: Vec<SlimDeath> = g
            .takedowns
            .map(|sqlx::types::Json(RawTakedowns(arr))| {
                let mut out = Vec::with_capacity(arr.len());
                for td in arr {
                    let Some(&victim_id) = c.toon_ids.get(td.victim.as_str()) else {
                        continue;
                    };
                    let Some(victim_team) = player_team(&players, victim_id) else {
                        continue;
                    };
                    let killers: Box<[u32]> =
                        td.killers.iter().map(|k| c.intern(k.as_str())).collect();
                    out.push(SlimDeath {
                        time: td.time,
                        x: td.x,
                        y: td.y,
                        team: victim_team,
                        victim: victim_id,
                        killers,
                    });
                }
                out
            })
            .unwrap_or_default();
        deaths.sort_by(|a, b| a.time.total_cmp(&b.time));
        let leads = EarlyLeads {
            first_blood: deaths.first().map(|d| 1 - d.team),
            first_to_10: first_to_level(g.lt0_10.as_deref(), g.lt1_10.as_deref()),
            first_fort: team(g.first_fort),
            first_to_20: first_to_level(g.lt0_20.as_deref(), g.lt1_20.as_deref()),
        };
        let level_adv: Box<[(f32, f32, f32)]> = g
            .level_adv
            .map(|sqlx::types::Json(RawLevelAdv(arr))| arr.into_boxed_slice())
            .unwrap_or_default();
        let map_id = g.map.as_deref().and_then(|name| c.intern_map(name));
        c.games.insert(
            g.id,
            Arc::new(Game {
                id: g.id,
                parser_version: g.parser_version,
                map: map_id,
                mode: g.mode,
                played_at: g.played_at,
                winner: team(g.winner),
                length: g.length,
                leads,
                deaths: deaths.into_boxed_slice(),
                level_adv,
                players,
            }),
        );
    }
}

/// What to change in `have` to match `want` (`id → parser_version`): ids to drop (gone or re-processed),
/// ids to load (missing or re-processed, sorted).
pub fn diff(have: &HashMap<i64, i32>, want: &HashMap<i64, i32>) -> (Vec<i64>, Vec<i64>) {
    let gone: Vec<i64> = have
        .iter()
        .filter(|(id, pv)| want.get(id) != Some(pv))
        .map(|(id, _)| *id)
        .collect();
    let mut load: Vec<i64> = want
        .iter()
        .filter(|(id, pv)| have.get(id) != Some(pv))
        .map(|(id, _)| *id)
        .collect();
    load.sort_unstable();
    (gone, load)
}

/// The published corpus and its generation. Only ever locked briefly (clone or swap an `Arc`), never
/// across a database round trip: cache hits run concurrently.
#[derive(Default)]
struct Slot {
    generation: u64,
    corpus: Arc<Corpus>,
}

#[derive(Default)]
struct Cache {
    slot: std::sync::Mutex<Slot>,
    /// Held across the version recheck, id scan and load, so reloads run one at a time.
    refresh: Mutex<()>,
}

fn cache() -> &'static Cache {
    static CACHE: OnceLock<Cache> = OnceLock::new();
    CACHE.get_or_init(Cache::default)
}

impl Cache {
    fn slot(&self) -> std::sync::MutexGuard<'_, Slot> {
        // A panic elsewhere while swapping an Arc leaves this value consistent.
        self.slot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn invalidate(&self) {
        let mut s = self.slot();
        s.generation += 1;
        s.corpus = Arc::new(Corpus::default());
    }

    async fn corpus(&self, db: &PgPool) -> Result<Arc<Corpus>, sqlx::Error> {
        let v = version(db).await?;
        let cur = self.slot().corpus.clone();
        if cur.version == v {
            return Ok(cur);
        }
        loop {
            if let Some(next) = self.refresh(db).await? {
                return Ok(next);
            }
        }
    }

    /// `None` means the snapshot was invalidated while we were using it. Retry with a fresh one.
    async fn refresh(&self, db: &PgPool) -> Result<Option<Arc<Corpus>>, sqlx::Error> {
        let _reload = self.refresh.lock().await;
        // Another reload may have finished while we waited: recheck against the database now.
        let (generation, cur) = {
            let s = self.slot();
            (s.generation, s.corpus.clone())
        };
        #[cfg(test)]
        pause_at(&RECHECK_GATE).await;
        let v = version(db).await?;
        let next = if cur.version == v {
            cur
        } else {
            reload(db, &cur, v).await?
        };
        let mut s = self.slot();
        if s.generation != generation {
            return Ok(None);
        }
        s.corpus = next.clone();
        Ok(Some(next))
    }
}

/// Monotonic invalidation counter bumped whenever in-place repairs alter cached data without
/// changing `matches` count/max-id/parser-version. Shared by `analytics::ResponseCache`.
pub(crate) fn generation() -> u64 {
    cache().slot().generation
}

/// Reference hero repairs preserve match IDs and parser versions, so those edits are not
/// detectable by the normal version check. Bump the generation without waiting for a reload,
/// so a reload that may have read pre-repair games cannot publish or return them.
pub(crate) async fn invalidate() {
    cache().invalidate();
}

/// Returns the shared corpus; an invalidated refresh retries against the current generation.
pub async fn corpus(db: &PgPool) -> Result<Arc<Corpus>, sqlx::Error> {
    cache().corpus(db).await
}

async fn reload(db: &PgPool, cur: &Corpus, v: Version) -> Result<Arc<Corpus>, sqlx::Error> {
    // the ids read here are exactly what the new corpus holds, whatever is committed meanwhile
    let want: HashMap<i64, i32> =
        sqlx::query_as::<_, (i64, i32)>("SELECT id, COALESCE(parser_version, 0) FROM matches")
            .fetch_all(db)
            .await?
            .into_iter()
            .collect();
    let have: HashMap<i64, i32> = cur
        .games
        .iter()
        .map(|(id, g)| (*id, g.parser_version))
        .collect();
    let (gone, missing) = diff(&have, &want);
    let mut next = cur.clone();
    for id in &gone {
        next.games.remove(id);
    }
    load(db, &mut next, &missing).await?;
    // a game deleted between the id list and its load is simply absent from `load`'s result
    next.version = v;
    tracing::debug!(
        games = next.games.len(),
        dropped = gone.len(),
        loaded = missing.len(),
        "insights corpus refreshed"
    );
    Ok(Arc::new(next))
}

/// Loads the corpus in the background at startup, so the first visit of Records or Maps does not wait for it.
pub fn warm_up(db: PgPool) {
    tokio::spawn(async move {
        let t = std::time::Instant::now();
        match corpus(&db).await {
            Ok(c) => tracing::info!(
                games = c.games.len(),
                ms = t.elapsed().as_millis() as u64,
                "insights corpus loaded"
            ),
            Err(e) => tracing::warn!("insights corpus warm-up: {e}"),
        }
    });
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::players::testutil::{insert_match, row, uid};

    #[test]
    fn diff_drops_gone_and_reprocessed_games_and_loads_missing_ones() {
        let have: HashMap<i64, i32> = [(1, 5), (2, 5), (3, 5)].into_iter().collect();
        // 2 deleted, 3 re-processed, 4 and 9 new (out of order is fine)
        let want: HashMap<i64, i32> = [(1, 5), (3, 6), (9, 5), (4, 5)].into_iter().collect();
        let (mut gone, load) = diff(&have, &want);
        gone.sort_unstable();
        assert_eq!(gone, vec![2, 3]);
        assert_eq!(load, vec![3, 4, 9]);
        assert_eq!(diff(&want, &want), (vec![], vec![]));
    }

    #[test]
    fn add_parses_raw_takedowns_into_slim_deaths() {
        let mut c = Corpus::default();
        let prows = vec![
            PRow {
                match_id: 7,
                toon_handle: "1-Hero-1-10".into(),
                name: Some("Vic".into()),
                hero: Some("Valla".into()),
                team: Some(0),
                win: Some(false),
                kills: Some(0.0),
                takedowns: Some(0.0),
                assists: Some(0.0),
                deaths: Some(1.0),
                hero_damage: None,
                siege_damage: None,
                healing: None,
                self_healing: None,
                damage_taken: None,
                experience: None,
                camps: None,
                cc: None,
                award: None,
            },
            PRow {
                match_id: 7,
                toon_handle: "1-Hero-1-20".into(),
                name: Some("Kil".into()),
                hero: Some("Jaina".into()),
                team: Some(1),
                win: Some(true),
                kills: Some(1.0),
                takedowns: Some(1.0),
                assists: Some(0.0),
                deaths: Some(0.0),
                hero_damage: None,
                siege_damage: None,
                healing: None,
                self_healing: None,
                damage_taken: None,
                experience: None,
                camps: None,
                cc: None,
                award: None,
            },
        ];
        let grows = vec![GRow {
            id: 7,
            map: Some("Sky Temple".into()),
            mode: Some(50091),
            played_at: None,
            winner: Some(1),
            first_fort: Some(1),
            parser_version: 6,
            length: Some(900.0),
            lt0_10: Some("420.0".into()),
            lt1_10: Some("400.0".into()),
            lt0_20: None,
            lt1_20: Some("900.0".into()),
            takedowns: Some(sqlx::types::Json(
                serde_json::from_value(serde_json::json!([
                    {
                        "time": 120.5,
                        "x": 40960.0,
                        "y": 81920.0,
                        "victim": {"player": "1-Hero-1-10", "hero": "Valla"},
                        "killers": [{"player": "1-Hero-1-20", "hero": "Jaina"}]
                    },
                    {
                        "time": "30.0",
                        "x": "4096",
                        "y": 8192,
                        "ignored_extra": {"nested": [1, 2, 3]},
                        "killers": [{"player": "1-Hero-1-20", "hero": "Jaina"}, {"hero": "Creep"}],
                        "victim": {"player": "1-Hero-1-10", "hero": "Valla"}
                    },
                    {
                        "time": null,
                        "victim": {"player": "1-Hero-1-10"}
                    },
                    "not-an-object"
                ]))
                .unwrap(),
            )),
            level_adv: Some(sqlx::types::Json(
                serde_json::from_value(serde_json::json!([
                    {"start": 0, "end": "60", "levelDiff": -1, "extra": true},
                    {"start": 60, "end": null, "levelDiff": 0},
                    123
                ]))
                .unwrap(),
            )),
        }];
        add(&mut c, prows, grows);
        let g = &c.games[&7];
        assert_eq!(g.deaths.len(), 2);
        // Sorted ascending by time.
        assert_eq!(g.deaths[0].time, 30.0);
        assert_eq!(g.deaths[0].x, 1.0);
        assert_eq!(g.deaths[0].y, 2.0);
        assert_eq!(g.deaths[0].team, 0);
        assert_eq!(c.toon(g.deaths[0].victim), "1-Hero-1-10");
        assert_eq!(g.deaths[0].killers.len(), 1);
        assert_eq!(c.toon(g.deaths[0].killers[0]), "1-Hero-1-20");
        assert_eq!(g.deaths[1].time, 120.5);
        assert_eq!(g.deaths[1].x, 10.0);
        assert_eq!(g.deaths[1].y, 20.0);
        assert_eq!(g.leads.first_blood, Some(1));
        assert_eq!(g.leads.first_to_10, Some(1));
        assert_eq!(g.leads.first_to_20, Some(1));
        assert_eq!(g.leads.first_fort, Some(1));
        assert_eq!(g.level_adv.len(), 1);
    }

    #[test]
    fn team_index_is_zero_or_one() {
        assert_eq!(team(Some(1)), Some(1));
        assert_eq!(team(Some(2)), None);
        assert_eq!(team(Some(-1)), None);
        assert_eq!(team(None), None);
    }

    #[test]
    fn compact_corpus_struct_sizes_and_stat_roundtrip() {
        let player_size = std::mem::size_of::<PlayerRow>();
        let game_size = std::mem::size_of::<Game>();
        eprintln!("SIZE_OF PlayerRow={player_size} B, Game={game_size} B");
        assert!(
            player_size <= 80,
            "PlayerRow regressed in size: {player_size} B (expected <= 80 B)"
        );
        assert!(
            game_size <= 128,
            "Game regressed in size: {game_size} B (expected <= 128 B)"
        );

        let mut c = Corpus::default();
        let toon = c.intern("1-Hero-1-42");
        let name = Some(c.intern_name("VallaMain"));
        let hero = c.intern_hero("Valla");
        let map = c.intern_map("Sky Temple");
        let mut stats = [f32::NAN; N_STATS];
        stats[0] = 14.0;
        stats[4] = 245_890.0;
        stats[9] = 31_450.0;
        let row = PlayerRow {
            toon,
            name,
            hero,
            award: None,
            team: Some(0),
            win: true,
            stats,
        };
        assert_eq!(c.toon_str(&row), "1-Hero-1-42");
        assert_eq!(c.name(&row), Some("VallaMain"));
        assert_eq!(c.hero(&row), Some("Valla"));
        assert_eq!(row.stat(0), Some(14.0));
        assert_eq!(row.stat(1), None);
        assert_eq!(row.stat(4), Some(245_890.0));
        assert_eq!(row.stat(9), Some(31_450.0));
        assert_eq!(row.stat(N_STATS), None);

        let game = Game {
            id: 1,
            parser_version: 6,
            map,
            mode: Some(50091),
            played_at: None,
            winner: Some(0),
            length: Some(1200.0),
            leads: Default::default(),
            deaths: Box::new([]),
            level_adv: Box::new([]),
            players: vec![row].into_boxed_slice(),
        };
        assert_eq!(c.map(&game), Some("Sky Temple"));
    }

    /// M4: two requests that both hit an up-to-date corpus must be able to run their version
    /// check at the same time. Each one waits at a 2-party barrier inside `version()`: if the
    /// corpus lock is held across that query, the second never gets in and both stall.
    #[tokio::test]
    async fn concurrent_cache_hits_are_not_serialised() {
        let Some(state) = crate::api_tests::test_state(None).await else {
            return;
        };
        corpus(&state.db).await.unwrap();
        let gate = Arc::new(tokio::sync::Barrier::new(2));
        let hit = || {
            let db = state.db.clone();
            tokio::spawn(VERSION_GATE.scope(Some(gate.clone()).into(), async move {
                corpus(&db).await.map(|_| ())
            }))
        };
        let (a, b) = (hit(), hit());
        let (abort_a, abort_b) = (a.abort_handle(), b.abort_handle());
        let both = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            (a.await, b.await)
        })
        .await;
        // never leave a stalled task holding the process-wide corpus for the other tests
        abort_a.abort();
        abort_b.abort();
        let (a, b) = both.expect("two cache hits were serialised behind the corpus lock");
        a.unwrap().unwrap();
        b.unwrap().unwrap();
    }

    /// The cold reload must run even on a fresh database and must not block invalidation.
    #[tokio::test]
    async fn invalidate_during_a_reload_is_neither_blocked_nor_lost() {
        let Some((db, name)) = crate::refdata::tests::isolated_db().await else {
            return;
        };
        let game = insert_match(&db, None, &[row(&uid(), "probe", 0, "Valla")]).await;
        let cache = Cache::default();
        let loaded = assert_repaired_after_invalidation(&cache, &db, game).await;
        assert_eq!(loaded.games.len(), 1);
        crate::refdata::tests::drop_db(db, &name).await;
    }

    /// An incremental reload has already copied the cached game when the hero repair lands.
    /// The original caller (not just a later request) must see the corrected hero.
    #[tokio::test]
    async fn invalidated_inflight_caller_gets_the_repaired_hero() {
        let Some((db, name)) = crate::refdata::tests::isolated_db().await else {
            return;
        };
        let game = insert_match(&db, None, &[row(&uid(), "probe", 0, "Valla")]).await;
        let cache = Cache::default();
        let before = cache.corpus(&db).await.unwrap();
        assert_eq!(before.hero(&before.games[&game].players[0]), Some("Valla"));
        insert_match(&db, None, &[]).await;
        let loaded = assert_repaired_after_invalidation(&cache, &db, game).await;
        assert_eq!(loaded.games.len(), 2);
        crate::refdata::tests::drop_db(db, &name).await;
    }

    async fn assert_repaired_after_invalidation(
        cache: &Cache,
        db: &PgPool,
        game: i64,
    ) -> Arc<Corpus> {
        let entered = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        let reload = LOAD_GATE.scope(
            Some((entered.clone(), release.clone())).into(),
            cache.corpus(db),
        );
        let invalidate = async {
            entered.notified().await;
            sqlx::query("UPDATE match_players SET hero = 'Uther' WHERE match_id = $1")
                .bind(game)
                .execute(db)
                .await
                .unwrap();
            cache.invalidate();
            release.notify_one();
        };
        let (loaded, ()) = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            tokio::join!(reload, invalidate)
        })
        .await
        .expect("reload never reached the gate, or invalidation waited for the reload");
        let loaded = loaded.unwrap();
        assert_eq!(loaded.hero(&loaded.games[&game].players[0]), Some("Uther"));
        assert!(Arc::ptr_eq(&loaded, &cache.slot().corpus));
        loaded
    }

    #[tokio::test]
    async fn guarded_version_match_checks_generation_before_returning() {
        let Some((db, name)) = crate::refdata::tests::isolated_db().await else {
            return;
        };
        let cache = Cache::default();
        insert_match(&db, None, &[]).await;
        cache.corpus(&db).await.unwrap();
        let entered = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        // The guarded recheck sees a matching version, as when another reload just finished.
        let recheck = RECHECK_GATE.scope(
            Some((entered.clone(), release.clone())).into(),
            cache.refresh(&db),
        );
        let invalidate = async {
            entered.notified().await;
            cache.invalidate();
            release.notify_one();
        };
        let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            tokio::join!(recheck, invalidate)
        })
        .await
        .expect("guarded version recheck stalled");
        assert!(
            result.unwrap().is_none(),
            "recheck returned an invalidated corpus"
        );
        crate::refdata::tests::drop_db(db, &name).await;
    }
}
