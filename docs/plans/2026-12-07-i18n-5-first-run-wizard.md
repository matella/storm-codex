# Plan 5 — First-run setup wizard alignment (`/setup`, D7/D8)

Date: 2026-12-07
Branch: `i18n-5-first-run-wizard`
Tracking issue: #107 (`Part of #107`)
Specs:
- `docs/specs/2026-12-01-i18n-and-first-run-design.md` (decisions D7, D8, acceptance criteria 1–9)
- Operator alignment decision (2026-12-07): keep the Nexus `/setup` layout and `FirstReplay` flow introduced by `#126`, and close the three remaining gaps against D7/D8.

## Scope

1. **Gap 1 — Step 1 (`Language`) renders immediately without blocking on `/api/standalone/status`**
   - In `web-rs/app/src/pages/setup.rs`, render Step 1 (`Language`) immediately when landing on `/setup` (or `/setup?step=language`), before `standalone.known` turns true.
   - Show the lightweight `setup.detecting` indicator inline in the action footer while `!standalone.known`, and gate only non-language deep links (such as `/setup?step=folders`) behind `standalone.known` so they do not flash Step 1 before jumping to the target step.

2. **Gap 2 — `setup_done` key with legacy `onboarding_done` compatibility**
   - Introduce `SETUP_DONE_KEY = "setup_done"` in `web-rs/app/src/layout.rs`, backed by a pure helper `route::first_run_pending_from` with native unit tests.
   - Treat either `setup_done` or legacy `onboarding_done` (in `localStorage` or `sessionStorage`) as completed in `first_run_pending()` and `WhatsNew`, so existing upgraders skip `/setup` while fresh installs land on `/setup`.
   - Write `setup_done` on setup completion or skip in `web-rs/app/src/pages/setup.rs`.

3. **Gap 3 — Step 5 (`Ready`) guided-tour CTA, change-later guidance, and `NoFolders` redirect**
   - Expose `TourTrigger(RwSignal<bool>)` from `Layout` (`web-rs/app/src/layout.rs`) so Step 5 (`Ready`) offers a **"Show me around first"** button (`setup.show_me_around`) that completes setup, navigates to `/`, and opens the existing `<Onboarding />` guided-tour dialog.
   - Display an explicit note on Step 5 that all settings can be changed later under **Admin → This PC** (desktop, `setup.change_later_desktop`) or **Admin** (box, `setup.change_later_web`).
   - Add `standalone::startup_target(phase)` (`web-rs/core/src/standalone.rs`) and query-preserving `route::startup_redirect` (`web-rs/core/src/route.rs`) so `Phase::NoFolders` redirects to `/setup?step=folders` (preserving `?lang=` when present) while import/disk-full phases continue to open `/welcome` (D7).

4. **Plan 4 browser-verification fixes (folded in cleanly)**
   - Pass `&[("count", ...)]` to `t_plural("common.games_count", ...)` in `web-rs/app/src/pages/matches.rs` and `t_plural("common.small_sample_hint", ...)` in `web-rs/app/src/pages/session.rs` (the only two placeholder-omission call sites found by a full codebase audit).
   - Update `scouting.kicker` in `web-rs/i18n/fr.json` from `"Storm Codex · scouting"` to `"Storm Codex · repérage"` to match the French page heading.

## Verification

- Full `web-rs/` checks: `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo clippy --target wasm32-unknown-unknown --workspace -- -D warnings`, `cargo test`, `trunk build --release` (`overlay`, `sources`, `app`), and all three `scripts/check-web-rs-size.sh` gates.
- Root workspace checks: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
- Python & i18n checks: `prose-scan.py --mode lint`, `emit-obs-catalogs`, `prose-baseline-check.py`, and all 5 Python unit test suites.
- Browser check against the freshly built static `web-rs/dist/app`:
  - Clean storage `/` → redirects to `/setup` with Step 1 (`Language`) rendered immediately;
  - Step 5 (`Ready`) shows the change-later note and "Show me around first", which completes setup (`setup_done`), opens `/`, and displays the `<Onboarding />` tour dialog;
  - Legacy `onboarding_done=1` skips `/setup`;
  - `/v2/matches?lang=fr` renders `"0 partie · filtré"` (no literal `{count}`) and `/v2/scouting?lang=fr` renders `"Storm Codex · repérage"`.
- Follow-up Sweep 8 (`i18n-sweep-8`) translates the 3 new `setup.*` keys into all 10 `best-effort` catalogs to end at 100% across all 12 languages.
