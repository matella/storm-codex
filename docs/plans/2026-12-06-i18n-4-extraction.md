# Plan 4 — Bulk UI Extraction, OBS Per-Bundle Catalogs (D-L4), and Butler Brief (D9)

**Date:** 2026-12-06
**Specs:**
- `docs/specs/2026-12-01-i18n-and-first-run-design.md` (D5, D9, D10, D11; AC2, AC4, AC6)
- `docs/specs/2026-12-03-i18n-more-languages-design.md` (D-L4 replacing D6; "Timing and order" step 3)
**Tracking issue:** #107 (do not close until Plan 5 merges and the operator agrees)

## Global Constraints

- **Rule no. 0:** every contract change updates `docs/spec/` in the same commit.
- **Bundle size caps (hard):** `overlay <= 300,000 B gzip`, `sources <= 300,000 B gzip`, `app <= 1,250,000 B br`. Measure after every PR. (Starting point at `aa5b345`: `overlay` 225,518 B, `sources` 274,300 B, `app` 1,232,086 B.)
- **Maintained vs best-effort:** every extraction PR ships complete `en.json` and `fr.json` and deletes its files from `web-rs/i18n-allowlist.txt`. After each area PR merges, a dedicated sweep PR brings all ten `best-effort` catalogs back to 100% (unreviewed, flagged under "For native review").
- **No regressions to English baseline:** `scripts/prose-baseline-check.py` stays green (`lost: []`); the only allowed text changes are the spec's listed D9 (French Jarvis bank dropped) and D11 (already shipped in Plan 1) exceptions.
- **No `unwrap()` outside tests**, strict clippy (`--all-targets` native + `wasm32-unknown-unknown`), English code/comments/commits.
- **Top-bar 1,024 px check:** `#126` moved the primary nav out of `.ds-top` into the left `.nexus-rail` sidebar; verify `.ds-top` does not overflow at 1,024 px in `fr`, `de`, and `pl`.

## Staged PR Sequence

### PR 1 — `i18n-4-prereqs`: Scanner enhancements, D-L4 OBS catalogs, and D9 butler brief
1. **`scripts/prose-scan.py` & `scripts/test_prose_scan.py`**:
   - Suppress placeholder-name literals inside `t_args("k", &[("name", v)])` / `t_plural("k", n, &[("name", v)])` / `tk_args(k, &[("name", v)])` argument pairs.
   - Add non-UI plumbing calls to `NON_PROSE_FNS` (`storage_get`, `storage_set`, `storage_remove`, `session_get`, `session_set`, `set_param`, `set_params`, `bound`, `get_json`, `get_json_opt`, `get_json_counted`, `get_json_or_not_found`, `write`, `write_raw`, `map_image`, `minimap_image`).
   - Add `--mode emit-obs-catalogs`: scans each OBS bundle's `.rs` files plus its shared `core` modules, emits `web-rs/i18n-obs/<bundle>/<code>.json` for every release locale (committed so `Dockerfile` and desktop workflows need no Python at build time, and outside `web-rs/i18n/` so `app`'s `copy-dir` does not duplicate them), and supports a CI drift check in `.github/workflows/ci.yml`.
2. **D-L4 (OBS per-bundle catalogs)**:
   - Gate full `en.json` embedding in `web-rs/core/Cargo.toml` behind default feature `embed-en`; `sources` and `overlay` set `default-features = false` and call `i18n::install_english(include_str!("../../i18n-obs/<bundle>/en.json"))` before mount, keeping both OBS bundles far under the 300 kB gzip cap even at 100% extraction.
   - Add `i18n::load_bundle_catalog(locale, base_url)` (2 s timeout, English fallback on error/timeout); `sources/src/main.rs` and `overlay/src/main.rs` resolve `?lang=` / storage, await their per-bundle catalog before mounting, and set `<html lang>`.
   - Copy `web-rs/i18n-obs/<bundle>` to `i18n/` via Trunk `copy-dir` in `sources/index.html` and `overlay/index.html` (outside `check-web-rs-size.sh`, matching `app`).
