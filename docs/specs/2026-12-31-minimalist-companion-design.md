# Minimalist Companion (`/companion`) Design

**Date:** 2026-12-31
**Extends:** [2026-08-27-companion-live-design.md](2026-08-27-companion-live-design.md)

## Goal

Provide a fast, minimalist, stream-friendly `/companion` view inside Storm Codex for players in **Draft** (before the game loads) and during the **Loading Screen** (once `replay.server.battlelobby` appears on disk), plus automatic battlelobby detection in the standalone desktop server so users no longer need a separate watcher binary.

## Scope

### In scope
1. **Standalone `replay.server.battlelobby` watcher** (`storm-codex-watcher::lobby`):
   - Polls active Heroes of the Storm temporary replay directories (`TempWriteReplayP1`) on Windows/macOS/Linux (or `STORM_CODEX_LOBBY_DIR` override for isolated verification).
   - Skips a directory when `replay.details` sits alongside `replay.server.battlelobby` so finished games never reopen a stale lobby.
   - Opens `replay.server.battlelobby` with shared read/write/delete access on Windows (`share_mode(7)`) while HotS holds the file open.
   - Re-reads after a short settle delay to avoid truncated writes, deduplicates identical SHA/byte payloads locally in memory, and posts raw bytes to `POST /api/lobby` via `Uploader::post_lobby`.
   - Started by the standalone orchestrator once the upload token is provisioned (including when no replay folders exist yet) and aborted on shutdown.
2. **Backend scouting & map-pick APIs**:
   - `GET /api/heroes?mine=true&map=<map>` binds the existing `MatchFilter.map` field in `read.rs::list_heroes` so hero win rates filter accurately by map.
   - `enrich::historiques` is exposed as `player_histories` and always runs for resolved players even before operator identity is configured (so `top_heroes` is populated without inventing fake operator zeros).
   - `enrich::stats_operateur` adds `map_heroes` (top 8 comfort heroes for the operator on the detected/selected map).
   - `enrich::build_du_heros` is exposed as `hero_builds` and adds a `history_build` fallback (most recent 7-tier talent picks on that hero, preferring the operator's games).
   - `GET /api/lobby/scout?q=<query>`: lightweight draft lookup returning up to 6 matching players with their `games_with`, `wins_with`, `games_against`, `wins_against`, `last_seen`, and `top_heroes`.
   - `GET /api/lobby/hero-build/{hero}`: returns the same `{default, alternates, history_build}` payload as `state.build` for draft-time talent cheat sheets without mutating lobby state.
3. **Minimalist `/companion` page** (`web-rs/core/src/companion.rs`, `web-rs/app/src/pages/companion.rs`):
   - **Loading-screen / active lobby mode**: compact 5v5 Allies vs Enemies layout showing BattleTag, `W–L` record (`with` / `against`), `⚠` Nemesis indicator (`is_grudge`), top 3 comfort heroes, map selector/pill, hero selector (which updates `POST /api/lobby/hero`), status badge, **Clear** (`DELETE /api/lobby`), and quick links to `/live` and `/match/{id}` once linked.
   - **Draft mode (no active lobby)**: map pill bar (`CAST_MAPS`), **"Good heroes for you on [Map]"** ranked comfort picks (from `GET /api/heroes?mine=true&map=`), hero selector with 7-tier talent cheat sheet (pinned default build, alternates, or archive `history_build` fallback with 1-click **Pin default build** via `POST /api/builds`), and **Quick Draft Player Scout** (`GET /api/lobby/scout?q=`).
   - **Live updates**: `LiveBus` handles `lobby.detected` (shows toast `live.toast_lobby`, increments `lobby_changed`) and `lobby.updated` (silent refresh).
   - **Navigation**: `TABS` includes `/companion` and `NAV` places it between `/` (Home) and `/live` (Live).

### Non-goals
- No separate OS window, always-on-top overlay chrome, or global hotkey capture in this iteration.
- No automatic screen scraping / OCR of Blizzard draft screens (hero & enemy names during draft remain a 1-click/type flow).
- No changes to applied SQL migrations (`0001`..`0026`).
- No breaking changes to existing `/api/lobby` response fields (all additions are strictly additive).

## Data & Contract Details

- `GET /api/lobby/scout?q=<query>`: open read (same as other `GET /api/lobby*` routes). Blank/short queries return `{"players": []}`. Returns up to 6 entries matching name/tag via existing player search semantics, enriched with `player_histories`.
- `GET /api/lobby/hero-build/{hero}`: open read. Returns `{"default": ..., "alternates": [...], "history_build": ...}`.
- `POST /api/lobby` (`Uploader::post_lobby`): bearer-authenticated raw binary body (`application/octet-stream`), `MAX_LOBBY_BYTES = 8 MiB`.
- `STORM_CODEX_LOBBY_DIR`: optional env var read by `storm-codex-watcher::lobby::default_temp_replay_dirs()` to point polling at a single directory (used for verification and custom HotS temp paths).
- All user-visible strings live in `web-rs/i18n/en.json` and the 11 other locale catalogs under `nav.companion`, `live.toast_lobby`, and `companion.*`.

## Error Handling & Edge Cases

- Missing or unreadable `TempWriteReplayP1` directory: silently skipped until next poll interval.
- Finished game where `replay.server.battlelobby` remains on disk: ignored whenever `replay.details` exists in the same directory.
- Empty or truncated `replay.server.battlelobby` during Blizzard's multi-pass write: settle delay (350 ms) and server-side transient `parse_failed` guard prevent flickering.
- Operator identity unset: draft `map_heroes` / `mine=true` gracefully show empty state with a hint; `top_heroes` on known players still works.
- No pinned build for a hero: falls back to `history_build` with a 1-click **Pin default build** action that writes `POST /api/builds` with `is_default: true`.
