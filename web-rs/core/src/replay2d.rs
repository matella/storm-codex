//! Replay 2D viewer: wire model of `GET /api/matches/{id}/replay2d` and the pure seek logic. Port of
//! `web/src/replay2d.ts`, `usePlayback.ts` (`advance`) and `clipExport.ts` (`clipFrames`), plus the label helpers
//! of `Replay2D.tsx`.

use crate::i18n::{t, t_args};
use crate::json::{j_bool, j_f64, j_i64, j_opt_f64, j_opt_i64, j_opt_str, j_str, j_u32, j_vec};
use serde::Serialize;
use serde_json::Value as J;

pub use crate::replay2d_ext::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub t: f64,
    pub x: f64,
    pub y: f64,
    /// `false` when the coordinate comes from a move-click / extrapolated point rather than an exact sample.
    pub exact: bool,
}

impl Default for Sample {
    fn default() -> Self {
        Sample {
            t: 0.0,
            x: 0.0,
            y: 0.0,
            exact: true,
        }
    }
}

impl Sample {
    fn from_json(v: &J) -> Sample {
        Sample {
            // i18n-ignore
            t: j_f64(v, "t"),
            // i18n-ignore
            x: j_f64(v, "x"),
            // i18n-ignore
            y: j_f64(v, "y"),
            // i18n-ignore
            exact: v.get("exact").and_then(J::as_bool).unwrap_or(true),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Interval {
    pub from: f64,
    pub to: f64,
}

impl Interval {
    fn from_json(v: &J) -> Interval {
        Interval {
            // i18n-ignore
            from: j_f64(v, "from"),
            // i18n-ignore
            to: j_f64(v, "to"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TalentPick {
    pub t: f64,
    pub tier: i64,
}

impl TalentPick {
    fn from_json(v: &J) -> TalentPick {
        TalentPick {
            // i18n-ignore
            t: j_f64(v, "t"),
            // i18n-ignore
            tier: j_i64(v, "tier"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeroTrack {
    pub player_id: i64,
    pub samples: Vec<Sample>,
    pub life: Vec<Interval>,
    pub casts: Vec<f64>,
    pub talents: Vec<TalentPick>,
}

impl HeroTrack {
    fn from_json(v: &J) -> HeroTrack {
        HeroTrack {
            // i18n-ignore
            player_id: j_i64(v, "playerId"),
            // i18n-ignore
            samples: j_vec(v, "samples", Sample::from_json),
            // i18n-ignore
            life: j_vec(v, "life", Interval::from_json),
            casts: v
                // i18n-ignore
                .get("casts")
                .and_then(J::as_array)
                .map(|arr| arr.iter().filter_map(J::as_f64).collect())
                .unwrap_or_default(),
            // i18n-ignore
            talents: j_vec(v, "talents", TalentPick::from_json),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerMeta {
    pub player_id: i64,
    pub name: Option<String>,
    pub hero: Option<String>,
    pub team: Option<i64>,
}

impl PlayerMeta {
    fn from_json(v: &J) -> PlayerMeta {
        PlayerMeta {
            // i18n-ignore
            player_id: j_i64(v, "playerId"),
            // i18n-ignore
            name: j_opt_str(v, "name"),
            // i18n-ignore
            hero: j_opt_str(v, "hero"),
            // i18n-ignore
            team: j_opt_i64(v, "team"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Death {
    pub t: f64,
    pub x: f64,
    pub y: f64,
    pub victim_player_id: Option<i64>,
    pub killer_player_id: Option<i64>,
    pub assist_player_ids: Vec<i64>,
}

impl Death {
    fn from_json(v: &J) -> Death {
        Death {
            // i18n-ignore
            t: j_f64(v, "t"),
            // i18n-ignore
            x: j_f64(v, "x"),
            // i18n-ignore
            y: j_f64(v, "y"),
            // i18n-ignore
            victim_player_id: j_opt_i64(v, "victimPlayerId"),
            // i18n-ignore
            killer_player_id: j_opt_i64(v, "killerPlayerId"),
            assist_player_ids: v
                // i18n-ignore
                .get("assistPlayerIds")
                .and_then(J::as_array)
                .map(|arr| arr.iter().filter_map(J::as_i64).collect())
                .unwrap_or_default(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Structure {
    pub team: i64,
    pub kind: String,
    pub x: f64,
    pub y: f64,
    pub destroyed_at: Option<f64>,
}

impl Structure {
    fn from_json(v: &J) -> Structure {
        Structure {
            // i18n-ignore
            team: j_i64(v, "team"),
            // i18n-ignore
            kind: j_str(v, "kind"),
            // i18n-ignore
            x: j_f64(v, "x"),
            // i18n-ignore
            y: j_f64(v, "y"),
            // i18n-ignore
            destroyed_at: j_opt_f64(v, "destroyedAt"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FeedEvent {
    pub t: f64,
    pub kind: String,
    pub team: Option<i64>,
    pub victim_player_id: Option<i64>,
    pub killer_player_id: Option<i64>,
    pub structure_kind: Option<String>,
}

impl FeedEvent {
    fn from_json(v: &J) -> FeedEvent {
        FeedEvent {
            // i18n-ignore
            t: j_f64(v, "t"),
            // i18n-ignore
            kind: j_str(v, "kind"),
            // i18n-ignore
            team: j_opt_i64(v, "team"),
            // i18n-ignore
            victim_player_id: j_opt_i64(v, "victimPlayerId"),
            // i18n-ignore
            killer_player_id: j_opt_i64(v, "killerPlayerId"),
            // i18n-ignore
            structure_kind: j_opt_str(v, "structureKind"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LevelTick {
    pub t: f64,
    pub team: i64,
    pub level: i64,
}

impl LevelTick {
    fn from_json(v: &J) -> LevelTick {
        LevelTick {
            // i18n-ignore
            t: j_f64(v, "t"),
            // i18n-ignore
            team: j_i64(v, "team"),
            // i18n-ignore
            level: j_i64(v, "level"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Objective {
    pub t: f64,
    pub kind: String,
    pub team: Option<i64>,
    pub value: Option<f64>,
}

impl Objective {
    fn from_json(v: &J) -> Objective {
        Objective {
            // i18n-ignore
            t: j_f64(v, "t"),
            // i18n-ignore
            kind: j_str(v, "kind"),
            // i18n-ignore
            team: j_opt_i64(v, "team"),
            // i18n-ignore
            value: j_opt_f64(v, "value"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MinionSample {
    pub t: f64,
    pub x: f64,
    pub y: f64,
    pub team: i64,
    /// `"minion"` (default when omitted), `"boss"`, `"merc"`, or `"summon"`.
    pub kind: String,
}

impl Default for MinionSample {
    fn default() -> Self {
        MinionSample {
            t: 0.0,
            x: 0.0,
            y: 0.0,
            team: 0,
            // i18n-ignore
            kind: "minion".to_owned(),
        }
    }
}

impl MinionSample {
    fn from_json(v: &J) -> MinionSample {
        // i18n-ignore
        let raw_kind = j_str(v, "kind");
        MinionSample {
            // i18n-ignore
            t: j_f64(v, "t"),
            // i18n-ignore
            x: j_f64(v, "x"),
            // i18n-ignore
            y: j_f64(v, "y"),
            // i18n-ignore
            team: j_i64(v, "team"),
            kind: if raw_kind.is_empty() {
                // i18n-ignore
                "minion".to_owned()
            } else {
                raw_kind
            },
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CastTarget {
    pub t: f64,
    pub player_id: i64,
    pub tx: f64,
    pub ty: f64,
    pub heroic: bool,
}

impl CastTarget {
    fn from_json(v: &J) -> CastTarget {
        CastTarget {
            // i18n-ignore
            t: j_f64(v, "t"),
            // i18n-ignore
            player_id: j_i64(v, "playerId"),
            // i18n-ignore
            tx: j_f64(v, "tx"),
            // i18n-ignore
            ty: j_f64(v, "ty"),
            // i18n-ignore
            heroic: j_bool(v, "heroic"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeroicCast {
    pub t: f64,
    pub player_id: i64,
}

impl HeroicCast {
    fn from_json(v: &J) -> HeroicCast {
        HeroicCast {
            // i18n-ignore
            t: j_f64(v, "t"),
            // i18n-ignore
            player_id: j_i64(v, "playerId"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MapPing {
    pub t: f64,
    pub player_id: i64,
    pub team: u8,
    pub x: f64,
    pub y: f64,
    pub kind: String,
}

impl Default for MapPing {
    fn default() -> Self {
        MapPing {
            t: 0.0,
            player_id: 0,
            team: 0,
            x: 0.0,
            y: 0.0,
            // i18n-ignore
            kind: "ping".to_owned(),
        }
    }
}

impl MapPing {
    fn from_json(v: &J) -> MapPing {
        // i18n-ignore
        let raw_kind = j_str(v, "kind");
        MapPing {
            // i18n-ignore
            t: j_f64(v, "t"),
            // i18n-ignore
            player_id: j_i64(v, "playerId"),
            // i18n-ignore
            team: j_u32(v, "team").min(u8::MAX as u32) as u8,
            // i18n-ignore
            x: j_f64(v, "x"),
            // i18n-ignore
            y: j_f64(v, "y"),
            kind: if raw_kind.is_empty() {
                // i18n-ignore
                "ping".to_owned()
            } else {
                raw_kind
            },
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatBubble {
    pub t: f64,
    pub player_id: i64,
    pub team: u8,
    pub text: String,
}

impl ChatBubble {
    fn from_json(v: &J) -> ChatBubble {
        ChatBubble {
            // i18n-ignore
            t: j_f64(v, "t"),
            // i18n-ignore
            player_id: j_i64(v, "playerId"),
            // i18n-ignore
            team: j_u32(v, "team").min(u8::MAX as u32) as u8,
            // i18n-ignore
            text: j_str(v, "text"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    pub map_name: String,
    pub map_size: Option<[f64; 2]>,
    pub duration_sec: f64,
}

impl Meta {
    fn from_json(v: &J) -> Meta {
        let map_size = v
            // i18n-ignore
            .get("mapSize")
            .and_then(J::as_array)
            .and_then(|arr| {
                let w = arr.first()?.as_f64()?;
                let h = arr.get(1)?.as_f64()?;
                if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 {
                    Some([w, h])
                } else {
                    None
                }
            });
        Meta {
            // i18n-ignore
            map_name: j_str(v, "mapName"),
            map_size,
            // i18n-ignore
            duration_sec: j_f64(v, "durationSec"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Replay2D {
    pub meta: Meta,
    pub players: Vec<PlayerMeta>,
    pub heroes: Vec<HeroTrack>,
    pub deaths: Vec<Death>,
    pub structures: Vec<Structure>,
    pub events: Vec<FeedEvent>,
    pub levels: Vec<LevelTick>,
    pub objectives: Vec<Objective>,
    pub warnings: Vec<String>,
    pub minions: Vec<MinionSample>,
    pub cast_targets: Vec<CastTarget>,
    pub heroic_casts: Vec<HeroicCast>,
    pub pings: Vec<MapPing>,
    pub chat: Vec<ChatBubble>,
}

impl Replay2D {
    #[must_use]
    pub fn from_json(v: &J) -> Replay2D {
        Replay2D {
            meta: v
                // i18n-ignore
                .get("meta")
                .map(Meta::from_json)
                .unwrap_or_default(),
            // i18n-ignore
            players: j_vec(v, "players", PlayerMeta::from_json),
            // i18n-ignore
            heroes: j_vec(v, "heroes", HeroTrack::from_json),
            // i18n-ignore
            deaths: j_vec(v, "deaths", Death::from_json),
            // i18n-ignore
            structures: j_vec(v, "structures", Structure::from_json),
            // i18n-ignore
            events: j_vec(v, "events", FeedEvent::from_json),
            // i18n-ignore
            levels: j_vec(v, "levels", LevelTick::from_json),
            // i18n-ignore
            objectives: j_vec(v, "objectives", Objective::from_json),
            warnings: v
                // i18n-ignore
                .get("warnings")
                .and_then(J::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(J::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            // i18n-ignore
            minions: j_vec(v, "minions", MinionSample::from_json),
            // i18n-ignore
            cast_targets: j_vec(v, "castTargets", CastTarget::from_json),
            // i18n-ignore
            heroic_casts: j_vec(v, "heroicCasts", HeroicCast::from_json),
            // i18n-ignore
            pings: j_vec(v, "pings", MapPing::from_json),
            // i18n-ignore
            chat: j_vec(v, "chat", ChatBubble::from_json),
        }
    }
}

/// Calibration of a minimap: image position (fractions) of the two cores, and a vertical stretch around the centre.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Anchor {
    pub blue: [f64; 2],
    pub red: [f64; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vscale: Option<f64>,
}

impl Anchor {
    #[must_use]
    pub fn from_json(v: &J) -> Option<Anchor> {
        let pair = |key: &str| -> Option<[f64; 2]> {
            let a = v.get(key)?.as_array()?;
            Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?])
        };
        Some(Anchor {
            // i18n-ignore
            blue: pair("blue")?,
            // i18n-ignore
            red: pair("red")?,
            // i18n-ignore
            vscale: j_opt_f64(v, "vscale"),
        })
    }
}

/// Defaults baked in for the maps of the game; operator calibrations saved in the settings override them.
pub fn baked_anchor(slug: &str) -> Option<Anchor> {
    let (blue, red) = match slug {
        // i18n-ignore
        "cursed-hollow" => ([0.115, 0.6], [0.905, 0.365]),
        // i18n-ignore
        "battlefield-of-eternity" => ([0.05, 0.52], [0.94, 0.44]),
        // i18n-ignore
        "infernal-shrines" => ([0.06, 0.44], [0.92, 0.44]),
        // i18n-ignore
        "alterac-pass" => ([0.06, 0.63], [0.9, 0.4]),
        // i18n-ignore
        "dragon-shire" => ([0.06, 0.42], [0.93, 0.44]),
        // i18n-ignore
        "garden-of-terror" => ([0.09, 0.72], [0.92, 0.35]),
        // i18n-ignore
        "sky-temple" => ([0.06, 0.38], [0.93, 0.42]),
        // i18n-ignore
        "volskaya-foundry" => ([0.06, 0.35], [0.93, 0.38]),
        // i18n-ignore
        "hanamura-temple" => ([0.198, 0.498], [0.818, 0.500]),
        // i18n-ignore
        "warhead-junction" => ([0.06, 0.32], [0.93, 0.32]),
        // i18n-ignore
        "tomb-of-the-spider-queen" => ([0.1, 0.35], [0.9, 0.35]),
        // i18n-ignore
        "towers-of-doom" => ([0.08, 0.42], [0.92, 0.48]),
        // i18n-ignore
        "braxis-holdout" => ([0.08, 0.72], [0.85, 0.38]),
        _ => return None,
    };
    Some(Anchor {
        blue,
        red,
        vscale: None,
    })
}

pub(crate) fn alive_at(life: &[Interval], t: f64) -> bool {
    life.iter().any(|iv| t >= iv.from && t <= iv.to)
}

/// Most recent end of life at or before `t` (= the moment of the death); `None` before the first spawn.
fn last_alive_end(life: &[Interval], t: f64) -> Option<f64> {
    let mut best: Option<f64> = None;
    for iv in life {
        if iv.to <= t && best.is_none_or(|b| iv.to > b) {
            best = Some(iv.to);
        }
    }
    best
}

/// Linear interpolation of the position at `t`, clamped to the first and last sample.
fn interp(s: &[Sample], t: f64) -> (f64, f64) {
    let last = s.len() - 1;
    if t <= s[0].t {
        return (s[0].x, s[0].y);
    }
    if t >= s[last].t {
        return (s[last].x, s[last].y);
    }
    let (mut lo, mut hi, mut i) = (0i64, last as i64, 0usize);
    while lo <= hi {
        let mid = (lo + hi) >> 1;
        if s[mid as usize].t <= t {
            i = mid as usize;
            lo = mid + 1;
        } else {
            hi = mid - 1;
        }
    }
    let a = &s[i];
    let b = s.get(i + 1).unwrap_or(a);
    let f = if b.t == a.t {
        0.0
    } else {
        (t - a.t) / (b.t - a.t)
    };
    (a.x + (b.x - a.x) * f, a.y + (b.y - a.y) * f)
}

/// Position and alive state of a hero at `t`. Dead: the position is frozen at the moment of death, never
/// interpolated across the dead → respawn gap (the respawn is at the base, far from the place of death).
pub fn sample_at(h: &HeroTrack, t: f64) -> Option<(f64, f64, bool)> {
    if h.samples.is_empty() {
        return None;
    }
    let alive = alive_at(&h.life, t);
    let effective = if alive {
        t
    } else {
        last_alive_end(&h.life, t).unwrap_or(t)
    };
    let (x, y) = interp(&h.samples, effective);
    Some((x, y, alive))
}

/// Recent deaths at `t` (a marker that stays about 4 s). `deaths` is sorted ascending by `t`.
pub fn deaths_near(deaths: &[Death], t: f64) -> Vec<&Death> {
    let lo = deaths.partition_point(|d| d.t < t - 4.0);
    let hi = deaths.partition_point(|d| d.t <= t);
    deaths[lo..hi].iter().collect()
}

/// Minion/camp samples within ±5 s of `t` (nearest window, no interpolation).
/// `minions` is sorted ascending by `t`.
pub fn minions_near(minions: &[MinionSample], t: f64) -> Vec<&MinionSample> {
    let lo = minions.partition_point(|m| m.t < t - 5.0);
    let hi = minions.partition_point(|m| m.t <= t + 5.0);
    minions[lo..hi].iter().collect()
}

/// Intensity (0..1) of the ability-cast flash at `t`: linear decay from the latest cast at or before `t` over 0.6 s.
/// `casts` is sorted ascending.
pub fn cast_flash(casts: &[f64], t: f64) -> f64 {
    const WINDOW: f64 = 0.6;
    let (mut lo, mut hi) = (0i64, casts.len() as i64 - 1);
    let mut best: Option<f64> = None;
    while lo <= hi {
        let mid = (lo + hi) >> 1;
        if casts[mid as usize] <= t {
            best = Some(casts[mid as usize]);
            lo = mid + 1;
        } else {
            hi = mid - 1;
        }
    }
    let Some(best) = best else { return 0.0 };
    let dt = t - best;
    if dt >= WINDOW {
        0.0
    } else {
        (1.0 - dt / WINDOW).clamp(0.0, 1.0)
    }
}

/// Pure advance: `t + dt * speed` clamped to the duration; stops playing at the end.
pub fn advance(t: f64, dt: f64, speed: f64, duration: f64) -> (f64, bool) {
    let next = t + dt * speed;
    if next >= duration {
        (duration, false)
    } else {
        (next, true)
    }
}

/// Frames of a `[start, end]` interval at `fps`; 0 when empty or invalid.
pub fn clip_frames(start: f64, end: f64, fps: f64) -> i64 {
    if end <= start {
        0
    } else {
        ((end - start) * fps + 0.5).floor() as i64
    }
}

/// Similarity (a, b, c, d, e, f for `setTransform`) sending the two image points `s0`/`s1` onto the two canvas points
/// `d0`/`d1`: rotation, uniform scale and translation (complex-number method).
pub fn solve_similarity(
    s0: (f64, f64),
    s1: (f64, f64),
    d0: (f64, f64),
    d1: (f64, f64),
) -> [f64; 6] {
    let (vsx, vsy) = (s1.0 - s0.0, s1.1 - s0.1);
    let (vdx, vdy) = (d1.0 - d0.0, d1.1 - d0.1);
    let mut den = vsx * vsx + vsy * vsy;
    if den == 0.0 {
        den = 1.0;
    }
    let a = (vdx * vsx + vdy * vsy) / den;
    let b = (vdy * vsx - vdx * vsy) / den;
    let (c, d) = (-b, a);
    let e = d0.0 - (a * s0.0 + c * s0.1);
    let f = d0.1 - (b * s0.0 + d * s0.1);
    [a, b, c, d, e, f]
}

/// `m:ss`.
pub fn fmt_clock(t: f64) -> String {
    format!(
        "{}:{:02}",
        (t / 60.0).floor() as i64,
        (t % 60.0).floor() as i64
    )
}

/// Label of a kill-feed event (with emoji), resolved front-side through the players.
pub fn feed_label(e: &FeedEvent, hero_for: &dyn Fn(Option<i64>) -> Option<String>) -> String {
    match e.kind.as_str() {
        // i18n-ignore
        "takedown" => {
            let killer =
                hero_for(e.killer_player_id).unwrap_or_else(|| t("replay.unknown_hero_cap"));
            let victim =
                hero_for(e.victim_player_id).unwrap_or_else(|| t("replay.unknown_hero_cap"));
            format!("💀 {} → {}", killer, victim)
        }
        // i18n-ignore
        "structure" => {
            let team = match e.team {
                Some(1) => t("side.red"),
                Some(0) => t("side.blue"),
                _ => String::new(),
            };
            let kind = e
                .structure_kind
                .clone()
                .unwrap_or_else(|| t("replay.structure_fallback"));
            format!("🏰 {} {}", team, kind).trim().to_string()
        }
        // i18n-ignore
        "camp" => t("replay.feed_camp"),
        other => other.to_string(),
    }
}

/// Text label (no emoji): the event and its `m:ss` timecode.
pub fn feed_aria_label(e: &FeedEvent, hero_for: &dyn Fn(Option<i64>) -> Option<String>) -> String {
    let time = fmt_clock(e.t);
    match e.kind.as_str() {
        // i18n-ignore
        "takedown" => {
            let killer =
                hero_for(e.killer_player_id).unwrap_or_else(|| t("replay.unknown_hero_lower"));
            let victim =
                hero_for(e.victim_player_id).unwrap_or_else(|| t("replay.unknown_hero_lower"));
            t_args(
                "replay.aria_takedown",
                &[
                    ("killer", killer.as_str()),
                    ("victim", victim.as_str()),
                    ("time", time.as_str()),
                ],
            )
        }
        // i18n-ignore
        "structure" => {
            let team = match e.team {
                Some(1) => t("side.red"),
                Some(0) => t("side.blue"),
                _ => t("replay.unknown_hero_cap"),
            };
            let kind = e
                .structure_kind
                .clone()
                .unwrap_or_else(|| t("replay.structure_fallback"));
            t_args(
                "replay.aria_structure",
                &[
                    ("team", team.as_str()),
                    ("kind", kind.as_str()),
                    ("time", time.as_str()),
                ],
            )
        }
        // i18n-ignore
        "camp" => t_args("replay.aria_camp", &[("time", time.as_str())]),
        other => t_args(
            "replay.aria_event_at",
            &[("event", other), ("time", time.as_str())],
        ),
    }
}

/// Displayed label of a map objective. Only the Braxis `zerg_wave` has its own wording; any other kind falls back to a
/// generic one.
pub fn objective_label(o: &Objective) -> String {
    // i18n-ignore
    if o.kind == "zerg_wave" {
        return match o.value {
            Some(v) => {
                let n = fmt_js_number(v);
                t_args("replay.zerg_wave_units", &[("count", n.as_str())])
            }
            None => t("replay.zerg_wave"),
        };
    }
    format!("📌 {}", o.kind)
}

pub fn objective_aria_label(o: &Objective) -> String {
    let time = fmt_clock(o.t);
    // i18n-ignore
    if o.kind == "zerg_wave" {
        let units = o
            .value
            .map(|v| {
                let n = fmt_js_number(v);
                t_args("replay.aria_zerg_units", &[("count", n.as_str())])
            })
            .unwrap_or_default();
        return t_args(
            "replay.aria_zerg_at",
            &[("units", units.as_str()), ("time", time.as_str())],
        );
    }
    t_args(
        "replay.aria_event_at",
        &[("event", o.kind.as_str()), ("time", time.as_str())],
    )
}

/// A JS number printed like `String(n)` for the integers the server sends.
fn fmt_js_number(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// One row of the kill feed: an event or an objective.
#[derive(Clone, Debug, PartialEq)]
pub enum FeedRow {
    Event(FeedEvent),
    Objective(Objective),
}

impl FeedRow {
    pub fn t(&self) -> f64 {
        match self {
            Self::Event(e) => e.t,
            Self::Objective(o) => o.t,
        }
    }
}

/// Events and objectives merged into one list sorted by `t` (stable: events first on a tie).
pub fn feed_rows(data: &Replay2D) -> Vec<FeedRow> {
    let mut rows: Vec<FeedRow> = data
        .events
        .iter()
        .cloned()
        .map(FeedRow::Event)
        .chain(data.objectives.iter().cloned().map(FeedRow::Objective))
        .collect();
    rows.sort_by(|a, b| {
        a.t()
            .partial_cmp(&b.t())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    rows
}

/// Group near-simultaneous fight, camp and objective records into one stop on the timeline.
pub fn review_stops(
    data: &Replay2D,
    insights: Option<&crate::insights::MatchInsights>,
) -> Vec<f64> {
    let fights = insights
        .into_iter()
        .flat_map(|i| i.fights.iter().map(|f| f.start));
    let camps = data
        .events
        .iter()
        // i18n-ignore
        .filter(|event| event.kind == "camp")
        .map(|event| event.t);
    let objectives = data.objectives.iter().map(|event| event.t);
    let mut stops: Vec<_> = fights
        .chain(camps)
        .chain(objectives)
        .filter(|time| time.is_finite() && (0.0..=data.meta.duration_sec).contains(time))
        .collect();
    stops.sort_by(f64::total_cmp);
    stops.dedup_by(|later, earlier| *later - *earlier < 0.2);
    stops
}

/// Ignore rounding jitter from the 100 ms playhead slider when seeking from a marker.
pub fn adjacent_review_stop(stops: &[f64], time: f64, next: bool) -> Option<f64> {
    if next {
        stops.iter().copied().find(|t| *t > time + 0.1)
    } else {
        stops.iter().rev().copied().find(|t| *t < time - 0.1)
    }
}

/// Index of the last row at or before `t`, `None` before the first.
pub fn highlight_idx(rows: &[FeedRow], t: f64) -> Option<usize> {
    let mut idx = None;
    for (i, r) in rows.iter().enumerate() {
        if r.t() <= t {
            idx = Some(i);
        } else {
            break;
        }
    }
    idx
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track() -> HeroTrack {
        HeroTrack {
            samples: vec![
                Sample {
                    t: 0.0,
                    x: 0.0,
                    y: 0.0,
                    exact: true,
                },
                Sample {
                    t: 10.0,
                    x: 1.0,
                    y: 1.0,
                    exact: true,
                },
                Sample {
                    t: 20.0,
                    x: 0.0,
                    y: 1.0,
                    exact: true,
                },
            ],
            life: vec![
                Interval {
                    from: 0.0,
                    to: 12.0,
                },
                Interval {
                    from: 18.0,
                    to: 30.0,
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn positions_are_interpolated_and_clamped() {
        let t = track();
        assert_eq!(sample_at(&t, 5.0), Some((0.5, 0.5, true)));
        assert_eq!(sample_at(&t, 100.0).map(|p| (p.0, p.1)), Some((0.0, 1.0)));
        assert_eq!(sample_at(&HeroTrack::default(), 1.0), None);
    }

    #[test]
    fn a_dead_hero_stays_where_it_died() {
        let t = track();
        // dead between 12 and 18: frozen at t = 12 (0.8 of the way from sample 10 to 20 on x)
        let (x, y, alive) = sample_at(&t, 15.0).unwrap();
        assert!(!alive);
        assert!((x - 0.8).abs() < 1e-9 && (y - 1.0).abs() < 1e-9);
    }

    #[test]
    fn markers_and_flashes_follow_their_windows() {
        let d = vec![Death {
            t: 10.0,
            ..Default::default()
        }];
        assert_eq!(deaths_near(&d, 13.9).len(), 1);
        assert!(deaths_near(&d, 14.1).is_empty() && deaths_near(&d, 9.9).is_empty());
        let m = vec![MinionSample {
            t: 10.0,
            ..Default::default()
        }];
        assert_eq!(minions_near(&m, 15.0).len(), 1);
        assert!(minions_near(&m, 15.1).is_empty());
        let casts = [1.0, 5.0];
        assert_eq!(cast_flash(&casts, 0.5), 0.0);
        assert!((cast_flash(&casts, 5.3) - 0.5).abs() < 1e-9);
        assert_eq!(cast_flash(&casts, 6.0), 0.0);
        assert_eq!(cast_flash(&[], 1.0), 0.0);
    }

    #[test]
    fn playback_advances_and_stops_at_the_end() {
        assert_eq!(advance(1.0, 0.5, 2.0, 10.0), (2.0, true));
        assert_eq!(advance(9.5, 1.0, 1.0, 10.0), (10.0, false));
        assert_eq!(clip_frames(2.0, 4.0, 30.0), 60);
        assert_eq!(clip_frames(4.0, 2.0, 30.0), 0);
    }

    #[test]
    fn the_similarity_sends_the_anchors_onto_the_cores() {
        let m = solve_similarity((0.1, 0.5), (0.9, 0.5), (0.2, 0.4), (0.6, 0.4));
        let apply = |x: f64, y: f64| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
        let (x0, y0) = apply(0.1, 0.5);
        let (x1, y1) = apply(0.9, 0.5);
        assert!((x0 - 0.2).abs() < 1e-9 && (y0 - 0.4).abs() < 1e-9);
        assert!((x1 - 0.6).abs() < 1e-9 && (y1 - 0.4).abs() < 1e-9);
    }

    #[test]
    fn labels_use_the_heroes_of_the_players() {
        let hero = |id: Option<i64>| id.map(|i| format!("H{i}"));
        let td = FeedEvent {
            t: 65.0,
            kind: "takedown".into(),
            killer_player_id: Some(1),
            victim_player_id: Some(2),
            ..Default::default()
        };
        assert_eq!(feed_label(&td, &hero), "💀 H1 → H2");
        assert_eq!(
            feed_aria_label(&td, &hero),
            "Takedown: H1 killed H2 at 1:05"
        );
        let st = FeedEvent {
            kind: "structure".into(),
            team: Some(1),
            ..Default::default()
        };
        assert_eq!(feed_label(&st, &hero), "🏰 Red structure");
        let none = FeedEvent {
            kind: "structure".into(),
            ..Default::default()
        };
        assert_eq!(feed_label(&none, &hero), "🏰  structure".trim());
        let z = Objective {
            kind: "zerg_wave".into(),
            value: Some(12.0),
            ..Default::default()
        };
        assert_eq!(objective_label(&z), "⚡ Zerg wave (12 units)");
        assert_eq!(
            objective_aria_label(&Objective {
                kind: "x".into(),
                ..Default::default()
            }),
            "x at 0:00"
        );
    }

    #[test]
    fn replay_navigation_groups_events_and_excludes_invalid_times() {
        let data = Replay2D {
            meta: Meta {
                duration_sec: 180.0,
                ..Meta::default()
            },
            events: vec![
                FeedEvent {
                    t: 50.0,
                    kind: "camp".to_owned(),
                    ..FeedEvent::default()
                },
                FeedEvent {
                    t: 1.0,
                    kind: "takedown".to_owned(),
                    ..FeedEvent::default()
                },
            ],
            objectives: vec![
                Objective {
                    t: 50.05,
                    ..Objective::default()
                },
                Objective {
                    t: 120.0,
                    ..Objective::default()
                },
                Objective {
                    t: 181.0,
                    ..Objective::default()
                },
            ],
            ..Replay2D::default()
        };
        let stops = review_stops(&data, None);
        assert_eq!(stops, [50.0, 120.0]);
        assert_eq!(adjacent_review_stop(&stops, 0.0, true), Some(50.0));
        assert_eq!(adjacent_review_stop(&stops, 50.0, false), None);
        assert_eq!(adjacent_review_stop(&stops, 50.0, true), Some(120.0));
        assert_eq!(adjacent_review_stop(&stops, 130.0, false), Some(120.0));
    }

    #[test]
    fn the_feed_merges_events_and_objectives_in_time_order() {
        let data = Replay2D {
            events: vec![
                FeedEvent {
                    t: 5.0,
                    ..Default::default()
                },
                FeedEvent {
                    t: 20.0,
                    ..Default::default()
                },
            ],
            objectives: vec![
                Objective {
                    t: 5.0,
                    ..Default::default()
                },
                Objective {
                    t: 10.0,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let rows = feed_rows(&data);
        let ts: Vec<f64> = rows.iter().map(FeedRow::t).collect();
        assert_eq!(ts, vec![5.0, 5.0, 10.0, 20.0]);
        assert!(matches!(rows[0], FeedRow::Event(_)));
        assert_eq!(highlight_idx(&rows, 12.0), Some(2));
        assert_eq!(highlight_idx(&rows, 1.0), None);
    }

    #[test]
    fn parses_replay2d_and_anchor_from_json() {
        let model = Replay2D::from_json(&serde_json::json!({
            "meta": { "mapName": "Cursed Hollow", "durationSec": 900.5 },
            "players": [{ "playerId": 1, "name": "Mat", "hero": "Valla", "team": 0 }],
            "heroes": [{
                "playerId": 1,
                "samples": [{ "t": 1.0, "x": 0.2, "y": 0.3 }],
                "life": [{ "from": 0.0, "to": 900.5 }],
                "casts": [12.5],
                "talents": [{ "t": 5.0, "tier": 1 }]
            }],
            "structures": [{ "team": 0, "kind": "Fort", "x": 0.1, "y": 0.2, "destroyedAt": 420.0 }],
            "events": [{ "t": 50.0, "kind": "takedown", "killerPlayerId": 1, "victimPlayerId": 6 }]
        }));
        assert_eq!(model.meta.map_name, "Cursed Hollow");
        assert_eq!(model.heroes[0].player_id, 1);
        assert_eq!(model.structures[0].destroyed_at, Some(420.0));
        assert_eq!(model.events[0].killer_player_id, Some(1));

        let anchor = Anchor::from_json(&serde_json::json!({
            "blue": [0.1, 0.5],
            "red": [0.9, 0.4],
            "vscale": 1.1
        }));
        assert_eq!(
            anchor,
            Some(Anchor {
                blue: [0.1, 0.5],
                red: [0.9, 0.4],
                vscale: Some(1.1)
            })
        );
        assert_eq!(Anchor::from_json(&serde_json::json!({})), None);
    }

    #[test]
    fn parses_v8_additive_fields_with_safe_v7_defaults() {
        // v7 payload without additive fields keeps safe defaults.
        let v7 = Replay2D::from_json(&serde_json::json!({
            "meta": { "mapName": "Silver City", "durationSec": 600.0 },
            "heroes": [{
                "playerId": 1,
                "samples": [{ "t": 1.0, "x": 0.2, "y": 0.3 }],
                "life": [{ "from": 0.0, "to": 600.0 }]
            }],
            "deaths": [{ "t": 100.0, "x": 0.5, "y": 0.5 }],
            "minions": [{ "t": 20.0, "x": 0.4, "y": 0.4, "team": 0 }]
        }));
        assert_eq!(v7.meta.map_size, None);
        assert!(v7.heroes[0].samples[0].exact);
        assert_eq!(v7.minions[0].kind, "minion");
        assert_eq!(v7.deaths[0].victim_player_id, None);
        assert_eq!(v7.deaths[0].killer_player_id, None);
        assert!(v7.deaths[0].assist_player_ids.is_empty());
        assert!(v7.cast_targets.is_empty());
        assert!(v7.heroic_casts.is_empty());
        assert!(v7.pings.is_empty());
        assert!(v7.chat.is_empty());

        // v8 payload parses every additive field.
        let v8 = Replay2D::from_json(&serde_json::json!({
            "meta": { "mapName": "Cursed Hollow", "mapSize": [248.0, 208.0], "durationSec": 900.0 },
            "heroes": [{
                "playerId": 2,
                "samples": [
                    { "t": 1.0, "x": 0.2, "y": 0.3, "exact": true },
                    { "t": 1.5, "x": 0.25, "y": 0.35, "exact": false }
                ],
                "life": [{ "from": 0.0, "to": 900.0 }]
            }],
            "deaths": [{
                "t": 200.0, "x": 0.5, "y": 0.5,
                "victimPlayerId": 7,
                "killerPlayerId": 2,
                "assistPlayerIds": [1, 3, 4]
            }],
            "minions": [
                { "t": 50.0, "x": 0.3, "y": 0.4, "team": 0, "kind": "boss" },
                { "t": 51.0, "x": 0.3, "y": 0.4, "team": 1, "kind": "merc" },
                { "t": 52.0, "x": 0.3, "y": 0.4, "team": 0, "kind": "summon" }
            ],
            "castTargets": [{ "t": 120.0, "playerId": 2, "tx": 0.6, "ty": 0.5, "heroic": true }],
            "heroicCasts": [{ "t": 120.0, "playerId": 2, "abilLink": 999 }],
            "pings": [{ "t": 115.0, "playerId": 1, "team": 0, "x": 0.5, "y": 0.5, "kind": "danger" }],
            "chat": [{ "t": 116.0, "playerId": 1, "team": 0, "text": "care" }]
        }));
        assert_eq!(v8.meta.map_size, Some([248.0, 208.0]));
        assert!(v8.heroes[0].samples[0].exact);
        assert!(!v8.heroes[0].samples[1].exact);
        assert_eq!(v8.deaths[0].victim_player_id, Some(7));
        assert_eq!(v8.deaths[0].killer_player_id, Some(2));
        assert_eq!(v8.deaths[0].assist_player_ids, vec![1, 3, 4]);
        assert_eq!(v8.minions[0].kind, "boss");
        assert_eq!(v8.minions[1].kind, "merc");
        assert_eq!(v8.minions[2].kind, "summon");
        assert_eq!(v8.cast_targets.len(), 1);
        assert!(v8.cast_targets[0].heroic);
        assert_eq!(v8.heroic_casts.len(), 1);
        assert_eq!(v8.heroic_casts[0].player_id, 2);
        assert_eq!(v8.pings.len(), 1);
        assert_eq!(v8.pings[0].kind, "danger");
        assert_eq!(v8.chat.len(), 1);
        assert_eq!(v8.chat[0].text, "care");

        // Invalid mapSize falls back to None.
        let bad = Replay2D::from_json(&serde_json::json!({
            "meta": { "mapName": "X", "mapSize": [0.0, -10.0], "durationSec": 100.0 }
        }));
        assert_eq!(bad.meta.map_size, None);
    }
}