3. **D9 (Butler brief joins the catalog)**:
   - Server (`crates/storm-codex-server/src/manage.rs`): `PUT /api/admin/settings` accepts `"on"`, `"off"`, and for one-release compatibility `"fr"`/`"en"` (normalizing `"fr"`/`"en"` → `"on"`).
   - Core (`web-rs/core/src/session.rs`): `BriefVoice` becomes `{On, Off}` (default `On`, deserializing `"fr"`/`"en"`/`"on"` → `On`, `"off"` → `Off`). Move all 35 Jarvis phrases + fallback hero into `brief.*` keys (`en.json` + existing French idioms into `fr.json`). `jarvis_phrase` uses `const Key` tables (`t_key` / `tk_args`).
   - App (`web-rs/app/src/pages/admin.rs`): Admin Butler Brief selector offers `On` / `Off`, explaining that UI language controls brief language.
   - `web-rs/sources/src/sessions.rs`: pass `BriefVoice::On` (or `voice.get()`) plus localized hero/map labels to `jarvis_phrase`.
   - Update `web-rs/tests/prose-baseline.txt` for the dropped French bank (D9 exemption) and `docs/spec/{05-api,06-modele-donnees,08-frontend,09-operations}.md`.
   - Followed by **Sweep PR 1** (`i18n-sweep-2`) for the 36 new `brief.*` keys in the 10 best-effort catalogs.

### PR 2 — `i18n-4-obs` (+ Sweep PR): OBS `sources`, `overlay`, and shared core
- Extract all UI strings in `web-rs/sources/src/*`, `web-rs/overlay/src/*`, and their shared `core` modules (`session.rs`, `logic.rs`, `scenes.rs`, `goal.rs`, `review.rs`, `overlay_layout/simulation.rs`).
- Regenerate `web-rs/i18n/obs/{sources,overlay}/*.json`; remove extracted files from `web-rs/i18n-allowlist.txt`.

### PR 3 — `i18n-4-shell-admin` (+ Sweep PR): App shell, standalone, welcome, admin
- Extract `app/src/{layout,main,ui,matchui,patchui,reference,standalone,clip,export,safehtml}.rs`, `app/src/pages/{welcome,admin}.rs`, and `core/src/{standalone,whatsnew,live,net}.rs`.
- Remove those entries from `web-rs/i18n-allowlist.txt`.

### PR 4 — `i18n-4-stats` (+ Sweep PR): Stats & archive pages
- Extract `app/src/pages/{session,matches,heroes,hero,maps,players,player,player_identity,synergies,compare,records,trends,chat,leagues}.rs` and `core/src/{aggregates,dashboard,players,herodetail,heroes,insights}.rs`.
- Translate hero role display labels ("Tank", "Bruiser", "Healer", "Support", "Melee Assassin", "Ranged Assassin") while keeping English role filter keys.
- Wrap remaining `matches.rs` and `chat.rs` error wrappers (carried from Plan 2).
- Remove those entries from `web-rs/i18n-allowlist.txt`.

### PR 5 — `i18n-4-match-live-patches` (+ Sweep PR): Match detail, Live, Replay 2D, Patches
- Extract `app/src/pages/{match_detail,match_insights,live,patches,patch,hero_changes}.rs`, `app/src/replay.rs`, and `core/src/{matchdetail,livegame,replay2d,patchnotes,card}.rs`.
- Translate patch-type display labels ("Hotfix Patch", "Balance Update", etc.) while keeping stored English values.
- Remove those entries from `web-rs/i18n-allowlist.txt`.

### PR 6 — `i18n-4-cast-scouting-builder` (+ Sweep PR): Cast, Scouting, Overlay Builder + AC pass
- Extract `app/src/pages/cast/*`, `app/src/pages/{scouting,scouting_report}.rs`, `app/src/overlay_builder/*`, and `core/src/{castctl,scouting,reportexport,overlay_layout/wire.rs}.rs`.
- Empties the entire work queue in `web-rs/i18n-allowlist.txt` (leaving only `@permanent` entries).
- Run `qps` pseudo-locale layout pass + English/French browser check across routes (AC2, AC4, AC6).

## Verification per PR
- Root: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (plus Postgres 17 Docker when server SQL/routes change).
- `web-rs/`: `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo clippy --target wasm32-unknown-unknown --workspace -- -D warnings`, `cargo test`, `trunk build --release` (`overlay`, `sources`, `app`), and all three `scripts/check-web-rs-size.sh` gates.
- Python & i18n: `test_prose_scan.py`, `test_gen_pseudo_locale.py`, `test_prose_baseline_check.py`, `prose-baseline-check.py`, `prose-scan.py --mode lint`, `prose-scan.py --mode emit-obs-catalogs` drift check, `vendor-fonts.sh`.
