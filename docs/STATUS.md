# STATUS — read first, update last

## Talent Icons, 7-Column Builder & HotS Build Codes (`ASSET_LAYOUT = 2`, 2027-01-02)

Added optional talent icon extraction and serving, enriched talent/hero dimension metadata, HotS `[T...,Hero]` clipboard build codes, a shared left-to-right 7-column `TalentTreePanel` (safe `web_sys` DOM builders, zero `inner_html`), and a dedicated `/talents` Talent Builder page with Saved Builds CRUD — with **zero DB migrations** and **zero lockfile/cap changes**.

### What Shipped

- **Backend refdata & optional talent icons (`crates/storm-codex-server/src/refdata/{load,mod,standalone}.rs`)**:
  - Bumped `ASSET_LAYOUT = 2` (`app_settings` key `refdata_asset_layout`, plus `Active.asset_layout`) so existing installs pull newly added optional assets once.
  - Added `ImageCopy::optional`: `heroes/*` and `battlegrounds/*` remain required; `talents/<file>.png` (from `abilitytalents/*.png` in `HeroesOfTheStormPatchNotes` via `assets.json`) is copied and SHA-256 verified when present without failing trimmed bundles or fixtures that omit it.
  - Added `GET /images/talents/{name}` (same validation and cache handling as hero/map images).
- **Enriched API metadata (`crates/storm-codex-server/src/{read,analytics}.rs`)**:
  - `/api/dim/heroes` adds `hyperlinkId` (`COALESCE(e.data->>'hyperlinkId', e.data->>'key', e.name)`).
  - `/api/dim/talents` adds `sort`, `abilityType`, and `isQuest`.
  - `analytics::aggregate_talents` seeds 0-pick hero talents from `dim_talents`, adds `sort`, `ability_type`, `description`, and `is_quest` to `TalentStatRow`, and orders each tier by `sort` (fallback `99`), then picks, win rate, and `tree_id`.
- **Core codec & routing (`web-rs/core/src/{herodetail,heroes,route}.rs`)**:
  - Added `Dim::hyperlink_id`, `DimTalent::{hero, icon, sort, ability_type, is_quest}`, `TalentStat::{sort, ability_type, description, is_quest}`, `SavedBuild`, `TALENT_TIER_LEVELS = [1, 4, 7, 10, 13, 16, 20]`, `talent_icon_src` (rejecting traversal/non-`.png`), `selection_from_picks`, `encode_hots_build`, `encode_picks_hots_build`, `decode_hots_build`, and `default_or_top_build`.
  - Added `/talents` (`nav.talents`) to `TABS`, `NAV`, and `page_title`.
- **Frontend UI & WASM trim (`web-rs/app/src/{talents_ui.rs,pages/talents.rs,pages/hero.rs,pages/companion.rs,pages/match_detail.rs,replay.rs,main.rs,pages/mod.rs}`, `web-rs/app/ds.css`)**:
  - Shared `talents_ui.rs`: talent icon squares with `#1..#5` corner slot numbers (ordered by `sort`) and a capture-phase `error` fallback glyph when optional icon files are absent; horizontal `render_build_row` strips (`hero.rs`, `companion.rs`, `match_detail.rs`); `copy_code_btn` (`companion.rs`); and `TalentTreePanel` (left-to-right 7-column `Lv 1 | 4 | 7 | 10 | 13 | 16 | 20` tree, `All talents` | `Selected only` toggle, presets `Default` / `Most picked` / `Highest WR` / `Clear`, quest badge, hover/click description inspector, HotS `[T...,Hero]` Copy Default Build / Copy Build / Import `[T...]` / share link `?hero=&code=`).
  - Dedicated `/talents` page (`pages/talents.rs`): 91-hero rail with `/` search focus, `AggFilterBar`, and Saved Builds CRUD (`GET`/`POST /api/builds`, `PUT`/`DELETE /api/builds/{id}` — Load, Copy build, Make default, Delete).
  - WASM size diet (`#214`, `tal-wasm-trim`): replaced `serde_json::json!` bodies with `#[derive(Serialize)]` structs, switched reactive form/strip regions to shared `#[inline(never)]` `web_sys` DOM/SVG helpers and delegated handlers (`talents_ui.rs`, `pages/talents.rs`, `pages/hero.rs`, `pages/companion.rs`, `pages/match_detail.rs`, `replay.rs`) — shaving **9,242 B br** (`1,356,467 -> 1,347,225 B br`) with zero `inner_html`.
  - Added **29** `talents.*` keys across all 12 `web-rs/i18n/*.json` catalogs (**`2,134/2,134 (100%)`** across all 10 best-effort locales).
- **Compressed WASM sizes** (top-level `web-rs/dist/`, verified by `tal-wasm-trim` `#214`):
  - `web-rs/dist/app`: **`1,347,233 B br`** (cap `1,350,000 B br`, margin **`+2,767 B`**, `wasmValid=true`; post-CSS fix for `.ds-build` / `.ds-brow` overflow at `1280px`)
  - `web-rs/dist/overlay`: **`215,454 B gz`** (cap `300,000 B gz`, margin **`+84,546 B`**, `wasmValid=true`, `storm-web-overlay-b8494f5339379ddd_bg.wasm`)
  - `web-rs/dist/sources`: **`251,670 B gz`** (cap `300,000 B gz`, margin **`+48,330 B`**, `wasmValid=true`, `storm-web-sources-8ae4560b368b1614_bg.wasm`)
- **Release status**: `desktop-v0.4.2` (`db164f221e92c998c5fc9e4ee5a88a07cebd9307`) GitHub Actions run `53229395208` — **`success`** (`build-web` `6m0s`, `build-macos` `22m9s`, `build-windows` `12m41s`, `publish` `32s`).

### Verification Matrix

| Gate | Command / Scope | Status / Result |
|---|---|---|
| Root fmt | `cargo +1.99.1 fmt --all -- --check` | **passed** (exit `0`) |
| Desktop fmt | `cargo +1.99.1 fmt --manifest-path desktop/Cargo.toml --all -- --check` | **passed** (exit `0`) |
| Web fmt | `cargo +stable fmt --manifest-path web-rs/Cargo.toml --all -- --check` | **passed** (exit `0`) |
| Root clippy | `cargo +1.99.1 clippy --locked --workspace --all-targets -- -D warnings` | **passed** (exit `0`) |
| Desktop clippy | `cargo +1.99.1 clippy --locked --manifest-path desktop/Cargo.toml --all-targets -- -D warnings` | **passed** (exit `0`) |
| Web clippy (wasm32) | `cargo +stable clippy --locked --manifest-path web-rs/Cargo.toml --target wasm32-unknown-unknown --workspace -- -D warnings` | **passed** (exit `0`) |
| Prose baseline | `python scripts/prose-baseline-check.py` | **passed** (unlisted `[]`, lost `[]`, exit `0`) |
| Prose i18n lint | `python scripts/prose-scan.py --mode lint web-rs/core/src web-rs/app/src web-rs/overlay/src web-rs/sources/src --manifest web-rs/i18n/manifest.json --allowlist web-rs/i18n-allowlist.txt` | **passed** (`2134/2134 (100%)` across all 10 locales, `i18n lint: ok`, exit `0`) |
| Release build & precompress | `trunk build --release`, `node scripts/precompress-web.mjs web-rs/dist`, `node --test scripts/test-precompress-web.mjs` | **passed** (`app` `1,347,233 B br`, `overlay` `215,454 B gz`, `sources` `251,670 B gz`, precompress `1/1`, all `wasmValid=true`) |
| `desktop-v0.4.2` CI | `gh run view 53229395208` | **passed** (`conclusion: success`, `headSha: db164f2`) |

## Replay 2D Pro Expansion (`VIEWER_VERSION = 8`, 2027-01-02)

Expanded the 2D replay viewer end-to-end across telemetry extraction (`crates/storm-replay-viewer`), pure WASM/native engine (`web-rs/core`), crisp Canvas 2D renderer & broadcast UI (`web-rs/app`), and all 12 locale catalogs, with **zero DB migrations** and **zero changes to `Cargo.lock` files**.

### What Shipped (`#197`, `#198`, `#202`)

- **Backend telemetry (`crates/storm-replay-viewer/{src/model.rs,src/extract.rs,tests/extract.rs,tests/data/silver-city-aram.golden.json}`)**:
  - Bumped `VIEWER_VERSION = 8` (cache filename automatically rotates to `{match_id}-replay2d-v8-split2.json`; `storm-codex-server/src/replay2d.rs` unchanged).
  - Strictly additive `#[serde(default, skip_serializing_if = ...)]` fields (`camelCase`):
    - `minions[].kind`: `"minion"` (omitted on wire when default/empty) | `"boss"` | `"merc"` | `"summon"`.
    - `deaths[].assistPlayerIds`: sorted/deduped `1..=10` (excluding victim & killer), correlated within `±32` loops (`DEATH_CORRELATE_MAX_LOOPS = 32`); omitted when empty.
    - `castTargets`: `{t, playerId, tx, ty, heroic}` normalized `[0, 1]`, deduped `0.3s` (`CAST_DEDUP_SEC = 0.3`), capped at `4000` (`MAX_CAST_TARGETS`), omitted when empty.
    - `heroicCasts`: `{t, playerId, abilLink?}` (`abilLink` omitted when `None`; inferred post-Lv 10 `-1.0s`, `1..=12` casts, `>= 25.0s` min gap); omitted when empty.
    - `pings`: `{t, playerId, team, x, y, kind: "ping"}` from `SPingMessage`, normalized `[0, 1]`, capped at `500` (`MAX_PINGS`), omitted when empty.
    - `chat`: `{t, playerId, team, text}` from in-game `SChatMessage`, trimmed/non-empty, capped at `120` chars (`MAX_CHAT_CHARS`) and `500` messages (`MAX_CHAT`), omitted when empty.
- **Core engine & i18n (`web-rs/core/src/{lib.rs,replay2d.rs,replay2d_ext.rs}`, all 12 `web-rs/i18n/*.json`)**:
  - `storm_web_core::replay2d` re-exports `replay2d_ext`: `DEFAULT_MAP_SIZE = [220.0, 160.0]`, `Camera` (`1×–12×` zoom, clamp, pan, log-space ease, `screen_to_map`/`map_to_screen`), `FightWindow` / `detect_fights` / `director_target`, `effective_speed` (auto slow-mo), `hero_velocity` / `hero_trail` (life-clipped) / `move_clicks_near` / `respawn_remaining` / `team_levels_at` / `alive_counts_at` / `spacing_analysis` / `xp_timeline_points`, `WorldStroke` (`Pen`/`Arrow`/`Circle`), and `cast_targets_near`/`heroic_casts_near`/`pings_near`/`chat_near`/`tile_distance`/`tiles_to_norm_radius`.
  - Added **54 new `replay.*` keys** across all 12 locales (**`2,105/2,105 = 100%`** across all 10 best-effort catalogs + `fr` + `en`).
- **Renderer & Pro UI (`web-rs/app/src/{replay_draw.rs,replay.rs,main.rs}`, `web-rs/app/ds.css`)**:
  - Crisp `1×–12×` rendering: 2-layer offscreen cache (`bg_layer` + `struct_layer`) at `zoom <= 1.01`, direct GPU-cropped sub-rect from native minimap `HtmlImageElement` + screen-space crisp vectors at `zoom > 1.01`.
  - Broadcast HUD bar (top canvas, baked into WebM exports), interactive corner Minimap PiP (`zoom > 1.15`), Theater mode (`T`/`Esc`), Camera modes (`Free`/`Director`/`Follow`), `1×`/`2×`/`4×`/`8×`/`12×` presets, `44px` interactive Pro Timeline canvas, Fights Strip with 1-click `Export fight`, `A↔B` loop (`L`), speed (`0.25×`–`8×`) + Auto slow-mo, overlays (Trails `Off`/`5s`/`30s`, `8.5`-tile aggro Range rings, Spacing, half-res offscreen Fog-of-War, live Distance/Range Ruler, Map pings, Chat bubbles, Cast vectors), world-anchored Telestrator (`Pen`/`Arrow`/`Circle`, `Undo`/`Clear`), guarded keyboard shortcuts (`Space`, `←`/`→`/`,`/`.`, `R`, `T`, `Esc`, `L`, `+`/`-`, `1`/`2`/`4`/`8`), WebM export (`MediaRecorder`), and zero duplicate API fetches.
- **Compressed WASM sizes** (top-level `web-rs/dist/`, precompress siblings excluded):
  - `web-rs/dist/app`: **`1,339,026 B br`** (cap `1,350,000 B br`, margin `10,974 B`) — OK
  - `web-rs/dist/overlay`: **`215,424 B gz`** (cap `300,000 B gz`, margin `84,576 B`) — OK
  - `web-rs/dist/sources`: **`251,629 B gz`** (cap `300,000 B gz`, margin `48,371 B`) — OK
- **Release status**: `desktop-v0.4.1` GitHub Actions run `53199876268` — **`success`** (`build-macos`, `build-web`, `build-windows`, `publish` all `success`).

### Full Repo Verification Matrix (Wave 3)

| Gate | Command / Scope | Status / Result |
|---|---|---|
| Root fmt | `cargo +1.99.1 fmt --all -- --check` | **passed** (exit `0`) |
| Desktop fmt | `cargo +1.99.1 fmt --manifest-path desktop/Cargo.toml --all -- --check` | **passed** (exit `0`) |
| Web fmt | `cargo +stable fmt --manifest-path web-rs/Cargo.toml --all -- --check` | **passed** (exit `0`) |
| Root clippy | `cargo +1.99.1 clippy --locked --workspace --all-targets -- -D warnings` | **passed** (exit `0`) |
| Desktop clippy | `cargo +1.99.1 clippy --locked --manifest-path desktop/Cargo.toml --all-targets -- -D warnings` | **passed** (exit `0`) |
| Web clippy (native) | `cargo +stable clippy --locked --manifest-path web-rs/Cargo.toml --all-targets -- -D warnings` | **passed** (exit `0`) |
| Web clippy (wasm32) | `cargo +stable clippy --locked --manifest-path web-rs/Cargo.toml --target wasm32-unknown-unknown --workspace -- -D warnings` | **passed** (exit `0`) |
| Root tests (excl. server) | `cargo +1.99.1 test --locked --workspace --exclude storm-codex-server --quiet` | **passed** (`158` passed, `0` failed, `8` ignored; exit `0`) |
| Desktop tests | `cargo +1.99.1 test --locked --manifest-path desktop/Cargo.toml --quiet -- --test-threads=1` | **passed** (`88` passed, `0` failed, `1` ignored; exit `0`) |
| Web core tests | `cargo +stable test --locked --manifest-path web-rs/Cargo.toml -p storm-web-core --quiet` | **passed** (`334` unit + `3` integration passed, `0` failed; exit `0`) |
| Server PG17 tests | `cargo +1.99.1 test --locked -p storm-codex-server --quiet -- --test-threads=1` (temp PG17 `-E UTF8 --locale=C`, `DEVNULL` stdio) | **passed** (`583` passed, `0` failed, `3` ignored, `102.69s`; `PG17_TMP_REMOVED=True`, exit `0`) |
| Python unit tests | `python -m unittest discover -s scripts -p "test_*.py"` | **passed** (`124/124` OK, `7.993s`, exit `0`) |
| Prose baseline | `python scripts/prose-baseline-check.py` | **passed** (unlisted `[]`, lost `[]`, exit `0`) |
| Prose i18n lint | `python scripts/prose-scan.py --mode lint web-rs/core/src web-rs/app/src web-rs/overlay/src web-rs/sources/src --manifest web-rs/i18n/manifest.json --allowlist web-rs/i18n-allowlist.txt` | **passed** (`2105/2105 (100%)` across all 10 locales, `i18n lint: ok`, exit `0`) |
| Precompress JS test | `node --test scripts/test-precompress-web.mjs` | **passed** (`1/1`, `228.88ms`, exit `0`) |
| Bundle size budgets | Node `zlib` q11 br / lvl9 gz matching `scripts/check-web-rs-size.sh` (excluding `.br`/`.gz` sidecars) | **passed** (`app` `1,339,026 B br`, `overlay` `215,424 B gz`, `sources` `251,629 B gz`) |
| Live Chrome E2E (`#206`) | Headless Chrome `1280×800`, Silver City ARAM + Dragon Shire | **passed** (`0` console/page/HTTP/network/WASM errors, `0` dup API calls, **`60.1 FPS`** at both `1×` [`16.63 ms` avg] and `8×`+overlays [`16.64 ms` avg]) |
| `cargo audit` | RustSec advisory scan | **not run** (`cargo-audit` not installed locally) |
| `tools/parity-harness` | Node reference harness | **blocked** on Windows (`heroprotocol-rs@3.0.10` is Linux-x64 only / `EBADPLATFORM`) |

### Observer-Shifted Player-Slot Fix

- **Fixed `storm-replay-viewer` player-slot mapping for custom games with observers** (`crates/storm-replay-viewer/src/{extract.rs,lib.rs}`): in replays with observer slots (such as `2026-05-03 19.39.21 Dragon Shire.StormReplay`), `details.players[*].working_set_slot_id` skips the observer slot while `SPlayerSetupEvent.m_slotId` stays a dense 0-based index into `details.players`. Switched `resolve_players` (shared by `build_and_toons` and `player_toons`) to use authoritative `SStatGameEvent` `"PlayerInit"` (`PlayerID`, `Team`, `ToonHandle`) as primary with `details.players[m_slotId]` (then `working_set_slot_id`) as fallback.
- **Verified**: `storm-replay-viewer` (`10` unit + `16` integration/golden passed, `silver-city-aram.golden.json` unchanged), `storm-codex-server` `replay2d` (`9/9` passed), and live upload of `2026-05-03 19.39.21 Dragon Shire.StormReplay` (`10/10` players incl. `pid=5` Muradin / `pid=6` Mal'Ganis / `pid=10` Arthas, `deaths=51`, `missingPlayers=0`, `sameTeamKills=0`, `sameTeamAssists=0`).

## 3-Hour Deep Optimization Marathon & 2,000-Match Benchmark (2027-01-01)

Waves 2–5E optimized replay decoding/stats/2D viewing, Postgres schema & covering indexes (migrations `0029`/`0030`), server batching & response caching, build-time WASM diet & precompression, frontend duplicate-fetch elimination & 2-layer offscreen Replay 2D canvas, and desktop cold-start supervision. Ground truth: `bench-3h-baseline.json` (`#120`) vs `bench-3h-final-v2.json` (`#163`, uncontended post-Wave-5E run, `2,000` matches / `20,000` `match_players` / `40,000` deaths / `10,000` chat messages [`1,589` `gg` hits] / `60` `ranked_results`).

### Executive Highlights (`#120` → `#163`)

- **Static WASM cold fetch**: `br` **`77.26 ms → 1.42 ms` (`−98.2%`, wire `1,701,296 → 1,256,841 B`, `−26.1%`)**; `gzip` **`63.31 ms → 2.43 ms` (`−96.2%`)**; `/favicon.ico` `404 → 204` (`public, max-age=86400`).
- **Bundle sizes**: `app` **`1,345,399 → 1,290,589 B br` (`−4.1%`, `59,411 B` under `1,350,000` cap)**; `overlay` **`248,482 → 215,420 B gz` (`−13.3%`, `84,580 B` under `300,000` cap)**; `sources` **`297,512 → 251,566 B gz` (`−15.4%`, `48,434 B` under `300,000` cap)**.
- **Chrome 10-route mount storm**: **`35 → 0` wasted duplicate `GET /api/*` calls** (`0` HTTP / `0` console errors; `/maps` fires strictly `1` `/deaths` fetch).
- **Replay parse & 2D viewer** (`--release`, single-core): isolated `storm-stats` **`84.56 → 44.54 ms/replay` (`−47.3%`, 114/114 corpus byte-for-byte parity)**, isolated `storm-replay-viewer` **`75.20 → 41.36 ms` (`−45.0%`)**; end-to-end HTTP upload+parse+project (`PARSE_CONCURRENCY=1`) **`128.90 → 91.13 ms/replay` (`−29.3%`)**; `replay2d` cold decode **`102.62/84.63 → 64.09/48.02 ms` (`−37.5%`/`−43.3%`)**; Chrome Replay 2D locked at **60 FPS (`16.67 ms` avg rAF)**.
- **2,000-match API & SQL**: `/api/records` **`488.82 / 14.55 → 188.80 / 1.21 ms` (`−61.4%` cold / `−91.7%` warm)**; `/api/draft-meta` **`52.45 → 16.57 ms` (`−68.4%`)**; `/api/synergies` **`59.39 → 28.11 ms` (`−52.7%`, 3 queries → 1)**; `/api/heroes` **`17.63 → 6.31 ms` (`−64.2%`)**; `/api/chat?q=gg` warm **`4.73 → 0.91 ms` (`−80.8%`)**; `/api/players/{toon}` warm **`4.52 → 0.91 ms` (`−79.9%`)**; **all 22 endpoints warm p50 `0.88–1.62 ms`**.
- **Desktop cold start & autostart**: `desktop/src/supervise.rs` `HEALTH_CONNECT_TIMEOUT = 100 ms` + `POLL_INTERVAL = 50 ms` cuts simulated bind-at-`70 ms` wait **`506.3 → 133.9 ms` (`3.8×`)**; `--minimized` autostart skips hidden splash WebView2.

### 1. Sizes & Precompression (`#120` → `#163`, top-level `web-rs/dist/`)

| Artifact | Raw B (Before → After, Δ) | `br11` B (Before → After, Δ) | `gz9` B (Before → After, Δ) | Cap / Sidecars |
|---|---:|---:|---:|---:|
| `target/release/storm-codex-server.exe` | `22,030,848 → 22,108,160` (`+0.4%`) | — | — | `strip = "symbols"` (MSVC omits exe symbols) |
| `app` (top-level) | `5,092,242 → 4,625,123` (`−9.2%`) | **`1,345,399 → 1,290,589`** (`−4.1%`) | `1,877,132 → 1,784,844` (`−4.9%`) | `1,350,000 br` (`59,411 B` margin) / 20 |
| `app` `*_bg.wasm` | `4,855,825 → 4,455,474` (`−8.2%`) | `1,305,522 → 1,256,841` (`−3.7%`) | `1,830,491 → 1,746,251` (`−4.6%`) | `.br`/`.gz` verified |
| `overlay` (top-level) | `639,899 → 528,579` (`−17.4%`) | `198,029 → 171,911` (`−13.2%`) | **`248,482 → 215,420`** (`−13.3%`) | `300,000 gz` (`84,580 B` margin) / 10 |
| `sources` (top-level) | `751,198 → 605,915` (`−19.3%`) | `235,678 → 199,900` (`−15.2%`) | **`297,512 → 251,566`** (`−15.4%`) | `300,000 gz` (`48,434 B` margin) / 8 |

### 2. Static WASM Fetch & `/favicon.ico` (`#120` → `#163`)

| Asset / Encoding | Wire Bytes (Before → After) | Cold Total / TTFB (After) | Warm p50 Total / TTFB (After) | p50 Total (Before → After, Δ) |
|---|---:|---:|---:|---:|
| `br` | `1,701,296 → 1,256,841` (`−26.1%`) | `5.81 / 4.24 ms` | `1.40 / 0.36 ms` | `77.26 → 1.42 ms` (`−98.2%`) |
| `gzip` | `1,854,908 → 1,746,251` (`−5.9%`) | `2.43 / 1.14 ms` | `2.23 / 0.44 ms` | `63.31 → 2.43 ms` (`−96.2%`) |
| `identity` | `4,855,825 → 4,455,474` (`−8.2%`) | `14.84 / 0.53 ms` | `4.79 / 0.38 ms` | `6.17 → 4.91 ms` (`−20.4%`) |
| `/favicon.ico` | `0 B` | `204` (`public, max-age=86400`), `0.79 / 0.74 ms` | — | eliminates Chrome 404 |

### 3. Replay Parse, `replay2d` Decode & Chrome 100-Frame Replay 2D Bench

| Metric | Before | After | Delta / Notes |
|---|---:|---:|---|
| Isolated `storm-stats` parse (5 committed, 1-core med-7) | `84.56 ms` | **`44.54 ms`** | **`−47.3%`** (`#126`/`#150`; 114/114 corpus parity) |
| Isolated `storm-replay-viewer` (5 committed, 1-core med-7) | `75.20 ms` | **`41.36 ms`** | **`−45.0%`** (`#126`; 2-pass + `build_model_and_toons`) |
| HTTP upload+parse+project (4 unique, `PARSE_CONCURRENCY=1`) | `515.59 ms` (`128.90/r`) | **`364.51 ms` (`91.13/r`)** | **`−29.3%`** (dup 5th SHA `409` in `2.41 ms`) |
| `replay2d` m1 `silver-city-aram` (534 KB) cold / warm | `102.62 / 9.52 ms` | **`64.09 / 7.71 ms`** | **`−37.5%`** cold / `−19.0%` warm |
| `replay2d` m2 `2024-10-07 Industrial` (519 KB) cold / warm | `84.63 / 8.90 ms` | **`48.02 / 6.43 ms`** | **`−43.3%`** cold / `−27.8%` warm |
| Chrome Replay 2D (`m1`, `560×298`, 100 rAF frames, `#163`) | — | **`16.67 ms` avg rAF** | p50 `16.7` / p95 `16.7` / max `16.8 ms` (**60 FPS locked**); sync draw+readback avg `3.81 ms` (p95 `6.0 ms`); load-to-canvas `294.91 ms`; `nonBlank=true`, `animated=true`, `0` HTTP/console errors |

### 4. 2,000-Match Stress Corpus: Startup, RAM, DB & All 22 API Endpoints (`#120` → `#163`)

- **Startup (`200 /api/health`)**: cold `108.95 → 109.26 ms`, median `77.12 → 62.17 ms`.
- **Migrations & DB size**: `0029` backfill+VA `1,815.78 ms`; `0030` DDL+VA `289.49 + 250.38 = 539.87 ms` (`1,600` draft rows; `2.75 MiB` total `0030` indexes); DB size Baseline `48.86 MiB` → After `VACUUM ANALYZE` `85.51 MiB` → After `VACUUM FULL` (`703.98 ms`) + `VACUUM ANALYZE` **`54.90 MiB`** (`matches` `6.72 MiB` / `match_players` `36.74 MiB`; `match_players` indexes `11.75 → 7.13 MiB`).
- **RAM (WS / Priv)**: Idle srv `14.43/3.45 → 14.41/3.46 MB`, PG17 `111.36/28.80 → 111.26/28.65 MB`; Post-`/api/records` srv `21.45/10.58 → 21.35/10.80 MB`, PG17 `145.19/29.78 → 191.56/41.62 MB`; Post-sweep srv `24.86/13.42 → 25.27/13.90 MB`, PG17 `178.54/35.49 → 258.81/46.82 MB`.

| Endpoint | Cold ms (B → v2, Δ) | Warm p50 ms (B → v2, Δ) | Bytes |
|---|---:|---:|---:|
| `/api/records` | `488.82 → 188.80` (`−61.4%`) | `14.55 → 1.21` (`−91.7%`) | `11,310` |
| `/api/synergies` | `59.39 → 28.11` (`−52.7%`) | `1.14 → 1.09` (`−4.4%`) | `9,883` |
| `/api/draft-meta` | `52.45 → 16.57` (`−68.4%`) | `1.09 → 1.03` (`−5.5%`) | `6,214` |
| `/api/compositions` | `25.55 → 18.17` (`−28.9%`) | `0.89 → 1.03` (`+15.7%`) | `783` |
| `/api/players/2-Hero-1-100001/deep` | `24.33 → 23.37` (`−3.9%`) | `0.86 → 0.89` (`+3.5%`) | `6,541` |
| `/api/heroes` | `17.63 → 6.31` (`−64.2%`) | `1.02 → 1.01` (`−1.0%`) | `1,247` |
| `/api/matches/2000` | `17.06 → 28.55` (`+67.4%`) | `2.39 → 1.25` (`−47.7%`) | `16,963` |
| `/api/matches?limit=50` | `13.78 → 8.76` (`−36.4%`) | `4.37 → 1.61` (`−63.2%`) | `97,324` |
| `/api/maps` | `10.94 → 5.92` (`−45.9%`) | `1.09 → 0.95` (`−12.8%`) | `994` |
| `/api/maps/Cursed%20Hollow/deaths` | `10.48 → 9.09` (`−13.3%`) | `1.81 → 1.41` (`−22.1%`) | `44,188` |
| `/api/matches/1999` | `10.38 → 15.02` (`+44.7%`) | `2.47 → 1.02` (`−58.7%`) | `17,210` |
| `/api/hero/Valla/matchups` | `10.21 → 8.63` (`−15.5%`) | `1.14 → 1.01` (`−11.4%`) | `5,246` |
| `/api/trends` | `10.11 → 8.86` (`−12.4%`) | `0.86 → 0.95` (`+10.5%`) | `861` |
| `/api/hero/Valla` | `9.68 → 12.50` (`+29.1%`) | `1.00 → 0.94` (`−6.0%`) | `1,485` |
| `/api/players/2-Hero-1-100001` | `9.68 → 10.19` (`+5.3%`) | `4.52 → 0.91` (`−79.9%`) | `4,771` |
| `/api/chat?q=gg` | `8.00 → 9.52` (`+19.0%`) | `4.73 → 0.91` (`−80.8%`) | `16,301` |
| `/api/party-stats` | `7.44 → 4.72` (`−36.6%`) | `1.06 → 0.88` (`−17.0%`) | `307` |
| `/api/players/2-Hero-1-100001/talents` | `6.59 → 7.14` (`+8.3%`) | `0.98 → 0.88` (`−10.2%`) | `14,342` |
| `/api/hero/Valla/talents` | `6.56 → 6.36` (`−3.0%`) | `0.95 → 0.98` (`+3.2%`) | `2,674` |
| `/api/matches.csv?limit=5000` | `5.08 → 5.33` (`+4.9%`) | `4.91 → 1.62` (`−67.0%`) | `127,394` |
| `/api/rank/history` | `3.91 → 2.37` (`−39.4%`) | `1.13 → 1.05` (`−7.1%`) | `14,023` |
| `/api/dim/heroes` | `1.63 → 1.48` (`−9.2%`) | `0.93 → 0.91` (`−2.2%`) | `3,337` |

### 5. `EXPLAIN (ANALYZE, BUFFERS)` Steady-State (`work_mem=4MB`, `#120` → `#163`)

*Always run **`VACUUM ANALYZE`** (never bare `ANALYZE`) after `VACUUM FULL` so PostgreSQL keeps visibility-map all-visible bits set for `0030` Index-Only Scans.*

| Query | Baseline (ms / buf) | v2 `VACUUM ANALYZE` (ms / buf) | v2 post-`VACUUM FULL` + `VA` (ms / buf) | Active Index / Notes |
|---|---:|---:|---:|---|
| `insights_load_prows_all2000` | `88.46 ms / 6,674` (`temp w=1972`) | `30.61 ms / 5,138` (`temp=0`) | `34.85 ms / 5,114` (`temp=0`) | `match_players_match_idx`; `batch100` `1.46 ms / 263` |
| `insights_load_grows_all2000` | `39.99 ms / 18,065` | `21.40 ms / 6,123` | `21.78 ms / 6,123` | single detoast; `batch100` `1.32 ms / 331` |
| `draft_meta` | `19.37 ms / 6,065` | `6.26 ms / 309` | **`6.59 ms / 309`** | `cover_analytics` IOS (`0` `seq:match_players`) |
| `synergies` | *(3 queries)* | `25.69 ms / 240` | **`28.40 ms / 240`** | `cover_analytics` + `mode_played_at` IOS |
| `compositions` | `26.84 ms / 3,394` | `20.83 ms / 327` | **`18.31 ms / 327`** | `cover_analytics` IOS |
| `player_deep` | `28.95 ms / 7,900` | `22.55 ms / 1,729` | **`21.23 ms / 1,627`** | `cover_analytics` + `toon_idx` IOS |
| `hero_matchups` | `14.76 ms / 4,517` | `6.61 ms / 428` | **`7.33 ms / 428`** | `cover_analytics` + `matches_pkey` IOS |
| `heroes` | — | `5.54 ms / 98` | **`5.35 ms / 98`** | `hero_win` + `matches_pkey` IOS |
| `party_stats` | — | `5.02 ms / 65` | **`4.80 ms / 65`** | `party_win` + `matches_pkey` IOS |
| `list_matches` | `3.00 ms / 565` | `3.41 ms / 375` | `3.53 ms / 375` | `mode_played_at` + `match_idx` |
| `chat_search` | `3.98 ms / 610` | `3.46 ms / 882` | `3.32 ms / 882` | `cover_analytics` + `mode_played_at` |
| `map_deaths` | `2.89 ms / 1,303` | `2.83 ms / 1,376` | `2.98 ms / 1,376` | `map_played_at` + `match_idx` |
| `get_player` | `5.44 ms / 1,291` | `6.38 ms / 1,509` | `5.96 ms / 1,407` | `match_id_toon_handle_key` |

### 6. Chrome 10-Route Audit (`#120` → `#163`, `0` HTTP / `0` Console Errors)

| Route | Load ms (B → v2) | API Calls (B → v2) | Wasted Dups (B → v2) | JS Heap MB (B → v2) | DOM Nodes |
|---|---:|---:|---:|---:|---:|
| `/` | `273.85 → 115.03` | `12 → 10` | `2 → 0` | `1.42 → 1.39` | `166` |
| `/companion` | `130.79 → 110.29` | `11 → 10` | `1 → 0` | `1.70 → 1.70` | `273` |
| `/heroes` | `218.82 → 217.71` | `16 → 10` | `6 → 0` | `1.76 → 1.76` | `787` |
| `/hero/Valla` | `222.59 → 186.62` | `21 → 12` | `9 → 0` | `1.98 → 1.84` | `806` |
| `/matches` | `239.90 → 203.88` | `11 → 9` | `2 → 0` | `1.77 → 1.83` | `1,423` |
| `/match/1` | `206.26 → 172.32` | `11 → 10` | `1 → 0` | `1.91 → 1.87` | `1,315` |
| `/player/2-Hero-1-100001` | `203.54 → 190.67` | `12 → 11` | `1 → 0` | `1.85 → 1.83` | `1,528` |
| `/maps` | `144.53 → 202.99` | `14 → 9` | `5 → 0` | `2.09 → 2.00` | `1,658` |
| `/trends` | `217.53 → 202.89` | `15 → 9` | `6 → 0` | `1.92 → 1.72` | `468` |
| `/compare?kind=hero&ha=Valla&hb=Jaina` | `216.70 → 189.01` | `12 → 10` | `2 → 0` | `1.53 → 1.39` | `428` |
| **Total** | — | **`135 → 100`** | **`35 → 0`** | — | — |

### Verification Status & Remaining Follow-Ups

- **Step 2 (`opt-live-site`, `#174` — post-Wave-6 surgical polish on `standalone/` & `site/`)**: removed unconditional `candidates.clone()` in `standalone/orchestrator.rs` (rescan only on rare `skipped() > 0`), borrowed `Host` as `&str` in `standalone/api.rs`, added `decoding="async"` to 6 below-the-fold `loading="lazy"` images across `site/index.html` and `site/pages/replay-analyzer.html`. Verified: `fmt`, `clippy -D warnings`, `--release` server rebuild, UTF-8 PG17 `standalone::` **`73/73` passed**, Python **`124/124` passed**, Chrome `site/` **`4/4` passed** (`0` console/page/HTTP errors).
- **Post-Marathon Follow-Ups Fixed (`#179`–`#185` — `chat_fold` + all 5 deferred items)**:
  - **`migrations/0031_chat_fold_uppercase.sql`** (pre-existing desktop `--locale=C` bug): replaced `chat_fold` with 108 unique 1-to-1 lowercase/uppercase pairs (incl. `İ`) + 8 digraph pairs (`ßẞæÆœŒþÞ`) and rebuilt `match_messages.text_fold`. On 2,000 matches / 10,000 rows under `C|C|UTF8`: DDL `135.83 ms` + `VA` `65.25 ms`; `GET /api/chat?q=DÉJÀ` jumped **`1 → 712` hits (`== q=deja`)**.
  - **`storm-replay` `bzip2 0.6.1` (`libbz2-rs-sys 0.2.8`)**: pure Rust, zero C/DLL deps, zero `bzip2-sys`, **100.000% parity** (`5/5` committed + `114/114` corpus `342/342` streams). Isolated single-core parse **`44.54 → 43.30 ms/replay` (−48.8% vs `84.56 ms` baseline)**; HTTP upload (`PARSE_CONCURRENCY=1`, 4 unique) **`364.51 → 325.99 ms` (`81.50 ms/r`, −36.8% vs baseline / −10.6% vs `#163`)**. Direct comparison proved single-threaded BWT/MTF decode of 430 KB low-ratio `game.events` is inherently ~20–22 ms across `libbz2-rs-sys` (`22.26 ms`) and static C `libbz2 1.0.8` (`20.67 ms`).
  - **Streaming `/api/matches.csv`** (`futures-util 0.3.34`, zero duplicate crates): keeps `cached_raw_response` for `limit <= 5000` (`0.87 ms` warm p50) and streams 16 KiB `Bytes` chunks over `Body::from_stream` for `limit > 5000` (**`0.37 ms` cold TTFB / `3.26 ms` total**, identical SHA-256 on 2,001 lines / `127,378 B`).
  - **`storm-codex-watcher/src/lobby.rs`**: racily-clean `(len, mtime)` guard (`2 s` window) skips redundant full `battlelobby` reads during live matches.
  - **`desktop/src/main.rs`**: defers `main` WebView2 creation on `--minimized` autostart until the user clicks the tray icon (IPC capability registered before `shell.port.set(port)`, panic-safe `OpeningMainGuard`, spawned off tray `WM_COMMAND` thread, updater still starts).
  - **`site/battleground.jpg`**: downscaled from `assets/minimaps/dragon-shire.jpg` (`359,595 B`, untouched) to **`56,571 B` (`880×649`, −84.3%)**; `scripts/build-pages.py` updated.
- **Final Post-Follow-Up Verification Matrix (`#183`, `#185` — ALL runnable gates passed)**:
  - **Formatting**: root, `desktop/`, and `web-rs/` `cargo fmt --all -- --check` — **3/3 passed**.
  - **Scripts & i18n**: `python -m unittest discover -s scripts -p "test_*.py"` **`124/124`**, `prose-baseline-check.py` (unlisted `[]`, lost `[]`), `prose-scan.py --mode lint` **`2,051/2,051 (100%)`** across 10/10 locales, `node --test scripts/test-precompress-web.mjs` **`1/1`** — **passed**.
  - **Strict Clippy (`-D warnings`, all targets)**: root, `desktop/`, and `web-rs/` (`wasm32-unknown-unknown`) — **3/3 passed**.
  - **Unit tests (non-PG)**: root workspace **`733/733`** (`11` ignored), `storm-web-core` **`331/331`**, `desktop` **`86/86`** (`1` ignored) — **passed**.
  - **PG17 integration tests (`-E UTF8 --locale=C`, verified `C|C|UTF8`)**: `storm-codex-server` **`176/176`** (`project` 13, `insights::` 44, `analytics::tests` 18, `read::` 15 incl. `csv_stream_tests` 2/2, `upload::resume_tests` 3, `replay2d` 9, `chat_search_spans_matches_and_carries_each_hit_s_context` **`1/1` under `--locale=C`**, `standalone::` 73), `storm-codex-supervisor` **`7/7`**, `desktop` **`1/1`** — **10/10 suites passed**.
  - **Headless Chrome E2E (`#168`, `#183`)**: full `22/22` Wave 6 suite + post-Wave-A smoke (`9/9` app, Replay 2D **60 FPS**, `2/2` OBS, `4/4` `site/` w/ `battleground.jpg` `200` / `56,571 B`, `/favicon.ico` `204`, `0` console/page/HTTP errors, `0` duplicate mount `GET /api/*` fetches).
  - **Bundle caps & hygiene (`#185`)**: `app` `1,290,589 B br` (`59,411 B` margin), `overlay` `215,420 B gz` (`84,580 B` margin), `sources` `251,566 B gz` (`48,434 B` margin), all 3 `WebAssembly.validate() == true`, `0` missing/orphan sidecars; empty diff on `desktop/Cargo.lock`, `web-rs/Cargo.lock`, `scripts/check-web-rs-size.sh`, `assets/minimaps/dragon-shire.jpg`, and migrations `0001..0026`; root `Cargo.lock` diff strictly `+17/-1`; `0` stray non-desktop PIDs or temp dirs.
- **Not run / Blocked**:
  - `cargo audit`: **not run** (`cargo-audit` not installed locally).
  - `tools/parity-harness`: **blocked** on Windows (`heroprotocol-rs@3.0.10` is Linux-x64 only / `EBADPLATFORM`).
- **Post-Release CI & Duplicate-Fetch Cleanup (`#189`, `#192`)**:
  - Updated `zbus` and `zbus_macros` `5.19.2 → 5.19.3` in `desktop/Cargo.lock` (resolving `RUSTSEC-2026-0752`; `desktop` `fmt`/`clippy --locked`/`86/86` unit tests passed).
  - Fixed 3 Rust 1.101 `clippy::unnecessary_sort_by` lints in `web-rs/app/src/pages/{compare,heroes,maps}.rs` (`sort_by_key`).
  - Eliminated OBS `/ticker` & `/queue` double mount fetches (`web-rs/sources/src/{frame,sessions}.rs`: `on_reconnect_or_event` skips initial `"open"` after mount; `operator_settings()` merges `operator_names` + `brief_voice` into 1 `GET /api/settings`) — live Chrome verified `1` `/api/matches?limit=200` and `1` `/api/settings` on both routes.
  - Eliminated Replay 2D tab re-fetches (`web-rs/app/src/{ui,replay}.rs`, `pages/{match_detail,match_insights}.rs`: lifted `base_insights`, reused `match_data` + `use_minimap_anchors()`) — live Chrome verified `0` extra `/api/matches/1`, `/api/matches/1/insights`, or `/api/settings` requests when switching to the Replay 2D tab.

## 2-Hour Improvement Marathon & 500-Match `--release` A/B Benchmark (2027-01-01)

Cycles 1–6 completed across backend, frontend, desktop/supervisor, static SEO site, and live verification (release-build A/B benchmark, hardening, QoL, UX/WCAG/mobile `>= 32px`, OBS overlays, and final Chrome E2E).

### 500-Match `--release` A/B Benchmark (`HEAD 221983b` vs Pass 4 / Cycle 5)

Identical deterministic **500-match / 5,000-player-row / 10,000-death / 30-ranked-result** corpus (`10` maps, `30` heroes, `50` players incl. `matella`, `VACUUM ANALYZE`, clean PG17 restart, `standalone_reference_enabled=false`; sources: `#69`, `#75`, `#95`):

| Metric | Before (`HEAD 221983b`, default PG17) | After Pass 4 (`#75`) | After Cycle 5 (`#95`) | Delta vs Before |
|---|---:|---:|---:|---:|
| Startup `200 /api/health` (cold / 5× p50) | `129.08` / `76.54 ms` (+132 ms eager warm-up) | `128.52` / `77.83 ms` *(lazy)* | `156.97` / `77.09 ms` *(lazy)* | parity p50 |
| **Idle Server** WS / Priv / Threads | `20.43 MB` / `10.01 MB` / `22` | `14.43 MB` / `3.82 MB` / `8` | **`14.41 MB` / `3.44 MB` / `8`** | **`-29.5%` WS / `-65.6%` Priv / `-63.6%` threads** |
| **Idle Combined** (Srv + PG17) WS / Priv | `187.20 MB` / `51.97 MB` | `125.72 MB` / `32.45 MB` | **`125.71 MB` / `32.22 MB`** | **`-32.8%` WS / `-38.0%` Priv** |
| **Post-Records Combined** WS / Priv | `188.63 MB` / `52.77 MB` | `139.69 MB` / `35.85 MB` | **`139.67 MB` / `35.78 MB`** | **`-26.0%` WS / `-32.2%` Priv** |
| **Post-Sweep Combined** WS / Priv | `207.50 MB` / `58.65 MB` *(10 routes)* | `157.12 MB` / `42.01 MB` *(19 routes)* | **`157.74 MB` / `43.29 MB`** *(19 routes)* | **`-24.0%` WS / `-26.2%` Priv** |
| `/api/matches?limit=50` (warm p50) | `3.92 ms` | `4.32 ms` | `4.77 ms` | `+0.85 ms` |
| `/api/hero/Valla` (warm p50) | `1.85 ms` | `1.22 ms` | **`0.98 ms`** *(+avg stats)* | **`-47.0%`** |
| `/api/synergies` (warm p50, 2.8× payload) | `5.03 ms` | *(0.92–1.53 ms band)* | *(0.83–1.45 ms band)* | **`~4×` faster** *(Pass 3: `1.13 ms`)* |
| `/api/players/2-Hero-1-100001` (3→1 SQL) | `3.86 ms` *(1,244 bufs)* | `2.82 ms` | **`3.09 ms`** *(Pass 3: 380 bufs)* | **`-19.9%`** *(`-69.5%` bufs)* |
| `/api/matches/500` *(+XP/vitals/party/scores)* | `1.80 ms` *(no scores)* | `2.99 ms` *(Pass 3: `6.52 ms`)* | **`2.75 ms`** | Pass 3→5 **`-57.8%`** |
| `/api/matches/499` *(baseline reuse)* | n/a | `2.40 ms` | **`2.68 ms`** | cross-match cache hit |
| `/api/players/…/deep` (warm p50) | n/a | `0.97 ms` *(Pass 3: `8.20 ms`)* | **`0.85 ms`** | Pass 3→5 **`-89.6%`** |
| `/api/players/…/talents` (warm p50) | n/a | `0.93 ms` *(Pass 3: `3.23 ms`)* | **`0.84 ms`** | Pass 3→5 **`-74.0%`** |
| `/api/rank/history` (warm p50) | n/a | `1.00 ms` *(Pass 3: `1.69 ms`)* | **`1.00 ms`** | Pass 3→5 **`-40.8%`** |
| `/api/records` (warm p50) | `5.38 ms` | `5.19 ms` *(Pass 3: `4.09 ms`)* | **`5.12 ms`** | `-4.8%` |
| All 15 cached analytics/read routes | n/a | `0.92–1.53 ms` | **`0.83–1.45 ms`** | **0 DB bottlenecks > 5 ms** |

Chrome repeat transfer (`/heroes`, `#69`): **`2,463,217 B` (2.35 MB) → `7,562 B` (7.4 KB) (`-99.69%`)**, JS heap `1.60–2.16 MB`, `0` active `backdrop-filter`, `1,000` raw deaths clustered into `364` SVG nodes (`-63.6%`).

### Cycles 1–6 Accomplishments

- **Cycle 1 (`#69`, `#75` — Release A/B Benchmark & Pass 4)**: Verified PG17 `DESKTOP_PG_OPTIONS` (`shared_buffers=32MB`, `work_mem=4MB`, `maintenance_work_mem=32MB`, `max_connections=25`, `jit=off`, `max_parallel_workers=2`, `max_parallel_workers_per_gather=1`, `synchronous_commit=on`); added Pass 4 caching for `player_deep`, `player_talents`, `rank_history`, `DataVersion.ranked_version`, and isolated 128-entry `perf_baselines` map inside `ResponseCache`.
- **Cycle 2 (`#79` — UX / Responsive / WCAG AA)**: Fixed `.ds-panel.flush.scroll` desktop scoreboard scroll, `.ds-pool` mobile overflow, 14 unlabeled form controls (incl. `SearchSelect` default `aria_label`), raised `--kicker` `#7b8197` → `#848aa1` (`5.04:1` on `th` `#171a29`), added `compare.hero_title` (`"Compare two heroes"`), `live.waiting_sub_standalone`, hidden `See games ›` on 0 games, and mobile `>= 32px` touch targets.
- **Cycle 3 (`#80` — Security, Edge-Case & Reliability Hardening)**: Added `MAX_CACHE_KEY_LEN = 2048` on `ResponseCache`, year-`0000` rejection (`year() >= 1`, SQLSTATE `22008`) and empty `?from=&to=` handling (`non_empty`), `reject_nul` (`400 bad_filter`, SQLSTATE `22021`) across `analytics.rs` & `read.rs`, safe `scout` (`> 128` chars / `\0` → `200 {"players": []}`) & `hero_build` (`\0`), and watcher `last_posted = None` reset on session end.
- **Cycle 4 (`#82`, `#86` — QoL & WASM Headroom)**: Added additive `avg_hero_dmg`/`avg_siege_dmg`/`avg_healing`/`avg_xp` on `GET /api/hero/{hero}` and `party_id`/`party_size`/`party_group` on `GET /api/lobby` (preserved across manual team swaps); shipped live `/companion` color-coded Party Stack pills (`.cmp-stack-{a,b,c,d}`), full `/compare?kind=hero` stat parity, `/` search shortcut (`ui::use_slash_focus` on `/matches`, `/heroes`, `/players`), and reclaimed **10,166 B br** WASM headroom via `serde_json::Value` parsing in `overlay_builder` and `core/net.rs`.
- **Cycle 4B (`#89`, `#90` — Static SEO Sub-Pages & Offline ARAM Fallback)**: Added 3 pure-static English SEO guide pages (`/replay-analyzer/`, `/obs-overlays/`, `/self-hosting/` — **15** pages in `sitemap.xml`, `BreadcrumbList` + `SoftwareApplication` / `TechArticle` JSON-LD, zero JS, strict CSP); added offline ARAM `internalHeroName` fallback in `project.rs` via `live::state::lookup_hero_unit` (`hero_units.json` 91/91 bijection with `attr.json`, `dim_talents` stays primary); removed dead `match_id`/`mut` in `performance_scores_for_match` and added `tracing::debug!` on `post_live_end` errors.
- **Cycle 5 (`#95`, `#97`, `#100`, `#105` — Regression Check, `/overlay-builder`, Desktop/Supervisor & OBS Polish)**: Confirmed **ZERO** benchmark regression after Cycles 3–4B (`#95`); converted `/overlay-builder` buttons across `mod.rs`/`canvas.rs`/`inspector.rs` to `.ds-btn`, fixed waiting URL wrapping & transparent `color-scheme` iframe preview, fixed `/scouting/1` / `/?s=-1` / `/hero-changes` mobile overflow, labeled 3 remaining inputs, raised `/cast` `ON AIR` `#c43231` (`5.46:1`) and disabled button contrast (`>= 5.71:1`), added `/scouting/999` `<h1>`, guarded `ui.rs::map_art()` with `has_map_art` (0 missing-minimap 404s), added **Match Detail 1-click Copy summary** (`match.copy_summary`/`match.summary_copied`, **2,051** keys), added `postgres.log` 5 MiB rotation (`rotate_log_if_large`), `loading.html` `aria-live="polite"` + `min-height: 3em` (+ `loading_ui_matches_all_release_locales_and_csp`), `open_companion` quit guard & `shell.log` error logging, `site/` mobile `.site-brand` `32px`, and OBS `OverlayFrame` `inset:0`, `--kicker` `#8a92ad`, suppressed outer clipped shadows, `<link rel="icon" href="data:,">`, and en-dash `"–"`.
- **Cycle 6 (`#107`, `#109`, `#111` — Final E2E & Residual Fixes)**: Caught and fixed `/ticker @ 800×200` off-canvas clipping via `top:clamp(12px,calc(100vh - 72px),{t}px)` in `frame.rs` (`128px` at `800×200`, unchanged `250px` at `1920×1080`) and mobile `/cast` `.cr-scene` / `.cr select.ds-input` heights (`30px`/`28px` → `32px–37px` in `cast.css`); re-verified all 3 assertions cleanly with 0 errors.

### Verification Summary & Final Bundle Sizes

- **Passed**:
  - Formatting (`root`, `desktop`, `web-rs`) & `node --check site/platform.js`.
  - Strict clippy (`-D warnings`): `root`, `desktop`, `web-rs` native, `web-rs` wasm32 (**0 warnings**).
  - Scripts & i18n: Python unit tests **124/124** (`test_build_pages.py` **21/21**), `prose-baseline-check.py` (`lost: []`, `unlisted: []`), `prose-scan.py --mode lint` (**2,051/2,051 = 100%** across all 10 best-effort catalogs), `emit-obs-catalogs` synced.
  - Unit & PG17 integration tests: root workspace **720 passed / 0 failed / 11 ignored** (`storm-codex-server` **575 passed / 0 failed / 3 ignored**), `storm-codex-supervisor` **30 unit + 27 PG17 IT**, `desktop` **83 passed**, `storm-web-core` **328 + 3 = 331 passed**, PG17 `project::tests` **10/10**, `analytics::tests` **18/18**, `read::tests` **6/6**, `standalone::tests` **66/66**.
  - Final Trunk release bundles (`#109`, `trunk 0.22.0-beta.1`, `stable` toolchain): `overlay` **248,482 B gz** (cap `300,000`), `sources` **297,512 B gz** (cap `300,000`), `app` **1,345,399 B br** (cap `1,350,000`).
  - Clean Chrome E2E evidence: `#95` (offline ARAM, Cycle 2/4 fixes, static `site/` — 0 console/page/HTTP>=400/network errors), `#107` (16/16 suites with `0` `/images/minimaps/industrial-district.jpg` or `/favicon.ico` 404s; `/overlay-builder` offline `REFDATA_URL=""` logged 1 expected `cursed-hollow.png` 404), `#111` (`/ticker @ 800×200` `14,465` non-transparent px at `top: 128px`, `/ticker @ 1920×1080` at `top: 250px`, `/cast @ 390×844` 5/5 `.cr-scene` `32px` & 5/5 `select.ds-input` `32–37px` & `ON AIR` `5.46:1` — **0** console/page/HTTP>=400/network/`/favicon.ico` errors).
- **Blocked**: `tools/parity-harness` `npm ci` on Windows (`heroprotocol-rs@3.0.10` `EBADPLATFORM` linux/x64).
- **Not run**: full Tauri desktop binary live run with HotS open on screen; `scripts/check-web-rs-size.sh` shell invocation (exact q=11 Brotli & level-9 gzip sizes verified via Node `zlib`).

## SEO, 7 local HeroesProfile analytics features & 3-pass potato-PC/tiny-VPS optimization (2027-01-01)

- **Public download site SEO (`site/`, `scripts/build-pages.py`, `scripts/test_build_pages.py`)**:
  - Added `--base-url` (default `https://matella.github.io/storm-codex/`), generated `robots.txt` + `sitemap.xml` (all 12 locales with `<lastmod>` and 13 `xhtml:link` `hreflang` alternates), `<link rel="canonical">`, OpenGraph (`og:*`, `replay-preview/fight.jpg` 640×443), Twitter Card (`summary_large_image`), and escaped `SoftwareApplication` + 5-question localized `FAQPage` JSON-LD matching 4 semantic capability cards and `<details>` FAQ across all 12 `site/i18n/*.json` catalogs (+23 keys each).
  - Replaced automatic first-visit `/` JS redirect in `site/platform.js` with a non-blocking dismissible localized banner (skipped when `navigator.webdriver` is true) so search engines index `/` cleanly.
- **Party / stack size tracking & 9 new + 2 enriched analytics APIs (`crates/storm-lobby`, `crates/storm-codex-server`)**:
  - `storm-lobby::extract_parties` decodes battlelobby party flags (`0x20` solo, `0x10` party + big-endian `i64` id) across builds 92665–97039; migration `0027_match_player_party.sql` adds `match_players.party_id`, `party_size`, and partial index `idx_match_players_party_size`; `project.rs` persists team-scoped stack sizes (`1..=5`) and bumped `PARSER_VERSION` `5 → 6`.
  - Added `analytics.rs` exposing 9 routes (`GET /api/hero/{hero}/talents`, `/api/hero/{hero}/matchups`, `/api/players/{toon}/talents`, `/api/players/{toon}/deep`, `/api/maps/{map}/deaths` with adaptive spatial bucketing `weight`, `/api/draft-meta`, `/api/compositions`, `/api/rank/history`, `/api/party-stats`) and enriched `GET /api/synergies` (`ally_heroes`, `foes` + filters) and `GET /api/matches/{id}` (`xp_breakdown`, `vitals`, `party_sizes`, `performance_scores`).
- **7 local HeroesProfile frontend views & 12-locale i18n (`web-rs/`)**:
  - Enriched `/hero/:name` (Draft Meta strip, interactive Per-Tier Talent Builder + **Pin to Companion**, 2×2 Matchups), `/heroes` (`?map=` filter, Draft Meta columns, `Table`/`Wall` toggle, Role Compositions), `/synergies` (4 panels + filters), `/companion` (hero-specific counters when a hero is selected), `/player/:toon` (filter bar, Deep Summary KPIs/Roles/Maps/Friends & Foes/Awards/Party sizes, Player Talents), `/trends` (Storm League `.ds-rank-svg` chart + Party size table), `/compare?kind=hero` (Hero vs Hero mode with guarded `fetch_opt_reference_json` and hydrated `<select>`s), `/match/:id` (`Score` badges, stack tags, `Dead %`/`Globes`, `XP sources` bar, match Death Heatmap), and `/maps` (Minimap Death Heatmap with weighted cluster circles + exact per-team totals).
  - Expanded all 12 `web-rs/i18n/*.json` catalogs to **2,047** keys in `en.json` (**100%** coverage across all 10 best-effort catalogs; `web-rs/i18n-obs/` synced).
- **3-pass potato-PC & tiny-VPS optimization (`storm-codex-server`, `storm-codex-supervisor`, `storm-codex-watcher`, `web-rs/`, `docker-compose.low-ram.yml`)**:
  - **Pass 1 (SQL, indexes, Postgres & low-RAM Docker)**: eliminated redundant JSONB detoasts in `analytics.rs`; added `migrations/0028_analytics_perf_indexes.sql` (7 B-tree/partial indexes); added `DB_MAX_CONNECTIONS` (8 standalone / 16 box, `idle_timeout(120s)`), `PARSE_CONCURRENCY` (`(cores/2).clamp(1, 4)` standalone / `cores.clamp(1, 16)` box), and `INSIGHTS_LAZY`; tuned bundled desktop Postgres 17 (`shared_buffers=32MB`, `work_mem=4MB`, `maintenance_work_mem=32MB`, `max_connections=25`, `jit=off`, `max_parallel_workers=2`, `max_parallel_workers_per_gather=1`, `synchronous_commit=on`); added `docker-compose.low-ram.yml`.
  - **Pass 2 (Backend RAM/CPU + Frontend GPU/WASM)**: expanded zero-staleness `analytics::ResponseCache` to 128 entries (incl. `read.rs` aggregate + `dim_*` routes, keyed by `DataVersion` + `dim_maps` + refdata revision + `insights::cache::generation()`); collapsed `get_player` into 1 `MATERIALIZED` SQL query; compacted `insights::cache::Corpus` (`PlayerRow` **272 B → 72 B**, `Game` **144 B → 112 B**, 2,864 B → 832 B per 10-player game); defaulted standalone `RAW_CACHE_MAX_BYTES` to `512 MiB` and `INSIGHTS_LAZY` to `true`; capped Tokio workers (`TOKIO_WORKER_THREADS`: `cores.clamp(1, 2)` standalone / `cores.clamp(1, 8)` box, `max_blocking_threads` 8/16); added `Cache-Control: public, max-age=86400` on `/images/*` and `immutable` 1 yr on hashed Trunk bundles; switched idle `storm-codex-watcher::lobby` polling to zero-alloc 2 s checks; removed all `backdrop-filter: blur(...)` rules in `ds.css`; added `content-visibility: auto` on repeating rows/tiles and `decoding="async"` on portraits/avatars; optimized `Replay2D` (`Copy` `enum Projection`, `MAX_DPR = 1.5`, `DrawKey` dedup); converted `Deserialize` wire structs across `web-rs/core` to `serde_json::Value` `from_json` readers + boxed `fetch*` URL closures.
- **Docs (Rule no. 0)**: updated `docs/spec/{04-serveur,05-api,06-modele-donnees,08-frontend,09-operations}.md` and `docs/STATUS.md`.
- **Verification**:
  - Formatting (`root`, `desktop`, `web-rs`) & JS syntax (`node --check site/platform.js`): **passed**.
  - Scripts & i18n: Python tests **122/122 passed** (`test_build_pages.py` 19/19), `prose-baseline-check.py` (0 lost, 0 unlisted), `prose-scan.py --mode lint` (`i18n lint: ok`, **2,047/2,047 (100%)** across all 10 best-effort catalogs), `emit-obs-catalogs` synced: **passed**.
  - Strict clippy (`-D warnings`): `root`, `desktop`, `web-rs` native, `web-rs` wasm32: **passed** (0 warnings).
  - Unit & Postgres 17 integration tests: root workspace (`storm-codex-server` **563 passed**, `storm-codex-supervisor` **29 unit + 27 `postgres_it` = 56/56**, `storm-lobby` + all other crates 0 failed), `desktop` with `PG_BIN_DIR` `--include-ignored` (**82/82 passed**), `storm-web-core` (**327 + 3 = 330 passed**), PG17 `standalone::tests` (**64/64**), `analytics::tests` (**13/13**), `insights::` (**43/43**), `project::tests` (**7/7**), `read::tests` (**6/6**), `upload::resume_tests` (**3/3**), `refdata::tests::dim_` (**3/3**), `api_tests::get_player` (**1/1**), `docker compose -f docker-compose.yml -f docker-compose.low-ram.yml config --quiet` (exit 0): **passed**.
  - Release Trunk builds (`trunk 0.22.0-beta.1`, `stable` toolchain; top-level sizes via Node `zlib`): `overlay` **248,880 B gz** (cap 300,000; 51,120 B headroom), `sources` **296,620 B gz** (cap 300,000; 3,380 B headroom), `app` **1,348,410 B br** (cap 1,350,000; 1,590 B headroom; wasm 4,865,234 B raw / 1,309,039 B br): **passed**.
  - Pass 3 live potato profiling & 9-page Chrome headless E2E (isolated temp PG17 with desktop low-RAM flags + `storm-codex-server.exe` + final `web-rs/dist/`):
    - Idle startup RSS (`STANDALONE=1`, `INSIGHTS_LAZY=true`): `storm-codex-server.exe` **53.77 MB WS** (32.18 MB private; initial Pass 3 run 91.68 MB WS / 69.11 MB private before post-E2E trim to 71.98 MB WS / 43.01 MB private), PG17 **145.56 MB WS** (**38.43 MB private**; initial run 166.06 MB WS / 44.62 MB private).
    - Cold → warm latency across 14 endpoints: all `200 OK` under 25 ms cold and 1.25–10.35 ms warm (`/api/heroes` 23.58 → 1.97 ms = **11.97×** on clean rerun; `/api/hero/Valla` 14.92 → 1.67 ms = 8.93×; `/api/hero/Valla/talents` 12.34 → 2.04 ms = 6.05×; `/api/compositions` 7.99 → 1.46 ms = 5.47×; `/api/maps/Cursed%20Hollow/deaths` 8.26 → 1.74 ms = 4.75×).
    - `EXPLAIN (ANALYZE, BUFFERS)`: `draft_meta` 0.211 ms, `hero_matchups` 0.210 ms, `list_matches` 1.278 ms (`Index Scan using match_players_match_idx`), `get_player` 0.493 ms (single `MATERIALIZED my_rows`), `map_deaths` 0.198 ms.
    - HTTP `Cache-Control` verified (`/` `no-cache`, hashed `.wasm`/`.js`/`.css` `public, max-age=31536000, immutable`, `/images/minimaps/cursed-hollow.jpg` `public, max-age=86400`); **0** DOM elements with active `backdrop-filter`.
    - Clean 9/9 Chrome E2E rerun (`/hero/Valla`, `/heroes`, `/synergies`, `/companion`, `/player/:toon`, `/trends`, `/compare?kind=hero` incl. hydrated `Valla`/`Jaina` selects, `/match/1`, `/maps` 480 deaths → 12 weighted SVG clusters): **9/9 passed** with **0** console errors, **0** HTTP ≥400 responses, and **0** network failures.
  - **Blocked**: `tools/parity-harness` `npm ci` blocked on Windows (`heroprotocol-rs@3.0.10` `EBADPLATFORM` linux/x64).
  - **Not run**: full Tauri desktop binary live run with HotS open on screen.

## Companion upgrades, standalone `/live` tailer, Match Detail rank badge, Dependabot #166/#167/#169 & WASM headroom (2027-01-01)

- **Dependabot PRs squash-merged & fast-forwarded**:
  - `#166` (`9e97d51`): `hots-parser` `7.56.8` → `7.56.10` in `tools/parity-harness` (`storm-stats` has no `MAX_SUPPORTED_BUILD` cap, so no parser change was needed).
  - `#167` (`3f52ae6`): `actions-minor-and-patch`.
  - `#169` (`221983b`): `cargo-minor-and-patch` across all 3 lockfiles (`Cargo.lock`, `desktop/Cargo.lock`, `web-rs/Cargo.lock`).
- **Server & standalone live-stream watcher (`crates/storm-codex-server`, `crates/storm-codex-watcher`)**:
  - `lobby/api.rs`: `POST /api/lobby` now returns `"session": content_hash` in both `200` (`unchanged`) and `202` (`ok`) JSON responses.
  - `read.rs` + `standalone/tests.rs`: `GET /api/matches/{id}` adds nullable `rank` (`{rank_name, total_points, promotion_required, points_delta, read_at}`) matched from `ranked_results` (`status = 'valide'`, `match_id` preferred over `match_fingerprint`, then latest `read_at`).
  - `storm-codex-watcher::lobby` & `upload.rs`: extended the standalone battlelobby poller to tail `replay.tracker.events` (`"tracker"`) and `replay.game.events` (`"game"`) with Windows `share_mode(7)`, 512 KiB chunks (`MAX_CHUNK_BYTES`), up to 16 chunks/stream/tick (`MAX_CHUNKS_PER_TICK`), `409 gap` (`expected_offset`) offset resync, and `POST /api/live/end` on new session, `replay.details`, or missing battlelobby.
- **Desktop shell & CI (`desktop/`, `.github/workflows/auto-draft-desktop.yml`)**:
  - Added tray menu item **Open Companion** below **Open Storm Codex** (`desktop/src/{main,locale}.rs`), navigating `main` to `http://127.0.0.1:<port>/companion` and localized across all 12 locales.
  - Added `decide` job (`ubuntu-latest`, `fetch-depth: 0`) in `.github/workflows/auto-draft-desktop.yml` skipping `draft` when `HEAD` already carries a `desktop-v*` release tag.
- **Frontend, 12-locale i18n & WASM headroom (`web-rs/`)**:
  - `/companion` (`app/src/pages/companion.rs`, `core/src/companion.rs`, `app/nexus.css`): added alternate build `.ds-pill` tabs (`active_build_tiers`), Draft **Enemy matchups** two-column section (`split_matchups` from `GET /api/synergies` `enemies`, `≥ 55%` / `≤ 45%` with `≥ 3` games, up to 4 per column), and Loading-screen 1-click `⇄` team swap via `POST /api/lobby/teams`.
  - Clickable `lobby.detected` toast (`core/src/live.rs` `flash_to: Some("/companion")`, `app/src/layout.rs` `<Link class="ds-flash">`).
  - `/match/:id` (`app/src/pages/match_detail.rs`): displays post-game Storm League `rank` badge (`ds-tag award`, `match.rank_pts`) + signed `points_delta` tag (`ds-tag win`/`loss`).
  - Changelog (`core/src/whatsnew.rs`): bumped `APP_VERSION = "2027.01.01"` across all 12 `web-rs/i18n/*.json` catalogs (**1,900** keys in `en.json`).
  - WASM headroom refactor (`core/src/{herodetail,aggregates,scouting,players}.rs`, `app/src/{ui.rs,pages/*.rs}`): converted `Deserialize` wire types to lightweight `serde_json::Value` `from_json` readers (keeping `Deserialize` on `PatchItem`/`PatchList` for untouched `sources`, and a `#[cfg(test)]` shim on `ScoutingReport`), saving **37,892 B br** locally (`1,359,121 B → 1,321,229 B`) with zero API/UI behavior change.
- **Docs (Rule no. 0)**: updated `docs/spec/{04-serveur,05-api,07-evenements,08-frontend,09-operations}.md` and `docs/STATUS.md`.
- **Verification**:
  - Formatting (`root`, `desktop`, `web-rs`): **passed**.
  - Scripts & i18n: Python tests **113 passed**, `prose-baseline-check.py` (0 lost, 0 unlisted), `prose-scan.py --mode lint` (`i18n lint: ok`, 10/10 best-effort catalogs **1900/1900 (100%)**), `emit-obs-catalogs` synced: **passed**.
  - Strict clippy (`-D warnings`): `root`, `desktop`, `web-rs` native, `web-rs` wasm32: **passed** (0 warnings).
  - Unit tests: root workspace (`storm-codex-server` 544 passed / 3 ignored, `storm-codex-watcher` 13/13, 0 failed), `desktop` with `PG_BIN_DIR` `--include-ignored` (**82/82 passed**), `storm-web-core` (**317 + 3 = 320 passed**): **passed**.
  - Postgres 17 integration tests (`standalone::tests`): **63/63 passed**.
  - Release Trunk builds (`trunk 0.22.0-beta.1`, `stable` toolchain; top-level sizes via Node `zlib` matching `scripts/check-web-rs-size.sh`): `overlay` **249,396 B gz** (cap 300,000; 50,604 B headroom), `sources` **296,824 B gz** (cap 300,000; 3,176 B headroom), `app` **1,321,229 B br** (cap 1,350,000; 28,771 B headroom; `-37,892 B br` from `1,359,121 B`): **passed**.
  - Live browser E2E (`chrome.exe` headless CDP, isolated temp Postgres 17 + `storm-codex-server.exe` against final `web-rs/dist/`): **5/5 passed** (0 console errors, 0 HTTP ≥400 responses, 0 network failures):
    1. Draft `/companion`: alternate build `.ds-pill` tabs (`AA Build` → `Q Build` switching all 7 `.cmp-tier` rows) and **Enemy matchups** (`Good against` Muradin 5–0 · 100%, `Tough against` Diablo 0–4 · 0%).
    2. Clickable `lobby.detected` toast on `/` (`<a class="ds-flash" href="/companion">`) navigating directly to `/companion` in Loading mode.
    3. Loading `/companion`: 1-click `⇄` (`.cmp-swap`) persisting `POST /api/lobby/teams` (200) and swapping player across Enemies/Allies (`5/5 → 6/4`).
    4. Standalone `/live`: streaming `replay.tracker.events` + `replay.game.events` rendered active `/live` (`status: "live"`, clock `9:03`, Lv 13 vs Lv 16, 10 players, ability counts, feed); writing `replay.details` transitioned to `status: "ended"` (`game over`).
    5. Match Detail `/match/1`: Storm League rank badge `.ds-tag.award` (`Diamond 3 · 650 pts`) + `.ds-tag.win` (`+200`).
  - **Blocked**: `tools/parity-harness` `npm ci` blocked on Windows (`heroprotocol-rs@3.0.10` `EBADPLATFORM` linux/x64).
  - **Not run**: full Tauri desktop binary live run with HotS open on screen.

## Desktop release 0.3.5 (`desktop-v0.3.5`, 2026-12-31)

Version bump for the `desktop-v0.3.5` dual-platform release (`chore(desktop): bump version to 0.3.5 (no contract change)`): `desktop/tauri.conf.json`, `desktop/Cargo.toml`, and `desktop/Cargo.lock`.

Bundles everything merged since `desktop-v0.3.4`:
- Minimalist `/companion` page (Draft mode with battleground art cover, comfort hero picks per map, 7-column talent strip with hero-prefix stripping & 1-click **Pin default build**, Quick Draft Player Scout; Loading-screen 5v5 equal-height hairline rosters with `YOU`/`NEMESIS` tags, top 3 comfort heroes, hero/map pickers, and **Clear**), open-read `GET /api/lobby/scout` & `GET /api/lobby/hero-build/{hero}` APIs, `GET /api/heroes?map=` binding, and standalone `TempWriteReplayP1/replay.server.battlelobby` auto-detection (`storm-codex-watcher::lobby`);
- CI maintenance (`d7394e2`: Rust 1.101 clippy fix and `zbus`/`zvariant` RustSec update).

## Minimalist `/companion` & standalone battlelobby auto-detection (2026-12-31)

Design spec: [2026-12-31-minimalist-companion-design.md](specs/2026-12-31-minimalist-companion-design.md) (extends `2026-08-27-companion-live-design.md`).

- **Standalone battlelobby watcher (`crates/storm-codex-watcher/src/{lib,upload,lobby}.rs`, `crates/storm-codex-server/src/standalone/{mod,orchestrator}.rs`)**: added `Uploader::post_lobby` and `storm_codex_watcher::lobby` polling `TempWriteReplayP1/replay.server.battlelobby` (or `STORM_CODEX_LOBBY_DIR`), skipping finished games when `replay.details` sits alongside it, opening with Windows `share_mode(7)`, settling 350 ms, deduplicating bytes, and posting to `POST /api/lobby`. Wired into the standalone orchestrator once the upload token is provisioned (including when `folders.is_empty()`) and aborted on shutdown.
- **Server scouting & map-pick APIs (`crates/storm-codex-server/src/{read,main,lobby/enrich,lobby/api}.rs`)**:
  - `GET /api/heroes` now binds `MatchFilter.map` (`$7`).
  - `lobby::enrich`: exported `player_histories` (always populated so `top_heroes` works even before operator identity is configured), added `me_stats.map_heroes` (top 8 comfort heroes on the lobby's map), and exported `hero_builds` adding `history_build` fallback (`{picks, games, wins, mine}`).
  - Added open-read `GET /api/lobby/scout?q=` and `GET /api/lobby/hero-build/{hero}` routes, plus Postgres-backed integration test `companion_map_heroes_scout_and_history_build_endpoints` in `standalone/tests.rs`.
- **Frontend `/companion` & 12-locale i18n (`web-rs/core/src/{lib,companion,live,route}.rs`, `web-rs/app/src/{layout,main,pages/mod,pages/companion}.rs`, `web-rs/app/nexus.css`, all 12 `web-rs/i18n/*.json`)**: added `LiveBus.lobby` (`lobby.detected` toast `live.toast_lobby`, `lobby.updated` silent), `/companion` in `TABS` (17) and `NAV` (14) between `/` and `/live`, Nexus editorial cover (`ds-cover` with battleground art, live status/map/record kicker, inline hero/map controls), Draft mode (`.ds-pill` `CAST_MAPS`, single-line comfort picks with `wr_class` tone, 7-column horizontal talent strip reusing `herodetail::decamelize` with hero-prefix stripping & transient 3 s inline **Pin default build** confirmation, full-width Quick Draft Player Scout), and Loading-screen 5v5 mode (equal-height hairline-divided Allies/Enemies panels with `--tm-blue`/`--tm-red` top accents, `/player/{toon}` links, `YOU`/`NEMESIS` tags, top 3 heroes, Clear, `/live` + `/match/{id}`). All 4 async reads use a shared `StoredValue<[u32; 5]>` generation guard + `try_set`.
- **Docs (Rule no. 0)**: updated `docs/spec/{04-serveur,05-api,07-evenements,08-frontend,09-operations}.md` and `docs/STATUS.md`.
- **Verification**:
  - Formatting (`root`, `desktop`, `web-rs`): all passed.
  - Strict clippy (`-D warnings`): `root` (`--workspace --all-targets`), `desktop` (`--all-targets`), `web-rs` native (`-p storm-web-core --all-targets`), and `web-rs` wasm32 (`--workspace`): all passed (0 warnings).
  - Unit tests: root workspace (`storm-codex-watcher` 10/10, `storm-codex-server` 544 passed / 3 ignored, all crates 0 failed); `storm-web-core` **313 + 3 passed** (0 failed).
  - Postgres 17 integration tests (`standalone::tests`): **63/63 passed** (62 + `companion_map_heroes_scout_and_history_build_endpoints` passed against temporary Postgres 17).
  - Scripts & i18n: Python tests (**113 passed**), `prose-baseline-check.py` (0 lost, 0 unlisted), `prose-scan.py --mode lint` (`i18n lint: ok`, 10/10 best-effort catalogs **1891/1891 (100%)**), `emit-obs-catalogs` (synced).
  - Release Trunk builds (`trunk 0.22.0-beta.1`, `stable` toolchain; top-level sizes matching `scripts/check-web-rs-size.sh`): `overlay` **249,410 B gz** (cap 300,000), `sources` **296,815 B gz** (cap 300,000), `app` **1,349,937 B br** (cap 1,350,000 — trimmed via single `StoredValue<[u32; 5]>`, shared `fetch_json` / `stat_span`, and top-level `render_row`).
  - Live browser E2E (isolated temp Postgres 17 + `storm-codex-server`, `STANDALONE=1`, `STORM_CODEX_LOBBY_DIR`, 2 real replays + 3 seeded Cursed Hollow matches + real `game3.battlelobby` extracted via `dump_lobby`): Draft and Loading 5v5 screenshots visually verified (`Cursed Hollow` art cover, single-line `Valla 2-0 · 100%` / `Jaina 0-1 · 0%`, 7-column `Hot Pursuit`..`Farflight Quiver` talent strip with transient inline `PINNED DEFAULT` confirmation, hairline `Zhai` scout row, automatic WS transition to `LOADING · INDUSTRIAL DISTRICT · 1–0 (100%)`, equal-height blue/red 5v5 panels, `Valla` pinned strip in Loading mode with no stuck banner, and clean **Clear** back to Draft); zero console errors and zero HTTP ≥400 responses. Temp daemon and dirs cleaned up.
  - Not run locally: full Tauri desktop binary live run with HotS running on screen.

## Desktop release 0.3.4 (`desktop-v0.3.4`, 2026-12-31)

Version bump for the `desktop-v0.3.4` dual-platform release (`chore(desktop): bump version to 0.3.4 (no contract change)`): `desktop/tauri.conf.json`, `desktop/Cargo.toml`, and `desktop/Cargo.lock`.

Bundles everything merged since `desktop-v0.3.3`:
- Launch 1 → Launch 2 → Launch 3 UX overhaul: fallback HTTP port persistence (`<data>/server-port`), fresh standalone `operator_names` seed cleanup, reordered & clickable `/setup` wizard with native `Browse…` folder picker, immediate standard HotS folder `ToonHandle` confirmation, BattleTag `#digits` stripping & `Enter`-to-save, `"First launch"` → `"Setup"` label switch, heading focus-outline & rapid-click view-transition fixes, persisted rejected-replay diagnostics across restarts, 12-locale desktop tray & splash localization (`<data>/ui-locale`), desktop-adapted Onboarding tour, and `WhatsNew` `2026.12.31`;
- Review & dependency maintenance (`0791476` wasm32 clippy & empty account filter fix, `hots-parser`, `rust_xlsxwriter` `0.106.0`, and Cargo minor/patch updates).

## Launch 1 → Launch 2 → Launch 3 UX audit & fixes (2026-12-31)

Audited the desktop standalone & web user experience across first launch, second launch, and third launch (two rounds — Round 1 bug fixes + Round 2 operator-approved UX polish across all 8 remaining items), and verified end-to-end against real Postgres 17 + `storm-codex-server` + live browser:

### Round 1 — Core launch-lifecycle bugs
- **Fallback HTTP port persistence (`crates/storm-codex-supervisor/src/{datadir,ports,lib}.rs`, `desktop/src/supervise.rs`)**: added `DataDir::server_port()` (`<data>/server-port`) and `pick_server_port(preferred, saved_port_file)` (wired via `Host::pick_server_port`). When `8088` is occupied on `127.0.0.1` or `[::1]`, subsequent launches reuse the persisted fallback port instead of choosing a new random port on every launch (preventing port-scoped `localStorage` loss, repeating `/setup` loops, and broken OBS Browser Source URLs). Clears `<data>/server-port` once `8088` is free again.
- **`/setup` Step 1 no-op reload guard & R33 notice (`web-rs/app/src/pages/setup.rs`)**: `Languages` checks `i18n::switch_is_noop` / `switch_outcome`, persists an unstored `?lang=` choice without triggering a full reload, and renders `chip_notice` (`lang.blocked` / `lang.unavailable`).
- **Identity input & refresh timing (`web-rs/app/src/pages/{welcome,setup,admin}.rs`, `web-rs/app/{layout,ui}.rs`)**: added `Enter`-key submission on manual in-game names in `/setup?step=accounts`, `/welcome`, and `/admin`; added `save_manual_names_if_dirty` + shared draft signal in `Setup`; moved `LiveBus` before `provide_operator` and tracked `status.folders` + `bus.matches` with `pending`+`rerun` coalescing.
- **`Skip setup` race & desktop-aware tour/empty state (`web-rs/app/src/{standalone,layout}.rs`, `web-rs/app/src/pages/{setup,session}.rs`, all 12 `web-rs/i18n/*.json`, `web-rs/i18n-obs/`)**: exposed `WELCOME_DECIDED_KEY` and set it inside `complete()`; separated `Skip setup` (`/` directly) from `Open Storm Codex`; adapted `<Onboarding />` Steps 1–2 and `/` `NoSession` to desktop standalone mode.
- **`/welcome` settled empty-scan UI (`web-rs/app/src/pages/welcome.rs`)**: shows `ActivityMark complete=true` whenever `phase == Ready && failed.is_empty()` and hides the empty `0% · 0 of 0 replays` progress bar when `phase == Ready && total == 0`.
- **Drifted Playwright harnesses (`web-rs/app/tests/{nexus,navigate-away}.cjs`)**: updated `nexus.cjs` to check `setup_done`, French labels, and the new step order, and `navigate-away.cjs` to match `loading.upload` case-insensitively.

### Round 2 — UX polish items 1–8
1. **Fresh standalone `operator_names` seed cleanup (`crates/storm-codex-server/src/{main,standalone/mod}.rs`)**: added `clear_legacy_seed_if_fresh_install(&db)` gated by `app_settings.standalone_identity_seed_checked` so fresh empty standalone installs clear frozen migration `0003`'s `["matella"]` seed to `[]` without modifying applied migrations, existing installs, or box mode.
2. **`/setup` step order, clickable stepper & immediate folder `toon` (`web-rs/app/src/pages/setup.rs`, `web-rs/app/nexus.css`, `crates/storm-codex-server/src/standalone/identity.rs`)**: reordered desktop steps to `Language → Replay folders → Accounts → Game data → Ready`, made stepper pills clickable `<Link>`s once standalone detection finishes, and exposed verified `ToonHandle`s on standard HotS folders in `GET /api/standalone/identity` immediately before the first replay is projected.
3. **Native OS folder picker (`desktop/src/{command_names,commands,main}.rs`, `web-rs/core/src/standalone.rs`, `web-rs/app/src/standalone.rs`)**: added zero-arg Tauri IPC command `pick_replay_folder` (via `tauri-plugin-dialog` + `backup::check_local_path` + `is_dir`) and a **Browse…** button (`standalone.browse_folder`) in `FolderEditor`.
4. **BattleTag `#<digits>` stripping (`web-rs/core/src/standalone.rs`, `crates/storm-codex-server/src/manage.rs`)**: added `strip_battletag` in both `parse_names` and `PUT /api/admin/settings` (`Player#1234` → `Player`).
5. **`"First launch"` → `"Setup"` label transition (`web-rs/app/src/{layout,pages/setup}.rs`)**: initialized `setup_done` from `!first_run_pending()` and switched both the sidebar rail link and `/setup` `<h1>` from `nexus.first_run` to `nav.setup` once setup completes.
6. **Programmatic heading focus outline fix (`web-rs/app/ds.css`)**: scoped `[tabindex]` to `[tabindex]:not([tabindex="-1"])` and suppressed focus rectangles on `:where(main, h1, h2, .ds-title)[tabindex="-1"]:focus`, preserving focus rings on interactive elements (including roving-tabindex `<button tabindex="-1">` tabs).
7. **Fast `/setup` click responsiveness (`web-rs/app/{nexus.css,src/layout.rs}`)**: added `::view-transition { pointer-events: none; }` and skipped `document.startViewTransition` for intra-`/setup` step clicks.
8. **Persisted rejected replays, localized desktop chrome & `WhatsNew` (`crates/storm-codex-server/src/standalone/{mod,orchestrator}.rs`, `desktop/src/{locale,command_names,commands,main}.rs`, `desktop/ui/{loading.html,loading.js}`, `web-rs/core/src/whatsnew.rs`, all 12 `web-rs/i18n/*.json`)**: surfaced `uploaded.json` `Ledger::rejected()` entries in `GET /api/standalone/status` across restarts while those files remain on disk (deduplicated by filename); added 12-locale `desktop/src/locale.rs` + `<data>/ui-locale` + `set_ui_locale` IPC + CSP-`'self'` `desktop/ui/loading.js` for the splash window and system tray items; bumped `APP_VERSION` to `"2026.12.31"` with a new `whatsnew.2026_12_31` changelog entry.

- **Docs (Rule no. 0)**: updated `docs/spec/04-serveur.md`, `docs/spec/05-api.md`, `docs/spec/08-frontend.md`, `docs/spec/09-operations.md`, and `docs/STATUS.md`.
- **Verified (Round 2)**:
  - `cargo fmt --check` on root, `desktop/`, and `web-rs/`: passed.
  - `cargo +1.99.1 clippy --locked --workspace --all-targets -- -D warnings`, `desktop/`, `web-rs` `-p storm-web-core` native, and `web-rs` `--target wasm32-unknown-unknown --workspace`: all passed (0 warnings).
  - `cargo +1.99.1 test --locked --workspace --quiet`: passed (0 failed; `storm-codex-server` 543 passed / 3 ignored).
  - `cargo +stable test --locked --manifest-path web-rs/Cargo.toml -p storm-web-core --quiet`: **307 + 3 passed** (0 failed).
  - `PG_BIN_DIR=target/postgres/bin cargo +1.99.1 test --locked --manifest-path desktop/Cargo.toml -- --include-ignored --quiet`: **82 passed** (0 failed, including locale & folder-picker tests + real-Postgres backup roundtrip).
  - `PG_BIN_DIR=target/postgres/bin cargo +1.99.1 test --locked -p storm-codex-supervisor -- --include-ignored --test-threads=1 --quiet`: **28 unit + 27 `postgres_it` passed** (0 failed).
  - `DATABASE_URL` temp Postgres 17 `cargo +1.99.1 test --locked -p storm-codex-server standalone::tests -- --test-threads=1`: **62 passed** (0 failed, including fresh-seed cleanup, unprojected standard folder `toon`, and rejected-replay persistence across restart).
  - Scripts, i18n & JS syntax: `python -m unittest discover -s scripts -p "test_*.py"` (**113 passed**), `prose-baseline-check.py` (0 lost, 0 unlisted), `prose-scan.py --mode lint ... --allowlist web-rs/i18n-allowlist.txt` (`i18n lint: ok`, 10/10 best-effort catalogs **1859/1859 (100%)**), `emit-obs-catalogs`, `node --check web-rs/app/tests/nexus.cjs && node --check desktop/ui/loading.js`.
  - Release Trunk builds (`trunk 0.22.0-beta.1`, `stable` toolchain; full-folder sizes matching `scripts/check-web-rs-size.sh`, measured via Node `zlib`): `overlay` **249,379 B gz** (cap 300,000), `sources` **296,797 B gz** (cap 300,000), `app` **1,325,737 B br** (cap 1,350,000).
  - Live Launch 1 → Launch 2 → Launch 3 browser pass against temporary Postgres 17 + freshly built `storm-codex-server.exe` (`STANDALONE=1`, 3 real replays + `qa-invalid.StormReplay`): all 3 launches passed with zero console errors and zero failed network requests (`operator_names: []` on Launch 1, no purple outline on `<h1>`, reordered clickable stepper, rapid `Continue` clicks, immediate `Add to My Identity` on unprojected `2-Hero-1-12345`, `TestHero#1234` → `TestHero`, `"Setup"` rail & `<h1>` on Launch 2/3, `qa-invalid.StormReplay` retained without duplication across Launch 2/3, live `game3.StormReplay` pickup → 3 games, desktop-adapted Onboarding tour). Temp daemon and dir removed.
  - Not run locally: Playwright `.cjs` runtime execution (`playwright` npm package not installed in this environment; syntax verified with `node --check`), full Tauri NSIS desktop shell binary launch for native OS dialogs/tray menu rendering (logic and 12-locale tables covered by unit tests).

## Desktop release 0.3.3 (`desktop-v0.3.3`, 2026-12-13)

Version bump for the `desktop-v0.3.3` dual-platform release (`chore(desktop): bump version to 0.3.3 (no contract change)`): `desktop/tauri.conf.json`, `desktop/Cargo.toml`, and `desktop/Cargo.lock`.

Bundles everything merged since `desktop-v0.3.2`:
- `storm-stats` parity alignment with `hots-parser 7.56.1` (`victim.killedBy` exact killer correlation, hero `UnitDied` `killerPlayerId`/`killerLoop`, `GameMode.ARAM`, ARAM `match.objective.events`, `PARSER_VERSION` 5 background re-process);
- CI & Dependabot maintenance (`taiki-e/install-action` `2.90.16`, `hots-parser` `7.56.1` in `tools/parity-harness`, `ureq >= 3.6.0` ignore rule).

## Dependabot PR triage (#157, #158, #159) & hots-parser 7.56.1 parity (2026-12-13)

Handled all three open Dependabot PRs:
- **PR #159 (`taiki-e/install-action` 2.90.12 → 2.90.16)**: verified commit SHA against upstream tag `v2.90.16` and green CI, then squash-merged into `main`.
- **PR #158 (`ureq` 3.5.2 → 3.6.0)**: closed with rationale (`ureq 3.6.0` switches default `rustls` from `ring` to `aws-lc-rs`, pulling in `aws-lc-sys` + `cmake`, which breaks `Dockerfile`'s `rust:1-slim` stage; `cookie 0.18.3` for `RUSTSEC-2026-0594` is already present in `Cargo.lock` and `desktop/Cargo.lock`), and added `ignore: ureq >= 3.6.0` to `.github/dependabot.yml`.
- **PR #157 (`hots-parser` 7.55.7 → 7.56.1 in `tools/parity-harness`)**: aligned `storm-stats`, `storm-codex-server`, `tools/parity-harness`, and living specs with `hots-parser 7.56.1`, proved field-by-field parity on the 4 committed replays, and squash-merged PR #157:
  - `crates/storm-stats/data/constants.json` & `src/process/{mod,events,objectives}.rs`: added `LostCavern`, `SilverCity`, `BraxisOutpost`, `IndustrialDistrict` to `MapType`, `ARAM: 50031` to `GameMode`, and `ARAMMaps`; moved Brawl rejection after map resolution (`isBrawl`); initialized ARAM `match.objective = {"type": <map>, "events": []}`; recorded `killerPlayerId`/`killerLoop` on hero unit deaths and correlated `victim.killedBy` across `match.takedowns`, `players[victim].deaths`, and `players[killer].takedowns`; guarded `HauntedWoods` `firstObjective` when both unit arrays are empty.
  - `crates/storm-stats/tests/{extended_maps,invariants}.rs`: updated ARAM `objective.events` assertions and added `victim.killedBy` / `killerLoop` assertions.
  - `crates/storm-codex-server/src/{project,main}.rs`: propagated talent-based played-hero corrections into `victim.killedBy` (`fix_takedown_heroes` + unit test) and bumped `PARSER_VERSION` from `4` to `5`.
  - `tools/parity-harness/{diff.py,README.md}`: removed the obsolete `EXTENDED_MAPS` bypass (ARAM maps now run full field-by-field parity against `hots-parser 7.56.1`).
- **Docs (Rule no. 0)**: Updated `docs/spec/03-storm-stats.md`, `docs/spec/04-serveur.md`, `docs/spec/06-modele-donnees.md`, `docs/spec/09-operations.md`, `crates/storm-stats/README.md`, and `docs/STATUS.md`.
- **Verified**:
  - Field-by-field parity (`tools/parity-harness/diff.py` vs `hots-parser 7.56.1` on the 4 committed ARAM replays): **4 OK · 0 DIFF · 0 SKIP / 4**.
  - Root workspace: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (**651 passed**, 0 failed, 11 Postgres-gated ignored).
  - Scripts & config: `python3 -m unittest discover -s scripts -p 'test_*.py'` (**113 passed**), `python3 scripts/prose-baseline-check.py` (0 lost, 0 unlisted), `.github/dependabot.yml` YAML load OK.
  - Not run locally: private 114-replay corpus parity re-run (corpus not in repo — run `diff.py` after clearing `.ref/` when available), Postgres-backed server tests (`DATABASE_URL` not set), `web-rs/` / `desktop/` checks (unmodified).

## Full-app bug-fix sweep, 12-language READMEs & support links (2026-12-08)

Shipped across server, frontend, OBS sources, download site, release notes, and documentation:
- **Identity confirmation & first-launch flow (Option B)**:
  - `crates/storm-codex-server/src/standalone/identity.rs`, `players/{identity,api}.rs`, `read.rs`: `GET /api/standalone/identity` returns persisted `confirmed_identity` entries even after a folder is dropped; `GET /api/matches/{id}` emits `perspective_toon`; player-identity suggestions exclude `confirmed_identity` and standalone verified handles.
  - `web-rs/core/src/{standalone,session,dashboard}.rs`, `web-rs/sources/src/sessions.rs`, `web-rs/app/src/{ui,standalone}.rs`, `web-rs/app/src/pages/{admin,match_detail,setup,welcome}.rs`: **Add to My Identity** / **Remove** serialize against the 3 s identity poll (`poll_epoch` + `mutating`), confirm/unconfirm the `ToonHandle` **and** symmetrically sync detected alias(es) into `operator_names` (`PUT /api/admin/settings`), display all aliases per folder (falling back to the toon handle if nameless), mount `FolderIdentities` inside Admin → Section 01 ("My identity") instead of duplicating under "This PC", wire `perspective_toon` into Match Detail, Session, and OBS session sources, and mark setup complete on **Open Settings** / **Matches** exits. Updated `web-rs/app/tests/confirmed-identity.cjs`.
- **Server routing & data fixes**:
  - `crates/storm-codex-server/src/main.rs`: exempted `/hero/*` routes from the dotted-asset 404 filter so `/hero/E.T.C.`, `/hero/D.Va`, `/hero/Sgt.%20Hammer`, and `/hero/Lt.%20Morales` serve the SPA shell directly (regression test `v2_page_handler_serves_dotted_hero_routes_and_rejects_missing_assets`).
  - `crates/storm-codex-server/src/lobby/enrich.rs`: selected `mp.win AS my_win` (prioritizing verified `owner_toons`) and used `cr.my_win` for `wins_against` (fixing inverted opponent win counts).
  - `crates/storm-codex-server/src/read.rs`: raised `GET /api/matches` max `limit` from `200` to `5,000`; added `404 unknown_player` on `GET /api/players/{toon}` for absent handles.
  - `crates/storm-codex-server/src/refdata/mod.rs` & `web-rs/core/src/{heroes,patchnotes,aggregates}.rs` & `web-rs/app/src/pages/{patch,hero_changes}.rs`: added canonical `heroName` to patch TOC entries (`Dim::canonical_name` fallback + post-render `#anchor` scroll), excluded PTR patches from Hero Changes, switched Timeline to offset-based pagination past 300 entries, and memoized `<For>` rows so open `<details>` stay expanded.
  - `crates/storm-codex-server/src/insights/api.rs`: switched `/api/compare` display names to current dated names (`current_names_batch`).
- **Frontend, Replay 2D, OBS Sources, Cast, Scouting & Overlay Builder**:
  - Guarded async/timer signal writes with `try_set`/`try_update` and generation counters across `admin`, `match_detail`, `player_identity`, `replay`, `cast/*`, `scouting_report`, `standalone`, `ui`, and `welcome`.
  - Surfaced hidden errors across `admin`, `hero`, `heroes`, `maps`, `leagues`, `synergies`, `trends`, `patches`, `hero_changes`, `match_insights`, `replay` (clip export + guarded calibration save), `scouting`, `scouting_report`, and `cast/draft`.
  - Fixed `<select prop:value>` desyncs (`matches`, `ui::AggFilterBar`, `hero_changes`, `replay`, `cast/{mod,workspace,rail,draft}`, `overlay_builder/{mod,inspector}`), `hero.rs` reactive "See games" link & `map=null` guard, `hero`/`synergies`/`trends` `fetch_operator_stats`, `match_detail` empty chat transcript & dead anchor chips, `player.rs` double-navigation guard, `patchui.rs` date formatting, `chat`/`players` URL-to-input sync, `live.rs` transient-error preservation & Space scroll guard, `replay.rs` cold-cache/revisioned portrait preloading, `cast` `ScenePreview` `?skin=` forwarding & `ReplayPanel` interval typing, `scouting_report` `:id`-change reset & flash-free loading, and `sources` (`nemesis` race fix, `frame`/`patch_banner` reconnect/poll refresh).
- **12-language READMEs & Buy Me a Coffee (`https://buymeacoffee.com/matella`)**:
  - Added 10 localized READMEs (`README.{de,es,es-MX,it,pl,pt-BR,ru,ko,zh-Hans,zh-Hant}.md`) and refreshed `README.md` / `README.fr.md` with Windows + macOS (`v0.3.1`) instructions and a 12-language switcher.
  - Added the support link in the app sidebar (`nexus.support` in all 12 `web-rs/i18n/*.json`), download site (`site/index.html`, `scripts/build-pages.py`, all 12 `site/i18n/*.json`), GitHub release notes (`scripts/release-notes.py`, keeping `render_plain()` link-free), and all 12 READMEs.
- **Round 2 deep audit fixes (server, desktop/macOS, supervisor, watcher, frontend, OBS, GitHub Pages)**:
  - **Server**: updated `refdata/tests.rs` `tableOfContents` assertion for `heroName`; prevented duplicate confirmed identity rows in `standalone/identity.rs` when `name_history` is empty; tightened `standalone/api.rs::is_app_origin` to reject port-80 loopback `Origin` when bound to a non-80 port and publish updated `folders`/`phase` immediately on `PUT /api/standalone/folders`; returned `500` on `Outcome { status: "error" }` and reset `parse_attempts = 0` on failed re-uploads in `upload.rs`; acquired `LOCK TABLE matches IN ROW EXCLUSIVE MODE` before `talent_lookup` in `project.rs` (closing the reference-activation hero-repair lock race); restricted `series_bans` to `Format::Fearless` in `draft/{mod,api}.rs` and recomputed Fearless bans on `remove_game`/`move_game` in `draft/replay.rs` (with unit tests); added `DISTINCT ON` / verified-toon priority to `goal.rs`, `read.rs` (`synergies`, `list_maps`), `manage.rs` (`trends`), and `insights/api.rs` (`early_leads`, plus `YYYY-MM-DD` dates); excluded PTR from `/api/hero/{hero}/patches` and normalized/validated `account`/`result` in `read.rs`; returned empty body on `204` + write-lock re-check in `lobby/api.rs`; broadcast `live.updated` on `Status::Unreadable` in `live/api.rs`; marked failed standalone reprocesses with `error_class = 'reprocess_failed'` in `admin.rs` so manual reprocess retries them.
  - **Desktop / Supervisor / Watcher**: registered macOS `.on_download(...)` in `desktop/src/main.rs` so WKWebView downloads/exports save to Downloads instead of cancelling; added Unix stdin-pipe parent-death shutdown (`STORM_PARENT_STDIN_EOF=1`) across `desktop/src/supervise.rs` and `crates/storm-codex-server/src/main.rs`; matched moved-bundle `postgres` processes by exe name + `-D <data_dir>` in `storm-codex-supervisor/src/postgres.rs` (with unit test); skipped `.tmp-*` archive temp files in `desktop/src/backup.rs`; added `InstallOutcome::LoadFailed` in `desktop/src/{updater,commands}.rs` so pre-stop payload read failures leave the stack running; made `watch::start` per-folder resilient and restarted watches on every Rescan + deferred retry for files skipped in the 2 s grace window in `standalone/orchestrator.rs`; restored `dirty` on rollback + added async `Ledger::record_async` in `ledger.rs`; propagated response body read errors in `watcher/src/upload.rs`.
  - **Frontend / OBS / GitHub Pages**: fixed `FolderIdentities` cross-route mutation lock, disabled all buttons while busy, and surfaced `PUT /api/admin/settings` errors in `ui.rs`; fixed disposed-signal panics in `admin.rs` (`refresh`, `reprocess`) and `match_detail.rs` (`copy`/`flash`) and skipped unchanged team-league blurs in `admin.rs`; added `prop:value` to `cast/pool.rs` and `records.rs` selects; deferred `checked.set` and guarded timer with generation counter in `sources/src/recordflash.rs`; displayed desktop `app_version` in `ThisPc` (`standalone.rs`); wrapped `<Onboarding>` / `<WhatsNew>` dialog padding in inner `<div>` (`layout.rs`); added `url_safe` + `on:error` fallback on OBS Cast team logos (`overlay/src/cast.rs`); localized first-replay map name (`welcome.rs`); preserved `#hash`, added storage-blocked English fallback, and restored `<summary>` focus on `Escape` in `site/platform.js`.
- **Docs (Rule no. 0)**: Updated `docs/spec/05-api.md`, `docs/spec/08-frontend.md`, `docs/spec/09-operations.md`, and `docs/STATUS.md`.
- **Verified**:
  - Root workspace: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --quiet` (**651 passed**, 0 failed, 11 Postgres-gated ignored).
  - Desktop: `cargo fmt --manifest-path desktop/Cargo.toml --check`, `cargo clippy --manifest-path desktop/Cargo.toml --all-targets -- -D warnings`, `cargo test --manifest-path desktop/Cargo.toml --quiet` (**77 passed**, 0 failed, 1 ignored).
  - Frontend (`web-rs/`): `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo clippy --target wasm32-unknown-unknown --workspace -- -D warnings`, `cargo test --quiet` (**310 passed**, 0 failed).
  - Release Trunk builds & size gates: `overlay` **233,371 B** gzip (< 300,000), `sources` **279,224 B** gzip (< 300,000), `app` **1,272,743 B** br (< 1,350,000); `scripts/vendor-fonts.sh` ok.
  - Scripts, JS & i18n: `node --check site/platform.js`, `python3 -m unittest discover -s scripts -p 'test_*.py'` (**113 passed**), `prose-baseline-check.py` (0 lost, 0 unlisted), `prose-scan.py --mode lint` (`i18n lint: ok`, 10/10 catalogs `1844/1844 (100%)`), `emit-obs-catalogs` (0 drift).
  - Not run / blocked locally: Postgres-backed server integration tests (`DATABASE_URL` not set), Playwright browser test (`web-rs/app/tests/confirmed-identity.cjs` requires live server + browser harness).

## CI & release pipeline fixes and optimizations (2026-12-08, branch `chore/optimize-ci-pipelines`)

Audited and optimized all 4 GitHub Actions workflows (`.github/workflows/{ci,release-desktop,auto-draft-desktop,pages}.yml`):
- **`ci.yml` + `scripts/check-web-rs-size.sh`**:
  - Fixed `check-migrations.sh` failing on `workflow_dispatch` (empty `github.event.before`) and moved `github.base_ref`/`github.event.before` out of `run:` into `env:`.
  - Added PR-only `concurrency` cancellation (preserving `main`/`v*` runs) and explicit `timeout-minutes` on every job.
  - Added path-change detection in `checks` so Windows `desktop` and macOS `desktop-macos` run only when PRs touch desktop/supervisor/watcher/migration/Cargo/`ci.yml` files (and always run on `main`, `v*`, and `workflow_dispatch`).
  - Cached the pinned HotsPatchNotes reference dataset in `rust` keyed on `desktop/referential-pin.txt`.
  - Added Node `zlib.brotliCompressSync` fallback in `scripts/check-web-rs-size.sh`, eliminating `sudo apt-get install -y brotli` (~15–20 s saved per run).
- **`release-desktop.yml`**:
  - Extracted shared uncached `build-web` job on `ubuntu-latest` (SHA-256 verified Linux Trunk `0.22.2`), removing ~9 min of duplicate WASM builds from both `build-windows` and `build-macos` (saving ~85 macOS-weighted minutes per release while preserving zero build cache and all supply-chain rules).
  - Added `timeout-minutes` on all 4 jobs.
- **`auto-draft-desktop.yml` & `pages.yml`**:
  - Added `paths-ignore` for doc/site-only pushes and Cargo/Postgres caches on the unsigned dev-only `auto-draft-desktop.yml` preview (~24 min → ~6–8 min), plus `timeout-minutes` on both workflows.
- **`storm-codex-supervisor` (macOS reliability)**:
  - Fixed intermittent `UnknownPostmaster` race after a hard kill on macOS (`crates/storm-codex-supervisor/src/postgres.rs`, `tests/postgres_it.rs`): `inspect_postmaster` treats `Zombie`/`Dead` as stale, `process_confirmed_dead` checks macOS `sysctl KERN_PROC_PID` `SZOMB` for unreaped zombies (added unit test `zombie_process_is_stale`), and `hard_kill` waits for `ESRCH` on Unix.
- **Docs (Rule no. 0)**: Updated `docs/spec/09-operations.md` and `docs/STATUS.md`.

## Archive spike removal & unused i18n key retirement (2026-12-07, branch `chore/remove-spikes-and-unused-i18n-keys`)

Operator-approved cleanup follow-up to PR #151:
- **Removed `spike/`** (`spike/frontend-rust/`, `spike/bench-dotnet/`, `spike/storm-decode/`, benchmark scripts) and updated workspace excludes/ignores/docs (`Cargo.toml`, `desktop/Cargo.toml`, `.gitignore`, `.dockerignore`, `docs/spec/{README,01-architecture,09-operations}.md`).
- **Retired 3 unused i18n keys** (`nav.tools`, `standalone.exporting`, `standalone.importing`) from all 12 `web-rs/i18n/*.json` catalogs (`en.json`: 1,846 → 1,843 keys) and removed their 3 retired strings from `web-rs/tests/prose-baseline.txt` (`2,391 → 2,388`).

## Dead-code & slop cleanup (2026-12-07, branch `chore/cleanup-dead-code`)

Audited all 30 PostgreSQL tables, Cargo dependencies across all 3 workspaces, i18n catalogs, and internal Rust public APIs:
- **Removed 9 dead `pub` functions** (zero production callers): `net::{skin_from_search, start_live}`, `castctl::cast_map_options`, `patchnotes::filter_heroes` (test moved directly onto `filter_heroes_labeled`), `route::{query_has, legacy_redirect}`, `standalone::BackupAction::busy_label`, `cast::series::Series::display_name`, and `draft::DraftState::{active_side, seed_series}` (tests updated to assert directly on `current_step`/`side_of` and `series_bans`).
- **Removed stale `#[allow(dead_code)]`** on `RawStreams::replay` in `crates/storm-stats/src/process/mod.rs` (actively used by `process/messages.rs`).
- **Audited & kept**: all 30 PostgreSQL tables are actively referenced in production code (zero dead tables), zero unused Cargo dependencies across all 3 workspaces; flagged archived `spike/` directories and 3 baseline-locked i18n keys (`nav.tools`, `standalone.{exporting,importing}`) for operator decision.

## GitHub security & CodeQL hardening (2026-12-07, branch `fix/github-security-codeql`)

- **Resolved all 7 `rust/path-injection` CodeQL alerts (`#25`–`#31`) at the root (`crates/storm-codex-server/src/{raw,replay2d}.rs`)**: `get_raw` and `get_replay2d` reject non-positive match IDs upfront and derive their cache filenames from the Postgres-returned `match_id` (`SELECT match_id, archived_path FROM uploads WHERE match_id = $1 ...`) rather than formatting the raw HTTP `Path(id)` directly into disk paths.
- **Updated `SECURITY.md`**: reflects both Windows and macOS standalone desktop builds (loopback binding + minisign vs OS code signing/notarization).
- **CodeQL false positives (`#23` in `rank.rs:194`, `#24` in `scouting/analysis.rs:187`)**: confirmed `serde_json` deserialization behind auth, `DefaultBodyLimit`, and domain validation; dismissed via GitHub Code Scanning API with audit comments.

## Desktop version bump to 0.3.0 (2026-12-07, branch `chore/desktop-bump-0.3.0`)

Version bump for the `desktop-v0.3.0` dual-platform release (`chore(desktop): bump version to 0.3.0`): `desktop/tauri.conf.json`, `desktop/Cargo.toml`, and `desktop/Cargo.lock` (synced via `cargo update --manifest-path desktop/Cargo.toml --offline -p storm-codex-desktop --precise 0.3.0`) — no contract change.

Bundles everything merged since `desktop-v0.2.0`, including:
- Universal macOS desktop app (`x86_64` Intel + `arm64` Apple Silicon, macOS 12+) with bundled universal Postgres 17.12-2, macOS replay folder detection, menu/Dock integration, and `desktop-macos` CI (`#146`);
- Unified dual-platform `release-desktop.yml` (Windows NSIS `.exe` + Universal macOS `.dmg` + unified `latest.json`) and dual-platform GitHub Pages download site (`#147`);
- 3-lockfile RustSec audit coverage and safe dependency refreshes (`#145`).

**Next step**: Merge PR once CI is green, run a signed `workflow_dispatch` draft release dry-run to validate both Windows and Universal macOS artifacts, and ask the operator to approve cutting the live `desktop-v0.3.0` tag.

## Universal macOS app — PR 2: dual-platform release workflow & GitHub Pages download site (2026-12-07, branch `feat/macos-universal-release`)

Approved spec: `docs/specs/2026-12-07-macos-universal-app-design.md` (target release: `0.3.0`, PR 2 of 3).

Shipped:
- **Release pipeline (`.github/workflows/release-desktop.yml`)**: refactored into 3 jobs (`build-windows`, `build-macos`, `publish`), scoping `contents: write` strictly to `publish`. Added SHA-256-pinned macOS prebuilt Trunk (`0.22.2`) and Tauri CLI (`2.13.0`), universal `storm-codex-server` (`aarch64-apple-darwin` + `x86_64-apple-darwin` via `lipo` + ad-hoc `codesign` + `check-macho-imports.sh`), `cargo tauri build --target universal-apple-darwin --config tauri.macos.bundle.conf.json` (with ad-hoc signing fallback `APPLE_SIGNING_IDENTITY=-` when optional Apple Developer ID secrets are unset, plus universal/codesign verification), and unified `latest.json` (`windows-x86_64`, `darwin-aarch64`, `darwin-x86_64`).
- **Download site (`scripts/build-pages.py`, `scripts/test_build_pages.py`, `site/index.html`, `site/style.css`)**: backwards-compatible with Windows-only releases (`0.2.0`) and dual-platform Windows + Universal macOS releases (`0.3.0+`), validating minisign signatures across all published targets and rendering both download buttons with Gatekeeper/SmartScreen notes.
- **Docs**: `docs/spec/09-operations.md` (Rule no. 0) and `docs/STATUS.md`.

**Checks passed locally**:
- Ruby Psych YAML parse + `bash -n` on all `build-macos` and `publish` workflow steps.
- `python3 -m unittest discover -s scripts -p 'test_build_pages.py'` (9/9 passed).
- `python3 -m unittest discover -s scripts -p 'test_release_notes.py'` (16/16 passed).
- `python3 scripts/prose-baseline-check.py` (`lost: []`).
- Live `python3 scripts/build-pages.py --repo matella/storm-codex --out /tmp/test-pages-check` against published `desktop-v0.2.0` (backward-compatibility verified).

**Next step**: Merge PR 2 once CI is green, bump desktop version to `0.3.0` (PR 3), and run a signed `workflow_dispatch` draft release dry-run to verify both Windows `.exe` and Universal macOS `.dmg` before asking the operator to approve the live `desktop-v0.3.0` tag.

## Universal macOS app — PR 1: runtime, universal Postgres fetcher, icons and CI (2026-12-07, branch `feat/macos-universal-foundation`)

Approved spec: `docs/specs/2026-12-07-macos-universal-app-design.md` (target release: `0.3.0`, PR 1 of 3).

Shipped:
- **macOS Postgres 17.12-2 universal pin & verification**: `desktop/postgres-macos-pin.txt` (`448,842,681` bytes, SHA-256 verified), `scripts/fetch-postgres-macos.sh` (safe zip/symlink check, strips `lib/*.a`, `pgxs`, and unused LanguagePack `plperl`/`plpython3`/`pltcl` dylibs), and `scripts/check-macho-imports.sh` (verifies all 173 universal `x86_64` + `arm64` Mach-O files resolve every non-system dylib inside `lib/`).
- **macOS runtime & shell ergonomics**:
  - `crates/storm-codex-watcher/src/detector.rs`: detects `~/Library/Application Support/Blizzard/Heroes of the Storm/Accounts` on macOS (plus `Documents` fallback) with unit test.
  - `desktop/src/supervise.rs`: platform-appropriate `SERVER_ENV_PASSTHROUGH` (`HOME`, `TMPDIR`, `PATH`, `RUST_LOG` on Unix) with real child-process allow-list test (`child_process_inherits_no_unlisted_variable_unix`).
  - `desktop/src/main.rs`: minimal macOS app/Edit menu (`Cmd+Q` and `WKWebView` clipboard shortcuts), `RunEvent::Reopen` to restore hidden window on Dock click, and clean stack stop on explicit `Cmd+Q` / Quit.
  - `desktop/icons/icon.icns` (added to `desktop/tauri.conf.json`) and `desktop/tauri.macos.bundle.conf.json` (macOS 12+ minimum, `dmg`/`app` targets).
- **CI**: added `desktop-macos` (`macos-latest`) job in `.github/workflows/ci.yml` running format, strict clippy, and real-Postgres tests for `desktop` and `storm-codex-supervisor`.
- **Docs**: `docs/specs/2026-12-07-macos-universal-app-design.md`, `docs/spec/09-operations.md`, `docs/STATUS.md`.

**Checks passed locally (macOS)**:
- `scripts/fetch-postgres-macos.sh` + `scripts/check-macho-imports.sh`: `ok (173 universal Mach-O files verified)`.
- `cargo fmt --all -- --check`, `cargo fmt --manifest-path desktop/Cargo.toml --check`.
- `cargo clippy --workspace --all-targets -- -D warnings`, `cargo clippy --manifest-path desktop/Cargo.toml --all-targets -- -D warnings`.
- `cargo test -p storm-codex-watcher` (27 passed, 0 failed).
- `PG_BIN_DIR=/tmp/storm-pg-macos/bin cargo test --manifest-path desktop/Cargo.toml -- --include-ignored` (78 passed, 0 failed).
- `PG_BIN_DIR=/tmp/storm-pg-macos/bin cargo test -p storm-codex-supervisor -- --include-ignored --test-threads=1` (15 unit + 26 real-Postgres IT passed, 0 failed).

**Next step**: Merge PR 1 once CI (`desktop` + `desktop-macos` + all checks) is green, then implement PR 2 (unified Windows + macOS `release-desktop.yml` and GitHub Pages download site).

## Security & dependency audit refresh (2026-12-07, branch `chore/security-deps-audit`)

- **CI RustSec coverage (`.github/workflows/ci.yml`, `docs/spec/09-operations.md`)**: expanded the `audit` job to run `cargo audit` on all three workspace lockfiles (`Cargo.lock`, `web-rs/Cargo.lock`, and `desktop/Cargo.lock`) rather than root `Cargo.lock` alone.
- **Stale advisory cleanup (`.cargo/audit.toml`)**: removed `RUSTSEC-2023-0071` (`rsa`), which is no longer present in any lockfile; retained `RUSTSEC-2026-0459` (`libsqlite3-sys`, still present via `sqlx-sqlite` in root `Cargo.lock` and uncompiled for any target).
- **Safe crate refreshes (`Cargo.lock`, `web-rs/Cargo.lock`, `desktop/Cargo.lock`)**: updated compatible patch/minor crates (`rustls 0.23.48`, `brotli 9.1.5`, `serde_json 1.0.157`, `getrandom 0.4.4`, `memchr 2.8.4`, `auto-launch 0.6.1`, `muda 0.22.2`, `polling 3.12.0`, `async-process 2.6.0`, etc.). Deliberately held `ureq` at `3.5.2` because `ureq 3.6.0` introduces `aws-lc-sys` + `cmake` (not installed in `Dockerfile`'s `rust:1-slim` stage).
- **Baseline hygiene (`web-rs/tests/prose-reclassified.txt`)**: removed the stale `"HTTP {}"` entry flagged by `prose-baseline-check.py`.

## Desktop version bump to 0.2.0 (2026-12-07, branch `chore/desktop-bump-0.2.0`)

Version bump for the `desktop-v0.2.0` release (`chore(desktop): bump version to 0.2.0`): `desktop/tauri.conf.json`,
`desktop/Cargo.toml`, and `desktop/Cargo.lock` (synced via `cargo update --manifest-path desktop/Cargo.toml --offline -p storm-codex-desktop --precise 0.2.0`) — no contract change.

Bundles everything merged since `desktop-v0.1.7`, including:
- Nexus UI rollout, replay review, and desktop update improvements (`#126`);
- Full 12-language internationalisation programme (Plans 1–5 + Sweeps 1–8: `#109`, `#124` breaking API error-code contract, `#125`, `#128`–`#143`), localized game vocabulary, per-bundle OBS catalogs, Butler brief localization, and the aligned `/setup` first-run wizard;
- Discoverable match chat & cross-match chat search (`#108`), backup/shutdown/security/performance hardening (`#117`, `#123`).

**Next step**: Merge PR once CI is green, push annotated tag `desktop-v0.2.0` to trigger `release-desktop.yml` (and follow-up `pages.yml`).

## Internationalisation — best-effort sweep 8 & programme completion (2026-12-07, branch `i18n-sweep-8`)

Translated the 3 final `/setup` keys added by PR #142 (`setup.change_later_desktop`, `setup.change_later_web`, `setup.show_me_around`) into all ten `best-effort` catalogs (`de`, `es`, `es-MX`, `it`, `pl`, `pt-BR`, `ru`, `ko`, `zh-Hans`, `zh-Hant`), bringing all twelve shipped UI languages to **100%** coverage (`1,846/1,846` keys) with an empty allowlist work queue (**0** entries; only the 4 `@permanent` entries remain). All ten best-effort catalogs remain machine-translated and **unreviewed**.

**Checks passed**:
- `scripts/prose-scan.py --mode lint` (`i18n lint: ok`, all 10 best-effort catalogs at `1846/1846 (100%)`).
- `scripts/prose-scan.py --mode emit-obs-catalogs --manifest web-rs/i18n/manifest.json --out web-rs/i18n-obs` (zero drift).
- `scripts/prose-baseline-check.py` (`lost: []`).
- `web-rs/`: `cargo test` (309 passed, 0 failed — includes runtime JSON parser checks on all 12 full catalogs and all 24 OBS subset catalogs).

**Not run locally**: full Trunk builds, Postgres DB tests, `cargo audit`, Windows `desktop` job (catalog-only change; verified in PR CI).

**Next step**: Merge `i18n-sweep-8` once CI is green, then report full i18n programme completion (Plans 1–5) to the operator and confirm before closing tracking issue `#107` (plus manual Windows gaming-PC installer + live OBS acceptance).

## Internationalisation — plan 5: first-run setup wizard alignment (2026-12-07, branch `i18n-5-first-run-wizard`)

Plan `docs/plans/2026-12-07-i18n-5-first-run-wizard.md`, closing the three operator-approved D7/D8 gaps on `/setup` plus two Plan 4 browser-verified fixes, built on `origin/main` (`8721112`, PR #141).

Shipped:
- **Step 1 non-blocking (`web-rs/app/src/pages/setup.rs`)**: Step 1 (`Language`) renders immediately without waiting behind `/api/standalone/status`; a lightweight `setup.detecting` status appears inline in the footer until detection resolves, and only deep links to later steps wait for `standalone.known`.
- **`setup_done` with legacy `onboarding_done` compatibility (`web-rs/core/src/route.rs`, `web-rs/app/src/layout.rs`, `web-rs/app/src/pages/setup.rs`)**: Added `SETUP_DONE_KEY = "setup_done"` and pure `route::first_run_pending_from`; `first_run_pending()` and `WhatsNew` accept either `setup_done` or legacy `onboarding_done` so upgraders skip `/setup`, while completion/skip writes `setup_done`.
- **Step 5 Ready CTA, change-later guidance & `NoFolders` redirect (`web-rs/core/src/{route,standalone}.rs`, `web-rs/app/src/{layout,standalone,pages/setup}.rs`)**:
  - Exposed `TourTrigger(RwSignal<bool>)` from `Layout` and added **"Show me around first"** (`setup.show_me_around`) on Step 5 to complete setup, open `/`, and show the `<Onboarding />` guided-tour dialog.
  - Added explicit change-later guidance (`setup.change_later_desktop` pointing to Admin → This PC, `setup.change_later_web` pointing to Admin).
  - Added `standalone::startup_target` and query-aware `route::startup_redirect` so `Phase::NoFolders` redirects to `/setup?step=folders` (preserving `?lang=` when present) while import/disk-full phases open `/welcome`.
- **Plan 4 browser-verified fixes**: Passed `&[("count", ...)]` to `t_plural` in `web-rs/app/src/pages/matches.rs` (`common.games_count`) and `web-rs/app/src/pages/session.rs` (`common.small_sample_hint`), and updated `scouting.kicker` in `web-rs/i18n/fr.json` to `"Storm Codex · repérage"`.
- **Catalogs**: Added 3 keys (`setup.change_later_desktop`, `setup.change_later_web`, `setup.show_me_around`) to `web-rs/i18n/{en,fr}.json` (`en.json` now **1,846 keys**).
- **Docs**: `docs/plans/2026-12-07-i18n-5-first-run-wizard.md`, `docs/spec/08-frontend.md`, and `docs/STATUS.md`.

Measured final bundle sizes (deltas vs `46bd1dc`):
- `overlay`: **231,668 B gzip** (cap 300,000; +13,911 B vs 217,757 B)
- `sources`: **279,095 B gzip** (cap 300,000; +16,530 B vs 262,565 B)
- `app`: **1,260,005 B br** (cap 1,350,000 — 89,995 B headroom; +141,994 B vs 1,118,011 B)

**Checks passed**:
- Python & i18n: `prose-scan.py --mode lint` (`i18n lint: ok`, 0 work-queue files; best-effort catalogs `1843/1846 (99%)` pending Sweep 8), `prose-baseline-check.py` (`lost: []`), `emit-obs-catalogs` clean, all 5 Python unit test suites (`test_prose_scan.py` 67 OK, `test_gen_pseudo_locale.py` 10 OK, `test_prose_baseline_check.py` 10 OK, `test_build_pages.py` 7 OK, `test_release_notes.py` 16 OK).
- Frontend (`web-rs/`): `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo clippy --target wasm32-unknown-unknown --workspace -- -D warnings`, `cargo test` (309 passed, 0 failed), `trunk build --release` (`overlay`, `sources`, `app`) + all 3 `scripts/check-web-rs-size.sh` gates.
- Root workspace: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (DB tests skipped locally without `DATABASE_URL`; verified in PR CI).
- Browser check (static SPA at 1,024×800): clean storage `/` → `/setup` with Step 1 immediately rendered; French switch → `<html lang="fr-FR">`; Ready step shows change-later note + "Faire le tour d’abord"; clicking it opens `<Onboarding />` modal over `/` and persists `setup_done`; revisiting `/v2/?lang=fr` stays on `/`; `/v2/matches?lang=fr` renders `"0 partie · filtré"`; `/v2/scouting?lang=fr` renders `"STORM CODEX · REPÉRAGE"`.

**Not run locally**: Postgres DB tests (no local Postgres; verified in PR CI), `cargo audit`, Windows `desktop` job (verified in PR CI), real Windows gaming-PC installer & live OBS check (manual operator acceptance).

**Next step**: Open and squash-merge Plan 5 PR once CI is green, then open and squash-merge Sweep 8 (`i18n-sweep-8`, 3 keys already staged → all 12 languages at 1,846/1,846 = 100%) and report programme completion to the operator (asking before closing #107).

## Internationalisation — best-effort sweep 7: cast control room, scouting and overlay builder keys (2026-12-07, branch `i18n-sweep-7`)

Translated the 441 keys added by PR #140 (including 12 CLDR plural bases) into all ten `best-effort` catalogs (`de`, `es`, `es-MX`, `it`, `pl`, `pt-BR`, `ru`, `ko`, `zh-Hans`, `zh-Hant`), bringing all twelve shipped UI languages to **100%** coverage across the entire front-end (`1,843/1,843`). All ten best-effort catalogs remain machine-translated and **unreviewed**.

**Checks passed**:
- `scripts/prose-scan.py --mode lint` (`i18n lint: ok`, all 10 best-effort catalogs at `1843/1843 (100%)`).
- `scripts/prose-scan.py --mode emit-obs-catalogs --manifest web-rs/i18n/manifest.json --out web-rs/i18n-obs` (zero drift).
- `scripts/prose-baseline-check.py` (`lost: []`).
- `web-rs/`: `cargo test` (306 passed, 0 failed — includes runtime JSON parser checks on all 12 full catalogs and all 24 OBS subset catalogs).

**Not run locally**: full Trunk builds and server/desktop CI (catalog-only change; verified in PR CI).

**Next step**: Merge `i18n-sweep-7` once CI is green, run Plan 4 browser verification across `en`/`fr`/`de`/`pl`, then implement Plan 5 (`/setup` D7/D8 alignment).

## Internationalisation — plan 4 PR 6: cast control room, scouting and overlay builder extraction (2026-12-07, branch `i18n-4-cast-scouting-builder`)

Plan `docs/plans/2026-12-06-i18n-4-extraction.md` (PR 6 of 6 — **final Plan 4 extraction PR**), built on `origin/main` (`5c81220`, PR #139).

Shipped:
- **Cast control room, Scouting & Overlay Builder extraction** (`web-rs/app/src/pages/cast/{api,mod,pool,workspace,rail,draft}.rs`, `web-rs/app/src/pages/{scouting,scouting_report}.rs`, `web-rs/app/src/overlay_builder/{mod,canvas,inspector}.rs`, `web-rs/core/src/{castctl,scouting,reportexport,overlay_layout/wire}.rs`):
  - Extracted 441 UI keys (including 12 CLDR plural bases: `cast.{games,replays,maps_selected,rotating_slides,import_replays,auto_replay_count,auto_game_count,draft_games}.*`, `scouting.{replays_count,excluded_replays,roster_count}.*`, `builder.hidden_count.*`) into `web-rs/i18n/en.json` and `web-rs/i18n/fr.json` (`en.json` now **1,843 keys**).
  - Converted `castctl::SCENES` and `SLIDE_NAMES` to `i18n::Key`, localized `castctl::{scene_label,replay_note,mode_a_hint,next_hint,phase_label}` and `scouting::{ReportStatus::label,upload_label}`, moved `t()`/`t_args()` directly into `core::reportexport`, and kept `overlay_layout/wire.rs`'s server-shared serde validation message annotated with `// i18n-ignore`.
  - Replaced English string-matching state machines with locale-independent enums (`UploadState` in `scouting_report.rs`, `CopyState` in `cast/mod.rs`), and localized `cast/draft.rs` role tabs via `heroes::role_label` while keeping canonical English filter keys.
  - Emptied the `web-rs/i18n-allowlist.txt` work queue from 15 → **0** entries (only the 4 `@permanent` entries remain across the entire front-end workspace) and recorded audited non-UI / CLDR-plural-replaced literals in `web-rs/tests/prose-reclassified.txt`.
- **Docs**: `docs/spec/08-frontend.md` (updated allowlist completion status, bundle sizes, and cleared stale pre-Plan-4 notes) and `docs/STATUS.md`.

Measured bundle sizes: `overlay` **231,661 B gzip** (cap 300,000); `sources` **279,102 B gzip** (cap 300,000); `app` **1,258,328 B br** (cap 1,350,000 — 91,672 B headroom remaining).

**Checks passed**:
- Python & i18n: `prose-scan.py --mode lint` (`i18n lint: ok`, 0 work-queue files left; best-effort catalogs `1402/1843 (76%)` pending Sweep 7), `prose-baseline-check.py` (`lost: []`), `emit-obs-catalogs` clean (zero diff in `web-rs/i18n-obs/`), `test_prose_scan.py` (67 OK), `test_gen_pseudo_locale.py` (10 OK), `test_prose_baseline_check.py` (10 OK), `test_build_pages.py` (7 OK), `test_release_notes.py` (16 OK).
- Frontend (`web-rs/`): `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo clippy --target wasm32-unknown-unknown --workspace -- -D warnings`, `cargo test` (306 passed, 0 failed), `trunk build --release` (`overlay`, `sources`, `app`) + all 3 `scripts/check-web-rs-size.sh` gates.

**Not run locally**: root server tests/clippy, `cargo audit`, Windows `desktop` job (server and desktop untouched; verified in PR CI).

**Next step**: Open and squash-merge PR 6 once CI is green, open and merge Sweep 7 (`i18n-sweep-7`, all 10 locales staged → 1,843/1,843 = 100%), run Plan 4 browser verification across `en`/`fr`/`de`/`pl`, then implement Plan 5 (`/setup` D7/D8 alignment).

## Internationalisation — best-effort sweep 6: match detail, insights, replay, live and patch notes keys (2026-12-07, branch `i18n-sweep-6`)

Translated the 307 keys added by PR #138 (including 11 CLDR plural bases) into all ten `best-effort` catalogs (`de`, `es`, `es-MX`, `it`, `pl`, `pt-BR`, `ru`, `ko`, `zh-Hans`, `zh-Hant`). All ten remain machine-translated and **unreviewed**.

**Checks passed**:
- `scripts/prose-scan.py --mode lint` (`i18n lint: ok`, all 10 best-effort catalogs at `1402/1402 (100%)`).
- `scripts/prose-scan.py --mode emit-obs-catalogs --manifest web-rs/i18n/manifest.json --out web-rs/i18n-obs` (zero drift).
- `scripts/prose-baseline-check.py` (`lost: []`).
- `web-rs/`: `cargo test` (306 passed, 0 failed — includes runtime JSON parser checks on all 12 full catalogs and all 24 OBS subset catalogs).

**Not run locally**: full Trunk builds and server/desktop CI (catalog-only change; verified in PR CI).

**Next step**: Merge `i18n-sweep-6` once CI is green, then execute Plan 4 PR 6 (`i18n-4-cast-scouting-builder`) to empty the allowlist work queue from 15 → 0.

## Internationalisation — plan 4 PR 5: match detail, insights, replay, live and patch notes extraction (2026-12-07, branch `i18n-4-match-live-patches`)

Plan `docs/plans/2026-12-06-i18n-4-extraction.md` (PR 5 of 6), built on `origin/main` (`0d4d6d5`, PR #137).

Shipped:
- **Match detail, insights, 2D replay, live game & patch notes extraction** (`web-rs/app/src/pages/{match_detail,match_insights,live,patches,patch,hero_changes}.rs`, `web-rs/app/src/{replay,matchui,patchui}.rs`, `web-rs/core/src/{matchdetail,livegame,replay2d,patchnotes,card}.rs`):
  - Extracted 307 UI keys (including 11 CLDR plural bases: `match.{levels_ahead,levels_behind,chat_badge_title,copy_lines,chat_speaker_title}.*`, `insights.{buildings_after,camps_after,camps_sub}.*`, `live.{presses_3min,presses_total}.*`, `hero_changes.changes_count.*`) into `web-rs/i18n/en.json` and `web-rs/i18n/fr.json` (`en.json` now 1,402 keys).
  - Converted `matchdetail::COLS` labels and `livegame::SCOPES` labels/notes to `i18n::Key`, localized `matchdetail::{announce_label,ban_phase,target,timeline_events,level_adv,chat_transcript}`, `livegame::{team_name,feed_text}`, `replay2d::{feed_label,feed_aria_label,objective_label,objective_aria_label}`, `card::mode_name`, and added `patchnotes::class_label` for `BUFF`/`NERF`/`REWORK`/`MIXED`/`BUGFIX`.
  - Replaced legacy French aria-labels in `app/src/replay.rs` with English keys in `en.json` and preserved French equivalents in `fr.json`.
  - Removed all 12 files from `web-rs/i18n-allowlist.txt` (work queue down from 27 → **15** entries) and recorded audited non-UI / legacy-French-aria / CLDR-plural-replaced entries in `web-rs/tests/prose-reclassified.txt`.
- **App size budget contract update** (`.github/workflows/ci.yml`, `docs/spec/08-frontend.md`, `docs/spec/09-operations.md`):
  - Raised the `web-rs/dist/app` Brotli cap from `1,250,000 B` (1.25 MB) to **`1,350,000 B` (1.35 MB)** per operator approval (2026-12-07).
- **Docs**: `docs/spec/08-frontend.md`, `docs/spec/09-operations.md`, and `docs/STATUS.md`.

Measured bundle sizes: `overlay` **231,661 B gzip** (cap 300,000); `sources` **279,100 B gzip** (cap 300,000); `app` **1,251,559 B br** (cap 1,350,000 — 98,441 B headroom remaining).

**Checks passed**:
- Python & i18n: `prose-scan.py --mode lint` (`i18n lint: ok`, best-effort catalogs `1095/1402 (78%)` pending Sweep 6), `prose-baseline-check.py` (`lost: []`), `emit-obs-catalogs` clean, `test_prose_scan.py` (67 OK), `test_gen_pseudo_locale.py` (10 OK), `test_prose_baseline_check.py` (10 OK), `test_build_pages.py` (7 OK), `test_release_notes.py` (16 OK).
- Frontend (`web-rs/`): `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo clippy --target wasm32-unknown-unknown --workspace -- -D warnings`, `cargo test` (306 passed, 0 failed), `trunk build --release` (`overlay`, `sources`, `app`) + all 3 `scripts/check-web-rs-size.sh` gates.

**Not run locally**: root server tests/clippy, `cargo audit`, Windows `desktop` job (server and desktop untouched; verified in PR CI).

**Next step**: Open and squash-merge PR 5 once CI is green, open and merge Sweep 6 (`i18n-sweep-6`, all 10 locales staged), then execute Plan 4 PR 6 (`i18n-4-cast-scouting-builder`) to empty the allowlist work queue to 0.

## Internationalisation — best-effort sweep 5: stats, archive, player and session keys (2026-12-07, branch `i18n-sweep-5`)

Translated the 368 keys added by PR #136 (including 12 CLDR plural bases) into all ten `best-effort` catalogs (`de`, `es`, `es-MX`, `it`, `pl`, `pt-BR`, `ru`, `ko`, `zh-Hans`, `zh-Hant`) and regenerated `web-rs/i18n-obs/sources/`. All ten remain machine-translated and **unreviewed**.

**Checks passed**:
- `scripts/prose-scan.py --mode lint` (`i18n lint: ok`, all 10 best-effort catalogs at `1095/1095 (100%)`).
- `scripts/prose-scan.py --mode emit-obs-catalogs --manifest web-rs/i18n/manifest.json --out web-rs/i18n-obs` (clean).
- `scripts/prose-baseline-check.py` (`lost: []`).
- `web-rs/`: `cargo test` (306 passed, 0 failed — includes runtime JSON parser checks on all 12 full catalogs and all 24 OBS subset catalogs).

**Not run locally**: full Trunk builds and server/desktop CI (catalog-only change; verified in PR CI).

**Next step**: Merge `i18n-sweep-5` once CI is green, then finish Plan 4 PR 5 (`i18n-4-match-live-patches`, with the operator-approved 1.35 MB `app` Brotli cap).

## Internationalisation — plan 4 PR 4: stats, archive, player and session extraction (2026-12-06, branch `i18n-4-stats`)

Plan `docs/plans/2026-12-06-i18n-4-extraction.md` (PR 4 of 6), built on `origin/main` (`15b6193`, PR #135).

Shipped:
- **Stats, archive, player & session extraction** (`web-rs/app/src/pages/{heroes,hero,maps,players,synergies,records,compare,trends,chat,leagues,player_identity,player,matches,session}.rs`, `web-rs/app/src/ui.rs`, `web-rs/core/src/{aggregates,dashboard,players,herodetail,heroes,insights}.rs`):
  - Extracted 368 UI keys (including 12 CLDR plural bases such as `common.games_count.*`, `common.small_sample_hint.*`, `patch.{heroes,maps}_count.*`, `chat.{hits,messages_count,truncated_count}.*`, `leagues.{teams,leagues}_count.*`, `maps.count.*`, `hero.changes_sub.*`, `players.found.*`) into `web-rs/i18n/en.json` and `web-rs/i18n/fr.json` (`en.json` now 1,095 keys).
  - Converted `aggregates::MODES`, `dashboard::SEARCH_STATS`, and `players::MONTHS` to `i18n::Key`, added `heroes::role_label` so role filters keep canonical English wire keys while displaying localized role labels, updated `dashboard::mode_fam` to match both English and localized mode labels, and widened `compare::Picker` to `#[prop(into)] String`.
  - Regenerated `web-rs/i18n-obs/sources/{en,fr}.json` (synced with `core::dashboard` / `core::aggregates` keys).
  - Removed all 20 files from `web-rs/i18n-allowlist.txt` (work queue down from 47 → **27** entries).
  - Updated `scripts/prose-baseline-check.py` (with regression test in `scripts/test_prose_baseline_check.py`) so `#`-prefixed tab-separated entries (such as hex colors `#378add`) are parsed as entries rather than comments, and recorded 91 audited non-UI / CLDR-plural-replaced literals in `web-rs/tests/prose-reclassified.txt`.
- **WASM size optimization** (`web-rs/core/src/i18n.rs`, `web-rs/app/index.html`):
  - Marked `i18n::{t, tk, t_args, tk_args, t_plural, substitute}` `#[inline(never)]` and enabled `--converge` in `app`'s `data-wasm-opt-params`, reducing `app` Brotli by 1,492 B (from 1,249,916 B to 1,248,424 B).
- **Docs**: `docs/spec/08-frontend.md` and `docs/STATUS.md`.

Measured bundle sizes: `overlay` **231,661 B gzip** (cap 300,000); `sources` **279,105 B gzip** (cap 300,000); `app` **1,248,424 B br** (cap 1,250,000 — 1,576 B headroom remaining; operator decision requested before PR 5 on raising the cap vs deeper WASM refactor).

**Checks passed**:
- Python & i18n: `prose-scan.py --mode lint` (`i18n lint: ok`, best-effort catalogs `727/1095 (66%)` pending Sweep 5), `prose-baseline-check.py` (`lost: []`), `emit-obs-catalogs` clean, `test_prose_scan.py` (67 OK), `test_prose_baseline_check.py` (10 OK), `test_gen_pseudo_locale.py` (10 OK), `test_build_pages.py` (7 OK), `test_release_notes.py` (16 OK).
- Frontend (`web-rs/`): `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo clippy --target wasm32-unknown-unknown --workspace -- -D warnings`, `cargo test` (306 passed, 0 failed), `trunk build --release` (`overlay`, `sources`, `app`) + all 3 `scripts/check-web-rs-size.sh` gates.

**Not run locally**: root server tests/clippy, `cargo audit`, Windows `desktop` job (server and desktop untouched; verified in PR CI).

**Next step**: Open and squash-merge PR 4 once CI is green, open and merge Sweep 5 (`i18n-sweep-5`) for the 368 new keys across the 10 best-effort catalogs (translations already staged), then proceed with Plan 4 PR 5 (`i18n-4-match-live-patches`) after operator decision on the `app` Brotli cap.

## Internationalisation — best-effort sweep 4: shell, standalone, welcome, admin and core keys (2026-12-06, branch `i18n-sweep-4`)

Translated the 232 keys added by PR #134 (including CLDR plural forms for `welcome.progress.*`, `admin.members.*`, and `admin.matches.*`) into all ten `best-effort` catalogs (`de`, `es`, `es-MX`, `it`, `pl`, `pt-BR`, `ru`, `ko`, `zh-Hans`, `zh-Hant`). All ten remain machine-translated and **unreviewed**.

**Checks passed**:
- `scripts/prose-scan.py --mode lint` (`i18n lint: ok`, all 10 best-effort catalogs at `727/727 (100%)`).
- `scripts/prose-scan.py --mode emit-obs-catalogs --manifest web-rs/i18n/manifest.json --out web-rs/i18n-obs` (zero diff).
- `scripts/prose-baseline-check.py` (`lost: []`).
- `web-rs/`: `cargo test` (306 passed, 0 failed — includes runtime JSON parser checks on all 12 full catalogs and all 24 OBS subset catalogs).

**Not run locally**: full Trunk builds and server/desktop CI (catalog-only change; verified in PR CI).

**Next step**: Merge `i18n-sweep-4` once CI is green, then start Plan 4 PR 4 (`i18n-4-stats`: extract stats pages and shared core aggregates/dashboard/players/heroes/insights, and evaluate `app` Brotli optimization to stay well under the 1,250,000 B cap).

## Internationalisation — plan 4 PR 3: app shell, standalone, welcome, admin and shared core extraction (2026-12-06, branch `i18n-4-shell-admin`)

Plan `docs/plans/2026-12-06-i18n-4-extraction.md` (PR 3 of 6), built on `origin/main` (`c291a41`, PR #133).

Shipped:
- **App shell, standalone, Welcome, Admin & core extraction** (`web-rs/app/src/{layout,main,ui,matchui,patchui,reference,standalone,clip,export,safehtml}.rs`, `web-rs/app/src/pages/{welcome,admin}.rs`, `web-rs/core/src/{standalone,whatsnew,live,net}.rs`):
  - Extracted 232 UI keys (including plural bases `welcome.progress.*`, `admin.members.*`, and `admin.matches.*`) into `web-rs/i18n/en.json` and `web-rs/i18n/fr.json` (`en.json` now 727 keys).
  - Converted `core::whatsnew::Entry` to `i18n::Key` so changelog modals follow the active locale, replaced sentence-spliced standalone ready/backup messages with whole-sentence keys, and widened `SearchSelect`, `AggFilterBar`, `Step`, and `admin::Sec` string props to `#[prop(into)] String` for upcoming page extractions.
  - Removed all 16 files from `web-rs/i18n-allowlist.txt` (work queue down from 63 → **47** entries).
  - Recorded 126 audited non-UI / whole-sentence-replaced literals in `web-rs/tests/prose-reclassified.txt`.
- **Docs**: `docs/spec/08-frontend.md` and `docs/STATUS.md`.

Measured bundle sizes: `overlay` **231,680 B gzip** (cap 300,000); `sources` **278,855 B gzip** (cap 300,000); `app` **1,239,521 B br** (cap 1,250,000 — 10,479 B headroom remaining).

**Checks passed**:
- Python & i18n: `prose-scan.py --mode lint` (`i18n lint: ok`, best-effort catalogs `495/727 (68%)` pending sweep PR), `prose-baseline-check.py` (`lost: []`), `emit-obs-catalogs` clean (zero diff in `web-rs/i18n-obs/`).
- Frontend (`web-rs/`): `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo clippy --target wasm32-unknown-unknown --workspace -- -D warnings`, `cargo test` (306 passed, 0 failed), `trunk build --release` (`overlay`, `sources`, `app`) + all 3 `scripts/check-web-rs-size.sh` gates.

**Not run locally**: root server tests/clippy, `cargo audit`, Windows `desktop` job (server and desktop untouched; verified in PR CI).

**Next step**: Open and squash-merge PR 3 once CI is green, run Sweep PR (`i18n-sweep-4`) for the 232 new keys across the 10 best-effort catalogs, then proceed with Plan 4 PR 4 (`i18n-4-stats`, watching the `app` Brotli cap closely).

## Internationalisation — best-effort sweep 3: OBS sources, overlay and shared core keys (2026-12-06, branch `i18n-sweep-3`)

Translated the 104 keys added by PR #132 (including CLDR plural forms for `obs.takedowns.*` and `obs.queue_summary.*`) into all ten `best-effort` catalogs (`de`, `es`, `es-MX`, `it`, `pl`, `pt-BR`, `ru`, `ko`, `zh-Hans`, `zh-Hant`) and regenerated `web-rs/i18n-obs/`. All ten remain machine-translated and **unreviewed**.

**Checks passed**:
- `scripts/prose-scan.py --mode lint` (`i18n lint: ok`, all 10 best-effort catalogs at `495/495 (100%)`).
- `scripts/prose-scan.py --mode emit-obs-catalogs --manifest web-rs/i18n/manifest.json --out web-rs/i18n-obs` (clean).
- `scripts/prose-baseline-check.py` (`lost: []`).
- `web-rs/`: `cargo test` (306 passed, 0 failed — includes runtime JSON parser checks on all 12 full catalogs and all 24 OBS subset catalogs).

**Not run locally**: full Trunk builds and server/desktop CI (catalog-only change; verified in PR CI).

**Next step**: Merge `i18n-sweep-3` once CI is green, then start Plan 4 PR 3 (`i18n-4-shell-admin`: extract app shell, standalone, welcome, and admin).

## Internationalisation — plan 4 PR 2: OBS sources, overlay and shared core extraction (2026-12-06, branch `i18n-4-obs`)

Plan `docs/plans/2026-12-06-i18n-4-extraction.md` (PR 2 of 6), built on `origin/main` (`ab1f373`, PR #131).

Shipped:
- **100% OBS localization** (`web-rs/sources/src/*`, `web-rs/overlay/src/*`, and shared `web-rs/core/src/{goal,logic,overlay_layout/simulation,review,scenes,session}.rs`):
  - Extracted 104 UI keys (including plural bases `obs.takedowns.*` and `obs.queue_summary.*`) into `web-rs/i18n/en.json` and `web-rs/i18n/fr.json` (`en.json` now 495 keys).
  - Regenerated `web-rs/i18n-obs/{sources,overlay}/*.json` (`overlay/en.json` 2,717 B, `sources/en.json` 5,429 B).
  - Removed all 18 OBS/shared-core files from `web-rs/i18n-allowlist.txt` (work queue down to 63 entries).
- **Scanner & baseline** (`scripts/prose-scan.py`, `scripts/test_prose_scan.py`, `web-rs/tests/prose-reclassified.txt`, `web-rs/tests/prose-baseline.txt`):
  - Fixed `_is_placeholder_name` so empty string literals (`""`) inside an earlier `t_args`/`tk_args` tuple no longer corrupt bracket depth for subsequent placeholder keys (added regression test).
  - Recorded 60 audited non-UI CSS/wire/SVG/parser-token literals in `web-rs/tests/prose-reclassified.txt` and split `"{m}-game {} streak"` into `"{count}-game win streak"` / `"{count}-game loss streak"` in `web-rs/tests/prose-baseline.txt` for grammatical translation.
- **Docs**: `docs/spec/08-frontend.md` and `docs/STATUS.md`.

Measured bundle sizes: `overlay` **231,682 B gzip** (cap 300,000); `sources` **278,854 B gzip** (cap 300,000); `app` **1,234,225 B br** (cap 1,250,000).

**Checks passed**:
- Python & i18n: `test_prose_scan.py` (66 OK), `test_prose_baseline_check.py` (10 OK), `prose-baseline-check.py` (`lost: []`), `prose-scan.py --mode lint` (`i18n lint: ok`, best-effort catalogs `391/495 (78%)` pending sweep PR), `emit-obs-catalogs` clean.
- Frontend (`web-rs/`): `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo clippy --target wasm32-unknown-unknown --workspace -- -D warnings`, `cargo test` (306 passed, 0 failed), `trunk build --release` (`overlay`, `sources`, `app`) + all 3 `scripts/check-web-rs-size.sh` gates.

**Not run locally**: root server tests/clippy, `cargo audit`, Windows `desktop` job (server and desktop untouched; verified in PR CI).

**Next step**: Open and squash-merge PR 2 once CI is green, run Sweep PR (`i18n-sweep-3`) for the 104 new keys across the 10 best-effort catalogs, then proceed with Plan 4 PR 3 (`i18n-4-shell-admin`).

## Internationalisation — best-effort sweep 2: Butler brief (`brief.*`) keys (2026-12-06, branch `i18n-sweep-2`)

Translated the 35 `brief.*` keys added by PR #130 into all ten `best-effort` catalogs (`de`, `es`, `es-MX`, `it`, `pl`, `pt-BR`, `ru`, `ko`, `zh-Hans`, `zh-Hant`) and regenerated `web-rs/i18n-obs/`. All ten remain machine-translated and **unreviewed**.

**Checks passed**:
- `scripts/prose-scan.py --mode lint` (`i18n lint: ok`, all 10 best-effort catalogs at `391/391 (100%)`).
- `scripts/prose-scan.py --mode emit-obs-catalogs --manifest web-rs/i18n/manifest.json --out web-rs/i18n-obs` (clean).
- `scripts/prose-baseline-check.py` (`lost: []`).
- `web-rs/`: `cargo test` (306 passed, 0 failed — includes runtime JSON parser checks on all 12 full catalogs and all 24 OBS subset catalogs).

**Not run locally**: full Trunk builds and server/desktop CI (catalog-only change; verified in PR CI).

**Next step**: Merge `i18n-sweep-2` once CI is green, then start Plan 4 PR 2 (`i18n-4-obs`: extract `sources`, `overlay`, and shared core OBS modules).

## Internationalisation — plan 4 PR 1: scanner enhancements, OBS per-bundle catalogs (D-L4), and Butler brief (D9) (2026-12-06, branch `i18n-4-prereqs`)

Plan `docs/plans/2026-12-06-i18n-4-extraction.md` (PR 1 of 6), built on `origin/main` (`aa5b345`, PR #129).

Shipped:
- **Scanner & baseline tooling** (`scripts/prose-scan.py`, `scripts/prose-baseline-check.py`, `web-rs/tests/prose-reclassified.txt`):
  - Suppressed closure/expression-computed non-prose markup attributes inside `view!` (`class=`, `style=`, `to=`, `class:*=`, `prop:*=`, `attr:*=`; `on:*=` event handlers stay linted), added storage/image plumbing to `NON_PROSE_FNS`, added `// i18n-ignore` opt-out for non-UI plumbing, and suppressed placeholder-name literals inside `t_args`/`t_plural`/`tk_args` slices.
  - Added `--mode emit-obs-catalogs` to generate deterministic per-bundle subset catalogs for `sources` and `overlay` from `web-rs/i18n/manifest.json`.
  - Updated `prose-baseline-check.py` to accept reviewed location reclassifications in `web-rs/tests/prose-reclassified.txt` (112 audited CSS/SVG/storage entries added) and match baseline `format!` strings whose placeholders were named when moved to `en.json`.
- **D-L4 OBS per-bundle catalogs** (`web-rs/core`, `web-rs/sources`, `web-rs/overlay`, `web-rs/i18n-obs/`, `.github/workflows/ci.yml`):
  - Gated full `en.json` embedding behind `storm-web-core` default feature `embed-en`; `sources` and `overlay` set `default-features = false`, embed their own generated `web-rs/i18n-obs/<bundle>/en.json` via `i18n::install_english`, await `i18n::load_bundle_catalog` (2 s timeout, English fallback), and set `<html lang>` before mounting.
  - Trunk copies `web-rs/i18n-obs/<bundle>` to `i18n/` (`data-target-path="i18n"`, outside `check-web-rs-size.sh`, stored outside `web-rs/i18n/` so `app` does not duplicate them); `ci.yml` verifies `web-rs/i18n-obs` stays in sync.
- **D9 Butler brief joins the catalog** (`crates/storm-codex-server/src/manage.rs`, `web-rs/core/src/session.rs`, `web-rs/sources/src/sessions.rs`, `web-rs/app/src/pages/admin.rs`, `web-rs/i18n/{en,fr}.json`, `web-rs/sources/tests/butler-brief.cjs`):
  - `PUT /api/admin/settings` accepts `on` / `off` plus legacy `fr` / `en` normalized to `on` for one release.
  - `BriefVoice` becomes `{On, Off}` (default `On`, serde aliases `"fr"` / `"en"` → `On`). All 35 `brief.*` keys live in `en.json` and `fr.json` (retaining the hand-written French idiom) and in `web-rs/i18n-obs/sources/`.
  - `/admin` offers an `On` / `Off` toggle; `/widget` and `/queue` pass localized hero and map labels into `jarvis_phrase`.
  - Updated `web-rs/tests/prose-baseline.txt` (2,425 → 2,390) for the dropped French bank and updated Admin brief labels (D9 exception).
- **Rule no. 0 docs updated**: `docs/spec/{05-api,06-modele-donnees,08-frontend,09-operations}.md`.

Measured bundle sizes: `overlay` **229,558 B gzip** (cap 300,000); `sources` **278,321 B gzip** (cap 300,000); `app` **1,232,596 B br** (cap 1,250,000).

**Checks passed**:
- Root workspace: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (non-DB tests green; includes `manage::tests::brief_voice_normalizes_on_off_and_legacy_locales`).
- Python & i18n: `test_prose_scan.py` (65 OK), `test_gen_pseudo_locale.py`, `test_prose_baseline_check.py` (10 OK), `test_build_pages.py`, `test_release_notes.py`, `prose-baseline-check.py` (`lost: []`), `prose-scan.py --mode lint` (`i18n lint: ok`, best-effort catalogs `356/391 (91%)` pending sweep PR), `emit-obs-catalogs` clean.
- Frontend (`web-rs/`): `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo clippy --target wasm32-unknown-unknown --workspace -- -D warnings`, `cargo test` (306 passed, 0 failed), `trunk build --release` (`overlay`, `sources`, `app`) + all 3 `scripts/check-web-rs-size.sh` gates.

**Not run locally**:
- Server DB integration tests (`DATABASE_URL` runs in PR CI against Postgres 17), `cargo audit`, Windows `desktop` job (run in PR CI), and Playwright `butler-brief.cjs`.

**Next step**: Open and squash-merge PR 1 once CI is green, run Sweep PR (`i18n-sweep-2`) for the 35 `brief.*` keys in the 10 best-effort catalogs, then proceed with Plan 4 PR 2 (`i18n-4-obs`).

## Internationalisation — plan 3: game vocabulary (2026-12-06, branch `i18n-3-game-vocabulary`, merged `origin/main` `13d910f`)

Plan `docs/plans/2026-12-03-i18n-3-game-vocabulary.md` (spec D4 + D-L7), built on `origin/main` (`13d910f`).

Shipped:
- **Spec correction (D4, 2026-12-03)**: `docs/specs/2026-12-01-i18n-and-first-run-design.md` records that
  the Heroes of the Storm dataset bundles per-locale name maps (`locales/<code4>.json`) with known partial
  gaps (per-locale `missing` counts in `manifest.json`) rather than complete per-locale hero/talent/map JSONs;
  every missing translation falls back to `enus`, never another locale.
- **Database & refdata ingest** (`migrations/0026_refdata_locales.sql`, `crates/storm-codex-server/src/refdata/`):
  - Composite locale PKs on `dim_heroes(id, locale)`, `dim_talents(locale, hero_id, tier, name)`, and new
    `dim_maps(id, locale)` (with English `enus` canonical rows + per-locale label rows; existing English
    queries stay scoped to `locale = 'enus'`, keeping projection/scouting/search counts unchanged).
  - Pure `refdata::locale` mapper (`dataset_code`: UI code → 4-letter dataset code, exact match, fallback
    `enus`) and per-locale reader; `app_settings` keys `refdata_locales` and `refdata_missing`.
  - Merged `origin/main` `UNNEST` batch inserts for `dim_heroes` and `dim_talents` while keeping `locale`.
- **Localized `/api/dim` endpoints** (`crates/storm-codex-server/src/read.rs`):
  - `GET /api/dim/heroes?lang=`, `GET /api/dim/talents?lang=`, and new `GET /api/dim/maps?lang=` return
    `displayName` in the requested locale (falling back to `enus`, never an error); English `name`/keys
    stay untouched.
- **Standalone locale sync** (`crates/storm-codex-server/src/refdata/standalone.rs`, `web-rs/app/src/reference.rs`):
  - `PUT /api/standalone/reference/locale` (`400 unknown_locale`, `404` on box), persisted in
    `app_settings.standalone_reference_locale`; `GET /api/standalone/reference` reports `locale` and
    `locales: [{code, missing}]`. Same-version locale switches reuse verified local images without
    re-downloading `dataset.tar.gz`.
  - App reports the active locale once after the first status read and displays per-locale missing-translation
    counts in This PC via `t_plural("reference.missing_translations", ...)`.
  - Added `error.unknown_locale` and `reference.missing_translations.*` to all 12 catalogs (bringing all 10
    best-effort catalogs to `356/356 (100%)` after merging `#128`; machine-translated and unreviewed).
- **`t_plural` lint** (`scripts/prose-scan.py`, `scripts/test_prose_scan.py`): validates `<base>.one` and
  `<base>.other` in `en.json` for `t_plural("..", ..)` calls (closes the item previously carried to plan 4).
- **Front-end display sweep** (`web-rs/{core,app,sources,overlay}`):
  - `i18n::dim_url` appends `?lang=<code>` to `/api/dim/{heroes,talents,maps}` fetches; `Dim::label`,
    `DimTalent::label`, and `MapLabels::label` resolve `displayName` with English-key fallback (`DimMap::safe_slug`
    guards slugs).
  - Swept hero, talent, and battleground display sites across app pages, Cast control room, Scouting report,
    Replay 2D viewer, and OBS `sources`/`overlay` bundles (including `Portrait`/`Avatar`/`HeroPortrait`/`Splash`
    alt/title/Unicode initials, `SearchSelect` `(key, label)` typeahead helpers, localized hero filter in
    `/hero-changes` and Draft picker, and explicit English `<option value>` attributes) while keeping URLs,
    API queries, filter keys, comparisons, and asset slugs English. (OBS `sources`/`overlay` do not read
    `?lang=` until plan 4, D-L4.)
- **Rule no. 0 docs updated**: `docs/spec/{04-serveur,05-api,06-modele-donnees,08-frontend,09-operations}.md`.

Measured after merging `origin/main` (`13d910f`): `overlay` **225,518 B gzip** (cap 300,000); `sources`
**274,300 B gzip** (cap 300,000); `app` **1,232,086 B br** (cap 1,250,000).

**Checks passed**:
- Root workspace: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace` (all non-DB tests green).
- Server + Postgres 17 (Docker `postgres:17`): `DATABASE_URL=... cargo test -p storm-codex-server -- refdata::`
  (86 passed, 0 failed — covers migrations, two-locale ingest, `/api/dim/{heroes,talents,maps}`, and standalone
  locale sync).
- Migrations & fonts: `sh scripts/check-migrations.sh origin/main`, `sh scripts/vendor-fonts.sh` (clean).
- Python & i18n: `test_prose_scan.py` (61 OK), `test_gen_pseudo_locale.py`, `test_prose_baseline_check.py`,
  `test_build_pages.py`, `test_release_notes.py`, `scripts/prose-baseline-check.py` (`lost: []`),
  `scripts/prose-scan.py --mode lint` (`i18n lint: ok`, all 10 best-effort catalogs `356/356 (100%)`).
- Frontend (`web-rs/`): `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo clippy --target wasm32-unknown-unknown --workspace -- -D warnings`, `cargo test` (304 passed, 0 failed),
  `trunk build --release` (`overlay`, `sources`, `app`) + all 3 `scripts/check-web-rs-size.sh` gates.
- Static browser check on `web-rs/dist/app` at `/v2/matches?lang=fr` (`<html lang="fr-FR">`, French nav +
  `Français` selected) and `?lang=en` (`<html lang="en-GB">`, English nav + `English` selected): clean WASM
  mount, zero JS/WASM page errors.

**Not run, and why**:
- Full server Postgres 17 test suite outside `refdata::` and `cargo audit` (run in PR CI).
- Desktop / Windows cross-target tests (`desktop/` untouched by plan 3; run in PR CI).
- Full-dataset `refdata` release tests (`REFDATA_DATASET_DIR` not downloaded locally).
- Live browser check against a running server with real localized refdata (static SPA only).

**Next step**: Push `i18n-3-game-vocabulary`, open PR, confirm all CI checks green, squash-merge (pending
operator confirmation of PR/merge delegation); then write and execute **i18n plan 4** (bulk UI extraction,
top-bar 1,024 px overflow fix, lint attribute check, D-L4 OBS per-bundle catalogs, D9 butler brief, D11
formatting, area PRs + best-effort sweeps).

## Code-review security, correctness, and performance fixes (2026-12-06, rebased on `d89a815`)

Synced local `main` to `origin/main` (`d89a815`) and resolved findings across the Rust core crates,
`storm-codex-server`, `storm-codex-supervisor`, `storm-codex-watcher`, `desktop/`, and `web-rs/`.
Updated matching sections in `docs/spec/{02-storm-replay,04-serveur,05-api,08-frontend,09-operations}.md`.

Shipped:
- **Core parsers & stats** (`storm-replay`, `storm-lobby`, `storm-replay-viewer`, `storm-stats`):
  - Replaced `nom-mpq` archive parsing with a self-contained, bounds-checked `MpqArchive::parse`
    (static `OnceLock` crypt table, integer-only decryption, no panic on crafted headers; `nom-mpq`
    moved to dev-dependencies for the byte-parity test) and progressive `inflate_bounded`
    decompression so tiny garbage streams cannot preallocate `MAX_STREAM_BYTES`.
  - Hardened `versioned.rs` (`vint` overflow/`i64::MIN`, `skip_instance` negative/unbounded counts),
    `protocol.rs` (`checked_add` gameloop deltas, deduplicated tracker visitor), and `stream.rs`
    (`MAX_PENDING_BYTES = 16 MiB`).
  - Aligned `storm-lobby` discriminator stripping with `storm-stats`, deduplicated map hashes with a
    `HashSet`, and switched `MAP_BY_HASH` lookup to `binary_search_by_key`.
  - Fixed `storm-replay-viewer` `map_size()` finite/`> 0` check, missing `m_unitTagIndex` handling,
    `checked_add`, zero-alloc `event_name`, and structured `warnings` instead of `eprintln!`.
  - Fixed `storm-stats` `js_cmp` total order via `f64::total_cmp` (no NaN sort panic), precomputed
    `player_handles`, eliminated cloning in `process_unit_positions`, switched `SCmdEvent` counts to
    `i64` `m_userId`, cached objective predicates in `OnceLock`, made `time_with_hero_adv` O(n), and
    hardened `actions.rs`/`hotkey_profiles.rs` tests against the committed fixture.
- **Server** (`storm-codex-server`):
  - Moved admin and upload-token auth checks into pre-body middleware (`guard_writes`,
    `guard_upload_token`); reduced global `DefaultBodyLimit` to `256 KiB` (`64 MiB` only on raw
    replay routes, `512 KiB` on scouting analysis); mounted `/ws` as `GET` with 4 KiB frame/message
    caps and a 256-socket semaphore (`503` when full); added `X-Content-Type-Options: nosniff` on
    `/images`; added HTTP global timeouts (`ureq`) on Azure, patchimg, refdata, and patch webhook.
  - Allowlisted `GET /api/settings` to `operator_names`, `brief_voice`, `minimap_anchors`;
    switched `/api/chat` substring match to `strpos(...) > 0`; validated `from`/`to` dates (`400
    bad_filter`) across `/api/matches`, `/api/heroes`, `/api/hero/{hero}`, and `/api/maps`; stopped
    swallowing DB errors as `200`/`404` in `admin.rs`, `read.rs`, `raw.rs`, and `replay2d.rs`;
    added single-flight guard on `POST /api/admin/reprocess`.
  - Deduplicated concurrent `'pending'` uploads atomically (`ON CONFLICT ... WHERE`), added
    `pg_advisory_xact_lock` in `project_once`, cleaned up failed atomic temp files, throttled cold
    `/raw` and `/replay2d` decodes with `parse_sem`, offloaded CPU-heavy work (`sha256_hex`,
    `storm_lobby::parse`, `xlsx`, scouting `analysis::import`, `player_insights`, raw JSON
    serialization) to `spawn_blocking`, replaced O(N²) JSON scan in `scouting/analysis.rs` with
    O(N) stack scan, collapsed `get_player` subqueries into a CTE, bulk-inserted refdata with
    `UNNEST`, and batched identity candidate feature queries with `ANY($1)`.
- **Desktop, supervisor, watcher** (`storm-codex-supervisor`, `storm-codex-watcher`, `desktop/`):
  - Capped `output_limited` subprocess pipes to 32 MiB and moved `import.toc` to the private data
    dir; hardened Windows `is_private_dir` with `FILE_FLAG_OPEN_REPARSE_POINT`, reparse rejection,
    and per-ACE DACL verification.
  - Added 64 MiB pre-read size cap (`http_413`), async metadata checks, symlink-safe `file_type()`,
    error-body truncation, and 5 s ledger flush interval in `storm-codex-watcher`.
  - Added archive-wide deflated ZIP ratio cap, buffered unpack (skipping per-file NTFS flushes on
    Windows for archive replays), and `swap-ready-empty` 0-replay post-promotion recovery in
    `desktop/src/backup.rs`; wrapped Windows `wndproc` stop in `catch_unwind`; streamed updater
    installer payloads to an anonymous temp file (`Payload::File`) with panic drop-guard.
- **Frontend** (`web-rs/`):
  - Replaced `SafeHtml` style denylist with an explicit CSS property allowlist; blocked SVG `data:`
    URIs and validated ring hex colors in `reportexport.rs`; quoted/checked CSS `url(...)` in
    overlays/sources; moved wasm-only crates under wasm32 target dependencies in `core/Cargo.toml`.
  - Fixed Replay 2D performance and lifecycle (`COLOR_CACHE`, memoized `talent_names`, `taken`,
    and `saved_anchor`, `raf_loop` cycle cleanup, minimap `on_cleanup` + `try_set`/`try_update`,
    calibration zero-rect guard) and `clip::Recording` drop cleanup + deferred URL revocation.
  - Fixed `follow_live` WebSocket open/close events + exponential backoff, `net::observe_width`
    RAII `WidthObserver`, `Layout` `Closure::once_into_js`, `ScoutingReport` retained shell, keyed
    `<For>` in `Matches`, `Player` scoped reactive reads, `Nemesis` stale-request guard, `Admin`
    HTTP status checks, `CastDraft` memoized pre-bans + `noopener`, `MatchDetail` team ordering,
    `OverlayBuilder` simulation cleanup, and single `/api/settings` fetch in `Feeds`.

Measured: `overlay` 220,855 B gzip (cap 300,000); `sources` 267,625 B gzip (cap 300,000); `app`
1,216,194 B br (cap 1,250,000).

**Checks passed**:
- Root workspace: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace --quiet` (624 passed, 0 failed, 11 ignored).
- Server + Postgres 17 (Docker `postgres:17`): 514/516 passed in debug (`upload_parse_lecture_et_dedup`
  hit the 2 s sync-parse timeout in unoptimized debug mode on this Mac where `storm-stats-dump`
  takes ~2.27 s CPU; `scene_switch_to_overlay_poll_under_500ms` passed standalone in debug, and both
  passed in 1.05 s total in `cargo test --release -p storm-codex-server`).
- Windows cross-check: `cargo check -p storm-codex-supervisor --target x86_64-pc-windows-msvc` and
  `cargo clippy -p storm-codex-supervisor --target x86_64-pc-windows-msvc -- -D warnings`.
- Desktop: `cargo fmt --manifest-path desktop/Cargo.toml --check`,
  `cargo clippy --manifest-path desktop/Cargo.toml --all-targets -- -D warnings`,
  `cargo test --manifest-path desktop/Cargo.toml --quiet` (76 passed, 0 failed, 1 ignored).
- Frontend (`web-rs/`): `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo clippy --target wasm32-unknown-unknown --workspace -- -D warnings`, `cargo test --quiet`
  (295 passed, 0 failed), `trunk build --release` (`overlay`, `sources`, `app`) + all 3 size gates.
- Scripts & invariants: `python3 -m unittest discover -s scripts -p 'test_*.py'` (101 OK),
  `python3 scripts/prose-baseline-check.py` (0 lost, 0 unlisted reclassified),
  `python3 scripts/prose-scan.py --mode lint ...` (ok), `sh scripts/vendor-fonts.sh` (ok),
  `sh scripts/check-migrations.sh origin/main` (ok).

**Not run, and why**:
- `cargo audit`: `cargo-audit` is not installed in this environment (runs in CI `audit` job).
- Real-Postgres supervisor/desktop tests (`--include-ignored`, `PG_BIN_DIR`): require Windows
  Postgres 17 binaries (run in CI `desktop` job on `windows-latest`).
- Full-dataset `refdata` release tests (`REFDATA_DATASET_DIR`): dataset archive not downloaded locally.
- Live Playwright/browser E2E smoke tests against a running server.
- Note: Context7 MCP was not connected during this session.

## Internationalisation — translation sweep after #126 (2026-12-06, branch `i18n-sweep-1`)

#126 (Nexus redesign) added 184 English and French keys. The ten best-effort catalogs had dropped to 169/353, and
this sweep brings them back to 353/353 (spec amendment, "Timing and order" step 3: a sweep after each area PR).
The new strings are machine-translated by an agent and unreviewed, like the rest of these catalogs. Terms the
translators were least sure of, for a native reader: "builds", "Atlas", "mid ban", "dossier"/"scouting",
"broadcast" vs the existing `nav.cast` term, "first fort", "takedowns" (ru), the confidence-interval abbreviation
(pl, pt-BR, ru). es-MX was derived from es with regional substitutions. Checks: i18n lint ok (ten `353/353`),
`cargo test -p storm-web-core` 292 passed.

**Next step**: unchanged, i18n plan 3 (game vocabulary, spec D4 + D-L7).

## Internationalisation — ten more UI languages (2026-12-03, branch `i18n-more-languages`)

Spec amendment `docs/specs/2026-12-03-i18n-more-languages-design.md` (approved by the operator 2026-12-03);
plan `docs/plans/2026-12-03-i18n-more-languages.md` ("Timing and order" step 1). Built on `i18n-2-error-codes`
(PR #124): 126 of the 169 keys are its server error messages.

Shipped: the UI is selectable in **twelve languages** — English, French, German, Spanish (Spain), Spanish
(Mexico), Italian, Polish, Portuguese (Brazil), Russian, Korean, Chinese Simplified and Traditional (codes `en`,
`fr`, `de`, `es`, `es-MX`, `it`, `pl`, `pt-BR`, `ru`, `ko`, `zh-Hans`, `zh-Hant`).
- `manifest.json` describes each locale (`tier`: reference / maintained / best-effort; `plurals`). A Rust test
  ties `plural()` to it.
- CLDR integer plurals (pl, ru one/few/many; ko, zh other only). `t_plural` falls back to English's own category,
  never a bare `matches.few` key.
- The i18n lint reads the manifest: French must stay complete; the ten best-effort catalogs print coverage
  instead of failing, but every catalog fails on placeholder, unknown-key, plural-category and endonym errors.
- The top-bar chip is a native `<select>` of endonyms; on blocked storage it snaps back to the language in use.
- Chinese and Korean use system CJK faces through `:lang()` stacks in `theme.css` (no vendored CJK font: zero
  bytes added).
- **All ten new catalogs are machine-translated (agent) and unreviewed**, at 169/169 coverage for today's keys.
  Russian, Korean and both Chinese need a native reader first. Most of the UI is still English in every language
  until plan 4 extracts it (French included).

Measured: app 1,152,562 br (+101 against 1,152,461; cap 1,250,000); sources 263,771 and overlay 218,455 gzip
(cap 300,000). Catalogs sit in `i18n/`, outside the size gate.

**Checks run**: root fmt, clippy, `cargo test --workspace` 627 passed / 0 failed / 11 ignored; web-rs fmt,
clippy native and wasm, `cargo test` 290 passed; Python suites 60 + 10 + 8 OK; i18n lint ok with ten
`169/169` coverage lines; baseline check and fonts check ok. Browser-checked on a static release build: the
select lists twelve endonyms in order; picking stores the code and reloads; `?lang=` selects and is cleared on
pick; blocked storage resets the select; each locale loads its catalog with no fallback notice, translates the
nav and sets `<html lang>` to its BCP 47 tag; Russian loads the vendored Cyrillic faces; zh-CN, zh-TW and ko-KR
render through their system stacks with no missing glyphs; phone width (375 px) has no horizontal scroll.
**Not run, and why**: error messages against a running server (no Postgres locally) — the native test
`every_catalog_renders_admin_required` stands in; Windows installer acceptance (no shell change).

**Found, not fixed (pre-existing)**: the top bar overflows a 1,024 px window in French (1,079 px), German
(1,033) and Polish (1,053); English fits. Polish `nav.patches` ("Informacje o aktualizacjach") is the longest
label. The nav needs to wrap or shorten before most of the UI is translated.

**Open for the operator**: native review of the ten catalogs (the terms flagged in `08-frontend.md`); the
reviewer's wording notes for zh, ko, ru, it, pl and es-MX are in the PR description.

**Next step**: i18n plan 3 — game vocabulary for every shipped locale (spec D-L7: box ingests all twelve;
standalone syncs `enus` plus the active locale).

**Carried to plan 4**: the i18n lint does not know `t_plural` yet (`LOOKUP_FNS` in `scripts/prose-scan.py`): the first
caller would be flagged as an unwrapped string `'<base>'` and its base not checked against `en.json`; teach the lint
`t_plural` (require `base.one` and `base.other` in English) with that first caller.

## Internationalisation — server error codes (2026-12-03, branch `i18n-2-error-codes`)

Plan 2 of 5, `docs/plans/2026-12-03-i18n-2-error-codes.md`. The server now sends only codes
(`^[a-z0-9_]+$`), never prose, and the SPA renders them in the UI language.

Shipped: `crates/storm-codex-server/src/api_error.rs` (`code!`, `body`, `body_with`, `body_with_detail`; codes
checked at compile time) and the source scan test `no_hand_built_error_bodies`, whose `NOT_YET_CONVERTED` list
is now empty and stays empty. Cast and draft codes became snake_case (**breaking**): `NotInPool` →
`not_in_pool`; draft 409s are `hero_unavailable`, `draft_complete`, `nothing_to_undo`, `no_game` (were
`Unavailable`/`Complete`/`NothingToUndo`/`NoGame`, the Debug names). The replay 422 carries its English
diagnostic under `detail` (was `message`). Plain-text French bodies (raw, replay2d) became codes, and the last
French diagnostics are English. The standalone watcher's rejection reasons are codes (`<server code>`,
`not_imported_<class>`, `not_imported`, `http_<status>`). The SPA renders them through
`web-rs/core/src/api_error.rs` (`error_text`, `error_text_from_body`; 126 `error.*` keys in `en.json` and
`fr.json`; a sync test reads the server and watcher sources so a new code without a catalog key fails).
`docs/spec/05-api.md` carries the code table. The analysis import's warnings are codes too
(`{"code", args…}`: `report_id_assumed`, `facts_version_mismatch` with `got`/`expected`, `facts_version_missing`),
and its importer diagnostic (`detail`) is shown as a secondary line under the translated error.

**Acceptance criterion 4 exceptions** (English wording that changes with `lang` unset, from the commits'
prose-baseline lists, `8ef9188` and `e5bd9b7`): the `<code>: ` prefixes of the replay errors are dropped;
"HTTP {status}" -> "Request failed (HTTP {status})"; "incomplete: the replay lacks …" -> "The replay lacks the winner,
duration or takedowns."; "map_mismatch: this replay is not from …" -> "This replay is not from the map chosen for its
game. Pick the replay's own map in the list."; "not_custom: only Custom games …" and "not a custom game — only custom
games are accepted" -> "Only Custom games can be read from a replay."; "parse_failed: the replay could not be
decoded." and "replay could not be read" -> "The replay could not be decoded."; "side_mismatch: the replay's winner
contradicts …" -> "The replay's winner contradicts … otherwise check the recorded winner."; "empty file" -> "The file
is empty."; "no draft found in this replay" -> "No draft was found in this replay."; "upload failed" -> the generic or
HTTP text; the cast texts "MapNotChosen: …", "SeriesInactive: …", "UnknownMap: …" and "series_changed: …" now come from
the catalog under their snake_case codes (same sentences, minus the prefix).

`client-rs` (Hots-Overlay repo) reads only HTTP status codes, never the error text (checked 2026-12-02 against
a local checkout that was not fetched first; a read-only re-check of the same unfetched checkout, HEAD `61c8fac`, on
2026-12-03 again found it status-only), so no transition window is needed; the operator should re-check after fetching
Hots-Overlay. The aegis uploader (`aegis/crates/aegis-uploader`) is status-based too.

Measured: app 1,151,699 br (was 1,148,156 at `c321cf6`; cap 1,250,000); sources 263,397 gzip (was 263,368);
overlay 218,334 gzip (was 218,332); cap 300,000.

**Checks run**: the acceptance scan `grep -rnE '"error"\s*:' crates/storm-codex-server/src | grep -v -e
api_error.rs -e tests.rs` shows only test-module assertions and doc comments; `cargo test -p storm-codex-server
api_error` 7 passed, 0 failed.
**Not run, and why**: the Postgres-backed server tests (no local database; they first run in PR CI); the manual
check against a running server in English and French (needs Postgres) — **the operator should do it before
merge**: an admin action without the token, a bad folder in Admin → This PC (standalone), a cast action with no
series running; each should show catalog text in the active language.

**Deferred minors** (later plans): matches/chat error wrappers are still hard-coded English with nested
parentheses (plan 4 extraction); a caller that drops arguments would show `{max}`-style placeholders literally
(latent: `cast/api.rs`, `welcome.rs`); the draft decoder-panic `parse_failed` has no `detail` while cast's has
one; the error-body scan is line-based (braces in strings and `cfg(all(test, …))` are not understood).

**Open for the operator**: the French error texts need review.

**Next step**: the more-languages spec amendment the operator asked for (all 12 dataset locales) comes first;
then i18n plan 3 (game vocabulary: `locale` columns, `frfr` ingest, `dim_maps`, spec D4).

## 2026-12-03 — Nexus workspace rollout

The [Nexus rollout](specs/2026-12-03-nexus-interface-rollout.md) extends the loading change to the
application rail, session and replay review, research, live and broadcast controls, setup,
download, and the actual match PNG and offline scouting HTML. It includes the interactive
design mockups. The new setup and export labels use the active locale and the existing catalog
fallback. The replay timestamp link joins Session, Replay 2D, and Cast without changing the
broadcast scene.


## 2026-12-04 — First replay and desktop updates

[Follow-up specification](specs/2026-12-04-first-replay-and-desktop-updates.md). Setup and
Welcome expose an indexed replay as soon as it can be reviewed, with folder recovery and a
public sample. Replay 2D has event navigation and timestamp links, and match detail can return
to the tab's archive filters. The OBS editor measures its preview canvas and preserves the
source viewport when resizing. The download page independently selects the stable desktop
release and validates its updater manifest. The updater exposes download, verification, retry,
and deferral.

PR review covered slow archive reads during imports, already indexed libraries after a fresh
scan, language-only entry links, and late identity settings during replay playback. The Cast
handoff now uses the visible playhead. Player searches ignore obsolete replies, the draft
overlay honours reduced motion, and the updater clears errors superseded by a new phase.
Pages checks the NSIS-specific entry and the structure of both minisign signature packets.
Windows CI runs the real-Postgres supervisor tests serially after two concurrent initialisations
exceeded the production deadline on a hosted runner.

## Dependency refresh and Windows Postgres recovery (2026-12-03)

Apply the updates in #118–#122 together so the root, desktop and web lockfiles
agree where they share dependencies. Refresh the compatible sysinfo, SHA-2 and
Rustls patch releases. Windows now recognizes a terminated Postgres process even
while an open handle keeps its process object alive, so hard-kill recovery works
without treating unreadable live processes as stale.
Pin both Windows packaging workflows to Rust 1.100.1, since sysinfo 0.40
requires at least Rust 1.95.
Refresh compatible dependencies in all three supported Rust workspaces, including
Tauri 2.13, and update the file watcher and browser adapters. Build tools use
Trunk 0.22.2 and Tauri CLI 2.13.0 with verified release checksums. The bundled
Windows Postgres binaries use EDB build 17.12-2.

## Desktop audit follow-ups (2026-12-03)

The changes for #111–#116 shorten an in-progress import stop at Windows session end,
preserve PID files when Postgres process ownership is unknown, distinguish shutdown
failure from installer failure, retry transient Windows backup renames, make exit
events share a single terminating stop, and give each export its own temporary file.

## Rust dependency updates (2026-12-02)

The replacement for Dependabot #104, #105 and #106 updates `rand` to 0.10.3 and
`sysinfo` to 0.40.4. The server uses the new thread-local RNG API for upload tokens.
The Postgres supervisor propagates process inspection initialization errors so an
unverified PID file is preserved. Both workspace lockfiles track the supervisor update.

## Internationalisation — foundation, with French shipping (2026-12-01 → 02, branch `worktree-i18n-foundation`, PR #109)

Spec `docs/specs/2026-12-01-i18n-and-first-run-design.md` (approved 2026-12-01); plan 1 of 5,
`docs/plans/2026-12-01-i18n-1-foundation.md`. Answers issue #107 ("Could the app support any other languages?").

Shipped: runtime JSON catalogs in `storm-web-core::i18n` (`t` / `t_args` / `plural`; English compiled in as
the always-present fallback, other locales fetched from `web-rs/i18n/` with a 2 s timeout and English on any
failure); locale resolution from `?lang=` and `localStorage` by exact match against shipped codes, so no
caller text reaches the fetch URL; a **language chip** in the top bar (persists and reloads once, clears a
`?lang=` override, and shows a `role="status"` notice when the chosen language could not load or storage is
blocked); a **seven-check i18n lint** with a self-shrinking allowlist (85 entries); the **2,451-string prose
baseline**, gated in CI; a debug-only `qps` pseudo-locale; locale-aware number, date and time formatting; a
**per-script font layer** with the Cyrillic faces vendored (checksum- and pin-verified, enforced in CI); and the
first extraction — the 26 nav labels, behind an opaque `Key` type so a forgotten lookup does not compile.

**Behaviour change for existing English users.** Numbers were formatted `fr-FR`, a leftover of the removed
React front-end, so English showed `1 234`; it now shows `1,234`, and times gain a comma (`09/11, 21:05`).
Intended, and exempted by the spec's baseline-parity criterion. **Release note:** `scripts/release-notes.py`
keeps only conventional-commit subjects and PRs are squash-merged, so this never surfaces on its own. Add this
line by hand to the next desktop release draft: *"Numbers and dates now follow the chosen language: English
shows `1,234` (previously `1 234`)."*

Measured: a second language costs ~500 bytes of top-level bundle, and 46 kB of Cyrillic woff2 costs nothing —
catalogs and fonts sit in subdirectories `scripts/check-web-rs-size.sh` does not walk (load-bearing; do not
make it recurse). App 1,148,156 br (cap 1,250,000); sources 263,368 and overlay 218,332 gzip (cap 300,000).

**Checks run**: `cargo test --workspace` (root) 499 + 20 suites, 0 failed; `web-rs` `cargo test` 258 debug /
257 release; Python 44 + 10 + 8; clippy native and wasm32 clean; `cargo fmt --check` clean at the root and in
`web-rs` (newly gated); i18n lint ok; baseline check `lost: []`; fonts check ok; all three size budgets green;
PR CI green apart from a flaky server test (below). Browser-checked against a static build: switching and reload, the `?lang=` override, an
unrecognised `?lang=` falling through to storage, `?lang=../../fonts/x` producing only the legitimate fetch,
`<html lang>`, the French nav with stable DOM ids and no raw key leaking, the Cyrillic faces rendering from the
vendored files, and the fallback notice against a build with `fr.json` deleted, at desktop and phone width.
**Not run, and why**: rendered number and date formatting against live data (every surface needs a backend);
Windows installer acceptance (desktop shell untouched); the `.cjs` Playwright harnesses — they find the nav by
the English text `Stats`, so they **fail against a French UI**; update them before relying on them.
**Pre-existing flaky test, unrelated to this branch** (which changes no server file):
`upload::resume_tests::accepted_upload_recovers_from_transient_attempt_write_error` failed once on CI with
`("parsed", None, 2)` where it expects `parse_attempts` 1, then passed on a re-run of the identical commit
(run 46852689226). Two workers appear to process the same upload — a race in the test or in the resume path,
worth a look before it masks a real failure.

**Next step**: the operator merges PR #109 (a push to `main` publishes the image to ghcr.io). Then plans 2–5.
**Plan 4 (bulk extraction) has a prerequisite this plan found**: a file mixing UI prose with storage keys, CSS
selectors and DOM event names (`layout.rs` is the first) cannot leave the allowlist until suppression works by
location rather than shape — extend `NON_PROSE_FNS` with the DOM and storage API surface, recognise
closure-computed attributes, then delete scanner filter class 6 (a recorded exception, not a precedent).
Extraction is 2,451 strings, not the 969 the spec estimated. `aggregates::plural(n, "team", "teams")` is a
second pluralisation path that bypasses the catalog: migrate it, do not keep it. **Decide catalog partitioning
before plan 4 (estimate, not measured):** `en.json` is one file compiled into `storm-web-core`, so the first `t()`
call in `sources` or `overlay` pulls in the whole English catalog. At full extraction that is ~44 kB gzip for
English alone against ~36.6 kB of headroom in `sources` (263,368 of 300,000), and D6 compiles French in too — so
D6 as written would breach the 300 kB contract. Split per bundle or per area first. Lint gaps to close in the
same plan: `set_attribute("title", "…")` and `value=` currently hide prose, and keys present only in `fr.json`
or used nowhere (`lang.en`, `lang.fr` today) are not flagged. `release_shipped_is_exactly_the_release_locales`
never runs in CI, which tests debug only.

**Open for the operator**: who maintains French after this release; OBS widget overflow with French text
15–20% longer (needs a real OBS pass).

## Match chat — discoverability, filters and exports (2026-11-30, branch `feat/chat-visibility`)

Spec `docs/specs/2026-11-30-chat-visibility-design.md`, written from the real code plus an
exploration of `hotsreplay.com` (a chat-first replay viewer: per-player counts with click-to-filter,
Markdown/image/share exports, a report-letter generator, AI translation; **no in-app social layer**,
so nothing there argues for comments or a community feed in a single-operator app). The operator
approved tiers 0–2; **tier 3 is deferred**, see below.

Shipped (front-end only, no contract beyond `08-frontend.md`): a **sticky section bar** on
`/match/:id` — the page was the only dossier without one, which is what buried the chat as section
09 of 11 — with a `Chat (N)` chip; a `Chat` message count in the match header; a `💬 N` badge on each
scoreboard row of a player who spoke, which opens the feed filtered on them; chat **search**
(case/accent-insensitive, stroke letters folded), **player / team / recipient chips** with counts,
a `shown / total` counter and `reset filters`; **Copy text** and **Copy Markdown** of the shown
messages; and a message's **clock as a button** that shows that moment in the Replay 2D tab
(`Replay2D`/`Viewer` gained an optional `seek` signal, cleared once honoured — default behaviour
unchanged). Two honest empty states, one of which names the discarded observer messages.

Pure rules and tests in `core/matchdetail.rs` (`chat_count`, `chat_counts_by_toon`, `fold`,
`ChatFilter`, `chat_matches`, `chat_shown`, `chat_transcript`). `reportexport::deaccent` became
`pub` and is unchanged; `fold` adds the stroke letters NFD does not decompose, so export slugs keep
their current output.

**Checks run**: `cargo fmt --all -- --check` green; `cargo clippy -p storm-web-core --all-targets
-- -D warnings` green; `cargo clippy -p storm-web-app --target wasm32-unknown-unknown --all-targets
-- -D warnings` green (test targets compiled too); `cargo test` in `web-rs` **219 passed, 0 failed**
(216 core, including 6 new chat cases, + 3 overlay wire).
**Not run, and why**: `trunk build --release` and therefore the **bundle size budget** — `trunk`
could not be installed, `index.crates.io` is unreachable from this machine (`rustup target add
wasm32-unknown-unknown` did work). **No browser check on real data**: the `.cjs` Playwright
harnesses need a release bundle. Both are required by `10-developpement.md` for a front-end change,
so this is **not "done"** until they are run where the toolchain exists. `cargo test --workspace`
in `web-rs` fails natively on `storm_web_core::net` for `app`/`sources` — pre-existing (those
crates are wasm-only), unrelated to this branch.

**Tier 3 — shipped in the same branch** (migration `0025_match_messages`, `GET /api/chat`, `/chat`
page in the **Stats** nav group, hit → `/match/:id#msg-<loop>`), with **one decision left to the
operator**: how to index the search. Details below.

- The table is a derived read table (no `PARSER_VERSION` bump), fed by `project::index_messages` and
  backfilled by the migration. **Backfill verified**: expected 221 = actual 221 rows, 0 mismatched
  matches, after a clean re-apply at server startup on the dev Postgres. An earlier 6-row disagreement
  was two matches left by a *failed* run of the new test, not a migration bug.
- **`pg_trgm` is NOT used**, and neither is `unaccent`: migration 0011 already records that these
  migrations run at startup against the box's shared Postgres — now also the standalone app's
  embedded one — where `CREATE EXTENSION` needs rights the server does not have. The 2026-09-08
  part-D spec assumed otherwise. So `chat_fold` spells the accent fold out with `translate`/`replace`
  (verified identical to the front-end's `core::matchdetail::fold`) and lives in a STORED generated
  column, `text_fold`; its migration number is 0025, not the 0010 that spec proposed (taken by
  scouting).
- **Budget not met for every query shape, and the relaxed budget was accepted** (operator,
  2026-12-01, option A: ship the substring scan). On a synthetic archive of the real shape (3,330
  games / 119,021 messages): `q=gg` p95 91.7 ms, `q=deja` 95.1 ms, `q=gg&player=…` 8.0 ms — but
  `q=report him` 205.8 ms and a no-hit needle 265.0 ms. Cost grows with the needle length, not the
  hit count. An index was **not** bought, because it only attacks the PostgreSQL share (15–30 ms of
  a 200–265 ms request) and the rest is unexplained; B (tsvector, no extension, loses substring) and
  C (`pg_trgm`, needs the extension on the box *and* in the standalone app) stay on the table.
- **Unexplained, not diagnosed**: the same statement is 15–37 ms inside PostgreSQL and 18–37 ms
  through the axum stack in-process, so the 200–265 ms over HTTP is not accounted for by the query.
  Worth a look before accepting option A.

**Checks for tier 3**: `cargo +nightly test -p storm-codex-server chat_search` green (a new
integration test covering the grouping, the context lines, `X-Total-Count`, every filter, paging,
accent-insensitivity and the two 400s); the migration applied twice from scratch. **`cargo clippy`
could not run on the root workspace**: sqlx 0.9 requires rustc ≥ 1.94 and this machine's stable is
1.91, so the server was checked with `cargo +nightly check` (nightly 1.100) instead — CI's stable
clippy has not seen this code.

**Next step on this route**: diagnose that gap — time the handler's `fetch_one` against the total
request time. If the query call is ~200 ms the cost is the round trip; if it is ~20 ms it is in the
axum or response path, where no index helps. The accepted budget is conditional on that diagnosis
happening before any index is added.
**Still owed by the operator**: the four policy questions at the end of the dated spec (observer
messages, chat in exported images, the evidence/report letter, translation).

## Fix — `initdb` fails under an accented Windows profile (2026-11-30)

Field report, clean install of desktop v0.1.7 under `C:\Users\Stéphanie`: the app refused to start
with `Postgres: `initdb` failed (exit code: 1): … FATAL:  invalid byte sequence for encoding "UTF8":
0xe9 0x70 0x68`. `0xe9 0x70 0x68` is `éph` of `Stéphanie` in code page 1252.

Cause (upstream PostgreSQL bug #16926, still open — the project declined a Windows-only fix):
`initdb` derives `share/` from its own narrow module path and loads the share files through SQL the
bootstrap backend reads as **UTF-8** (`COPY information_schema.sql_features FROM E'<share>/sql_features.txt'`,
same for the description files). An accent fits a Western code page perfectly, so `ToolPaths` left the
path alone — and the perfectly valid `0xe9` is not valid UTF-8. Only the **binaries** path matters
(`…\AppData\Local\Programs\Storm Codex`): an accented *data* root never reaches the backend and keeps
working as before (IT `data_dir_with_spaces_and_accents_works`).

Fix (`crates/storm-codex-supervisor`): `ToolPaths` now has two entry points instead of one.
`map` (unchanged rule: survive the ANSI code page) for a path a tool *opens*; `map_tool`
(code-page bytes must also be valid UTF-8, i.e. plain ASCII unless the ANSI code page is UTF-8)
for the path a tool is *started by*, used by `Postgres::command`. The existing cascade is reused as
is: path kept → 8.3 short form → private junction in `%ProgramData%\StormCodex-<SID>`. Spec:
`docs/spec/09-operations.md`, "Paths the Postgres tools cannot take".

Checks run (macOS): `cargo fmt`, `cargo clippy -p storm-codex-supervisor --all-targets -D warnings`
for both `x86_64-apple-darwin` and `x86_64-pc-windows-msvc`, `cargo test -p storm-codex-supervisor`
(19 passed, 7 ignored without `PG_BIN_DIR`). **Not run here:** the `toolpath` unit tests are
`#[cfg(all(test, windows))]` and the Postgres ITs need `PG_BIN_DIR`, so the two new cases —
`an_accented_path_is_kept_for_data_and_made_ascii_for_the_tools` and IT
`binaries_under_an_accented_path_work` — have only been compiled, never executed. **Next step:**
run the `desktop` CI job (Windows + `PG_BIN_DIR`), then confirm on a real clean install under an
accented profile before cutting the next desktop release.

## Desktop version bump to 0.1.7 (2026-11-23)

Version bump for the next release (`chore(desktop): bump version to 0.1.7`): `desktop/tauri.conf.json`,
`desktop/Cargo.toml`, `desktop/Cargo.lock` (synced via `cargo update --offline -p storm-codex-desktop
--precise 0.1.7`) — same pattern as prior bumps. Bundles PR #98 (overlay widget UX polish: Backspace/Delete
removal, session-recap award-label fix) and PR #100 (overlay builder Simulate toggles for Patch Banner/
Nemesis/Record Flash, plus filed issue #99 for a pre-existing unrelated iframe-reload timing bug).
`cargo audit` clean (exit 0) on root and desktop lockfiles — no new advisories since this morning's
RUSTSEC-2026-0594 (`cookie`) fix; only pre-existing allowed `unmaintained`/`unsound` warnings
(`chrono`, `proc-macro-error`, `zbus_names`, `zvariant`, `zvariant_derive`, `glib`).

## Implementation notes — Overlay Builder: simulate widgets (2026-11-23)

Implemented `docs/specs/2026-11-23-overlay-builder-simulate-widgets.md` without deviations.
The inspector's three independent, in-memory toggles share an editor signal with the canvas.
The canvas forwards the flags using `storm-overlay-simulate` after the existing guarded ready
handshake and on changes. The preview uses hardcoded samples at render time; live feeds,
including Record Flash expiration, keep running unchanged. No changes to backend endpoints,
saved layout data, browser storage, fixed-source behavior, or saved OBS output. Removing a
simulated widget (via the inspector's "Remove widget" button or `fix/widget-ux-polish`'s
Backspace/Delete, merged after this branch started) clears that kind's simulate flag through
the same shared `Editor::remove_selected()`, so a later re-added widget of the same kind starts
with Simulate off regardless of which removal path was used.

Verified in `storm-dev:latest` with `storm-cargo-registry` mounted at `/usr/local/cargo/registry`:
root and web formatting and strict Clippy passed (native and wasm32 for web). Workspace tests
with disposable PostgreSQL: **601 passed, 0 failed, 11 ignored**. Web native: **224 passed,
0 failed, 0 ignored** (212 core, including 2 new protocol tests; 5 app and 7 sources library
cases). The wasm32 test build compiled all 7 test executables; the Rust wasm harnesses were not
run. Three release builds and all size gates passed. Same-image comparison against `a242236`:
app Brotli **1,116,562 → 1,118,011 B** (cap 1,250,000); sources gzip **261,074 → 262,565 B**
(cap 300,000); overlay gzip **217,757 → 217,757 B** (cap 300,000).

Chromium 159, release app and sources with isolated API/WS fixtures: **3 simulation cases
passed, 0 failed** (root and `/v2` builder, and saved output ignoring simulation messages).
Confirmed toggle/reselect/removal/reload, live patch updates behind simulation, independent real
Record Flash during Nemesis simulation, and the sample surviving the real timer. Existing
builder regression: **2 passed**; fixed-source baseline parity: **33 route cases passed**
(plus DOM normalization). Two supplemental checks exposed pre-existing issues on both builds:
`custom-overlay.cjs` expects the former session-list request; and Chromium's preview iframe
can lose its layout box after accepting a discard prompt when opening a saved layout from a
dirty draft. Neither was changed here. No real OBS or deployment run.

Round 2 (review-found flakiness, not a logic bug): the saved-layout-reload assertions in the new
`web-rs/app/tests/simulate-widgets.cjs` timed out waiting for full visibility, traced to a
**pre-existing** iframe zero-size race on `main` unrelated to this feature (reproduced without
any of this branch's changes; filed separately as issue #99). Fixed by checking DOM-attachment
instead of full visibility for the reload legs only — the live Simulate toggle-on/toggle-off
checks (the actual feature) still require full visibility, unchanged. Verified stable 10/10 runs
on both `/` and `/v2`. Full verification suite reconfirmed green after the test fix.

## Overlay builder widget-UX polish (2026-11-23, branch `fix/widget-ux-polish`)

Three small fixes/clarifications from operator feedback on the overlay builder:

1. **Delete a focused widget with Backspace/Delete.** The canvas move-handle already had a
   `keydown` handler for arrow-key nudging; added `Backspace`/`Delete` on the same handler to
   remove the selected widget, factored into a new `Editor::remove_selected()` shared with the
   inspector's existing "Remove widget" button (`web-rs/app/src/overlay_builder/{canvas,mod,
   inspector}.rs`). No new UI element, no contract change.
2. **Session recap's standout-game award showed the raw string** (e.g.
   `EndOfMatchAwardMostHealingBoolean`) instead of a formatted label — `recap.rs` never called
   `award_label` the way every other award view does. Fixed; see
   `docs/specs/2026-11-20-streamer-widgets.md`'s new "Bug fix" section for detail.
3. **Patch banner, nemesis and record-flash widgets showing nothing in the builder preview is
   expected, not a bug** — all three only render on real, currently-true trigger conditions
   (recent unseen patch, an active grudge-match opponent in the lobby, a just-set personal
   record), and the builder's live preview has no sample/fixture override. Documented in the same
   spec section; a preview-sample-content follow-up is tracked separately, not built here.

Checks run on this branch: independent review (round 1) found a real bug in the Backspace/Delete
handler — it called `select()` before deleting, so Tab-ing to a different widget's handle (without
clicking it) and pressing Delete removed that handle's widget instead of the one actually selected.
Fixed by dropping the implicit re-select so the delete only ever acts on `editor.selected` (click or
the inspector's dropdown), never on mere keyboard focus; added a two-widget regression to
`web-rs/app/tests/overlay-builder.cjs` reproducing the exact Tab-then-Delete scenario. Round 2:
`cargo fmt --all -- --check`, `clippy --workspace --all-targets -D warnings` (native + wasm32),
`cargo test --workspace` (601 passed/0 failed/11 ignored), `web-rs` native tests (210 passed/0
failed), all three Trunk release builds under budget (`overlay` 217,757 B gzip, `sources` 261,492 B
gzip [+418 B from the recap fix], `app` 1,116,835 B Brotli — all well inside their caps). Playwright:
`web-rs/app/tests/overlay-builder.cjs` passed on both `/` and `/v2` (including the new keyboard-delete
regression) and `web-rs/sources/tests/recap-refresh.cjs` passed (1/1).


## Desktop version bump to 0.1.6, RUSTSEC-2026-0594 lockfile fix (2026-11-23)

Version bump for the next release (`chore(desktop): bump version to 0.1.6`): `desktop/tauri.conf.json`,
`desktop/Cargo.toml`, `desktop/Cargo.lock` (synced via `cargo update --offline -p storm-codex-desktop
--precise 0.1.6`) — same pattern as `desktop-v0.1.5`/`0.1.4`/`0.1.3`. Bundles PRs #90–96: auto-draft-desktop
preview CI, overlay widget fit, server concurrency fixes round 2, the issue #89 P2 archive-swap data-loss
fix, and manual play sessions.

Also fixed a brand-new advisory published today that blocked this PR's own CI: **RUSTSEC-2026-0594**
(`cookie` 0.18.2, private-cookie-nonce reuse in forked processes, medium 6.5) — bumped `cookie` to the
patched 2026-11-23 release `0.18.3` in all three affected lockfiles (`Cargo.lock`, `desktop/Cargo.lock`,
`spike/frontend-rust/Cargo.lock`; `web-rs/Cargo.lock` and `spike/storm-decode/Cargo.lock` don't depend on
it). `cargo update -p cookie --precise 0.18.3` also shifted an unrelated resolver edge in
`desktop/Cargo.lock` (`cssparser-macros` from `syn 3.0.10` back to `syn 2.0.119`, both already present in
the lockfile for other dependents) — reverted that edge manually to keep the diff scoped to `cookie` only,
then verified with `cargo metadata --locked` in all three manifests that the lockfile is still internally
consistent. `cargo audit` clean (exit 0) on the root and desktop lockfiles; `spike/frontend-rust` retains
its own pre-existing unrelated `RUSTSEC-2026-0533` (`ammonia`) advisory, untouched.

## Manual play sessions (`feat/manual-play-sessions`, local, not pushed)

Spec `docs/specs/2026-03-14-manual-play-sessions.md`. Migration 0024 (`manual_sessions`,
`match_session_overrides`); start / end / rename / per-match assignment under `/api/sessions`
(admin-guarded in hosted mode); negative manual IDs; `prefer_open` and `automatic_only` flags;
Session dashboard controls, empty-session cover, grouping form per game card; server-backed OBS
recap follows the preferred session (stream pool stays automatic-only). Contracts updated in
`docs/spec/04, 05, 06, 08`.

Verified in `storm-dev:latest` with a disposable PostgreSQL 17 (fresh DB): `cargo test --workspace`
all passed (588 passed, 0 failed across the workspace; DB tests running); `cargo clippy --workspace --all-targets -- -D warnings`
clean; `web-rs`: fmt, native and wasm32 clippy `-D warnings` clean, `cargo test` passed;
`trunk build --release` of overlay/sources/app OK; sizes 1,116,562 B app Brotli (cap 1,250,000),
218,086 / 256,177 B gzip overlay / sources (cap 300,000). Browser pass (Chromium, release server,
8-game seeded DB): start, reload, rename (keyboard, 80-char error), move a match with Tab+Enter,
end, history, failed write shown without change. Not run: hosted admin-token flow in the browser
(covered by the server test only), OBS recap in a browser, representative-corpus latency (smoke:
p95 < 4 ms on 8 games), standalone/desktop and Windows acceptance.


**PR #94 independent review follow-up:** merged current `origin/main`, preserving both status intros
above the common body. Reprojection moves explicit manual and forced-automatic assignments to the
replacement match ID in the projection transaction. Both session types use the first game's start as
the exclusive baseline cutoff. Standalone OBS review refreshes discard superseded responses.

Offline `storm-dev:latest` with disposable PostgreSQL 17.10: workspace tests reported 600 passed,
0 failed, 11 ignored; web native tests reported 210 passed, 0 failed. Workspace, web native and
wasm32 strict clippy passed. All three release bundles built within budget: app 1,116,562 B Brotli,
sources 261,074 B gzip, overlay 217,757 B gzip. The reprocessing and two baseline regressions each
passed in isolation. Chromium with intercepted API/WS traffic reproduced the old recap repaint before
the guard (0 passed, 1 failed) and passed with it (1 passed, 0 failed). The optional full refdata
release and supervisor-local PostgreSQL binaries were not supplied; no real OBS run.

**PR #94 review round 2:** clearing a session override now locks the match before touching the
override, in the same order as replay projection. If projection replaces the match first, the clear
returns `404 eligible_match_not_found` instead of reporting success against the old ID. The concurrent
regression reproduced the false `200` before the fix (0 passed, 1 failed) and passed afterward
(1 passed, 0 failed). Offline `storm-dev:latest` with disposable PostgreSQL 17.10: locked workspace
tests reported 601 passed, 0 failed, 11 ignored; strict workspace clippy and formatting passed.
The optional full refdata release and supervisor-local PostgreSQL binaries were not supplied.

## Desktop backup crash recovery (issue #89 P2)

PR #96 review round 3: promoted-import recovery checks that the live archive contains files
and that the replacement is no longer in `import-work/archive` before deleting anything.
An unconfirmed swap blocks startup and preserves the recovery files. Full Windows power-loss
ordering remains a follow-up. The isolated Linux harness with PostgreSQL 17.10 passed 55 tests
(0 failed, 0 ignored), including the new regression for the lost second rename. Harness strict
Clippy and desktop formatting passed. Full Tauri and Windows tests were not run.

PR #96 review round 2: import refuses a pre-existing `archive.old` and records `swap-ready`
before moving either archive. An interrupted, unpromoted import rolls back whether zero, one,
or both renames ran. Unix directory syncs order the journal and archive moves before database
promotion. Windows does not have the same power-loss guarantee. Ambiguous older journals still
preserve both archives for assisted recovery. P3 items are untouched.

In the isolated Linux backup/supervision/lifecycle harness with PostgreSQL 17.10: 54 passed,
0 failed, 0 ignored, including the real Postgres roundtrip and three commit-path interruption
tests. The second-rename regression reproduced the startup failure on the previous PR head.
Harness strict Clippy and desktop formatting passed. Full Tauri and Windows tests were not run.
## Server: no lock across DB I/O, round 2 — insights cache, lobby link, draft persistence (2026-11-22)

Three Medium concurrency findings fixed with the pattern PR #84 set for cast (branch
`fix/server-lock-across-io-round2`, PR #95):

- **Insights corpus** (`insights/cache.rs`): the global mutex was held across the version query, the id
  scan and `load()`, serialising every insights endpoint. Now the version check runs lock-free and a hit
  returns the published `Arc`; a refresh guard keeps reloads one at a time (waiters re-check the version);
  the result is swapped in under a brief `std::sync::Mutex`. `invalidate()` no longer waits for a reload:
  it bumps a generation and a reload begun before it retries instead of publishing or returning stale data.
- **Lobby link on upload** (`upload.rs::link_lobby`, extracted from `run_parse`): `lier_match` runs on a
  copy outside the lobby lock and `rank::attach_to_match` after it; the link is applied as a
  compare-and-swap (same `content_hash`, still unlinked). Deviation from the review's wording: the single
  `lobby_live` upsert stays under the brief write lock, like every other lobby write (`muter`), because
  saving outside it would let this snapshot overwrite a concurrent hero/map/team input (the M6 bug class).
- **Draft persistence** (`draft/api.rs::persist`, new `draft::store::spawn_saver`): snapshot + version taken
  together under the read lock, written by a single saver task that skips non-newer versions. Draft routes
  (and `/api/draft/replay/*`, and cast mutations with draft sync) now answer `500 persist_failed` on a write
  failure (R24, same as cast) instead of a silent 200; the auto-play tick only logs.

Proof: each regression test failed on the old code (draft: 20/20 rounds of 16 concurrent writers left an
older snapshot in `draft_live`; draft save failure answered 200; `GET /api/lobby` and a lobby replacement
timed out behind a held `match_players` lock; two cache hits deadlocked on a 2-party barrier inside
`version()`; `invalidate()` timed out behind a held reload) and passes on the new code. Fault injection on
the new guards: disabling the draft saver's version check fails `saver_never_writes_an_older_snapshot_after_a_newer_one`
(the route-level race test alone does not catch it — single-task arrival order already fixes most of it);
dropping the cache generation check fails `invalidate_during_a_reload_is_neither_blocked_nor_lost`; dropping
the `content_hash` comparison fails `a_lobby_replaced_during_the_link_is_not_stamped`. Docs: `04-serveur.md`
(draft versioned persistence + R24, insights corpus concurrency), `05-api.md` (draft R24, lobby link CAS).

**PR #95 review round 2:** replay timer changes now follow successful in-memory mutations before
persistence, so a failed save still answers `500 persist_failed` without skipping timer transitions.
A guarded corpus version hit and a completed reload now share the generation check; invalidated
callers retry. The cold-reload regression seeds a match in its own database and cache, independent
of other tests. The original play and stale-hero probes now assert the corrected behavior; both
passed, as did the guarded version-hit regression and all five isolated cold-reload runs. The
pre-existing lobby ingest/clear ordering gap was left out of scope. Offline `full-check.sh` on port
55443: all 13 steps passed (workspace: 589 passed, 0 failed, 11 ignored; web: 210 passed, 0 failed,
0 ignored). The optional full refdata dataset fixture was not supplied. Follow-up committed locally
for the operator to push and request another review.

## Auto-draft desktop preview on every push to main (2026-11-22)

New `.github/workflows/auto-draft-desktop.yml`: on every push to `main`, builds an **unsigned**
Windows installer (no `TAURI_SIGNING_PRIVATE_KEY`/`_PASSWORD`, `bundle.createUpdaterArtifacts`
forced off for that run) and publishes it to a fixed draft tag `desktop-main-auto`, replacing it
each time after verifying via structured `gh api --paginate .../releases` data (case-sensitive
tag match, not CLI error-text parsing) that it's actually a draft before deleting it. Never a
`desktop-v*` tag, always `--draft`, never `--latest` — invisible to installed apps and the
download page, and `gh api` itself throws loudly on any ambiguous lookup failure rather than
guessing. The previewed version is auto-computed (committed `tauri.conf.json` version, or latest
published `desktop-v*` + 1 patch, malformed/overflow tags skipped not crashed) and applied only to
that run's checkout — `desktop/Cargo.toml`'s `[package]` version alone, via a section-bounded
instance regex that can't cross into a dependency table even if indented — never committed back to
`main`, so this cannot create a push loop or affect what a real release later tags.
`desktop/Cargo.lock` isn't touched by a manual command: the unlocked `cargo tauri build` syncs its
own path-dependency entry. Cutting a real release is unchanged: still a human pushing a
`desktop-vX.Y.Z` tag. Went through 4 rounds of independent review (Codex, `gpt-6.2-sol`) before
merge, each round finding and fixing a real mutation-safety or correctness gap in the previous
round's fix (signing exposure, first-run delete-nothing, regex scope, malformed tags, split
delete/cleanup-tag, fail-closed existence check, case-sensitive tag match) — see PR #90 for the
full history. One residual risk accepted by design: the publish step isn't atomic (a cancelled
mid-publish run could leave the draft briefly missing or stale) — acceptable for a non-critical
preview that's replaced on the very next push. First live run (merge commit, PR #90) **failed**
with gh reporting "no matches found for `D`"; PR #91 misdiagnosed it as `--notes $body` corrupting
its argv on a literal backtick and switched to `--notes-file` (still correct practice, kept, but
not the actual bug) — the **next** real push failed identically. Real root cause: `$files =
(Get-ChildItem out).FullName` collapses to a plain *string* (not an array) whenever `out` has
exactly one file, true for this unsigned preview (no `.sig`/`.json`, unlike `release-desktop.yml`'s
`out` which always has 2+). Splatting `@files` on that scalar string enumerates it **character by
character** — `gh.exe`'s first positional argument after the tag became the single character `D`
(the installer path's drive letter). Fixed in PR #92 by wrapping the whole property-access
expression: `$files = @((Get-ChildItem out).FullName)`, forcing an array regardless of item count —
verified both the bug and the fix with a mocked `gh` function recording its exact argv in `pwsh`
(70 single-character arguments before, one clean path argument after). `release-desktop.yml` has
the identical `(Get-ChildItem out).FullName` pattern but is safe today only because its `out`
always has 2+ files; worth the same `@(...)` fix defensively at some point, not done here to keep
this fix scoped to the workflow it actually broke. Verify the next push produces a working draft.

## Custom overlay widget fitting (2026-11-22)

Each non-queue placement now measures its own unscaled content and refits on content or grid
size changes in both the builder preview and the saved overlay. Queue and standalone sources
retain their existing rendering. Release `sources`: 259,326 bytes gzip, up 4,401 from the
same-toolchain baseline and below the 300,000-byte cap.

Offline checks passed: formatting, native Clippy and tests (210 core, 7 sources), workspace
wasm32 Clippy and wasm32 test compilation. Headless Chromium with local fixtures verified all
eight non-queue kinds at three box sizes, two-tab preview/saved parity for stream pool, recap and
goal, and live stream-pool refitting (1 → 12 → 0 → 1 heroes without reload). The queue screenshot
matched the baseline, and the fixed-source browser regression passed. No live server or OBS run.

## Replay decoder hardening (PR #85)

Versioned struct and array counts are checked against remaining input; decoded collections
are not preallocated from file-supplied counts. Bitarray allocation and unknown-field nesting
are bounded. MPQ streams are capped at 256 MiB each; stored and decoded sector lengths are
checked, and each sector writes into the same bounded output buffer. Migration 0023 records
upload parse attempts before decoding and stops startup recovery at three recorded attempts.
The worker now retries transient bookkeeping failures in place while holding its parse permit.
If the write cannot be confirmed after the bounded retries, the decoder does not run and the
archived upload remains pending for startup recovery. Resume tests use separate migrated databases.

Local verification in `storm-dev:latest` with disposable PostgreSQL 17: formatting and strict
workspace Clippy passed; workspace tests: 579 passed, 0 failed, 11 ignored. The accepted-upload
regression recovered from an injected PostgreSQL failure without restart, and the startup
recovery and scouting isolation tests passed in the same run. All 21 MPQ streams from the three
committed replays matched nom-mpq byte for byte. Release smoke benchmark: decode + stats median
78.9 ms (p95 104.0 ms, three replays). The Python heroprotocol cross-check was not run offline;
the upstream MPQ archive-table parser still needs hardening.

## Restart after a late server exit during backup rollback

If stopping the server fails during backup import, rollback can now restart it once a nonblocking
status check confirms the retained child exited. A live child or an unreadable status still blocks
restart and leaves the child available for a later stop. The rollback regression failed before the
fix and passed after; live and unknown states also passed. The isolated offline Linux desktop
harness passed 47 tests and strict Clippy, with one real-Postgres round-trip ignored. The harness
used cached `errno` 0.3.14 and `zip` 9.7.3; the repository lockfile was unchanged. Full Tauri and
Windows installer checks were not run.

## Retain unconfirmed desktop shutdowns for retry

A failed stop retains the stack and server child handle. A later caller retries instead of
reporting that nothing is running, and PostgreSQL is stopped only after server exit is confirmed.
Both shutdown regressions failed before the changes and passed after; the isolated Linux desktop
harness passed 45 tests, with one real-Postgres round-trip ignored. No Windows installer run.

## Preserve pending backup import recovery

Another restore is refused while an import journal remains, before removing working files or
staging a new database. Restarting Storm Codex can still recover the original replay archive.
The double-swap-failure regression now checks that a retry makes no staging calls and that
startup restores the original archive. The regression failed before the guard and passed after
it; the isolated Linux harness ran 37 backup/supervision tests (one real-Postgres test ignored).
The packaged Windows app was not exercised.

## Web: CSV export and navigate-away crashes fixed (2026-11-22, branch `fix/web-crash-and-csv-export`)

Two release-build front-end bugs from the web review, both reproduced first against an unmodified
`origin/main` release build (`web-rs/app/tests/navigate-away.cjs`: 8/8 scenarios fail there, 8/8 pass after).
- **CSV export (H1).** "CSV ↓" on Matches had no `download`, so the A21 view-transition click listener (and,
  without it, the router itself) treated `/api/matches.csv?...` as an in-app route: URL changed, no request,
  router "Not found." page. The anchor now has `download`, and the layout listener hands every same-origin link
  outside the app's routes (`route::is_app_route`: `/api/`, `/images/`, OBS-source pages, outside the base) to
  the browser as a full load, so a future API link without `download` cannot regress the same way.
- **Disposed reads after navigation (H2).** Reading a disposed signal or running a disposed `Callback` panics
  in Leptos 0.8 and aborts the release WASM (`Storm Codex WASM panic at traits.rs:361/394`). Guarded with
  `try_*`: Players search debounce, Welcome manual-names save, every async action of the scouting report
  (upload loop, side/delete, plan import, patch, pack copy, delete-report navigation, HTML export). The upload
  loop now keeps sending the dropped files after the page is left (before, the panic killed it after the
  first file). The repo-wide sweep found one more: the cast draft replay panel's Space/Backspace window
  listener was never removed and panicked on the next key press after leaving; it is now removed in
  `on_cleanup`. Other `spawn_local`/timer sites only set signals, already use `try_*`/alive flags, or live in
  the layout (app lifetime); OBS bundles mount once per page. In these runs navigation kept working after
  the abort, so the reported full freeze was not reproduced; the panic and the killed upload loop were.

App bundle 1,104,867 bytes Brotli (origin/main 1,104,258), overlay 218,047 / sources 254,939 bytes gzip.
PR #86. The shared CI audit failure was addressed by updating `url` to 2.5.9
(RUSTSEC-2026-0592) and its required `form_urlencoded` dependency to 1.2.3 in
all four affected lockfiles. Root `cargo audit` and locked resolution pass.

## Removed the Jarvis/Redis event emitter (2026-11-22)

Dropped the optional Jarvis (Redis pub/sub) event emitter per the approved spec
(`docs/specs/2026-11-21-remove-jarvis-redis.md`): `crates/storm-codex-server/src/jarvis.rs`, its
`mod jarvis;`, the `redis = "1"` dependency, `AppConfig::redis_url`/`jarvis_channel` and all call
sites (`upload.rs`'s best-effort `tokio::spawn` emission, both test fixtures in `main.rs` and
`standalone/tests.rs`), `test_jarvis.py`, `REDIS_URL`/`JARVIS_CHANNEL` from `.env.example` /
`crates/storm-codex-server/.env.example` / `docker-compose.yml` (including the `jarvis` external
network block on the `server` service), and the `JARVIS_CHANNEL` entry in `desktop/src/supervise.rs`'s
env-leak allowlist test (`ADMIN_TOKEN`/`AZURE_PUSH_TOKEN` checks kept). The dormant Azure push used
the same `hots.match.completed` event builder as the Jarvis emitter; `match_completed_event` moved
from the deleted `jarvis.rs` into `azure.rs` (its only remaining caller), unit tests included —
`REDIS_URL` also dropped from `supervise.rs`'s leak-check lists and doc comments since the var no
longer exists server-side. The cosmetic "Jarvis" butler brief line
(`web-rs/core/src/session.rs::jarvis_phrase`, rendered in the OBS session widget and
`web-rs/sources/src/sessions.rs`) is explicitly out of scope and untouched — it is a deterministic
local flavor string, not an integration.

Docs updated in the same commit (Rule 0): `docs/spec/01-architecture.md` (architecture diagram and
spine-invariants bullet), `04-serveur.md` (pipeline line, env-var table), `07-evenements.md` (the
whole "Jarvis (Redis pub/sub)" section dropped, title updated), `09-operations.md` (external-dependency
table row, self-hosted-server note, desktop env-passthrough doc comment), `docs/spec/README.md`
(contents entry, maintenance-rule sentence). `docs/STATUS-historique.md`, `docs/runbooks/*`,
`docs/research/*`, `docs/plans/2026-06-12-jalon5-stream-jarvis.md`, and the dated `docs/specs/2026-06-*`
/ `2026-11-12-standalone-installer-design.md` design docs are historical record and were left untouched,
per the spec. `docker-compose.dev.yml`'s local-dev `redis` service and `gads/PROJECT.md`'s narrative
mentions of the former Jarvis integration are also outside the spec's listed scope (only
`docker-compose.yml` and the docs above are named) and were left as is.

Verification (`storm-dev:latest`, disposable PostgreSQL 17 on port 55440): `cargo fmt --all -- --check`
and `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test --workspace
--no-fail-fast` **471 passed, 1 failed, 3 ignored** — the failure
(`goal::endpoint_tests::put_goal_lifecycle_and_progress_from_operator_perspective`, "only today's win
counts") reproduces identically on an unmodified fresh `origin/main` clone (same commit, same DB), so
it is a pre-existing, unrelated flake (date/timezone-boundary sensitive), not caused by this change.
`web-rs`: native clippy clean (2 pre-existing unrelated `unused_dependency` warnings on `core/Cargo.toml`
for `gloo-net`/`gloo-timers`, not touched here); `cargo test` **201 passed, 0 failed** (includes
`session::tests::jarvis_is_deterministic_and_follows_the_context`, confirming the cosmetic phrase is
unaffected); WASM clippy (`--target wasm32-unknown-unknown --workspace -- -D warnings`) clean; `trunk
build --release` succeeded for `overlay`, `sources` and `app`. Bundle sizes: overlay **218,047 B
gzip**, sources **251,563 B gzip** (cap 300,000 each, unaffected), app **1,101,479 B Brotli** (cap
1,250,000, unaffected — server-only change). Desktop: with GTK/WebKit/pkg-config dev packages
installed ad hoc in the Linux `storm-dev` image for this session, `cargo fmt -- --check` passed;
`cargo clippy --all-targets -- -D warnings` reproduces the one pre-existing, unrelated
`set_session_ending` dead-code warning (Windows-only session code, dead on Linux); `cargo test`
**59 passed, 1 ignored** (needs `PG_BIN_DIR`), including the updated `env_has_no_secrets_and_is_loopback`
and `server_env_is_an_allow_list` (now checking only `ADMIN_TOKEN`/`AZURE_PUSH_TOKEN` for leaks) —
the Windows-only `child_process_inherits_no_unlisted_variable` was correctly skipped on Linux (`#[cfg(windows)]`).
Final grep of the whole repo for `jarvis`/`redis` (case-insensitive) outside historical docs, the
cosmetic `jarvis_phrase`/`Jarvis"` widget text, the already-applied migration comment
(`crates/storm-codex-server/migrations/0003_app_settings.sql`), `docker-compose.dev.yml`, and
unrelated false positives ("VC++ redistributable") confirms no remaining reference. Committed locally
on branch `remove/jarvis-redis`; merged as PR #81.

## Butler brief, full-fledged (2026-11-22)

Implemented `docs/specs/2026-11-21-butler-brief-full-fledged.md` (issue #79, APPROVED): expanded
`jarvis_phrase` (`web-rs/core/src/session.rs`) from 7 to 10 priority-ordered trigger buckets —
MVP this game (win or loss) · beat the tracked nemesis (win) · win streak >= 3 · session-best KDA
tonight (win) · no-death win · >= 15-takedown win · plain win · loss streak <= -3 · high-death
loss (>= 8) · plain loss. New signature `jarvis_phrase(won, hero, deaths, takedowns, streak, mvp,
beat_nemesis, session_best_kda, map, voice) -> Option<String>`; `map`, when known, is spliced into
one extra variant per bucket (appended only when present, so the no-map variant count and its
`seed % len` pick are unchanged from before this change — the old buckets' exact output is
unregressed). New `BriefVoice` enum (`Fr` default / `En` / `Off`) on `Settings` /
`app_settings.brief_voice`, read by `PUT /api/admin/settings` (new optional `brief_voice` field,
`400` on an unrecognised value) and exposed on `/admin` (new selector next to operator names). The
English bank (`jarvis_*_en` functions) is written fresh, not translated. Two new pure helpers:
`is_session_best_kda` (compares the session's most recent game's KDA against every earlier game
this session; `false` with fewer than two games — nothing yet to call "best") and `beat_nemesis`
(toon-set intersection, same shape as `nemesis::enemy_toons`). `/queue`'s `queue_content` gained a
`voice: ReadSignal<BriefVoice>` parameter (also threaded through the custom-overlay composition
and `Feeds`); its MVP flag reads `award_label(...).mvp`, map reads `MatchSummary.map`, but
`beat_nemesis` is always called with an empty enemy-toon slice and no nemesis toon: `/queue` has
no live `/api/lobby` subscription (only `/nemesis` does) and no persisted "current nemesis", so per
the spec's own guidance the trigger degrades to always-`false` rather than adding a new live
dependency for one line. `/widget` is untouched behaviourally (same Fr-only, no-mvp/nemesis/kda/map
call, just adapted to the new signature) — spec scope was `/queue` only.

Evidence: unit tests per new bucket (MVP win/loss, nemesis beaten — both outranking a win streak,
session-best KDA — outranking no-death/big-takedowns, map splice, `Off` always `None`, En is a
distinct phrase bank) plus the pre-existing bucket tests rewritten to the new signature and
asserting the same text as before (regression check). `is_session_best_kda` and `beat_nemesis` each
have their own dedicated tests.

Verification (`storm-dev:latest`, disposable PostgreSQL 17): main workspace `cargo fmt --all --
--check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test
--workspace --no-fail-fast` **572 passed, 0 failed, 11 ignored** (fresh disposable Postgres — a
reused one accumulates `operator_names` across runs via its `||` merge and makes the pre-existing
`goal` test flaky; unrelated to this change). `web-rs`: `cargo fmt --all -- --check` clean; native
`cargo clippy -- -D warnings` clean (206 `storm-web-core` tests + 3 `overlay_layout_wire` pass);
`cargo clippy --target wasm32-unknown-unknown --workspace -- -D warnings` clean; `trunk build
--release` succeeded for `overlay`, `sources` and `app`. Bundle sizes, before -> after (same
`storm-dev:latest` toolchain, same commands, before = `origin/main` `e8bf926`): `app` **1,070,627 B
-> 1,073,151 B Brotli** (+2,524 B; cap 1,250,000), `sources` **241,311 B -> 244,685 B gzip**
(+3,374 B; cap 300,000, unaffected budget: the two phrase banks are modest and bounded), `overlay`
unaffected (not touched by this feature). New Playwright regression
(`web-rs/sources/tests/butler-brief.cjs`, mocked `/api/settings` + `/api/matches`, no real
server/DB) against the built `sources` dist: `/queue` renders the MVP line with French wording by
default, the MVP line with no French wording once `brief_voice` is switched to `en`, and no
`— Jarvis` line at all (while the rest of the panel still renders) when it is `off` — **OK**.

PR #82.


## Top nav dropdown styling fix (2026-11-21)

The top bar's link rules (`.ds-topnav a`, `a:hover`, `a.on`) also matched the links inside the Stats/Tools
dropdowns, so the active dropdown item got the bar's 2px purple underline. Scoped them to top-level links
(`.ds-topnav > a`) in `web-rs/app/ds.css`; style only, no contract change. Checked in the browser on the local
server (1440 px, 900 px, 375 px): dropdown items navigate, active item has no underline, top-level links and the
active group trigger keep theirs, no top-bar overflow at 900 px. `nav-click.cjs` not re-run (no Playwright on
this PC); its selectors do not depend on the changed rules.

## Standalone confirmed identity (2026-11-21)

Added a persisted "confirmed" account source of "me" alongside live replay-folder detection and
manual names (`docs/specs/2026-11-21-standalone-confirmed-identity.md`). Migration 0022 adds
`confirmed_identity(toon, confirmed_at)`. `crate::standalone::operator_toons` is now `async` and
unions the live folders' toons with every persisted confirmed toon (sorted, deduplicated); all 14
call sites (`goal.rs`, `insights/api.rs` x3, `lobby/api.rs` x2, `manage.rs`, `read.rs` x7) await it
mechanically, no other behaviour change. New admin-gated standalone routes `POST
/api/admin/identity/confirm` and `DELETE /api/admin/identity/confirm/{toon}` (same gating as `PUT
/api/admin/settings`); `GET /api/standalone/identity` now also reports `confirmed` per folder row.
The Welcome page's `FolderIdentities` component shows an "Add to My Identity" / "Added to My
Identity ✓" + "Remove" toggle per detected toon, with an optimistic update that reverts on a
non-2xx response.

Evidence: 3 native unit tests on the pure union/dedup helper, 1 new server integration test
through `crate::api_tests`/`standalone::tests` (confirm survives the folder being dropped, admin
gating on both routes, an empty toon is rejected with 404), and a new Playwright regression
(`web-rs/app/tests/confirmed-identity.cjs`) covering the toggle, its persistence across a reload,
and the 401 revert — alongside the existing `nav-click`, `flash-flicker`, `manual-update`,
`production-ui` and `overlay-builder` regressions.

Verification (`storm-dev:latest`, disposable PostgreSQL 17): `cargo fmt --all -- --check` and
`cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test --workspace
--no-fail-fast` **572 passed, 0 failed, 11 ignored** (includes the new native union tests and the
new `standalone::tests` integration test). `web-rs`: native clippy clean; WASM clippy
(`--target wasm32-unknown-unknown --workspace -- -D warnings`) clean; `cargo test` **201 passed, 0
failed**; `trunk build --release` succeeded for `overlay`, `sources` and `app`. Bundle sizes:
overlay **218,047 B gzip**, sources **251,563 B gzip** (cap 300,000 each, unaffected), app
**1,101,416 B Brotli** (cap 1,250,000). `web-rs` `cargo fmt --all -- --check` still reports only
the pre-existing, unrelated `layout.rs` view-transition formatting difference noted in earlier
STATUS entries. Playwright: the new `confirmed-identity.cjs` passed, alongside the existing
`nav-click`, `flash-flicker`, `manual-update` and `overlay-builder` regressions (all re-run and
green); `production-ui.cjs` was not run (it needs a disposable standalone server seeded with the
four specific replay fixtures, not exercised in this pass). `scripts/check-migrations.sh
origin/main` confirms no existing migration was touched.

## Production audit review follow-up (2026-11-21)

Stats and Tools close when focus leaves their group without moving the new focus; Escape still
returns to the trigger only from within the open group. Matches Reset focuses **All** before
clearing the filters and disappearing. The shell logs success, failure or absence when enabling
**Restart to update** in the tray; the in-app `ready` state and restart action are unchanged.

Real Chromium with disposable PostgreSQL 17 reproduced both 390 px keyboard exits and the Reset
focus loss on `c7c54d4`; all 19 production UI checks and the four existing browser regressions passed
on the rebuilt release bundle. Web native tests (201), native core and WASM workspace all-target
Clippy, and the release app build passed. App: **1,099,710 B Brotli** (cap 1,250,000). Web rustfmt
reports the identical two baseline view-transition differences. Desktop rustfmt and four extracted
shell-method cases passed; native desktop Clippy/tests are blocked by missing Linux GTK/WebKit
development packages. Windows CI, installed tray/WebView2 and real OBS were not run.

## Production UI audit fixes (2026-11-21)

Stats/Tools flyouts work with a pointer at 1440 and 390 px; Escape returns focus to the
matching trigger only from inside its disclosure. Archive filters expose pressed state and
support keyboard activation, reset and clearing. Match detail wraps its actions and Replay 2D
controls at 390 px; both tabs measured 390 px rather than 518 px, and the PNG download worked.
Welcome labels the scan count as processed (5/5, four real matches and one rejected replay in
QA) and does not claim all replays were imported. All three font preloads and the existing
Storm Codex favicon load from `/v2/app/` on root and `/v2/` page routes.

Evidence: 17 RED → 17 GREEN checks in `web-rs/app/tests/production-ui.cjs` using release
bundles, Chromium and the base-commit server with disposable PostgreSQL 17 (migration 21).
`nav-click`, `flash-flicker`, `manual-update` and `overlay-builder` passed. Web native tests
(198 core + 3 wire), native core and WASM workspace all-target Clippy, and all three release
Trunk builds passed. App **1,097,922 B Brotli** (cap 1,250,000); overlay **218,047 B gzip** and
sources **251,563 B gzip** (cap 300,000 each). Web rustfmt has the same two pre-existing
view-transition differences as the base. No server-wide suite, production Docker image build,
installed Windows/WebView2 or real OBS acceptance; optional polish not included.

## Desktop updater check results (2026-11-21)

Manual update checks now reject check/download failures with fixed messages instead of returning
`none` and reporting "You're up to date." A manual and a scheduled attempt cannot both start a
manifest check; a second attempt reports busy during the manifest request or `downloading` once
an update is announced. The periodic status payload and six-hour schedule are unchanged. A
successful download from either path enables the existing **Restart to update** tray item.

Both new fake-source regressions reproduced on the base implementation and all 10 updater tests
passed after the fix in an isolated Rust harness using the desktop lockfile dependencies (only
the Tauri adapter was omitted). Harness Clippy and desktop formatting passed. The native desktop
build stopped at `glib-sys` because the Linux dev image lacks `pkg-config` and the host lacks the
GTK/WebKit development packages. Full desktop Clippy/tests, Windows CI and installed-app/OBS
acceptance were not run.

## Web production hardening (2026-11-21)

The app installs a release WASM panic hook before routing and mounting. It logs the source
filename, line and column to the local console without the panic payload or telemetry. In a
throwaway Trunk release build, an induced panic produced only an `unreachable` trap before the
change and also logged `Storm Codex WASM panic at main.rs:95:5` after it, with no payload. The
normal release build has no panic trigger and measured **1,097,393 bytes Brotli** (limit 1,250,000).

Live toast expiries now compare event generations, not display text. The Chromium regression
failed on `6e0a0c0` when the first same-map timer expired, then passed and confirmed the replacement
lasts its full six seconds. Real clicks with a mocked Tauri bridge cover version, pending/current,
check rejection, ready/restart, install rejection and retry; without a bridge the banner is absent.
The overlay-builder serialization test still checks the same payload and now returns errors instead
of unwrapping; WASM workspace `--all-targets` Clippy failed at the old unwrap and now passes.

Checks: native workspace Clippy and tests (isolated PostgreSQL), web core Clippy/tests, app model
library Clippy/tests, WASM workspace all-targets Clippy, and release Chromium `flash-flicker`,
`manual-update`, `nav-click` and `overlay-builder` passed. Web workspace rustfmt reports the same
two pre-existing view-transition formatting differences as `6e0a0c0`; left unchanged. No Windows
WebView2/installer or OBS run. Follow-up: the existing updater logs check/download errors and can
return `none` for them, which the manual UI displays as "You're up to date." No backend change here.

## Manual "check for updates" + version display (2026-11-21)

Two new desktop Tauri commands: `app_version` (the running build's `package_info().version`)
and `check_for_update_now` (runs one `Updater::tick` cycle on a blocking task and returns the
resulting `UpdateStatus`, same pattern as `install_update`'s `blocking()` helper). Both are
registered in `command_names.rs`/`main.rs` alongside the existing commands.

`web-rs/core/src/standalone.rs` gained two pure, unit-tested helpers: `version_label` (`v<ver>`,
blank-safe) and `check_now_message` (an inline "You're up to date." only when the check result
is `UpdateState::None`; `Downloading`/`Ready` show their own UI instead). `UpdateBanner` in
`web-rs/app/src/standalone.rs` (rendered once, globally, in `layout.rs`) now always shows the
running version plus a "Check for updates" button while no update is ready; the existing
"Restart to update" banner takes over once one is. Still gated behind
`tauri_invoke().is_some()`, so browsers and the box deployment render and poll nothing new.

Checks: `cargo fmt --check` (root workspace) passed. `cargo clippy --workspace --all-targets -D
warnings` (server workspace, unaffected) passed. `web-rs`: `cargo clippy --target
wasm32-unknown-unknown --workspace -D warnings` (CI's exact command) passed; `cargo clippy
--all-targets -D warnings` (native) passed for `storm-web-core` (201 tests, incl. 2 new:
`version_label_formats_or_hides_blank_versions`, `check_now_message_only_reports_up_to_date`);
`cargo test` passed (201 + 3 overlay-wire tests). `storm-web-app`'s own `--all-targets` clippy
hits a pre-existing unrelated `unwrap()` in a test (`overlay_builder_model.rs:210`, reproduced
on a fresh `origin/main` clone before this change) — out of scope here. `trunk build --release`
for `web-rs/app` succeeded; app bundle 1,096,126 B Brotli (budget 1,250,000 B).

Desktop: `cargo check` and `cargo clippy --all-targets -D warnings` both need GTK/WebKit dev
packages installed in the Linux Docker image (not present by default; installed ad hoc for this
session) — both then succeed, with the one pre-existing, unrelated `set_session_ending` dead-code
warning that also reproduces on an unmodified clone (Windows-only session code, dead on Linux).
No desktop Playwright/manual run; no Windows CI build; re-verified together with the nav-dropdown
+ now-playing removal (PR #72, already merged) on this integration branch.

## Top nav grouped into dropdowns by category (2026-11-21)

Replaced the 14-item flat top bar with Session/Live/Admin as always-visible links plus two
category dropdowns -- Stats (Matches, Players, Heroes, Maps, Records, Synergies, Patch Notes,
Trends, Leagues) and Tools (Cast, Scouting) -- via a new `NavEntry`/`NAV` structure in
`web-rs/core/src/route.rs` (a `nav_covers_every_tab_exactly_once` test keeps it in sync with the
existing `TABS`) and a `NavGroup` disclosure component in `web-rs/app/src/layout.rs`. Each
dropdown trigger highlights when the active route is one of its items (A11y: ARIA Authoring
Practices "Disclosure" pattern -- `aria-haspopup`/`aria-expanded`/`aria-controls` button plus a
plain list of links, not a half-implemented `menu`/`menuitem` role with no arrow-key model);
closes on outside click, Escape, or picking an item.

Adapted `nav-click.cjs` to open the Stats dropdown before clicking Players/Heroes/Records
(assertions unchanged); `flash-flicker.cjs` needed no change. `cargo fmt --check`, native
`storm-web-core` clippy/tests (200 passed) and server-workspace `cargo test --workspace` (468
passed, 3 ignored, plus other crates' suites, 0 failed) passed clean. Wasm clippy
(`-p storm-web-app --target wasm32-unknown-unknown --lib --bins -- -D warnings`) passed; the
pre-existing `--all-targets` unwrap-used failure in `overlay_builder_model.rs` is unrelated and
already present on `origin/main`. `trunk build --release` succeeded; app bundle 1,096,444 B
Brotli (budget 1,250,000 B; baseline on `origin/main` was 1,093,882 B, so +2,562 B from the new
dropdown code). Both Playwright regressions pass against the new DOM. Integrated together with
the now-playing removal below on `feat/nav-dropdown-and-remove-nowplaying`.

## Removed the "now playing" (Spotify/Orpheus) music widget (2026-11-21)

Operator decision: the widget was added earlier the same day as part of the overlay-builder work
and does not fit the project (local HotS stats tracker, no third-party music integration). Removed
entirely rather than kept behind a flag: server proxy (`GET /api/now-playing`, `ORPHEUS_URL`
config), the standalone `/now-playing` OBS source page (`web-rs/sources/src/now_playing.rs`,
`web-rs/core/src/music.rs`), its embed in the `/queue` scene, the `WidgetType::NowPlaying` /
`WidgetSettings::NowPlaying` overlay-builder widget type and its editor UI, and the
`now-playing-reveal.css` stylesheet. `overlay_widget_instance.widget_type` is DB-constrained
(0020's inline CHECK, unreleased): migration `0021_remove_now_playing_widget.sql` drops the
`now-playing` branch from the `widget_type` and `overlay_widget_settings_allowlist` CHECKs
(0020 itself is left untouched — never edit an existing migration). Test fixtures that referenced
the removed `now-playing` widget_type string now use `ticker`/`widget`/`queue` instead, exercising
the same validation code paths. `docs/spec/04-serveur.md`, `05-api.md`, `08-frontend.md` and
`09-operations.md` updated to drop the route/env var/API entries (Rule 0).

## Overlay builder Phase A — fixed-source parity helper (2026-11-20)

PR #68, CodeQL alert #19: the test helper strips comment nodes from a detached body clone,
not from an HTML string. The Chromium regression failed with the old comparison (it removed
literal text) and passed with the clone; it also checks that the live DOM is unchanged.

`node --check web-rs/sources/tests/fixed-sources.cjs` passed. The fixed-route harness passed
all 45 synthetic cases with Playwright 1.65.1 / Chromium 159.0.8154.6 against separate locked
Trunk 0.22.0-beta.1 release builds of `0c33e75` and `064159e` (Rust 1.100.0). Only the test
helper and docs changed. CodeQL was not rerun; the alert was not dismissed. No real OBS,
live data, push, merge, or deployment.

## Overlay builder Phase A — review fixes (2026-11-20)

Only the unreleased 0020 migration changed; published history has no Phase A migration. A
per-widget settings constraint protects direct writes and staged restores, public reads explicitly
project permitted fields and fail closed on invalid stored widgets, and server and web compile
one typed Serde wire contract without new dependencies. Valid settings keep their JSON shape.
Saved music uses boolean values (Reveal wins when both are true); fixed URLs still use flag
presence. Keep draft instance keys stable during edits and reconcile regenerated widget IDs on PUT.

RED→GREEN: direct writes, public field projection, invalid staged restore, and shared invalid wire
settings. The real HTTP router round-trips shared POST/GET/PUT types and regenerates widget IDs.
Combined checks with disposable PostgreSQL 17 and the pinned reference fixture: 568 Rust tests
passed (11 ignored), 201 web core tests, 6 source option tests, and 25 real PostgreSQL supervisor
cases (valid restore, invalid restore leaves active data untouched, and upgrade from 0019).
Fmt, strict native/Wasm Clippy, server build, migration freeze, Python checks and cargo-audit
passed (existing chrono maintenance warning). Three release builds passed; 45 Chromium synthetic
parity cases against `0c33e75`, with 217,942 B overlay gzip, 232,107 B sources gzip and 1,049,901 B
app Brotli. Warm loopback 100-widget GET/PUT p95: 4.26/8.27 ms (100 samples each, debug server).
Initial full checks needed the release fixture's top-level locale/checksum files, a fresh DB, and
separate baseline/candidate targets. No image packaging, installed Windows/real OBS acceptance,
new independent review, push, deployment, or live DB access in this pass.

## Overlay builder Phase A backend (2026-11-20)

Migration `0020_overlay_layouts.sql`, admin CRUD, and public UUID read are implemented, with atomic
widget replacement, grid/catalog/settings validation, and shared `storm_web_core::overlay_layout`
types. No new dependencies, browser routes, or changes to the ten existing source pages. See
`docs/specs/2026-11-20-overlay-builder.md` and the living REST, schema, and backup contracts.

Verified in `storm-dev:latest` with disposable PostgreSQL 17 and the pinned CI reference fixture:
server `cargo fmt --all -- --check`, `cargo clippy --locked --offline --workspace --all-targets -- -D warnings`,
`cargo test --locked --offline --workspace --no-fail-fast`, and server build passed. Three API tests
failed on missing routes before implementation, then passed. Two core wire tests failed to compile
before the type module existed, then passed (200 native web tests total). Web fmt, native and Wasm
strict Clippy, all three `trunk build --release` builds and bundle checks passed (217,951 B overlay
and 229,936 B sources gzip, 1,049,799 B app Brotli). Native Clippy's first run caught test-only
`unwrap` lint; rerun passed with the repo's test allowance. Migration freeze and Python CI checks
passed; `cargo audit` passed with the existing `chrono` maintenance warning.

Real PostgreSQL supervisor tests (`postgres_it --include-ignored`) passed 24/24, including layout
and child/settings restore plus migration of a 0019 dump. A first Linux harness run had four
path/PID test failures; the clean rerun used Docker `--init` and a relocatable PostgreSQL prefix.
Full-router HTTP smoke passed; 100-widget public read and admin replacement p95 were 4.99 ms and
15.07 ms on warm loopback, respectively. Diff self-reviewed; independent review and installed
Windows/OBS checks were not run in this worktree. No push, deploy or live database access.

## Overlay builder Phase A — widget-content slice (2026-11-20)

Extracted all ten fixed OBS views into reusable content functions with read-only inputs and typed
`WidgetOptions` / `NowPlayingMode`. Fixed routes, CSS, frame placement, data sources and timing are
unchanged; the queue keeps its intrinsic 1920×1080 scene. See the [implementation notes](specs/2026-11-20-overlay-builder.md#implementation-notes--phase-a-widget-slice)
for lifecycle and preview caveats. Backend, renderer and editor are separate work.

Verified on Rust 1.100.0 and Trunk 0.22.0-beta.1: formatting, native and WASM web lints, 198 core
and 5 option tests, three release builds, and 45 synthetic Chromium parity cases against `0c33e75`
(all ten routes, alias/query variants, populated/empty responses, event/poll timing and transparency).
New options tests first failed for the missing typed API. `sources` measured 232,191 bytes gzip
(base 230,027; cap 300,000); overlay 218,010 gzip and app 1,049,860 Brotli also passed. Real-data and
actual OBS acceptance were not run; no server/DB integration suite or live service used. Diff and
static scan reviewed inline; no separate reviewer was available in this session.

## Streamer widgets round 1, combined merge (2026-11-20), branch `feat/streamer-widgets`

Combined all three round-1 branches (`feat/streamer-widgets-recap` items 1/2/4/6, `feat/streamer-widgets-flash`
items 3/5, `feat/streamer-widgets-goal` item 7) onto one branch by cherry-picking their three commits
(`4d4a9dc`, `9a85b6e`, `d9450b4`) in that order. All conflicts were in the shared routing/doc files each
branch touched independently (`web-rs/core/src/route.rs` `Page` enum + `page_of` + its tests,
`web-rs/sources/src/main.rs` module list + match, `crates/storm-codex-server/src/main.rs` `v2_page()` + both
route tables + their tests, `docs/STATUS.md`, `docs/spec/04-serveur.md`, `docs/spec/08-frontend.md`,
this spec file): resolved by combining every enum variant / match arm / table row from all three sides and
keeping every dated section, no logic dropped from any branch.

Verified independently after resolution (`storm-dev:latest`, throwaway Postgres 17 on 55450, full
`scripts/full-check.sh` run — this is the number that matters, not the per-branch estimates in the sections
below): `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test
--workspace` all clean on the first run with no conflict-resolution fixes needed (no duplicate/missing match
arms, no stray compile errors). **562 server-workspace tests passed, 0 failed, 10 ignored** (includes all 12
`goal::` tests — midnight reset, kind switch, no-goal state, admin-token gating, upsert/clear lifecycle,
operator-perspective progress). In `web-rs`: `cargo fmt`, `cargo clippy
--all-targets -- -D warnings`, `cargo clippy --target wasm32-unknown-unknown --workspace -- -D warnings`, all
clean; **198 web-rs native tests passed, 0 failed** (includes the combined `core::goal`, `core::nemesis` (6 tests) and
`core::insights::new_personal_record` test sets, plus the combined `route.rs` test covering all seven new
`page_of`/`v2_page` entries). All three Trunk release builds (`overlay`, `sources`, `app`) succeeded.

**Final combined bundle sizes** (replaces the "re-measured once the merge's own check suite ran" placeholder
in `docs/spec/08-frontend.md`'s Contract sentence): `overlay` **217,951 bytes gzip** (unchanged, no overlay
code in this spec); `sources` **229,936 bytes gzip** (budget 300,000 — combined delta +48,574 bytes over the
181,362-byte pre-widgets baseline, comfortably inside budget and smaller than the sum of the three branches'
individually-measured deltas since they share some `core` code); `app` **1,049,799 bytes Brotli** (budget
1,250,000 — combined delta +3,061 bytes over the 1,046,738-byte pre-widgets baseline, for the same
shared-code reason smaller than the sum of the individual deltas).

Browser-checked all seven sources in headless Chromium against a throwaway copy of the box DB
(`storm-codex-pg`'s data restored into a scratch Postgres, release server + release Trunk build), per the
spec's acceptance bullets: `/ticker` milestone flash fires only at streak lengths 3/5/7/10 and the pill
reverts to its exact pre-flash markup; `/recap` and `/stream-pool` match the Session page's own
server-computed `Review` rows for the same session; `/record-flash` is silent against the real newest match
and fires + clears after ~8 s only when the newest match id is the real top-stat record; `/nemesis` flags
only the real <=35%-over->=3-games opponent, excludes the unresolved-toon opponent, and makes no extra
request within a lobby (debounce holds); `/patch-banner` shows for an unseen patch, hides on reload within 7
days, and hides once older than 7 days; `/goal` shows live progress matching real `matches`/`match_players`
rows, renders a blank frame with no goal set, and correctly excludes a game backdated a day for the
midnight-reset boundary. `/ticker`, `/widget`, `/queue` and `/now-playing` were re-checked unchanged (same
layout, same data) alongside the new sources.

Self-reviewed the full combined diff (`git diff origin/main...HEAD`; no `delegate_task` tool available in
this session to dispatch an isolated `[Reviewer]` subagent): the merged `Page` enum/`page_of`/`v2_page` and
both server route tables are exhaustive (match arms for all 7 new variants present exactly once, no
duplicates, confirmed by the passing combined `route.rs` test and a clean `-D warnings` clippy build which
would flag a non-exhaustive match); the goal tracker's SQL is fully parameterized (`$1`/`$2`/`$3` binds, no
`format!`/string interpolation of user input) and both `/api/admin/goal` routes are gated by the same
admin-token middleware as other Admin writes (covered by `put_and_get_goal_require_admin_token_when_configured`);
`/nemesis` and `/record-flash` stay within their stated privacy scope (opponent name + the operator's own
W–L only, no other opponent data, unresolved toons silently excluded); no regressions found in `/ticker`,
`/widget`, `/queue` or `/now-playing`.

Not done: no `delegate_task` tool in this session, so review was self-done rather than a dispatched
`[Reviewer]` subagent (per the operator's instruction to self-review thoroughly in that case); deploy to the
box (R3, operator decision); PR (operator will open it). Fixed: nothing — the hand-resolved merge compiled
and passed clean on the first run. Pushed to `origin/feat/streamer-widgets`.

## Streamer widgets round 1, part A (2026-11-20), branch `feat/streamer-widgets-recap`

Approved scope: `docs/specs/2026-11-20-streamer-widgets.md`, widgets **1, 2, 4, 6 only** (3/5/7 — record
flash, nemesis badge, daily goal — are separate work, not touched here). Client-only, no backend/migration
change.

- **Streak milestone flash** (`/ticker`): a 2x glow/scale pulse + "X-game win/loss streak" caption when
  `streak.abs()` crosses exactly 3/5/7/10, held ~4 s, then the pill settles back with its exact original
  markup (no residual class at rest). Pure logic `streak_milestone`/`streak_milestone_caption` in
  `core/session.rs` (native tests).
- **Session recap** (new `/recap`) and **"played this stream" hero pool** (new `/stream-pool`): found that
  `GET /api/sessions` / `GET /api/sessions/{id}` already exist (merged earlier with Local insights' session
  review, not literally new) — both sources call them directly (`storm_web_core::review::Review`), reusing
  the server's baseline-scored `best`/`worst` picks and already-sorted `heroes` rows instead of a weaker
  client-side reimplementation.
- **Patch-day banner** (new `/patch-banner`): reads `GET /api/patches`, shows the latest patch for up to 7
  real-world days unless already displayed once (`localStorage` "last seen" id written by the widget itself
  on display — there's no dismiss button since OBS sources aren't clicked).
- Routes registered the same way as `/ticker` etc.: `web-rs/sources/src/{main,route}.rs` (`Page` enum +
  `page_of`) and `crates/storm-codex-server/src/main.rs` (`v2_page` + both front-end test tables).
- Verified in `storm-dev:latest` (throwaway Postgres): `cargo fmt`/clippy native+wasm32, `cargo test`
  (550 workspace, 10 ignored; 183 web-rs native), `trunk build --release` for all three bundles. Bundle sizes:
  `sources` 181,362 → 208,614 bytes gzip (**+27,252**, budget 300 kB); `overlay` unchanged (217,951 bytes);
  `app` 1,046,825 → 1,047,110 bytes brotli (**+285**, budget 1.25 MB — shared `core::review` module already
  linked for the app's Session page). `cargo audit` could not run (not installed in `storm-dev:latest`, a
  pre-existing environment gap, not introduced here).
- Browser-checked in headless Chromium against a copy of the box DB (3,480+ games, release server + release
  binary): milestone flash fires exactly at a crossed threshold (synthetic 3-game win streak) and clears
  after the hold window; recap and stream-pool match the real session's server-computed review; patch banner
  shows for a fresh/unseen patch, hides on reload (seen) and hides once older than 7 days.
- Self-reviewed the diff thoroughly (no `delegate_task` subagent tool available in this run); found and
  documented (not fixed, out of scope) a latent `PatchItem.community_only: bool` deserialization trap on a
  present-but-null JSON value — see the spec's Implementation notes.
- Not done: widgets 3/5/7, a dispatched `[Reviewer]` subagent pass (self-reviewed instead), push/PR (left to
  the operator per standing instructions).
## Streamer widgets round 1, items 3 + 5 (2026-11-20), branch `feat/streamer-widgets-flash`, not merged

Spec `docs/specs/2026-11-20-streamer-widgets.md` (approved 2026-11-20, all 7 widgets; this branch implements
only items 3 and 5, client-only, no backend/migration change). New OBS sources in `web-rs/sources`:

- `/record-flash`: flashes "NEW RECORD · <stat> (<value>)" for ~8 s when the newest game (`frame::recent_matches`,
  the `/ticker`/`/widget`/`/queue` hook, refetched on `match.parsed`) is the top row of `GET
  /api/records?mine=true&limit=1` for some stat (`core::insights::new_personal_record`, tested).
- `/nemesis`: a badge per resolved opponent the operator has a grudge record against (<= 35% win rate over
  >= 3 games, `core::nemesis::is_grudge`, tested), shown during Draft/loading. Opponent toons resolve from `GET
  /api/lobby` (not `GET /api/live`, which never serialises toon handles — see the spec's Implementation notes),
  per-opponent record from two `limit=1` `GET /api/matches?against=<toon>[&result=win]` calls reading
  `X-Total-Count`; debounced to once per lobby (`core::nemesis::lobby_signature`, tested) via
  `lobby.detected`/`lobby.updated`, not the safety-net poll. An opponent whose toon isn't resolved yet is
  silently excluded. Shows only the opponent's name and the operator's own W–L against them.

New routes registered in `web-rs/core/src/route.rs` (`Page::RecordFlash`, `Page::Nemesis`) and
`web-rs/sources/src/main.rs`, plus the server's `v2_page()` mapping in `crates/storm-codex-server/src/main.rs`.
Contracts updated: `docs/spec/04-serveur.md` (`WEB_DIR` routing table), `docs/spec/08-frontend.md` (OBS source
table, `sources` crate description, bundle-size contract sentence).

Checks (Docker, `storm-dev:latest`, throwaway Postgres 17 on port 55481): `cargo fmt --all -- --check`,
`cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` (450 passed, 3 ignored,
unrelated to this change) on the main workspace; in `web-rs`: `cargo fmt`, `cargo clippy --all-targets -- -D
warnings` and `cargo test` (188 passed, including the new `nemesis` and `insights::new_personal_record` native
tests), `cargo clippy --target wasm32-unknown-unknown --workspace -- -D warnings`, `trunk build --release` for
`overlay`, `sources` and `app`. Bundle sizes: `sources` 199,574 bytes gzip / 165,517 bytes brotli (+18,212 bytes
gzip over the 181,362-byte baseline — well inside the 300 kB budget); `overlay` unchanged 217,943 bytes gzip;
`app` unchanged 1,046,738 bytes brotli (no app change). Browser-checked in headless Chromium against a copy of
the box database (3,503 matches, release server): `/record-flash` is empty against the real newest match,
flashes correctly when mocked to a real record-setting match id, and auto-hides after 8 s; `/nemesis` against a
mocked `/api/lobby` roster (real opponent toons from the corpus) correctly flagged a real 0/6 opponent, correctly
left a real 3/3 opponent unflagged, never queried the unresolved-toon opponent, made no extra request across a
10 s poll tick (debounce holds), and rendered nothing with no active lobby (`204`).

Self-reviewed (no delegate/subagent tool available in this session): focused on the live-feed enemy-toon
resolution (confirmed `/api/live`'s view never carries a toon handle at any scope, hence the `/api/lobby`
substitution above) and on not exceeding what Draft/cast already expose (badge shows only name + the operator's
own W–L, nothing else; unresolved toons are excluded, not guessed). Deviations from the literal spec wording are
recorded in the spec's "Implementation notes" section. Not done: patch-day banner, daily goal tracker and the
other round-1 items (out of scope for this branch); deploy (R3, operator). Committed locally on
`feat/streamer-widgets-flash`, not pushed.

## Daily goal tracker (2026-11-20), branch `feat/streamer-widgets-goal`

Approved scope: `docs/specs/2026-11-20-streamer-widgets.md`, item **7 only** (the one streamer widget
needing new backend state — items 1–6 are unimplemented, no-backend-change widgets, out of scope here).

**Backend**: migration `0019_app_goal.sql` adds `app_goal` (singleton, `id=1 CHECK`, `kind` ∈
`wins_today`/`games_today`, `target` positive int, `created_at` — same pattern as `cast_live`/`draft_live`).
New module `crates/storm-codex-server/src/goal.rs`: pure day-boundary math (`day_bounds`, injectable
`DateTime<FixedOffset>`) and kind switch (`compute_progress`), native-tested (midnight reset across
positive/negative offsets, kind switch, no-goal state — Rule 0's "measure, do not estimate" extends to
testing real clock edges with an injected clock rather than trusting the logic by inspection). Routes:
`GET`/`PUT /api/admin/goal` (admin-gated, same contract as `manage::put_settings`: `PUT` upserts the
single row, `kind` omitted/`null` clears it idempotently, unknown `kind`/non-positive `target` → `400`)
and `GET /api/goal/progress` (public, read-only like the other OBS endpoints; **nothing stored** —
recomputed from `matches`/`match_players` on every read using the same operator-perspective tally as
`manage::trends`, within the box's local-midnight-to-local-midnight window).

**Admin UI**: new "Daily goal" section in `/admin` (kind selector, target input, Save/Clear), right after
"My identity"; pure vocabulary/formatting shared with the OBS source in `web-rs/core/src/goal.rs`
(`GoalKind`, `Progress`, `display_line`, `is_active`, native-tested: no-goal state, kind switch, JSON
round-trip).

**OBS source**: new `/goal` in the `sources` bundle (`web-rs/sources/src/goal.rs`), registered in
`route::Page`/`page_of` and the server's `v2_page` the same way as the other session sources; polls
`GET /api/goal/progress` every 10 s; renders a blank transparent frame when no goal is set (no
placeholder box).

**Checks**: `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`
clean on the main workspace; 462 workspace tests passed (0 failed, 3 ignored, throwaway Postgres 17),
including 11 new `goal::` tests (pure + one consolidated admin-token/upsert/clear/progress endpoint
test — `app_goal` is a true singleton, so its own lifecycle test stays sequential rather than racing
other `#[tokio::test]`s on the shared row). `web-rs`: fmt/clippy native + wasm32 clean, 189 native tests
passed (was 181, +8 `core::goal` tests). Trunk release builds: `overlay` unchanged 217,943 bytes gzip
(no overlay file touched), **`sources` 185,111 bytes gzip** (was 181,362, +3,749 bytes for `/goal`, cap
300,000), **`app` 1,050,106 bytes Brotli** (was 1,046,738, +2,996 bytes for the Admin block, cap
1,250,000). `GET /api/goal/progress` measured at ~1.0 ms avg / 1.5 ms worst (25 warm loopback requests)
— far under the 100 ms API p95 budget.

**Browser-checked** against a copy of the running server's DB (throwaway Postgres + release server,
`WEB_DIR` pointed at the built `web-rs/dist`): set a goal (wins today, target 1) in `/admin`, confirmed
`/goal` showed live "1 / 1 wins today" matching a real win/loss pair inserted for the day; cleared the
goal and confirmed `/goal` renders a blank frame (`<div></div>`, no visible box). **Midnight reset**:
covered two ways — (a) native tests inject a `DateTime<FixedOffset>` at 23:30/00:01 local time across
positive and negative offsets and assert the UTC day-boundary instants (this is the "test clock" the
task asked to document: no real clock wait, `day_bounds` takes the instant as a parameter); (b) live
proof against the real DB — inserted an extra win for the same operator timestamped `now() - 1 day` and
confirmed `/goal` still read "1 / 5 wins today" (the target raised to 5 to distinguish it from a
coincidental match), i.e. the local-midnight boundary correctly excluded yesterday's win from today's
count.

Self-reviewed (`[Reviewer]`, no subagent dispatch available in this session — see "Self-review" below).
Docs updated in the same commit (Rule 0): `docs/spec/04-serveur.md` (new `goal.rs` section),
`docs/spec/05-api.md` (the three new routes), `docs/spec/06-modele-donnees.md` (`app_goal`),
`docs/spec/01-architecture.md` (perf budget row), `docs/spec/08-frontend.md` (`sources` bundle route
list, `/admin` page description, bundle-size history sentence). No deviations from the approved spec.

**Self-review** (admin-token gating and SQL injection focus, since no `delegate_task` tool was available
to dispatch an isolated `[Reviewer]` subagent in this session):
- `GET`/`PUT /api/admin/goal` both call `is_admin(&headers, &s)` before touching the database, same as
  every other `admin.rs`/`manage.rs` handler — verified by a dedicated test
  (`put_and_get_goal_require_admin_token_when_configured`): no token → `401`, wrong token → `401`.
- `GET /api/goal/progress` is deliberately public (OBS sources send no token, same as `/api/now-playing`,
  `/api/sessions`), and is read-only — it cannot be used to set or clear the goal.
- All SQL is parameterized (`sqlx::query(...).bind(...)`): `kind` and `target` go through `$1`/`$2`
  placeholders in both the `GET` (none needed) and `PUT` (`INSERT ... VALUES (1, $1, $2) ON CONFLICT ...`)
  paths; the progress query binds `$1`/`$2` (day bounds) and `$3` (operator toons) the same way as
  `manage::trends`. No `format!`/string interpolation of user input anywhere in `goal.rs`.
- `kind` is additionally restricted by the DB `CHECK` constraint (defence in depth beyond the Rust-side
  `GoalKind::parse` validation) and `target` by `CHECK target > 0`.
- No `unwrap()`/`expect()` outside `#[cfg(test)]` code (`day_bounds`'s one `and_hms_opt` call uses
  `unwrap_or_else` with a same-type fallback instead, since `clippy::expect_used`/`unwrap_used` are
  enabled project-wide, not just for `.unwrap()`).
- No should-fix or blocker findings from this pass.

Not run: box DB validation (used a throwaway copy, never the live `storm-codex-pg` volume), deploy,
Windows/standalone checks, a second independent reviewer pass. Committed locally on
`feat/streamer-widgets-goal`; not pushed (operator to review before PR, per the task).

## Merge of `origin/main` into `fix/web-audit-image-proxy` (2026-11-19)

Merged `origin/main` (`1c160c4`, App-slice accessibility fixes #63) into this branch as a true merge
commit (head `4e2b7e2`), resolving PR #64's CONFLICTING/DIRTY state. Conflict only in `docs/STATUS.md`
(append-style dated sections); kept every section from both sides, newest first. `docs/spec/08-frontend.md`
and every `web-rs/**` file auto-merged cleanly and are byte-identical to `origin/main` after the merge —
this branch never touches `web-rs` or `08-frontend.md` (server-side only change), so there is no bundle-size
history to fold and no stale placeholder to update there.

Full CI-equivalent suite on the merged tree (`storm-dev:latest`, throwaway PostgreSQL 17 on port 55470,
worktree-local `target/` as the dedicated target dir): `cargo fmt --all -- --check` and
`cargo clippy --locked --workspace --all-targets -- -D warnings` passed; 550 workspace tests passed (0
failed, 10 ignored); `web-rs` fmt/clippy native + wasm32 passed; 181 `web-rs` tests passed; all three Trunk
release builds passed their size budgets — overlay 217,951 bytes gzip, sources 181,334 bytes gzip, **app
1,047,110 bytes Brotli** (cap 1,250,000, unchanged from before the merge since no `web-rs` file is touched by
this branch). Not run: real OBS, Windows installer, box DB validation, independent review, deploy. Pushed to
`origin/fix/web-audit-image-proxy`; PR #64 not merged (operator decision).

## Patch-note image proxy/cache (2026-11-19), branch `fix/web-audit-image-proxy`

Approved scope: `docs/specs/2026-11-19-patch-image-proxy.md` (addendum to the web-audit-fixes spec,
reversing its "proxying remote patch-note images" out-of-scope line for P1(a) — the rest of that spec
is unchanged, merged in `fix/web-audit-platform`). Patch-note HTML can embed `<img src>` pointing at
Blizzard's CDN (`bnetcmsus-a.akamaihd.net`): `refdata::patchimg::rewrite` (new, pure, unit-tested) runs
inside `build_patch` and replaces any such `src` with a local `/images/patch-images/<hash>.<ext>` path
**before** the HTML is stored in Postgres, in both box and standalone mode — nothing stored ever embeds
a live third-party URL again. Only the box (`refdata::load::refresh`) actually fetches the referenced
images (`patchimg::fetch_missing`: size cap, content-type allowlist, atomic write), capped and
LRU-evicted (`PATCH_IMAGE_MAX_FILE_BYTES`, `PATCH_IMAGE_CACHE_MAX_BYTES`); standalone's bundle ingestion
stays 100% network-free, so a patch image never fetched by the box before the bundle was trimmed is
simply missing offline (broken `<img>`, no request attempted) — strictly better than the previous leak.
No new route: `patch-images/` is a subfolder of `IMAGES_DIR`, already served by the existing `/images`
`ServeDir`. Server-side only; no `web-rs` file touched (a local path already passes
`sanitize.rs::url_safe` unchanged), so this cannot conflict with the separately-scoped App-slice
audit-fix branch. Contracts updated: `docs/spec/04-serveur.md` ("Patch-note image proxy/cache", config
table), `docs/spec/01-architecture.md` (invariants).

Self-reviewed (`[Reviewer]`, no subagent dispatch available in this session): checked the host
allowlist against userinfo/subdomain bypass tricks (exact-match only, safe), size/content-type
enforcement order, atomic temp+rename writes, cross-patch dedup before fetch (no duplicate-fetch race),
and attribute-order robustness of the `<img>` regex — added a test for the last one
(`src_is_found_regardless_of_attribute_order`). No blockers found.

Verified in `storm-dev:latest` with a throwaway PostgreSQL 17 (`scripts/full-check.sh`, port 55462):
`cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` passed; new
module unit tests (11) and the new `refdata::tests::patch_image_proxy_rewrites_blizzard_cdn_images_in_both_the_article_and_its_sections`
integration test pass; full workspace test suite green; `web-rs` fmt/clippy/wasm/tests unaffected
(no `web-rs` file touched) and release bundle sizes unchanged, within budget. **Not done**: real-network
acceptance against the live `bnetcmsus-a.akamaihd.net` CDN (only a fake `ImageFetcher` was exercised);
carrying the patch-image cache into the standalone installer's trimmed bundle (noted out of scope in
the spec). Committed locally on `fix/web-audit-image-proxy`; not pushed, no PR opened (operator decision).

### Follow-up: redirect-bypass fix (independent reviewer finding)

`refdata::patchimg::Ureq::fetch` used `ureq`'s default agent, which follows up to 10 redirects
without re-validating the effective host against the exact-match `ALLOWED_HOSTS` allowlist — a
3xx from the allowlisted CDN host to a non-allowlisted origin would silently bypass the host
check (size/content-type checks still applied to whatever came back, but the allowlist guarantee
broke). Fixed by disabling redirects (`max_redirects(0)`) and treating a 3xx response as an
ordinary fetch failure — logged and skipped, same policy as any other fetch error; one bad patch
image does not block the others. Added `ureq_fetch_refuses_a_redirect_instead_of_following_it_to_another_host`,
a regression test with a real TCP fake server returning a 3xx `Location` to a non-existent,
non-allowlisted host, proving `Ureq::fetch` refuses it instead of chasing it. 12 `patchimg` unit
tests pass (was 11).

## Web-audit fixes — App slice (2026-11-19), branch `fix/web-audit-app`, not merged, not pushed

Approved scope: `docs/specs/2026-11-19-web-audit-fixes.md` ("App slice"), from `docs/research/2026-11-19-modern-web-guidance-audit.md`.
Keyboard (A1/A7/A8: real `<button>`/`<a>` for clickable spans/divs, `aria-pressed`, `aria-label`/`aria-current`
nav, skip link), focus/titles (A5/A6: one global `:focus-visible` ring, per-route `document.title`, focus to the
page heading), dark platform UI (A3/A12: `color-scheme: dark`, themed scrollbars), dialogs (A4: Onboarding/What's
new/scouting import as `<dialog>` + `showModal()`), contrast (A2: `--kicker` raised to 4.75:1+ on `--panel-2`),
loading (A9/A11/A15/A16/A22/A23: eager `Portrait` + `fetchpriority` on the Heroes wall's first row, font preload,
`Inter`→`var(--body)` fallback fix, fixed-background pseudo-element, `content-visibility` on sections, `--i`
custom-property stagger, head metadata), polish (A14/A18/A19/A20: wider reduced-motion scope, `text-wrap`
balance/pretty, forced-colors title fallback, empty `alt` on captioned portraits), view transitions (A21:
capture-phase click listener wraps internal navigation in `document.startViewTransition` when supported and
motion isn't reduced, pure progressive enhancement, feature-detected via `js_sys::Reflect` since the pinned
`web-sys` has no typed binding yet).

Implemented across `ds.css`/`theme.css`/`cast.css`/`index.html`, `core/src/route.rs` (new `page_title`, tested),
`app/src/{layout,ui}.rs` and the pages named in the audit (`patches`, `records`, `hero_changes`, `heroes`,
`matches`, `player`, `match_detail`, `match_insights`, `scouting`, `scouting_report`). Scoped out, documented in
the spec's "App implementation notes": eager/captioned portraits only on the Heroes wall (not every cover/avatar
call site); the Cast control room and Live page (not in the axe gate list) untouched.

- Checks (Docker `storm-dev:latest`, no DB needed — no server/migration change): `cargo fmt --all -- --check`,
  `cargo clippy --locked --target wasm32-unknown-unknown --workspace -- -D warnings`, `cargo clippy --locked
  --all-targets -- -D warnings` (native `core`), `cargo test --locked` (181 passed), `trunk build --release`
  for `overlay`/`sources`/`app`, and `cargo clippy --locked --workspace --all-targets -- -D warnings` on the
  main server workspace (untouched, still green). App bundle **1,046,738 bytes Brotli** (budget 1.25 MB;
  overlay 217,943 bytes gzip, sources 181,362 bytes gzip, both unchanged).
- Browser-checked in headless Chromium against the built `app` bundle served standalone (no backend, so
  pages render their loading/empty states): `color-scheme` computes `dark`; Onboarding opens via native
  `showModal()`, Esc closes it and native `showModal()`/focus-return place focus on the page `<h1>`;
  `document.title` is per-route; skip link/help button/nav landmarks present. **0 axe (4.9.1) serious/critical
  violations** on Session, Matches, Match (`/match/1`, not-found state), Heroes, Maps, Records, Patch notes,
  Scouting, Admin. A `.pill`-button contrast regression (WhatsNew "got it") and an onboarding-link
  `link-in-text-block` violation were caught by this review pass and fixed before the final check.
- **Not verified**: real-data pages (needs a running server + DB copy), Lighthouse accessibility scores, a
  full keyboard Tab-order walk per page, and any performance regression measurement. Windows WebView2 and
  real-OBS acceptance are out of scope for this web-only commit.
- Reviewed by the author against the diff (no separate reviewer subagent available in this session); findings
  (the `.pill` background reset, the onboarding link contrast, and several gate-page span/div conversions
  missed on the first pass — `match_detail.rs`, `scouting.rs`) were fixed before the final verification round
  above.
- Committed locally on `fix/web-audit-app`; **not pushed, no PR** — operator review requested before push.

## Dependabot alert #1 (glib unsoundness), branch `fix/glib-advisory` (2026-11-19)

Investigated GHSA-wrw7-89jp-8q8g / RUSTSEC-2024-0429 (`glib` 0.18.5, medium, transitive via
`tauri`→`wry`→`gtk`/`webkit2gtk` in `desktop/Cargo.lock`, Linux only). **Blocked upstream, no
action taken** — full writeup in `docs/research/2026-11-19-glib-dependabot-alert.md`.

- Latest Tauri 2.x (`tauri` 2.12.7, `wry` 0.57.3 as of today) still hard-pins
  `webkit2gtk = "=2.0.2"` / `gtk = "0.18"` in `wry`'s own `Cargo.toml`, which resolves `glib`
  0.18.5. Confirmed empirically: `cargo update` in `desktop/` (inside `storm-dev:latest`,
  `storm-cargo-registry` volume) bumped `tauri`/`wry` patch versions but left `glib` and
  `webkit2gtk` unchanged; reverted (`git checkout -- Cargo.lock`), not committed.
- `tauri-apps/tauri#12048` (the upstream tracking issue) was closed "not planned": gtk3-rs is
  EOL, and `webkit2gtk-rs` (Tauri's fork) would need a GTK4-era rewrite to move past glib 0.18.
- `cargo audit` (0.23.0, `storm-cargo-bin` volume) against the unmodified lockfile reproduces
  the alert directly: `glib 0.18.5`, `RUSTSEC-2024-0429`, "Upgrade to >=0.20.0" with no
  resolvable fix today.
- A `webkit2gtk` 3.0.0 crate requiring `glib ^0.22` was published on crates.io today, but no
  `wry`/`tauri` release depends on it yet — noted as a trigger to re-check, not something
  consumable now.
- Not vendor-patched, downgraded, or feature-dropped to dodge the check (explicitly out of
  scope). No dependency, lockfile, or source change committed. No build/test suite run was
  needed since nothing changed; `cargo update`/`cargo audit` were the only commands run,
  both reverted/read-only.
- Operator decision needed: accept the alert as open-and-tracked (re-check on each Tauri
  Dependabot PR) until `wry` ships a `webkit2gtk-rs`/gtk-rs bump, or consider the Linux
  webview backend's exposure acceptable to dismiss for now. No code or dependency changes
  pending either way.

## Second merge of `origin/main` into `feat/replay-search` (2026-11-19)

Merged `origin/main` (`733fd1d`, web-audit platform fixes #61, on top of the already-integrated match
card #59 and session review #60) as a true merge commit (head `a449a78`), resolving conflicts only in
`docs/STATUS.md` and `docs/spec/08-frontend.md` (both append-style; kept every dated section and the
`/match/:id` row's superset of fields — APM column, Save as image card, raw dump link — plus this
branch's own `/matches` filter row). Folded the bundle-size history into one ordered list and replaced
the "rebuild pending" placeholder with the real post-merge number.

Docker checks on the merged tree (`storm-dev:latest`, throwaway PostgreSQL 17 on 55451, dedicated
target volume `storm-dev-target-replay-search`): fmt, strict Clippy (native workspace, `-D warnings`)
passed; 537 workspace tests passed (0 failed, 3 ignored); web-rs fmt/clippy native + wasm32 passed;
180 web-rs tests passed; all three Trunk release builds passed their size budgets (overlay 217,951
bytes gzip, sources 181,343 bytes gzip, **app 1,041,779 bytes Brotli**, cap 1,250,000); `actionlint`
clean on the full workflow set. (A workspace-wide `cargo clippy --target wasm32-unknown-unknown` over
the *server* crates fails on `mio`/`tokio` — those crates are never built for wasm32 in CI; only
`web-rs`'s own wasm32 clippy, which passed, is the real CI gate.) Not run: real OBS, Windows installer,
box DB validation, independent review, deploy. Pushed to `origin/feat/replay-search`; PR #58 not
marked ready.

## Replay search (2026-11-19), branch `feat/replay-search`

Approved spec: `docs/specs/2026-11-19-replay-search.md` (operator decisions: typed stat columns only, total in
`X-Total-Count`, the UI hero filter means "my hero"). `GET /api/matches` and `/api/matches.csv` gain `my_hero`,
`with`/`against`, `min_`/`max_<stat>` (kills, deaths, takedowns, assists, hero damage, healing, XP, APM) and
`min_len`/`max_len`, validated in `read/filter.rs` (400 `bad_filter` / `perspective_required`), built with
`QueryBuilder` binds only. Matches has a "More filters" panel with removable chips, "N games" from the header and
"Load more" by 100 (operator decision, 2026-11-19: 100-row pages, p95 <= 65 ms accepted, worst measured 61 ms);
Player and Compare link to `/matches?with=` / `?against=`. Migration **0018** adds a partial
MVP index (the existing MVP filter measured 157 ms).

Measured on a synthetic 3,500-game archive with real storm-stats JSON (not the box DB copy): 200-game pages
82–96 ms p95 with any filters (before: ~100 ms unfiltered, 157 ms MVP, 1.1 s at `offset=3000`), `limit=50` 21 ms.
**Operator decision (2026-11-19): 100-row pages, p95 <= 65 ms accepted, worst measured 61 ms** (100-row page, all
typed bounds) — this closed the open 50 ms target question; reading each player's award from the JSON remains the
floor, but the smaller page keeps it within budget. Shared host: a busy rerun reached 121 ms. App bundle
1,030,208 bytes Brotli after merging `origin/main` (2026-11-19, re-measured with the 100-row page): needs PR #53's
1.25 MB cap. Docker checks passed (fmt, clippy, 516 workspace tests with
PostgreSQL 17, web fmt/clippy native+wasm32, 154 web tests, trunk release build + size check at 1.25 MB). Browser
check on the synthetic archive: Braxis example, with picker, stat switch, chip removal, Load more, back button,
perspective error. Not pushed.

### Paging and parsing follow-up (2026-11-19)

The archive now uses one database snapshot for page + count. The UI discards stale responses on filter,
import, reference-revision or operator changes, advances by server rows rather than unique displayed IDs,
and offers retry/reload recovery. JSON and CSV reject repeated and unknown bound keys, including blank ones.
No migration changed. The **200-row contract is unchanged; <50 ms p95 remains open**: warm release HTTP p95
70.3 ms unfiltered, 75.3 ms teammate + death bound, 79.7 ms all typed bounds on the 3,500-game synthetic
fixture. Query variants and diagnostics are in the dated spec; the box DB was not used.

Passed on throwaway PostgreSQL 17/55520: 520 workspace tests (serial, 10 ignored), strict Clippy and fmt;
158 web tests, native/wasm Clippy and fmt, all three Trunk release builds and size gates (app 1,010,441 bytes
Brotli). A parallel workspace run hit an intermittent insights-corpus assertion; an earlier parallel run and
the fresh-DB serial run passed. Chromium verified native keyboard controls, stale responses across an injected
import event and filter change, same-offset retry and zero-progress reload. Real OBS, Windows installer,
box DB validation and an independent review were not run. No push or deployment.

**Operator decision (2026-11-19): 100-row pages, p95 <= 65 ms accepted, worst measured 61 ms** (100-row page, all
typed bounds, synthetic 3,500-game fixture); closes the formerly open 50 ms target. The UI page size (`LIMIT` in
`web-rs/app/src/pages/matches.rs`, "Load more") is now 100, not 200. No longer an open blocker.

## Merge of `origin/main` into `feat/replay-search` (2026-11-19)

Merged `origin/main` as a merge commit (session review, update-notes, CI action pins, standalone reference data
downloads, download page; conflicts only in this file and `08-frontend.md`, resolved keeping both sides).
Docker checks on the merged tree (`storm-dev:latest`, throwaway PostgreSQL 17, dedicated target dir): fmt,
clippy (native, `-D warnings`) passed; 433 workspace tests passed (3 ignored; an initial parallel run hit
`PoolTimedOut` under default Postgres `max_connections` and a shared host — a rerun with a higher connection
limit passed cleanly, confirming contention rather than a regression); web-rs fmt/clippy native + wasm32 passed;
165 web tests passed; all three Trunk release builds passed their size budgets (overlay 217,601 bytes gzip,
sources 181,309 bytes gzip, **app 1,030,208 bytes Brotli**, cap 1,250,000). Not run: real OBS, Windows installer,
box DB validation, independent review, deploy.
## Three-way merge: web-audit platform + match card + session review (2026-11-19), branch `fix/web-audit-platform`

Merged `origin/main` (`17e82fc`, shareable match card #59) on top of the earlier `ad3da36` (session review)
merge to clear PR #61's second conflict round (`docs/STATUS.md`, `docs/spec/08-frontend.md`; both
append-style, kept all three sides' content). Full recheck on the fully-integrated tree (web-audit
platform fixes + match card + session review together) in `storm-dev:latest` with a dedicated
`/src/target` and a throwaway Postgres 17: fmt, strict Clippy (native workspace; web-rs native +
wasm32), `cargo audit` (one pre-existing `chrono` unmaintained warning, unrelated to this branch),
530 workspace tests passed (10 ignored), 174 web-rs tests passed, all three Trunk release bundles
built, actionlint clean, and the server `Dockerfile` built successfully end to end (front-end Trunk
stage, server cargo-chef stage, runtime image). Bundle sizes on the fully merged tree: **app
1,026,938 B Brotli** (cap 1,250,000), **overlay 217,950 B gzip**, **sources 181,341 B gzip** (caps
300,000) — all within budget; the app figure moved from 1,027,189 B (match card + session review
only) to 1,026,938 B after also integrating this branch's own platform fixes (no new web-rs code in
this branch, so the figure is essentially a wash, not an additive stack). No push beyond
`fix/web-audit-platform` itself at commit time; no release or deploy.

## Web audit platform slice (2026-11-19), branch `fix/web-audit-platform`

Docker and Windows packaging generate Brotli/gzip siblings; the loopback binary served them byte for
byte, with dynamic fallback. Only fingerprinted bundles and matching managed image revisions are
immutable. Patch images suppress referrers and load lazily. OBS fonts are local, with OBS 31+ required.
Linux: 515 workspace tests passed (10 ignored), 55 reference tests also passed with the full pinned
archive, 153 web tests passed, strict Clippy and actionlint passed, both Docker targets built and all
six OBS routes passed the Chromium fixture smoke. Bundle sizes: app 996,438 B Brotli, overlay
217,940 B gzip, sources 181,344 B gzip. Tauri's merged configuration and resource mapping passed
local validation; actual Windows NSIS/WebView2 and real OBS are pending. No push, release or deploy.

Review fixes (2026-11-19): managed reference images no longer get `immutable` caching for a generation
whose artwork has not yet passed a real digest check (a restored DB reports artwork present but
unverified until the background worker hashes it; serving `?ref=<revision>` during that window now
answers `no-cache`, not `immutable`). The managed-image 304 path no longer forces `no-store`; a
conditional hit now keeps the selected representation's own cache policy (`immutable` or `no-cache`),
matching the `/v2` bundle middleware. Added a router-level test matrix for Range/If-Range/conditional
negotiation across identity/br/gzip representations (206/304/416, `Content-Range` totals, `Vary`,
`Cache-Control`) in `platform_tests.rs`. Found and documented, rather than assumed: tower-http 0.7's
ServeDir/ServeFile does not implement If-Range at all (a stale If-Range validator does not fall back
to the full body; Range always wins). Rechecked on the merged tree (origin/main's release-notes banner
integrated locally): server fmt, strict Clippy and 517 workspace tests passed (10 ignored, throwaway
Postgres 17); web-rs and packaging not reverified by this review pass (no web-rs or desktop changes).

Merged `origin/main` (session review, `ad3da36`) to clear PR #61's merge conflict (`docs/STATUS.md`,
`docs/spec/08-frontend.md`; both append-style, kept both sides' content). Full recheck on the merged
tree in `storm-dev:latest` with the pinned reference dataset and a throwaway Postgres 17: fmt, strict
Clippy (native + wasm32), actionlint and `cargo audit` (one pre-existing `chrono` unmaintained warning,
unrelated to this PR) all passed; 530 workspace tests passed (10 ignored), 160 web-rs tests passed, all
three Trunk release bundles built. Bundle sizes on the merged tree: app 1,016,390 B Brotli (cap
1,250,000), overlay 217,926 B gzip, sources 181,343 B gzip (caps 300,000) — all within budget; the app
figure moved from 996,438 B to 1,016,390 B because of the session-review page merged in from main, not
this PR's own change. No push, release or deploy beyond `fix/web-audit-platform` itself.
## Shareable match card (2026-11-19), branch `feat/match-card`

Approved spec: `docs/specs/2026-11-19-match-card.md`. Match page: "Save as image" + "Show player names"
toggle (off by default, remembered). The 1200×675 PNG is drawn client-side on a canvas (`core/card.rs` pure
layout + tests, `app/card.rs` thin canvas code) from the match detail, insights fights, minimap and portraits,
then saved through `<a download>`. No API change, no new crate (one `web-sys` feature, `TextMetrics`).

Earlier Chromium check on a committed-replay fixture (win, names on/off, missing minimap, missing portrait):
render+download about 200 ms. **Not done**: box DB games
(loss, no operator account), installed WebView2 download on MH-Home (acceptance item 15; decides the
`save_card` fallback).

Review fixes: the keyboard-operable privacy switch invalidates a named export before download;
unknown results no longer claim a winner, and download setup failures are reported.

Merged `origin/main` (`b89c12d`). Linux PostgreSQL 17 workspace tests: 513 passed, 10 ignored; web tests:
167 passed, including 14 card tests. Release app: **1,007,131 bytes Brotli** (cap 1,250,000). On the integrated
release bundle, Chromium saved an actual 1200×675 PNG with names off, canceled a held named export after the
keyboard toggle went off and back on, and surfaced an injected download setup failure. The fixture used a
committed replay with no operator configured and no artwork. Installed WebView2 item 15 still needs a real
file-save check; no native fallback was added.

Merged `origin/main` (`ad3da36`, session review) to pick up the merged session-review PR. Docker checks on the
integrated branch (storm-dev, throwaway PostgreSQL): fmt, strict clippy (native workspace; web-rs native + wasm32),
full workspace tests 526 passed/0 failed/3 ignored, web-rs tests 173 passed, trunk release build of all three
bundles. Release app with both features integrated: **1,027,189 bytes Brotli** (cap 1,250,000, overlay 217,627
bytes gzip, sources 181,306 bytes gzip).

## Session review (2026-11-19), branch `feat/session-review`

Approved spec: `docs/specs/2026-11-19-session-review.md` (operator decisions: baseline = modes played in the
session, best/worst = most stats above the hero average with KDA ties, fixed 3 h gap). New `GET /api/sessions` and
`GET /api/sessions/{id}` on the insights corpus (pure logic `insights/session.rs`); the Session page reads them
(`?s=<id>`, previous / next links, new Review section; "Your form" unchanged). Measured on a copy of the box DB
(3,492 games): p95 6.7 ms for both endpoints. Deviations are listed in the spec's implementation notes
(deaths count as better when lower; `baseline.modes` added).

Review fixes: rank only games with comparable data, using the rounded deltas returned to the page.
Transport and server errors no longer look like empty or missing sessions. Verified with the
server workspace tests on throwaway PostgreSQL and Chromium against controlled HTTP responses.

Merged `origin/main` (`b89c12d`). The incremental corpus test now checks owned IDs and player rows, not
global growth. Deleting two fixtures while inserting one reproduced the old assertion failure; the corrected
test and 15 parallel insights-suite runs passed. Linux PostgreSQL 17 workspace tests: 526 passed, 10 ignored;
web tests: 159 passed. Release app: **1,016,321 bytes Brotli** (cap 1,250,000). Installed standalone acceptance
and API latency during an import remain pending.

## Release notes in the desktop update banner (2026-11-19), branch `feat/update-notes`

The shell forwards latest.json `notes` (`Update::body`, trimmed, `null` when blank) in `update_status`; the web update
banner shows them behind a collapsed "What's new" toggle as plain text (`white-space: pre-line`) plus a "Release page ↗"
link to `desktop-vX.Y.Z` (opened in the system browser by the shell's `target=_blank` handling). Older shells without
`notes` keep the previous banner. Checked in Docker: web-rs fmt, clippy native + wasm32, tests, app bundle size;
desktop `cargo fmt --check` and the `updater.rs` state-machine tests in an isolated crate (no GLib in `storm-dev`).
**Not done**: full desktop clippy/tests (Windows CI `desktop` job), seeing the banner with real notes in an installed build.

## CI action pins and desktop release notes (2026-11-19), branch `ci/pin-actions-release-notes`

Every action in `ci.yml` is now pinned to a full commit SHA (version in a comment, Dependabot `github-actions`
bumps them; `dtolnay/rust-toolchain` follows its `stable` branch commit by hand, `toolchain: stable` explicit).
`release-desktop.yml` builds the release body and latest.json `notes` from conventional commits since the previous
published desktop release (`scripts/release-notes.py`, tests in the `checks` job). Checked: actionlint, Python unit
tests, a dry render on the real history. **Not done**: a real `release-desktop` run (next dry run shows the notes in
the draft body and job summary). The desktop UI does not display `notes` yet (09-operations.md, "Release notes").

## Standalone reference data downloads, desktop 0.1.2 (2026-11-19), branch `docs/standalone-reference-download`

Approved spec: `docs/specs/2026-11-19-standalone-reference-download.md`. The NSIS installer no longer
ships a reference snapshot (0.1.1 draft baseline: **110,766,415 bytes**); the standalone server
downloads it in the background, verifies and stages artwork, and activates it atomically while keeping
the last good generation. Replays import and stay browsable before the first sync; activation repairs
hero attribution in place (projected matches and cached 2D replays; scouting summaries are not
repaired, see spec notes). This PC shows sync status, an automatic-download toggle and retry.

Three review rounds fixed: stale 2D cache after repair, incomplete or oversized releases (completeness
checks; caps 512 MiB download / 1 GiB expanded / 32 MiB per image), off/on during a download (epoch),
`artwork` derived from local files (presence at startup, background hash), refused releases not
re-downloaded (Retry clears that memory; a SHA-256 mismatch counts after two in a row), atomic 2D cache
entries with a length header, cancelled rounds not counted as failures, 2D cache hits served without parsing the model
(p50 about 8 ms → 0.14 ms on fixture models: 6–8.4 ms before, 0.11–0.14 ms after), and no double fetch on first load.

Docker checks on the integrated branch: see the PR. App bundle ~996 kB Brotli (cap 1,000,000, ~4 kB
left). **Not done**: browser check of the refetch, Windows draft build, installer size comparison,
clean offline install and 0.1.1 upgrade on MH-Home (needs the machine online).

## Download page (2026-11-19), issue #39, branch `feat/pages-download`

Approved spec: `docs/specs/2026-11-19-github-pages-download.md`. Static page in `site/`, rendered by
`scripts/build-pages.py` from the latest stable release and deployed by `pages.yml` to
`https://matella.github.io/storm-codex/`. Only drafts exist today, so the page shows "no stable installer yet";
the stable path is covered by unit tests and a fixture render (desktop and mobile layouts checked locally). The
first real stable release must refresh the page by itself: check it then.

## Standalone identity and import polish (2026-11-18), branch `fix/standalone-identity-import`

Approved scope: `docs/specs/2026-11-18-standalone-identity-import-polish.md`. My Identity shows the latest known name for each standard replay folder by ToonHandle and replay time; manual names remain separate. Verified handles keep older matches attributable after a rename. A flat folder without a verifiable handle does not guess its owner. Import publishes initialized counters, preserves the settled status on no-op rescans, and ignores stale poll responses.

The review fixes serialize folder saves, discard queued events from removed folders, align the archive and CSV with the selected account, and refresh identity-sensitive statistics when owners or replays change. The Windows-only path validation test was restored.

Combined Docker checks after the fixes: formatting and strict Clippy passed, 479 workspace tests passed with PostgreSQL 17 (10 ignored), 150 web tests passed, and all three release bundles passed their size checks (app: 984,515 bytes Brotli). Component browser tests covered the live name update, unsaved manual edit, held poll, stable progress panel, account perspective and statistics refresh. Installed Windows acceptance and the possible console flash on MH-Home are not verified. Nothing pushed or deployed.

## Local insights (2026-11-18), merged in PR #37, not deployed

Spec `docs/specs/2026-11-17-local-insights-design.md` (approved 2026-11-18, issue #34), from the hotsdash.com
gap analysis (`docs/research/2026-11-17-hotsdash-gap-analysis.md`; operator: local only, no Twitch/Discord).
F1–F7 implemented: `/records`, early leads on `/maps`, team fights + time window + camps on the match page,
`/compare`, Player "Insights" tab. Server `crates/storm-codex-server/src/insights/` (logic, endpoints, in-memory
corpus with incremental refresh + startup warm-up); web `pages/{records,compare,match_insights}.rs`,
`core/insights.rs`. Contracts in `docs/spec/05-api.md` ("Local insights"), `04-serveur.md`, `08-frontend.md`.

- Damage over a time window is **not in replays** (end-of-game totals only); the window shows what is
  timestamped and the whole-game teamfight totals, labelled.
- Measured on a copy of the box DB (3,480 games, release build): warm endpoints 4–100 ms (player insights at the 100 ms API budget); corpus load 3.3 s at
  startup (background); server RSS 55 MB after it (11 MB without). App bundle 977 kB br (budget 1 MB: 23 kB left).
- Checked in a browser on the copy: Records, Maps early leads, match fights/window/camps (fight click → window
  in URL), Player Insights, Compare.
- Synced with `origin/main` at `c1a034f` (reference dataset adapter). On the merged tree: 475 workspace tests passed, 10 ignored, and 145 web tests passed. The unchanged watcher backfill ordering test failed once, then passed five targeted reruns and the full rerun. All three web bundles are within budget (app: 976,994 bytes Brotli).
- Resynced with `origin/main` at `0ad25d7`, including the Windows Postgres path fix (PR #35) and release workflow changes (PR #36). The desktop release workflow succeeded on the path-fix commit (run `44367878850`), and the operator reported a successful full installer. On the resynced insights branch, Rust formatting and Clippy passed and 475 workspace tests passed (10 ignored).
- **Not done on this branch**: Windows standalone acceptance with Local Insights (mh-home); deploy (R3, operator).
- Reviewer pass done (GADS): corpus staleness bug, possible panic on a bad team index, interleaved fights,
  front-end error/empty states, Records map/hero filters fixed; deviations noted in the spec.
- Fight rule (≤ 15 s, ≤ 30 map units, ≥ 2 deaths) and camp reasons are heuristics: tune on real games if they
  read wrong.

## Reference dataset adapter (2026-11-15), merged into `main` in PR #33

Spec `docs/specs/2026-11-15-reference-dataset-adapter-design.md` (D1–D7) implemented. New module
`crates/storm-codex-server/src/refdata/` (pure dataset → rows, `classify` = port of `PatchClassifier.cs`, `load` =
box loader `REFDATA_URL` + standalone `ingest_bundle` + `refdata trim`); migration 0017 (`aliases`, `channel`);
`/api/patches/{id}` accepts an old id; PTR kept out of `/hero-changes`; "Community notes" label in the patch pages.
Removed: `dim.rs` (`sync_*`, `vendor_images`, `backfill_hero_sections`, `ingest_snapshot*`), `read::hpn_proxy`,
`HOTSPATCHNOTES_URL`, `REFERENTIAL_URL`, `scripts/make-referential.sh`, `scripts/fetch-referential.ps1`.
`desktop/referential-pin.txt` pins release `data-d6776d73…` (2026-11-16; formerly used by the desktop release
workflow, now retained for CI tests). That release came from HotsPatchNotes PR 6: 260 patches (blog/forum duplicates merged), old ids as aliases, the
square `heroSelect` icons (D3), and a file-safe `Battleground.slug` that names the map art (the front's `map_slug`
follows the same rule, so "Checkpoint: Hanamura" → `checkpoint-hanamura`).

Verified: the 8 acceptance criteria except the clean-VM half of 7 (fixture tests; full release with
`REFDATA_DATASET_DIR`: 91 heroes, every talentId, 260 patches, 1,893 hero sections, 91 square icons, 35 map arts;
corpus talent-hero diff 40 players, no difference; end-to-end box run against the earlier release `data-c8d8ff8f…`,
second round = manifest only; trimmed bundle 66.2 MB). 254 of the 300 distinct old HotsPatchNotes internalIds
resolve; the other 46 are left out on purpose (19 old PTR notes, kept out by the dataset's PTR policy, which the
operator confirmed; 27 Nexus-only patches, a source the dataset may not use). Open points for the operator:
- `.env.example` and `crates/storm-codex-server/.env.example` still name `HOTSPATCHNOTES_URL` (the agent could not
  edit `.env*` files): replace with `REFDATA_URL`.
- Box deployment: set `REFDATA_URL` (or keep the default) in the box `.env`, drop `HOTSPATCHNOTES_URL`; the old
  .NET service can then be stopped.

## Standalone Windows installer (2026-11-14), branch `feat/standalone-installer` (not merged, not released)

Spec `docs/specs/2026-11-12-standalone-installer-design.md`, plan `docs/plans/2026-11-12-standalone-installer.md`
(Tasks 1–10 implemented). One Windows app: Tauri v2 shell (`desktop/`) supervising a bundled Postgres 17
(`crates/storm-codex-supervisor`) and the server in standalone mode (`STANDALONE=1`: loopback only, in-process replay
watcher `crates/storm-codex-watcher`, first-launch import with progress, `/api/standalone/*`), Welcome page and "This PC"
settings in the web app, tray, single instance, updater (signed, `latest.json`), export/import of all data, autostart
(off by default), NSIS installer (per user, keep/delete data on uninstall) and `release-desktop.yml`. Contracts:
`docs/spec/04-serveur.md` (Standalone import), `05-api.md`, `08-frontend.md`, `09-operations.md` (Standalone desktop app).

**Acceptance: not complete** — [`docs/standalone-acceptance.md`](standalone-acceptance.md). Run on the operator's PC
with a debug shell and the real replay folders (read in place, scratch data root): first-launch import of 3,427
replays with no manual step, hard kill mid-import then resume with no data loss (3,425 distinct files = 3,425
uploads), new replay live in 2.6 s, six OBS routes 200, second launch focuses the first, clean stop, accented data
root OK. Measured: parse median ≈ 140 ms (spike50), API p95 39 ms on 3,345 matches, backfill ≈ 2.7 min for 3,427
files, first start 7.7–8.8 s (debug shell). Fixed during the run: a port held on `[::]` by another program
(qBittorrent on 8088) made `http://localhost:<port>` reach that program (`pick_port` now probes `[::1]`); saved extra
folders now load before the server listens (were `[]` while seeding); Postgres' narrow-char tools now get every path
(binaries included) in a form that fits the ANSI code page (8.3 short path, else a junction in a private
`%ProgramData%\StormCodex-<SID>` folder), so a Cyrillic profile name works (L1, verified end to end with binaries and
data under a Cyrillic folder); replays the server stores as `parse_failed` are listed as "not imported" (L5).

**Final whole-branch review (2026-11-14): fixed** — C1 (VC++ runtime bundled app-locally in `postgres\bin` + static
CRT for the release server, both checked by `scripts/check-pe-imports.ps1`), I1 (archived paths relative + resolved
under the current archive: backups move across PCs), I2 (newer bundled reference snapshot ingested after an update),
I3 (outdated `parser_version` re-processed in the background, progress on Welcome), I4 (Host/Origin checks on the
whole app in standalone mode), I5 ("Start with Windows" in This PC), plus in-game names detected after the first
import (were the box operator's seed) and clean import error messages. Report:
`.superpowers/sdd/2026-11-12-standalone-installer/final-fix-report.md`. Not verifiable here: a VM without the VC++
redistributable (acceptance step 0), the release workflow and NSIS hooks (never run).

**Next step (operator):**
1. Generate the updater key pair (`cargo tauri signer generate`), set the secrets `TAURI_SIGNING_PRIVATE_KEY` and
   `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, replace `plugins.updater.pubkey` in `desktop/tauri.conf.json`.
2. Reference snapshot: done by the reference dataset adapter (above) — the pin names a dataset release and the
   release workflow trims it.
3. First dry run of `release-desktop.yml` (Run workflow → draft): proves the NSIS hooks compile; record installer
   size and first start in `09-operations.md`.
4. Run the VM acceptance checklist in `docs/standalone-acceptance.md` (install, live game, OBS, kill/power cut,
   update N → N+1, hooks, uninstall keep/delete, Cyrillic/accented profile, no HotS install, export/import).
5. Review/merge the branch and tag `desktop-v0.1.0`.

Follow-ups outside v1: runtime snapshot refresh, SQLite instead of bundled Postgres (matella/storm-codex#31), a code-signing certificate (SmartScreen).

**React removed (2026-11-12), branch `chore/remove-react-frontend`:** `web/`, `.nvmrc`, the CI `web` job, the Dockerfile Node stage, the `storm-codex-web` launch config and the server's React serving (`serve_spa`, `WEB_ROOT`, `WEB_V2_DIR`) are gone. `WEB_DIR` now points at the Rust bundles (`web-rs/dist`; `/app/web` in the image) and every page answers at `/`; `publish` waits for `web-rs`. Rollback = deploy the previous image tag. Last commit with the React sources: `2134853` (the `Port of web/src/...` comments in `web-rs/` refer to it). Specs 01/04/08/09/10, `gads/PROJECT.md` and the spec README rewritten for the Rust front-end; dated specs, plans, runbooks and STATUS-historique are left as written (history).

**Leftovers closed (2026-11-12):** nothing of React is left unported. The `window.__cal` hook is ported; Replay 2D (playback, calibration save, webm export) and every Cast write (New series, marks, start/remove game, winners, per-game and batch replay load, Draft pick/undo/reset, Draft replay Auto) were exercised in the Rust app on an isolated database, with no discrepancy found; stale comments fixed. Only `web/` itself remains, for rollback, until one release after the switch.

**Step 5 — the switch (2026-11-12), branch `feat/rust-frontend-switch`:** `WEB_ROOT=rust` makes the server answer every page at `/` with the Rust front-end (`serve_v2_at_root`, API routes first, bundle files stay under `/v2/<bundle>/`, `/v2/...` still works); the app picks its router base from the loaded URL (`route::init_base`), OBS URL hints and the Cast preview/copy URL follow it. Dockerfile: new stage `web-rs` (pinned Trunk 0.22.0-beta.1, built OK in Docker: 3.4 MB app dir), image sets `WEB_V2_DIR=/app/web-rs` and `WEB_ROOT=rust`, React build kept for rollback (`WEB_ROOT=react` + restart). Checked at `:8098` with `WEB_ROOT=rust`: pages, client-side navigation and back, `/draft` legacy redirect, Cast URLs, every OBS source (`/cast/overlay`, `/draft/overlay`, `/ticker`, `/widget`, `/queue`, `/now-playing`) and `/v2/...`, no console error. **Not done:** the full Docker image was not built end to end (only the `web-rs` stage; CI `publish` will), real-OBS pass on the final URLs (operator), deleting `web/` + its CI job + the Node stage (one release after the switch).

**Size pass (2026-11-11, measured, nothing changed in the build):** the complete app is **1,242 kB gzip / 911 kB brotli** (wasm 3.2 MB raw; React's whole JS+CSS is 246 kB gzip). The server already negotiates brotli, so the transferred size is the brotli one. Code size by crate: `tachys` view machinery 35 % (incl. `IntoAny`), `core` 13 %, `storm_web_app` 10 %, `reactive_graph` 9 %, per-type serde 5.5 %, `fetch` futures (`ScopedFuture`) 4.6 %. `opt-level="s"` is worse (1,406 kB gzip) than `"z"`; `wasm-opt z` is already on. Remaining levers, each small: a non-generic core for `ui::fetch` (about 4 %), fewer distinct `view!` shapes. Budget decided: **app <= 1 MB brotli** enforced in CI (`SIZE_CODEC=br`). JetBrains Mono is now self-hosted in the `sources` and `overlay` bundles (verified: no Google Fonts request from `/v2/ticker`; the overlay still loads Cinzel/Oswald from Google like React).

## Rust front-end migration — step 4 started: Scouting and Admin (2026-11-11)
Step 3 is complete. Step 4 (PR #27): **Scouting** (list and creation) and **Admin** (identity, upload health, tokens, teams, collections)
are ported and DOM identical to React on real data; Admin writes were exercised on the dev database. New `net::write` (authenticated
writes with the stored admin token) and `core/scouting.rs`. **Scouting report** is also ported (DOM identical to React on real data; rename, roster, upload, import tested). **Export HTML** is ported too
(`core/reportexport.rs` + `app/export.rs`; output equal to React's on report 3 modulo asset-rule order and minimap encodes). The **Player Identity tab** is ported too. The **Cast control room** is ported too (rail, scenes, pool, Draft Live and Replay; `core/castctl.rs`; DOM identical to React on every workspace; the destructive actions were later run on an isolated empty database, see `08-frontend.md`). Step 4 is complete. Next: size pass on the app bundle (operator sets the budget), then the step 5 switch (needs the operator's go).

### Earlier: step 3 complete
Fifth batch (PR #27): **Match detail** (DOM identical to React on match 2746, SVG attributes included) and **Live** (identical for the idle
state and for a synthetic game through a mock `/api/live`). The Match **Replay 2D** tab is ported (canvas pixel identical to React at the same time). Logic in
`core/matchdetail.rs` and `core/livegame.rs` (90 native tests); talents are loaded once and shared. **App size: about 640 kB gzip for the
wasm (13 pages → 15 pages)**: the size pass is overdue and the operator must set the app budget. Step 3 is done; next is step 4 (Replay 2D,
Scouting, Scouting report, Admin, Cast, Player Identity tab), then the step 5 switch (needs approval).

### Earlier: Hero, Trends, Hero changes, Patch added
Fourth batch (PR #27): **Hero** (URL-driven filter, maps, winning builds with talent names, patch history), **Trends**, **Hero changes**
(By hero / Timeline, filters, unfolded history) and **Patch**. DOM identical to React on real data for Hero, Trends and Hero changes
(including interactions). **Patch detail** could only be checked on its "not found" path (the dev database returns `null` for every patch);
the content goes through the same `SafeHtml` as the patch history. New: the HTML sanitiser, **without `ammonia`** (about 300 kB): an
allowlist walk over an inert `<template>` (`core/sanitize.rs`, `app/src/safehtml.rs`), stricter than DOMPurify; the operator should
confirm this replaces the spike's `ammonia` option. Lists of unfoldable entries are keyed (Leptos reuses rows by position, which moved the
open state of a `<details>` onto another hero). Logic in `core/herodetail.rs`, `trends.rs`, `patchnotes.rs`, `sanitize.rs` (75 native
tests). **App size: 533 kB gzip with 13 pages** (428 kB with 9): +105 kB for four pages, the size pass is now needed. Remaining in
step 3: Live, Match detail.

### Earlier: Players, Player, Synergies added
Third batch (PR #27): **Players** (debounced search, `?q=`), **Player** (cover, hero pool, recent games, chat habits; the Identity tab is a
placeholder until step 4 because it writes with the admin token) and **Synergies**, all DOM-identical to React on real data. Logic in
`core/players.rs` (62 native tests). **App size: 428 kB gzip with 9 pages** (361 kB with 6): the size pass the operator postponed is now
overdue before the remaining pages. Remaining in step 3: Hero, Trends, Hero changes, Patch, Live, Match detail.

### Earlier: Session and Matches added
Second batch (PR #27): pages **Session** and **Matches** (DOM identical to React on real data; Matches filters live in the URL and were
exercised: mode, result, MVP, map search, reset, CSV/JSON links, row click and back). Logic in `core/dashboard.rs` (last session with the
3 h gap, tallies, filter and URL parameters), 58 native tests. **App size is now 361 kB gzip with 6 pages** (was 274 kB with 4): each page
costs about 40 kB, so the full app would be around 1 MB gzip; the operator must set the budget, and a size pass (view generics, `opt-level`,
wasm-opt level) is worth doing before the later pages. **Match detail** (dynamic JSON, timeline, chat, bans, XP curve) is next, then
Players, Player, Hero, Synergies, Trends, Hero changes, Patch, Live.

### Earlier in step 3: app bundle, layout, 4 pages
After the operator's go ("continue to pages"): new bundle `web-rs/app` (`/v2/app/`, router base `/v2`), with the top bar, the live
channel (toast, "online", new-patch dot), the onboarding and what's new modals, the `/draft` redirects, and the pages **Heroes, Maps,
Patch Notes, Leagues** (normalised DOM identical to React on real data). Fonts are now self-hosted (`web-rs/app/fonts`). The other
pages show a placeholder. **Size**: the app bundle is 274 kB gzip with these 4 pages, so it will pass 300 kB with the other pages and
the sanitiser; the 300 kB contract is for the OBS bundles, the operator has to set the app budget (CI records the size without a limit
for now). **Checklist of what remains in step 3**: Session (dashboard), Live, Matches, Match (without Replay 2D), Players, Player, Hero,
Synergies, Trends, Hero changes, Patch. **Next**: Session and Matches, then the player and hero pages.

## Rust front-end migration — step 2 done: the six OBS sources are ported (2026-11-11)
All OBS sources now exist under `/v2/`: `/cast/overlay`, `/draft/overlay` (bundle `overlay`, 229 kB gzip) and `/ticker`, `/widget`,
`/queue`, `/now-playing` (+ `?mini`, `?reveal`) (bundle `sources`, 191 kB gzip). Each checked in the browser against React: normalised DOM
identical on real data and on a synthetic multi-game session (mixed modes, awards, two operator accounts, streak, music card); reveal
phases observed (big, then mini after about 2.6 s). Logic lives in `web-rs/core` (`session.rs`, `music.rs`, `route.rs`) with native tests
(35). One bundle for everything came to 314 kB (over the 300 kB contract), so the session and music sources are a second bundle; the server
routes each path to its bundle (test `v2_serves_app_and_overlay_pages`); CI builds and size-checks both. **Blockers**: (1) real-OBS check
of each source (operator; `/v2/cast/overlay` was already pending); (2) **checkpoint (spec section 8): the operator decides whether to
continue with the app pages** (step 3 read-only pages, step 4 interactive pages, step 5 switch); (3) the switch needs approval. **To
fix before the switch**: self-host JetBrains Mono (loaded from Google Fonts in `base.css` and the cast CSS); the Dockerfile does not
build `web-rs` yet. **Next** (after the go): app bundle `web-rs/app` and the read-only pages.

## Rust front-end migration — step 1 foundation started: `web-rs/` + `/v2` (2026-11-11)
Started **before** the real-OBS go (operator's call: "continue"): React stays at `/`, everything lives under `/v2/`, so it is
discardable if the OBS check fails. Done: `web-rs/` workspace (`core`, `overlay`), the cast overlay (five scenes) served at
`/v2/cast/overlay` by the server (`WEB_V2_DIR`, test `v2_serves_app_and_overlay_pages`), CI job `web-rs` with the 300 kB size budget
(227 kB), docs (04, 08, 09, 10). GADS 1.3.0 pulled (`gads/standard/CODING_PRINCIPLES.md`: surgical changes, no speculative code):
only what the overlay uses was carried over from the spike. **Blockers**: (1) real-OBS check of `/v2/cast/overlay` (operator) before the
go is final; (2) checkpoint after step 2 (OBS sources): the operator decides whether to continue; (3) the switch needs approval.
**Next**: `/v2/draft/overlay`, `/ticker`, `/now-playing`, `/widget`, `/queue` (each needs its own real-OBS check), then the checkpoint.

## Rust front-end migration — Leptos chosen (2026-11-11)
The operator picked **Leptos** after the step-0 spike (overlay with all scenes ≈ 219 kB transferred vs
≈ 287 kB for Dioxus, 300 kB limit). Decision recorded in §6 of the spec. **Still open before the go**: real-OBS
check of the Leptos overlay (operator), cold time-to-first-scene measured on it. Next (after go): port order §8,
step 1 foundation. The Dioxus spike apps stay in `spike/` as reference only.

## Rust front-end migration — step 0 spike: overlay, profile, control room, canvas, sanitising done (2026-11-10)
`spike/frontend-rust/` (own workspace, excluded from the root one; results in its `RESULTS.md`).
The cast overlay (`ingame` + `series` map strip) and the player profile (Stats / Identity tabs) run in
Leptos 0.8 and Dioxus 0.7 against the real server with a shared Rust core: DOM identical to React's,
overlay behaviour (fade, live update, reconnection) and profile behaviour (`?tab=`, show all) verified.
All five overlay scenes (lineups, post-game slides, draft included) are DOM-identical to React in Dioxus and
identical in Leptos but for two `<g>` wrappers in an SVG: ≈ 219 kB (Leptos) / ≈ 287 kB (Dioxus) transferred, the
latter only 4 % under the 300 kB limit (React ≈ 143 kB for one scene); profile ≈ 215 / 294 kB gzip. Canvas + `MediaRecorder` and sanitising pass, but the Rust sanitiser alone costs ≈ 296 kB gzip, so
it cannot live in the bundle the overlays load. The reduced control room (`/cast`: scene tabs, Put on air,
scaled preview, Blue team editor, error banner) behaves the same in both: ≈ 137 kB (Leptos) / ≈ 260 kB
(Dioxus) gzip. **Not done**: rest of the control room,
real-OBS check (operator), cold time-to-first-scene, a real patch page. No go decision yet.
Tools installed on the PC: `trunk` 0.22.0-beta.1 (0.22.1 needs rustc 1.96), `dioxus-cli` 0.7.10,
`wasm-bindgen-cli` 0.2.130.

## Rust front-end migration — spec validated (2026-11-10)
Spec `docs/specs/2026-11-09-rust-frontend-migration-design.md`: port `web/` to Rust/WASM served by the
same Axum server, page by page under `/v2/`, React kept until the operator approves the switch.
Step 0 = throwaway go/no-go spike in `spike/frontend-rust/` (Leptos vs Dioxus on the player profile,
cast control room and cast overlay). **An overlay that misses its size/time limit ends the whole
port** (operator decision). Real-OBS checks are the operator's. Dependencies upgraded the same day
(PR #19: sqlx 0.9, redis 1, sha2 0.11, tower-http 0.7, React 19, TypeScript 7; `libsqlite3-sys`
RUSTSEC-2026-0459 ignore stays until sqlx allows >= 0.39).

## APM per game and per player (2026-11-08, branch `feat/apm`)
Spec `docs/specs/2026-11-08-apm-par-partie-design.md` (operator request, batch D "keyboard" reduced to APM).
`storm-stats` counts the `SCmdEvent`s per toon (`Output.actions`, outside parity), migration `0016`
(`match_players.apm`), `PARSER_VERSION` 4. API: `avg_apm`/`apm_games`/`recent[].apm` on
`/api/players/{toon}`, `apm` per player on `/api/matches/{id}`. Web: Avg APM tile, badge per recent
game, APM column in the score table. **To do (operator)**: `POST /api/admin/reprocess` to fill
`apm` on the corpus. Rest of batch D (keys used, fingerprint): not done.

## Chat habits (2026-11-08)
Plan `docs/plans/2026-11-08-chat-habitudes.md` (spec `2026-11-08-signaux-replay-supplementaires-design.md`, batch C).
`GET /api/players/{toon}/chat` (`players/chat.rs`): measures only, never the text, no
migration. "Chat" section of the player page + compact line in the scouting "Their players"
(not in the HTML export). **Remaining** (specs approved, plans to write): B deserters, A cosmetics,
E level (mastery/boost), D keyboard. Idea 2 (groups) dropped: empty fields in the replays.
Verified: clippy, `cargo test` (dev Postgres), vitest 256, web build. Not checked by eye: rendering
of the section with real data.

## Hotkey profiles → accounts of the same person (2026-11-08)
Spec `docs/specs/2026-11-08-profils-hotkeys-comptes-design.md` (approved). `storm-stats` reads
`SUserOptionsEvent.m_hotkeyProfile` (outside Node parity), migration `0015` (`match_players.hotkey_profile`),
`PARSER_VERSION` 3, module `players/profiles.rs`, signal `profile` (strong, HIGH on its own), section
"Hotkey profiles" of the Identity tab. **To do (operator)**: `POST /api/admin/reprocess` on the
corpus to fill the column, then a probe on the real corpus to tune the generic threshold (5 accounts).
Verified: clippy, `cargo test --workspace` with dev Postgres, vitest, web build.

## Full review + fixes (2026-11-07, branch `fix/revue-complete`)
Operator request: review the whole project then "fix it all". No data contract change
(no migration, no `PARSER_VERSION` bump).
- **Dev database**: migration `0014` had been applied during PR #12 then rewritten before the
  merge → `VersionMismatch(14)` and 97 DB tests failing on the dev database (CI starts from an
  empty database). No other database affected (the box does not have `0012`). Repaired: schema already compliant,
  checksum updated in `_sqlx_migrations` (10 `ranked_results` rows kept).
  CI guard: `scripts/check-migrations.sh`.
- **Server**: `pending` uploads resumed at startup; archive written atomically; clean
  shutdown (SIGTERM, 0.5 s measured in the container); gzip/brotli compression; `/assets/*` in
  immutable cache; cast/draft writes guarded by `ADMIN_TOKEN` when it is set; DB errors
  no longer swallowed (token revocation `404`/`500`, teams/collections `500`, reprocess logged);
  admin token compared by digest; reference data retried every 10 min as long as it is empty.
- **Front**: pages loaded on demand (main bundle 535 → 240 kB); admin token sent
  by the control room and the draft (`authHeaders`); react-router 7, vite 8, vitest 5, dompurify 3.4.17.
- **storm-stats**: `process.rs` split into `src/process/` (7 files) with no logic
  change — outputs identical byte for byte on 114 replays, parity 114/114.
- **Docker/CI**: cargo-chef (rebuild after a code change: 91 s), non-root user
  (uid 10001) + `storm-codex-init` service that resets `/data` to that uid; a single workflow: fmt,
  frozen migrations, clippy/tests, `cargo audit` (clean; `rsa` ignored as it is never compiled),
  `npm audit`, then publication of `latest` + `sha-…` **only if everything is green**; `publish.yml`
  deleted; `cargo fmt` applied to the whole workspace.
- **Verified**: see the PR report (commands and results). **Not done**: deployment on the
  box (on the first deployment, `storm-codex-init` resets `/data` to uid 10001 automatically);
  the stray file `e399b92a…` at the root (not tracked by git) still has to be deleted by hand.
- **Deployment warning**: if `ADMIN_TOKEN` is set on the box, the `/cast` control room and the
  draft now require the token entered in Admin (otherwise `401`). The OBS overlays are not
  affected (read-only).

## Cast control room — batch replay import (2026-10-31, merged into `main`, PR #10)
Spec `docs/specs/2026-10-31-cast-batch-replay-import-design.md` (approved, amended 2026-11-01: per-file routes,
`series_changed` guard, Swap sides option). Verified: `cargo test --workspace` with Postgres, `tsc`, vitest.
**Not verified**: browser walkthrough of the batch import.

## Cast control room — usability (2026-10-31, merged into `main`, PRs #9 and #10)
Spec `docs/specs/2026-10-31-cast-usage-ux-design.md` (approved by the operator, recommended choices). Shipped in the working tree: `since_ms` (server rotation anchor, `POST /api/cast/slide`); permanent OBS URL + skin + copy; explicit going on air; steps and next action in the rail; plain-language errors; labels. Verified: clippy `-D warnings` green, `cargo test -p storm-codex-server` 254 passed, vitest 247 passed, `npm run build` OK. **Not verified**: manual walkthrough in the browser (spec criterion 3) and rotation measured over two tabs (criterion 5). Not deployed on the box.

## Cast control room — SHIPPED on 2026-10-27 (PR #5 merged into `main`; **not yet deployed on the box**)
Spec `docs/specs/2026-10-25-cast-control-room-design.md` · plan `docs/plans/2026-10-25-cast-control-room.md`.
A **series** (Bo1/3/5/7, Fearless/Standard/Normal, map pool, 2 teams × 5 players, logos) is the single source
of truth for the teams; the caster drives it from `/cast` and OBS reads `/cast/overlay`.
- **Server** `src/cast/`: `series.rs` (pure engine: veto in any order, games, computed/forced score),
  `store.rs` (singleton `cast_live`, migrations `0012_cast_live` + `0013_cast_logo`, fallback to a fresh series if the JSON is unreadable),
  `sync.rs` (series → draft, one way; starting a series aligns the draft engine, R20), `api.rs`
  (`/api/cast`, `/series`, `/teams`, `/pool/map`, `/games/start`, `/games/{n}/winner`, `DELETE /games/{n}`, `/score`, `/scene`,
  `/lineup-mode`, `/slide`, logos `/logo/{side}`, `GET /api/cast/lineup`), `lineup.rs` (3 recent heroes / 20 games,
  hidden < 5 games), `summary.rs` + `replay.rs` (`POST /api/cast/games/{n}/replay`: **Custom** replay decoded on
  the fly, **nothing written to the database**, Blue/Red orientation proven by toon then name, `?swap=1`). WS `cast.updated`.
- **Front**: `/cast` (control room: series/teams rail with a player picker, pool, preview = the overlay in an iframe,
  Lineups / Series / Draft / In-game tabs, Draft moved here; `/draft*` redirect to `/cast?scene=draft`),
  `/cast/overlay` (outside Layout, transparent background for OBS: `lineups` A/B scenes, `series` + post-game slideshow
  with 4 tabs, `draft`, `ingame` with tabs anchored on the 1920×1080 HUD, `hide`).
- **Measurements (release build, dev Postgres, 2026-10-27)**: scene → overlay updated **7–9 ms** typical, **37 ms** max
  (12 switches, DOM of a browser on 127.0.0.1, not OBS; WS `cast.updated` received in 4–6 ms; budget < 500 ms) ·
  `GET /api/cast/lineup` 10 players **median 5.9 ms, p95 8.1 ms, 1st call 40 ms** (budget < 100 ms) ·
  **post-game decoding: 417–444 ms** (full route, local upload of 1.6 MB included, Custom Tomb replay) — measured
  **under load** (a game was running, CPU ~68%); the margin to the 500 ms budget is **thin** and **no
  idle re-measurement was made**: we cannot separate machine load from a possible regression (e.g. building
  the task 9 summary). For the record, an earlier run during development (other replays, undocumented conditions)
  gave 178–203 ms for the route; `docs/spec/05-api.md` also cites a `storm-stats-dump --bench` bench (6 Custom
  replays, median 177 ms) — **different** measurements, not comparable with this one.
  **Measure on `127.0.0.1`, never `localhost`**: on Windows, `localhost` tries IPv6 first and adds ~2 s
  of fallback per request, which skews every timing.
- **Verified end to end** (real Custom Tomb of 2026-09-27, real toons): Bo5 Fearless series pool 10, veto out of order,
  game 1 + replay → lineups A→B ("awaiting game data" for unlinked players), post-game slideshow
  matching the raw storm-stats output (takedowns 28/15, damage, bans), live draft + replay, In-game scene on
  `ingame.webp` (anchors 39.20% / 59.65% / 9.90%, 40-character name truncated with "…"), server restart:
  cast **and** draft state identical byte for byte.
- **Fix wave (final review, 2026-10-27)** verified in the browser on 127.0.0.1 (release build):
  R21 "Remove game" then "Change winner" from `/cast` (map launchable again, draft score followed); R22
  Bo3 2-0 → "GAME 2" (In-game and Series); Draft scene rendered with the series inactive, Series hidden; WS reconnection:
  server stopped, scene changed **in the database** (no event), server restarted → `GET /api/cast` sent within the millisecond
  of the WS reopening, overlay updated ≈ 1 s after the restart (over 3 tries, the 10 s safety net / TanStack
  retries sometimes delivered the state before the WS — both paths lead to the same state). Not in OBS.
- **Fix wave 2 ("Fix it all", 2026-10-28)** — everything that was deferred or "ship as is", except the
  R26 design choices (below): **versioned** cast persistence (an old snapshot never overwrites a
  recent one) and `500 persist_failed` if the write fails (R24); draft sync on the **current** cast state; stable
  error codes (`CastError::code`); `store::load` distinguishes DB error / unreadable JSON / newer schema;
  logos: byte signature checked (`415 mime_mismatch`); lineup: toon > 64 bytes → `400 bad_toon`, `EXPLAIN`
  must name `match_players_toon_idx`, test cleanup guaranteed; slideshow validated (R25: existing `game` otherwise
  `409 UnknownGame`, `index` ≤ 99 otherwise `400 bad_index`, control room 1–3600 s); forts·keeps `null` without Fort/Keep;
  `series_id` re-checked after decoding a replay (`409 series_changed`); the draft's replay queue follows the
  format of an active series (M5); replay response with `orientation` and `forced_against_evidence` (note visible
  in the control room); `draft/replay/load` decoded like the cast replay (M2: `spawn_blocking` + guard + `parse_sem`).
  Front: overlay exit fade, strip of 11–14 maps on three rows, preview without image at 0.4, full
  tabs pattern (arrows = focus only), aria for maps/winners, rail resynchronised by the server version seen +
  `TeamEditor`, "last search" guard of the player picker, "loading…"/error in the lineups preview,
  "auto" label of the slideshow, "Swap sides" unticked after drop, Live/Replay styled, shared helpers.
  Wave 3: the overlay's outgoing layer keeps the SAME instance (stable layer id used as `key`,
  `sceneTransition`) — its slideshow tick is no longer reset during the fade; the replay also re-checks the
  map of game `n` (number reused after R21 → `409 series_changed`); `/slide`: `SeriesInactive` guard before
  `bad_index`; `500 pool|io` documented; v2/v1 persistence edge case documented.
  Verified in the browser (release build, 127.0.0.1:8089, DOM): pool of 14 maps = 3 rows without overlap
  (bottom at 589 px / 1080); scene change → outgoing layer kept ≈ 300 ms with the old scene then unmounted
  (opacities not observable: preview pane in the background, animations frozen); tabs (local `aria-selected`,
  tabpanel, → moves the focus without changing the on-air scene); Live/Replay styled in both sub-modes;
  player search: Find disabled during the request, typing during the request → no stale list. Not in OBS.
- **Deliberately not changed (R26, design choices for the operator to decide)**: a click on a scene tab
  puts it on air **and** opens its workspace; the control room's "Start game" does not advance the draft and does not set
  its map; no automatic proposal of the decider when only one map remains; Google Fonts loaded via
  `@import` (Fontsource = a dependency decision, consistent with the draft overlay); R7 logos kept by a
  new series; R18 Blackheart's Bay in the allow list; writes in open mode; `PoolPanel` outside the rail (R11).
- **Not verified / caveats**: scene → overlay time measured in a browser on 127.0.0.1, **not in OBS**;
  the In-game scene was checked on a **still image** in an iframe, not on a live capture; the Fearless
  dimming of the lineups was **not seen on screen** (only the "HEROES LOCKED" banner and the G1 labels in the DOM);
  draft-replay script and orientation **not seen on screen**; **no comparison with a match page** (a
  Custom replay has no `matches` row: compared with the raw storm-stats output; proof of "nothing written to the database" =
  matches/uploads/match_players counts identical before/after two uploads: 6593/2862/51050).
- **Tests**: `DATABASE_URL=postgres://storm:storm@localhost:5433/storm_codex STORM_CAST_CUSTOM_REPLAY=<a Custom
  .StormReplay> cargo test --workspace` (without `DATABASE_URL`, the DB tests skip silently; without
  `STORM_CAST_CUSTOM_REPLAY`, the real-bytes test is skipped) → **271 passed, 3 ignored** (server: 227); after the
  final review fix wave: server **230 passed, 3 ignored** (`cargo test -p storm-codex-server`),
  web **201**; after wave 2: server **248 passed, 3 ignored** (+ real-bytes test Custom Tomb green with
  `STORM_CAST_CUSTOM_REPLAY`), web **238** (22 files);
  `cd web && npm test && npm run build` → 186 web before this wave; `cargo clippy --all-targets -- -D warnings` clean.
  The repo's DB tests leave fixtures in the dev database (one run: matches +454, uploads +10, match_players
  +2,912): **pre-existing** behaviour (mostly `players/`); the `cast/lineup.rs` tests also use the helper
  `insert_match` (a few rows, exact share not measured). Purge: `cargo test -p storm-codex-server purge_fixtures --
  --ignored`. The cast dev database (`cast_live`, `cast_logo`, `draft_live`) was **cleaned** after the check.
- **Known limits**:
  - *Draft*: **starting a series (`POST /api/cast/series`) resets the draft engine** (format/steps rebuilt,
    cursor 0, series bans emptied, replay game deselected, auto playback stopped) and **so clears a draft in
    progress** (R20); during an active series, the draft's "New series" is **disabled** (the series is managed from the
    rail); "Next game ›" stays active and only acts on the draft engine (Fearless bans accumulate) — the control room's
    "Start game" does not advance the draft.
  - *Replay of a game*: Blue/Red orientation by toon then name (R16); without proof, team 0 = Blue, but an
    entered winner that contradicts it → `409 side_mismatch`; `?swap=1` forced against contrary proof is **accepted
    but flagged** (`forced_against_evidence`, note in the control room); series replaced during decoding →
    `409 series_changed`; forts·keeps removed on maps without Fort/Keep; map objectives = allow list (R17), Blackheart's Bay kept on a thin corpus (1 game) —
    the operator may prefer to remove it (one constant + one doc line, R18).
  - *Slideshow* (R15): slide 0 = map strip, slides 1–4 = breakdown tabs (damage, healing, siege,
    takedowns), only slide 0 exists without a summary; in auto, the preview and the OBS source each have their own timer
    (the control room shows "auto", without claiming to know the slide on air).
  - *Overlay*: "GAME k" badge — R9 (game in progress, otherwise last + 1) and **R22** (series decided, one side at
    ⌈bo/2⌉: number of the last game); the Draft scene shows even without an active series (R19); the WS re-reads
    `cast`/`draft` at each reconnection (+ 10 s safety net); entry and exit fade ≈ 300 ms; In-game anchors =
    constants (`web/src/cast/anchors.ts`) to recalibrate if the game's UI changes; mode B only assigns a hero to a player
    linked by toon or exact name (never by position).
  - *Control room*: recoverable click error (**R21**): "Change winner" on a winner entered without a replay summary,
    "Remove game" (`DELETE /api/cast/games/{n}`) on the last game without a result; a winner coming from a replay
    can only be corrected by reloading the right replay. `POST /series` **keeps the existing logos** (R7, clear via `PUT /teams`); `PoolPanel` under the
    workspace and not in the left rail (R11). Database write failure = `persist_failed` banner (state applied in memory
    only, it will be lost at restart if the database stays unavailable).
- **Remaining**: final review then merge; **re-measure the post-game decoding on an idle machine before deployment**
  (417–444 ms measured under load); purge the fixtures from the dev database (`purge_fixtures`, see Tests); confirm in a real cast "replay team 0 = Blue" when there is no player proof; **deployment on the
  box** (rsync + docker compose build, migrations `0012_cast_live` **and** `0013_cast_logo`) and a trial on a real OBS
  broadcast; decide with the operator on rewriting history for the old `ingame.webp` capture (commit `cf372fa`,
  real names visible; the current version is blurred under the HUD strip).

## Draft from a replay — SHIPPED (2026-10-25, merged into `main` PR #4, not yet deployed)
Spec `docs/specs/2026-10-25-draft-replay-design.md`, plan `docs/plans/2026-10-25-draft-replay.md`, mockups
`docs/draft-replay-mockup.html`. Page `/draft/replay` (remote control) + existing OBS overlay: we load
**Custom** replays (nothing written to the database), the draft is prepared hidden then revealed **phase by phase** (12
Standard phases), by hand (Space) or in auto (**30 s per phase**), with a replay queue and **fearless**.
Verified on 3 real Custom replays (27/09/2026): loading 178–340 ms (release, local upload included, budget
< 500 ms), scripts matching the parser's `turn` (anonymised fixture committed), fearless (10 picks of
game 1 unavailable in game 2), auto-play at 2 s sampled, overlay empty → filled → "ready" after Reset.
Tests: 118 Rust (8 of them integration tests on local Postgres) + 101 web. Assumption to confirm in a real cast:
team 0 = Blue, team 1 = Red. Also fixed along the way: clippy lint `chunks_exact` (storm-replay-viewer) that
was failing `main`'s CI. **Not done**: manual editing of team names from this page (use `/draft`).
Custom replays without picks (games without a draft) → refused (`no_draft`).

## Player search + linked accounts SHIPPED on 2026-10-25 (merged into `main`)
Spec `docs/specs/2026-10-25-recherche-joueurs-design.md` (approved + amended on 2026-10-25) · plan
`docs/plans/2026-10-25-recherche-joueurs.md`.
- **Server** `src/players/`: `names.rs` (**dated** name history — current name = last seen in
  time, not `players.last_name`), `search.rs` (`GET /api/players/search`, old names included, `_`/`%`
  literal, p95 **20–26 ms** on 2,723 games / 7,618 players), `similarity.rs` (**pure** scoring),
  `features.rs` (cosine, talents, overlaps), `identity.rs` (token owners, pre-selection
  bounded to 30, ~400 ms/player), `api.rs` (`GET …/identity`, `PUT …/links/{other}` 🔒). Migration `0011_player_links`.
- **Front**: `/players` page, Stats / Identity tabs on `/player/:toon`, "Also plays as X →" line
  (confirmed link or HIGH suggestion only). Verified in the browser (search for an old name,
  Identity tab, Confirm → confirmed link, suggestion removed).
- **Deviations from the spec, reported to the operator**: "same uploader" signal → "token owner"
  (main ≥ 50% + other accounts ≥ 10% never in a game with them); operator and owners
  excluded from the teammates signal; front route `player/:toon` kept + `players`.
- **Known limits**: players seen *only* in scouting not searchable (isolated tables); search
  not accent-insensitive; no "undo a decision"; weights/thresholds of `similarity.rs` = starting
  values — **to review with the operator** on real cases (many LOW "teammates + hours" suggestions
  at 40–49 in the large social circles; the HIGH ones seen are plausible, e.g. Argas ↔ lilgas 72).
- **Tests**: `DATABASE_URL=postgres://storm:storm@localhost:5433/storm_codex cargo test -p storm-codex-server`
  (without it the DB tests skip silently). Test fixtures: `cargo test -p storm-codex-server
  purge_fixtures -- --ignored`; measurement: `mesure_p95_recherche`, `sonde_identite_corpus_reel` (`--ignored`).
- **Next step**: review of the thresholds with the operator, merge of the branch.

## Live in-game feed — server + `/live` page SHIPPED on 2026-10-24 (verified by simulator)
Spec `docs/specs/2026-10-24-feed-live-en-partie-design.md` (operator decisions of 2026-10-24) ·
plan `docs/plans/2026-10-24-feed-live.md` · measurements `docs/research/2026-10-24-tempwritereplay-live.md`.
- **storm-replay**: `StreamDecoder` (chunked decoding of the bare streams) + `*_events_raw()`.
  Splitting into 4 KB / random / byte by byte = whole decoding (mini-corpus).
- **Server** `src/live/`: `POST /api/live/chunk` (idempotent per offset, `409` on a gap, `413` beyond
  64 MB), `/end`, `GET /api/live?scope=self|allies|all&me=`, `DELETE` (admin guard), WS
  `live.updated` (stateless signal). Pure reducer; unit → hero table derived from the archive (90/90).
  A replay replayed in 4 KB blocks matches `details` (heroes) and storm-stats (deaths, takedowns,
  talents) on the 3 committed replays.
- **`/live` page** ("Live" nav) = `LiveGame` component: three visibility levels (default "Me +
  scoreboard"), unnamed abilities (key presses), event feed.
- **Criterion 2 measured**: chunk → `live.updated`, p95 **1.7 ms** (budget 200 ms). Operator: lobby
  taken into account only if its hash = session id (`X-Session` = SHA-256 of the battlelobby);
  "single human" inference restrained (tested on each block of a 10-player game).
- **Verified**: `examples/live_sim.rs` replayed the Sandbox game of 2026-10-24 (76 blocks) and a
  10-human game (259 blocks) against the release server + dev Postgres; page verified in the browser
  (idle, in progress, finished, three levels, 375 px). Finding: in Sandbox, the talent
  reset re-emits all the `TalentChosen` → the table keeps the last choice per tier.
- **`client-rs` watcher WRITTEN (2026-10-25)** — Hots-Overlay repo, `client-rs/src/live.rs`, commit
  `ac093e7` (matella/Hots-Overlay `main`): lobby → `/api/lobby`, full 4 KB blocks → `/api/live/chunk`
  (offset held per stream, `409` → resend, box unreachable → catch-up), end → queue + `/end`;
  game already finished at startup → nothing. 12 unit tests + 2 end-to-end runs (including a server
  cut and a watcher restart).
- **Spike done (2026-10-25)** on a 10-human **ARAM** game with the real watcher:
  `docs/research/2026-10-25-feed-live-spike-aram.md`. Orders of the **10** players present during the
  game; median delay **~5 s** for the abilities, **~28 s** for the tracker (the opposite of
  Sandbox); build readable mid-game from the **process path** (`Versions\BaseNNNNN`). **Criterion 3
  held** (final state = projection of the replay, 10/10 players).
- **Remaining**: spike point 4 (clock alignment with the in-game display); re-measure on a QM or
  SL; `X-Build` from the process path in `client-rs`; "in game" state of `/companion`
  once the page exists; naming of the abilities (step 2). **Not yet deployed on the box.**
- **Bug seen during the spike (outside live)**: in the projection of an ARAM replay, the heroes named in
  `deaths[].victim/killers` are not those of the game (`players[].hero` is correct) — to analyse
  in `storm-stats`.
- **Side finding**: the game of 2026-10-24 ran on build **98348** (2.57.0), newer than our
  tables (96477); heroprotocol had not published it (checked on 2026-10-24). Decoded correctly by the
  "last known protocol" fallback.

## "Dossier" design for the whole app — spec APPROVED on 2026-09-27, rolled out in batches
Spec `docs/specs/2026-09-27-design-dossier-app-design.md` (+ mockups). OBS overlays out of scope.
- **Batch 0 (foundations) — done**: self-hosted fonts (Fontsource, 132 KB latin), tokens in
  `theme.css`, global design system `src/ds.css` + `components/ds/`, new top bar,
  Scouting pages migrated (visually identical). `body` unchanged → OBS sources unchanged (only
  nuance: JetBrains Mono is now actually loaded where `.mono` already used it).
- **Batch 1 (core) — done**: Session, Matches, Match detail redone (all functions kept;
  level curve moved from uPlot to a stepped SVG, `LevelChart` deleted; uPlot stays as a
  dependency). Session: the coverage now follows the **operator's last game** (before:
  the archive's last game, even without them). Verified by headless Edge screenshots (real data).
- **Batch 2 (reference data) — done**: Heroes (hero wall, role), Hero (large portrait, maps, builds,
  patches), Player (hero pool, recent games), Maps (tiles on the map art). Patch HTML
  rendered by `SafeHtml` (DOMPurify fragment, no injected HTML string).
- **Batch 3 (analyses) — done**: Synergies, Trends (histogram per patch), Patch notes (dated list +
  detail with a table of contents), Hero changes, Leagues. `SafeHtml` is now the only insertion point
  for external HTML in the app (DOMPurify fragment, no injected HTML string).
- **Batch 4 (operator tools) — done**: Draft console and Admin moved to the design (labels in English,
  all functions kept). The OBS overlay `/draft/overlay` is not touched.
- **Rollout of the "dossier" design finished** (batches 0→4); the OBS overlays stay out of scope.
## Draft bans resolved on the match page — 2026-09-26
storm-stats stores the bans as a raw attribute code (`Crus`, `DEAT`…); the match page
showed them as is (seen on match 143). `dim_heroes` does not carry the `attributeId`
(missing from the HotsPatchNotes list) → new static route `GET /api/dim/hero-attributes`
(`attr.json` from storm-stats, a source already used by `dim.rs`) + `banHero` / `useDimHeroAttributes`
in `api.ts`. Draft block reorganised per team: picks then bans (name + portrait), `no ban` for
a skipped turn. Verified in the browser on 143, 1702, 69 (skipped turns), 1720 (custom), 1 (ARAM: no
block) and at 375 px. **Not yet deployed on the box.**
Side finding (CRLF of the migrations on a Windows checkout): fixed on `main` by `.gitattributes`
(`migrations/*.sql eol=lf`). Merged into `main` on 2026-09-27.

## Scouting reports — SHIPPED on `main` on 2026-09-26 (not yet deployed on the box)
Spec `docs/specs/2026-09-26-rapports-scouting-design.md` · plan `docs/plans/2026-09-26-rapports-scouting.md`.
Pages `/scouting` and `/scouting/:id`; routes `/api/scouting/*`; migration `0010` (dedicated tables:
the opponents' replays never touch `uploads`/`matches` — isolation integration test).
- **Part A** (draft of custom games): 3 real replays of the operator, **confirmed** by them.
- **Verified in the browser on these 3 replays** (release server :8089 + dev Postgres): ambiguous batch
  detected (series against the same opponent) → one anchor (player of the scouted team) → roster of the 5 expected, 3 games by
  the roster rule; facts identical to the confirmed drafts (first pick 2/3, 1st-phase bans
  Johanna/Falstad ×2, bans received Deathwing/Garrosh ×2, openings Dehaka/Hogger/Chromie, W/W/L);
  pack `.md` 19 KB + `.xlsx`; analysis written from the real pack (manual LLM step) imported
  through the import window: 16 claims, 0 without proof; re-import = overwrite.
- **Measured**: `GET /api/scouting/{id}` p95 5.9 ms (contract 100 ms).
- Tests: 25 scouting tests (DB integration included), 77 server, vitest 54; clippy `-D warnings` green.
- Infra fix along the way: `.gitattributes` forces LF on the migrations (a Windows CRLF
  checkout made sqlx fail with `VersionMismatch` against a database migrated with LF).
- **Still owed (operator)**: criterion D — give the real pack to **ChatGPT and Claude** and re-import
  their answers (the import tolerates prose around the JSON); criterion B — validate the detection on
  a larger batch (games of the opponent against several teams); box deployment
  (rsync + `docker compose up -d --build`, migration 0010 applies at startup).
- **Draft refocus (2026-09-26, operator request)**: the analysis becomes a **map-by-map draft
  plan** (`format_version: 2`: map choice, per map bans with phase / picks /
  expected opponent picks with the player / points to prepare, any-map plan); v1 is refused
  at import. New facts: heroes played against them with their record (`draft.faced.*`), player
  behind each pick per map; pack reordered (maps and draft before players). Verified in the
  browser on the series: v2 plan imported, 28 items, 0 without proof.
- **HTML export to share (2026-09-27, part G)**: "Export HTML" button → a standalone `.html` file
  (portraits + minimaps embedded only once as WebP via CSS classes, ~600 KB for the
  3-game series, 33/33 portraits). Pure rendering `web/src/reportHtml.ts` (vitest: escaping of the
  LLM text, data: URIs filtered, names instead of `pN`), loading `reportExport.ts`.
  Verified: real export from the button, rendering checked with headless Edge screenshots at 1400 px and
  in a 390 px iframe (phone). In dev, the portraits come from the box's HotsPatchNotes
  (`HOTSPATCHNOTES_URL` added to the preview config, read-only).
- **Pages in the "dossier" style (2026-09-27)**: `/scouting` and `/scouting/:id` take up the visual
  language of the export (single page with sections, draft tables per map, drop zone/roster restyled).
  Export unchanged. Verified with headless Edge screenshots of the real page (1400 px + 390 px iframe).
- Outside v1 (spec part F): match page / 2D viewer for scouting replays,
  bridge to the draft simulator.
- Local preview: `storm-codex-server` config in `.claude/launch.json` (release, port 8089, serves
  `web/dist`; 8088 may be taken by another session).

## ⚠ AWAITING OPERATOR APPROVAL — two specs dated 2026-09-08
Scope chosen by the operator, specs written and pushed, **nothing is implemented** (rule no. 0:
a design decision is approved before coding).
- `docs/specs/2026-09-08-github-pages-design.md` — 4 parts: doc site (mdBook), rustdoc of the
  crates, **WASM "drop a replay" playground** (100% in-browser decoding), static sharing
  of a match. **Measured technical go**: `cargo build -p storm-stats -p storm-replay-viewer
  --target wasm32-unknown-unknown --release` passes **without any change** (17.6 s) — the whole
  chain is pure Rust (`bzip2-rs`, `miniz_oxide`). Still to measure: the size of the `.wasm`
  (budget ≤ 3 MB gzip) and the decoding time in the browser (budget ≤ 1 s; 133 ms native).
- `docs/specs/2026-09-08-chat-de-match-design.md` — 4 parts: chat ↔ 2D viewer link (the
  pings' `point{x,y}` have always been decoded and never shown), search and
  filters, game context in the feed, cross-match search (migration `0010 match_messages`
  + `pg_trgm`, route `GET /api/chat`). **Partly superseded on 2026-11-30**: its part B (search and
  filters) and part A1 (message → 2D viewer) shipped through
  `docs/specs/2026-11-30-chat-visibility-design.md`; A2 stays unproven, part C untouched, part D
  deferred. Its file references (React, vitest, TanStack) and its migration number are stale —
  re-issue it before implementing what is left.
- **Open questions** listed at the end of each spec (privacy of the static sharing, observer
  messages discarded by the parser).

## Deployed on the box on 2026-09-01 — `/now-playing?reveal` variant
`main` merged and pushed (`642750c`), then rsync + `docker compose up -d --build` on matelab.
Checks from `docs/spec/09-operations.md` passed: containers healthy, `/api/health` 200, bundle
changed from `index-BmQMoQ9z.js` to `index-LjZbPmIC.js` (the hash matches the local build), `npr-card`
present in the served bundle, the box's `.env` intact, no error at startup.
**Still owed**: the browser check on real data required for a front route — it
requires the Spotify OAuth on the Orpheus side (section "Orpheus (music)" further down). The reveal has therefore
never been seen firing for real; first test to do = two skips within 2.6 s
(in-place retargeting, the transition the unit tests cannot judge visually).

## Companion live — plan 2 (server): SHIPPED (branch `feat/companion-live-serveur`, 2026-08-28)
Plan: `docs/plans/2026-08-28-companion-live-2-serveur.md`. The server exposes everything the companion
page will need. **Front = plan 3, `client-rs` watcher = plan 4** (the only piece that needs the gaming
PC). 6 tasks, each reviewed for spec+quality; **10 Important fixes folded in** (counted as 5 then
9 in earlier passes — both counts were wrong), all coming from the code of my own
plan and caught by the reviews — detail below.
- **Map inferred without entry**: `storm-lobby` extracts the `.s2ma` hashes from the blob and resolves them via
  a table derived from the archive (`src/maps.rs`, generated by `examples/derive_maps.rs`).
  **19 maps out of 19 covered, 116 hashes**, over 3,322 replays. Criterion kept: hash never
  observed on another map — cannot produce a wrong association. A stricter criterion
  had been considered (hash present in ALL the replays of its map) then dropped: measured once,
  while tuning the criterion, it only covered 9/19 maps (Blizzard republishes the
  `.s2ma` at each patch) — this criterion no longer exists in the code, so this figure cannot be
  replayed. Circular guarantee by construction (derived and validated on the same archive):
  documented on the `Lobby::map` field.
- **Migration `0009`**: `builds` (talent build library, `picks` in the exact shape of the
  parser) + `lobby_live` (singleton, modelled on `draft_live`) + BattleTag resolution index.
  The invariant "a single default build per hero" is held by a **partial unique index**.
- **Routes**: `POST/GET/DELETE /api/lobby`, `POST /api/lobby/{hero,map,teams}`, CRUD
  `/api/builds` + `POST /api/builds/from-match`. WS `lobby.detected` / `lobby.updated`.
- **Enrichment**: `name#discriminant` → `toon_handle` **against the archive itself**, then
  histories (games with/against you, win rates, favourite heroes) and your hero/map stats.
  **Batched** queries (LEFT JOIN LATERAL + `= ANY($1)`) instead of the plan's per-player loop.
  **Measured** (`/api/lobby` pass added to `backfill_bench.py` in the final review, then fixed in the
  last review before merge: the `GET` was measured *before* the first `POST`, so on empty
  memory — systematic `204`, a figure unrelated to serialising a real enriched state):
  **p95 ≈ 36 ms in steady state on `POST /api/lobby`** (decoding + SQL enrichment, median
  ~31 ms, max ~53 ms over 20 requests), against a 100 ms contract. `GET` serves memory once
  the enriched state is set (ten players, histories, build): p95 ~1.2 ms.
  ⚠️ **The cold path exceeds the 100 ms contractual budget, and this is not a startup
  anomaly to ignore**: measured at 165–169 ms reproducibly over 3 consecutive restarts
  (first `POST /api/lobby` after the server starts, before any other traffic). In real use there
  is exactly **one `POST /api/lobby` per game, with the server idle in between** (the box only runs
  in the evening) — **the cold path is therefore this endpoint's nominal path**, not the very first
  isolated call that a simple warm-up would make disappear. Still to investigate before production (connection
  pool pre-warmed at startup, or a budget to revisit specifically for this route).
- **Degradations held**: unreadable blob → `parse_failed` + manual selector, never an HTTP error
  nor an empty page; player never met → `toon_handle`/`history` at `null`, never a fabricated
  win rate; a transient `parse_failed` (file read while the game writes it) **does not overwrite**
  an already enriched lobby less than 2 minutes old.
- **Important fixes folded in** (all defects of my plan, caught in review — **10**, not
  5 or 9 as wrongly documented in earlier passes): the builds `update` committed the
  unmarking of the default on a 404; `meme_lobby` let an unreadable blob overwrite an enriched
  lobby; the operator was counted "with themself" in their own history; clearing the
  map still marked it "entered by hand"; the 6 h window of the replay↔lobby link
  was promised in prose and missing from the code; **(final branch review)** a rematch between the
  same ten players (league/scrim) was never ingested as long as the previous lobby stayed linked
  to its match; `from_match` never persisted `source_match_id`, making the provenance of any
  imported build unrecoverable; `mes_parties` could count the same opponent both "with"
  and "against" (join fan-out on an archive namesake, `DISTINCT ON` added); a NULL `hero`
  in the database made it answer 500 instead of the 422 already planned for missing talents; **(last
  review before merge)** a simple watcher restart that re-posted the already linked lobby blob
  destroyed the debrief (`match_id` overwritten with `null`, unrecoverable) — fixed by a SHA-256
  hash guard on the raw bytes of the blob, taking priority over all the other idempotence
  rules: a hash identical to the current state is always `unchanged`, linked included.
- **Check**: `cargo test --workspace` green, **42 tests** in `storm-codex-server` including pure
  tests on idempotence by BattleTags and by hash, team reassignment and the time
  window.
  **Clippy, stated exactly**: `-p storm-lobby --all-targets -- -D warnings` clean, and
  `-p storm-codex-server -- -D warnings` (lib + bin) clean. On the other hand `-p storm-codex-server
  --all-targets` **fails** — it includes the test module of `src/draft/mod.rs`, which carries 11
  `unwrap()`s. ⚠️ `clippy --workspace
  --all-targets` fails on 11 `unwrap()`s in the *tests* of `draft/mod.rs` — **pre-existing on
  `main`**, checked, out of scope.
- **Known leftovers**: `/api/admin/reprocess` does not call `lier_match` (exclusion judged legitimate:
  the backfill must not link an old match to today's lobby); no integration test against
  a database (project debt, no crate has any).


## Companion live — plan 1 (`storm-lobby`): SHIPPED + MEASURED (branch `feat/companion-live`, 2026-08-28)
Spec: `docs/specs/2026-08-27-companion-live-design.md` · Plan:
`docs/plans/2026-08-27-companion-live-1-storm-lobby.md`. New pure crate `crates/storm-lobby`:
decodes `replay.server.battlelobby` **alone** (without the `details` stream) to identify the players
of a game **in progress**, before the replay exists. Reopens decision no. 6 of the programme
spec ("no pre-game in V1"), by operator decision.
- **What the format gives, and does not give** (`docs/research/2026-08-27-lobby-format.md`):
  BattleTags **in clear text**, prefixed with a length **in UTF-8 bytes** (a Cyrillic tag is
  invisible to `strings` — an ASCII parser would lose a player without failing). **Missing**: toon
  handle, picked hero, map, mode, team field. Identity is therefore resolved by BattleTag against
  the archive (`match_players.name` + `data->>'tag'`), and hero/map become manual entries.
- **Parity measured on 3,322 replays, 25 builds** (`docs/research/2026-08-27-lobby-parity.md`):
  **GO on the matchmade modes — 100% of BattleTags AND 100% of teams over 2,710 games**
  (Storm League 1978/1978, ARAM 729/729, QM 3/3), i.e. 83.9% of the comparison base
  (2,710 / 3,231). The overall figure of 96.19% was **entirely** produced by the custom
  games (521 evaluated, 16.1% of the base: 398 exact on tags, 76%; and among these 398,
  115 exact on teams, 29%) — observers sit in the lobby and the order there does not carry the team. Failure
  mode checked **exhaustively** over the 3,231 replays: over-capture (3.81%), **never** a
  missing player, never a malformed decode (0% under-capture).
- **Limit to know**: the blob does not carry the mode → the parser cannot know it is reading a
  custom game. On a custom game with exactly 10 occupants and no observer, it will assign
  teams with confidence and be wrong in most of these cases — 283 of the 398 custom games
  with exact BattleTags have a wrong team (~71%). The report's recommendation: keep the
  inference (perfect on 83.9% of the comparison base) and offer a one-click manual swap
  on the product side.
- **Check**: `cargo test -p storm-lobby` green (oracle 3/3, robustness 4/4, team_rule 3/3).
  `cargo clippy -p storm-lobby
  --all-targets -- -D warnings` clean. ⚠️ `cargo clippy --workspace --all-targets` fails on
  `storm-codex-server` (11 `unwrap_used` in its *test target*) — **pre-existing on `main`**,
  checked, out of this branch's scope.
- **Remaining**: plan 2 (migration `0009`, module `lobby.rs`, routes `/api/lobby` + `/api/builds`, pages
  `/companion` and `/builds`) — to write now that hero/map are decided as manual;
  then plan 3, the `client-rs` watcher (Hots-Overlay repo), the only piece that needs the gaming PC.


## 2D viewer — in-game minimap backgrounds + calibration (branch `feat/minimap-backgrounds`, 2026-07-09)
Spec: `docs/specs/2026-07-09-minimap-backgrounds-design.md`. Replaces the painted loading-screen art (busy)
with the **real in-game tactical minimap** (clean top-down) → clearly better readability.
- **Assets**: 15 minimaps extracted from the game by the operator (CascView failed → direct download), downscaled
  to 1400px, slug-named, **committed** in `assets/minimaps/` (5.2 MB) and **baked into the image** (Dockerfile COPY
  + `MINIMAPS_BUNDLE_DIR`); `bundle_minimaps()` copies them into `IMAGES_DIR/minimaps` at startup (idempotent)
  → served at `/images/minimaps/<slug>.jpg`. No runtime fetch (baked fallback).
- **Front**: `minimapImage()`/`mapSlug()`; background **priority minimap → painted art → gradient**. The minimap is
  drawn STRAIGHT in the canvas; the overlays (heroes/structures/minions/deaths) are **PROJECTED** via a
  **per-map similarity** (rotation+scale) anchored on the 2 cores — the game's coordinate frame is rotated/stretched
  vs the image (Cursed Hollow ~20°). Core anchors per map in `MAP_ANCHORS`.
- **Calibration**: **13 battlegrounds calibrated** (Cursed Hollow refined + verified live; 12 measured on
  the image, spot-checked Dragon Shire/Braxis/Towers of Doom — orientation OK, cores near the bases). Haunted
  Mines (1 game) + Blackheart's Bay (5) → full-image fallback. **Refinable** by eye via the dev hook
  `window.__cal("<slug>",[bx,by],[rx,ry])` on a real game (box: all maps present).
- **Check**: local E2E (Cursed Hollow, Braxis, Dragon Shire, Towers of Doom…) — clean minimap + calibration.
  Workspace tests + vitest green. **Remaining: merge + box redeployment** (readability + calibration).
- **Idea (backlog, operator 2026-07-09)**: **interactive in-app calibration mode** — instead of measuring the
  anchors on the image / `window.__cal`, allow **dragging the 2 core points with the mouse** on the minimap
  to place them to the pixel, live preview, then save (persist `MAP_ANCHORS` on the server/settings side).
  Natural extension of the `window.__cal` hook already in place. Not implemented (idea).

## 2D viewer — fast-follows (Phases 2–5): SHIPPED + VERIFIED E2E (branch `feat/replay2d-fastfollows`, 2026-07-09)
Plan: `docs/plans/2026-07-09-visionneuse-2d-fast-follows.md` (9 batches, reviewed 2×). **8 feature batches shipped,
each reviewed for spec+quality (findings folded in)**: animated playback play/pause+speed (US-11); structures
alive/destroyed (US-16); clickable kill-feed → seek (US-20); ability flashes (US-18); talents/levels +
tier strip (US-19/US-27); per-map objectives + isolated framework + gap-map warnings + Braxis waves
(US-21→24); minions/camps toggle (US-26); webm clip export (US-25). `VIEWER_VERSION` 1→7 (extended schema,
backward-compatible: the front ignores unknown fields; `minions` excluded from the golden to avoid bloating it).
Everything stays **100% client-side seek**, no network request per scrub. Crate `storm-replay-viewer` still pure
(geometry/time, zero reference data; hero/talent names resolved on the front via `players[]`+`dim_*`).
- **Real bugs caught along the way**: `levels` determinism (sort (t,team,level) — otherwise a flaky golden under
  `--workspace`, same class as serde_json/preserve_order); talent mislabel in mirror ARAM (key by player
  name, not by hero); MediaRecorder leak on unmount; minion coords clamp; zerg typing via Born
  (SUnitDiedEvent does not carry `m_unitTypeName`).
- **Local E2E check (2026-07-09, read-only box)**: dev PG + server (new crate) + real images +
  Cursed Hollow & Braxis replays. Proven via browser preview: animated playback (dots move), structures
  on the map + destructions in the feed, **clickable kill-feed (seek to 9:56 confirmed)**, talent strip
  ("Blue lvl 11 · Red lvl 10", cells per tier), minion toggle (dull dots), **Braxis objectives in the
  feed** (⚡ Zerg wave 51/61/63/13 at 3:49/11:03/15:36/23:05), clip-export UI (Set in/out/Export), 0 console
  errors. v7 endpoints OK (Braxis: 4 zerg_wave, 0 warnings; Cursed Hollow: 94 structs, 58 events).
- ⚠️ **Known leftovers**: Braxis US-21 = best-effort inference **not covered by an automated test** (no
  Braxis replay committed; validated on 1 real replay). Clip export = real recording not exercised in
  headless (UI + logic tested; MediaRecorder = browser). `generic.rs` inline (no separate file).


## 2D replay viewer — MVP-1: shipped + VERIFIED (calibration confirmed) + merged into main (2026-07-09)
New feature (outside milestones 0→6): **"Replay 2D"** tab in the match detail — replays the
heroes' positions on the minimap with an instant-seek scrub (alive/dead state + death
markers; **no HP/mana** — data missing from the replay; no play/pause animation). Branch
**`feat/replay2d`** (merged into `main`).
- **Spec**: `docs/specs/2026-07-09-visionneuse-2d-replay-design.md` (approved, reviewed). **Plan**:
  `docs/plans/2026-07-09-visionneuse-2d-replay.md` (reviewed in 2 passes).
- **Code shipped (3 batches, each reviewed for spec+quality)**: ① crate `crates/storm-replay-viewer`
  (events→normalised `[0,1]` JSON model extraction, authoritative player mapping via
  `SPlayerSetupEvent`, golden test); ② endpoint `GET /api/matches/{id}/replay2d` (on-demand
  decoding + disk cache, reuses the `raw.rs` path, player meta joined from Postgres);
  ③ front canvas tab (`web/src/components/Replay2D.tsx` + `web/src/replay2d.ts` pure seek tested with
  vitest).
- **Real bugs caught along the way**: `m_firstUnitIndex` seed of the `SUnitPositionsEvent`s; repaint of the
  portraits on load; **golden test fragile to `serde_json/preserve_order`** (failed under
  `cargo test --workspace` through feature unification — fixed with a semantic comparison of `Value`).
- **Local E2E smoke OK (2026-07-09)**: dev Postgres + server + upload of the `silver-city-aram` replay
  → parse → `/replay2d` (HTTP 200, 499 KB, 10 heroes + samples + 21 deaths + 10 named players, coords
  all ∈ [0,1], cache written). Front: the tab renders 10 markers coloured by team + a legend with the real
  names, **the scrub repositions the heroes**, **0 network requests per seek** (100% client seek proven),
  gradient fallback on a map without an image OK, no console error.
- **Calibration verified (2026-07-09)** on a **map with an image** — read-only approach (no change to the box):
  1 Cursed Hollow replay + the 15 map images pulled from the box (`docker cp` → `/tmp` → scp/rsync,
  cleaned up), replayed in a local server. Result: **background = real Cursed Hollow image**, 10 heroes
  **well placed and separated by team** (blue on the left / red on the right at spawn, consistent with the
  map geometry), **orientation/Y flip correct — no correction needed**, the scrub animates
  the positions plausibly (teamfights, Dehaka solo-laning at the bottom…), 0 console errors. Portraits
  as initials only because `dim_heroes` is not replicated locally (no HotsPatchNotes) —
  on the box it is → real portraits. **Feature merged into `main`** (merge `feat/replay2d`).
- **Remaining (operator, optional)**: deploy on the box (rsync + `docker compose up -d --build`,
  `--exclude .env`) to have it live; that is the only "remaining" item. Runbook still valid:
  `docs/runbooks/2026-07-09-visionneuse-2d-verif-box.md`.

## History (2026-06-12 → 2026-08-03)
The sections of this period (milestones 0→5, box deployment, D1/D3, images, widget, test
campaign, August audit, living spec, chat) are in [`STATUS-historique.md`](STATUS-historique.md).

## Milestones (summary — detail and criteria in the spec)
0 spike **GO ✅** → 1 storm-replay **✅** → 2 storm-stats **✅** (+ 2.5 ARAM maps) →
3 server+DB+backfill **✅** → 4 front parity **base ✅** → 5 stream+Jarvis+cutover **code ✅ +
deployed on the box (non-invasive) ✅** → 6 publication **ready** (publish = operator action).

## Locked decisions (do not reopen without the operator)
Rust (**confirmed by the spike** — .NET fallback dropped) · Postgres · Nexus Codex design ·
replacement of the local Node server (Twitch Azure EBS kept in V1, fed by push) · V1 =
full parity · no pre-game · no data migration (backfill + manual recreation)
· name Storm Codex.

## Blockers / operator needs
- ~~Replay sample for milestone 0~~ — resolved: milestone 0 ran on the gaming PC
  (2,652 local replays, reproducible corpus via `spike/sample_corpus.ps1`).
- Creation of the public GitHub repos (storm-replay/storm-stats) at milestone 6 — until then,
  everything lives in this repo.

## Nexus loading states (2026-12-03)

The approved [loading design](specs/2026-12-03-nexus-loading-design.md) uses the D mark
throughout startup, replay reads, scouting, export, desktop tasks and the OBS editor.
Archive keeps its current rows during same-query refreshes and adds placeholders for
pagination. An optional waiting scene is available at `/overlay/custom?scene=waiting`.

The browser regression uses a real development server seeded with public replay
fixtures. It covers slow reads, pagination, refresh, failure and retry, empty results,
Replay 2D, French copy, reduced motion and the opt-in OBS source. The dedicated
first-run wizard remains coordinated with the internationalisation roadmap.

## Replay comparison tool dependency (2026-12-05)

Dependabot found `glob` 7 through the protocol generator's `fs-extra` 0.26.7 and `rimraf` 2.
The parity harness now pins the generator's `fs-extra` to 11.4.1. A clean `npm ci` and
`npm audit` passed, with zero advisories. All 390 generated protocol tables matched the
previous lockfile after excluding their generation timestamp. On six public replays, the
reference parser produced one byte-identical match dump and the same five rejection statuses.
