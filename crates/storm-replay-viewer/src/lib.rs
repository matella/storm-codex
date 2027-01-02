mod extract;
mod maps;
mod model;
pub use model::*;

use storm_replay::Replay;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("replay: {0}")]
    Replay(#[from] storm_replay::Error),
    #[error("missing data: {0}")]
    Missing(&'static str),
}

/// Projects a replay into the viewer model (geometry only, keyed by replay playerId).
pub fn build_model(replay: &Replay) -> Result<ViewerModel, Error> {
    extract::build(replay)
}

/// Projects a replay into both [`ViewerModel`] and the authoritative `playerId → toon_handle`
/// mapping while decoding `replay.tracker.events` and `replay.details` only once.
pub fn build_model_and_toons(replay: &Replay) -> Result<(ViewerModel, Vec<(i64, String)>), Error> {
    extract::build_and_toons(replay)
}

/// Authoritative mapping `playerId (tracker, 1..=10) → toon_handle` — so that the server
/// attaches the Postgres player metadata. Derived from `SStatGameEvent` `"PlayerInit"` with
/// `SPlayerSetupEvent` (`details.players[m_slotId]`, then `working_set_slot_id`) fallback.
/// Reused by Chunk 2.
pub fn player_toons(replay: &Replay) -> Result<Vec<(i64, String)>, Error> {
    extract::player_toons(replay)
}
