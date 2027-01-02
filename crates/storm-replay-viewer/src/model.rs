use serde::{Deserialize, Serialize};

pub const VIEWER_VERSION: u32 = 8;
pub const LOOP_OFFSET: i64 = 610;
pub const LOOPS_PER_SEC: f64 = 16.0;
pub const FIXED: f64 = 4096.0;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewerModel {
    pub meta: Meta,
    pub heroes: Vec<HeroTrack>,
    pub deaths: Vec<Death>,
    pub structures: Vec<Structure>,
    pub events: Vec<FeedEvent>,
    pub levels: Vec<LevelTick>,
    pub objectives: Vec<Objective>,
    pub warnings: Vec<String>,
    pub minions: Vec<MinionSample>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cast_targets: Vec<CastTarget>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub heroic_casts: Vec<HeroicCast>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pings: Vec<MapPing>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chat: Vec<ChatBubble>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub map_name: String,
    pub map_size: [f64; 2], // in tiles (MapSize/4096), diagnostic
    pub duration_sec: f64,
    pub loop_offset: i64,
    pub viewer_version: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HeroTrack {
    pub player_id: i64, // playerId replay (m_controlPlayerId, 1..=10)
    pub samples: Vec<Sample>,
    pub life: Vec<Interval>,
    pub casts: Vec<f64>, // ability cast times (sec), sorted, time-deduplicated
    pub talents: Vec<TalentPick>, // talent picks, sorted by increasing t (tier = pick order)
}

// US-19: a talent pick. `talent_id` stays `None` in V1 — this crate is reference-data-free (the
// name is resolved on the front side via dim_talents, from match_players.talents).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TalentPick {
    pub t: f64,
    pub tier: i64, // 1-based, pick order (not the HotS tier level)
    pub talent_id: Option<String>,
}

// US-19: a team level-up (ARAM = shared XP → the whole team levels up together).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LevelTick {
    pub t: f64,
    pub team: i64, // 0 = bleu, 1 = rouge
    pub level: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Sample {
    pub t: f64,
    pub x: f64,
    pub y: f64,
    pub exact: bool,
}

fn is_default_minion_kind(s: &str) -> bool {
    s.is_empty() || s == "minion"
}

fn default_minion_kind() -> String {
    "minion".to_string()
}

// US-26: minion/camp/summon (non-hero) position samples, aggressively deduplicated (see
// extract.rs) — potentially high volume, hence excluded from the dedicated test golden.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MinionSample {
    pub t: f64,
    pub x: f64,
    pub y: f64,
    pub team: i64, // 0 = blue, 1 = red, -1 = neutral/unknown
    #[serde(
        default = "default_minion_kind",
        skip_serializing_if = "is_default_minion_kind"
    )]
    pub kind: String, // "minion" (omitted on wire) | "boss" | "merc" | "summon"
}

#[derive(Debug, Clone, Serialize)]
pub struct Interval {
    pub from: f64,
    pub to: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Death {
    pub t: f64,
    pub x: f64,
    pub y: f64,
    pub victim_player_id: i64,
    pub killer_player_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assist_player_ids: Vec<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Structure {
    pub team: i64,
    pub kind: String,
    pub x: f64,
    pub y: f64,
    pub destroyed_at: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedEvent {
    pub t: f64,
    pub kind: String, // "takedown" | "structure" | "camp" | "objective"
    pub team: Option<i64>,
    pub victim_player_id: Option<i64>,
    pub killer_player_id: Option<i64>,
    pub structure_kind: Option<String>, // reuses the Structure.kind enum
}

// US-21..24: STRUCTURED map objective (no human text here — mirror of the
// FeedEvent decision: the crate stays reference-data/UI-free, the FRONT composes the displayed text). Routing and
// per-map extraction live in `crate::maps` (US-24); V1 only covers Braxis (zerg waves,
// best-effort — US-21); the other maps return an empty vec (+ a warning for the maps
// "gap" connues, cf. US-7/22/23).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Objective {
    pub t: f64,
    pub kind: String, // ex. "zerg_wave" (Braxis)
    pub team: Option<i64>,
    pub value: Option<i64>, // e.g. number of zerg units in the wave
}

/// Ability target-point vector extracted from `SCmdEvent` (eventid 27) carrying both a
/// non-generic `m_abil` and `m_data.TargetPoint`, normalized to `[0, 1]`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CastTarget {
    pub t: f64,
    pub player_id: i64,
    pub tx: f64,
    pub ty: f64,
    pub heroic: bool,
}

/// Likely Heroic (`R`) cast inferred from distinct non-generic `m_abilLink` values that first
/// appear at/after the player's team reaches level 10 and have a `>= 25s` inter-cast gap.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeroicCast {
    pub t: f64,
    pub player_id: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub abil_link: Option<u32>,
}

/// In-game minimap/world ping from `SPingMessage`, normalized to `[0, 1]` world coordinates.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapPing {
    pub t: f64,
    pub player_id: i64,
    pub team: u8,
    pub x: f64,
    pub y: f64,
    pub kind: String, // "ping" (HotS SPingMessage carries no ping-wheel sub-type)
}

/// In-game team/all chat message from `SChatMessage`, trimmed and capped at 120 chars.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatBubble {
    pub t: f64,
    pub player_id: i64,
    pub team: u8,
    pub text: String,
}
