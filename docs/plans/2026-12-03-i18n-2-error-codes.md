# Server Error Codes (i18n plan 2 of 5) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Every error the server sends is a stable `^[a-z0-9_]+$` code, and the SPA turns codes into catalog text, so error messages follow the UI language.

**Architecture:** A server module `api_error` owns the only way to build an error body; a `Code` type validated at compile time makes a prose error unrepresentable, and a source-scan test makes a hand-built `{"error": …}` a test failure. On the SPA side one `storm-web-core` module maps codes to catalog keys, and a test reads the server's source to prove every code it can send has a translation.

**Tech Stack:** Rust, axum, serde_json (server); Leptos 0.8 / `storm-web-core::i18n` (SPA); the i18n lint from plan 1.

**Spec:** `docs/specs/2026-12-01-i18n-and-first-run-design.md` — decision D3, acceptance criterion 3. Plan 1 (`docs/plans/2026-12-01-i18n-1-foundation.md`) built the catalog layer this plan consumes.

## Global Constraints

- Every `{"error": …}` value matches `^[a-z0-9_]+$` (acceptance criterion 3). `rank.rs`'s wire enum values `valide` / `indisponible` are exempt and unchanged.
- Codes, not prose: `Rejected.reason` and the validation messages become codes on the same rule. `error_class` values are already codes and stay as they are.
- **Diagnostic detail is not prose for translation** (builder's call, see "Decisions" below): a library's error text (`message` on the two replay `422`s, `error_msg` on Admin's failure list, `reason` on an unreadable live feed) stays untranslated English, is never the only text shown, and never carries a database error to the client.
- **`client-rs` needs no transition window**: checked 2026-12-02, it acts on HTTP status only (409 duplicate, 2xx success) and shows the body raw in a log line and a tooltip. Its `Hots-Overlay` checkout was not fetched first — re-check `client-rs/src/uploader.rs` after `git fetch` before Task 3 merges.
- Rule no. 0: an endpoint's error codes are contract — `docs/spec/05-api.md` changes **in the same commit** as the code; the SPA's error display is `docs/spec/08-frontend.md`.
- English for code, comments, logs, commits. A French string in server code is replaced, not kept beside its code.
- Bundle caps: app ≤ 1,250,000 bytes Brotli (1,148,156 at `c321cf6`); `sources` / `overlay` ≤ 300,000 gzip (263,368 / 218,332). The catalog grows by ~70 keys, compiled into all three bundles.
- No new dependency.

## Decisions taken in this plan (operator: check these)

1. **Extra fields are placeholder arguments.** `{"error": "too_many_folders", "max": 20}` renders `error.too_many_folders` = `"Too many folders (at most {max})"`. Every top-level field other than `error` and `detail` is an argument. `read.rs`'s existing `param` field already fits.
2. **Cast and draft codes become snake_case** (`NotInPool` → `not_in_pool`). They fail the spec's regex today; their only consumer is the SPA in this repo, updated in the same commit. A browser tab left open across the upgrade shows "Something went wrong (not_in_pool)" until reloaded.
3. **The replay `422`s rename `message` to `detail`**, one name for diagnostic text across the API.
4. **Legacy text passes through.** The standalone watcher stores rejection reasons in a ledger file on users' disks; entries written before this change hold prose. A value that is not code-shaped is shown verbatim, not wrapped in "Something went wrong (…)".

## Review Focus

1. **An upgraded desktop install with old ledger entries** — `reason` = `"admin token requis"` or `"HTTP 400"` must render as written. Test in Task 5.
2. **A non-JSON error body** (a proxy's HTML `502`) must render "Request failed (HTTP 502)", never raw HTML. Test in Task 5.
3. **A database failure must not leak `sqlx` text** — `builds.rs` sends `e.to_string()` today. Test in Task 2.
4. **A numeric argument** (`"max": 20`) must substitute as `20`, not be dropped for not being a string. Test in Task 5.
5. **A code the SPA does not know** (a newer server) must render the generic message with the code, never an empty string. Test in Task 5.

## File Structure

| File | Responsibility |
|---|---|
| `crates/storm-codex-server/src/api_error.rs` (new) | `Code`, `code!`, `body`, `body_with`, `body_with_detail`; the source-scan test |
| server handler files (Task 2–3) | call sites only |
| `crates/storm-codex-watcher/src/upload.rs` | rejection reasons as codes |
| `web-rs/core/src/api_error.rs` (new) | code → catalog key table, `error_text`, `error_text_from_body`, the sync test |
| `web-rs/core/src/{net,standalone,castctl}.rs`, `web-rs/app/src/pages/{cast/api,scouting_report}.rs`, `web-rs/app/src/{standalone,pages/welcome}.rs` | consumers |
| `web-rs/i18n/{en,fr}.json` | `error.*` keys |

---

### Task 1: The `api_error` module and the scan that enforces it

**Files:**
- Create: `crates/storm-codex-server/src/api_error.rs`
- Modify: `crates/storm-codex-server/src/main.rs` (declare the module)

**Interfaces:**
- Produces:
  - `pub struct Code(&'static str)` with `pub const fn new(s: &'static str) -> Code` (panics when `!is_code(s)`, so a `const` use fails the build) and `pub fn as_str(self) -> &'static str`.
  - `pub const fn is_code(s: &str) -> bool` — non-empty, bytes in `[a-z0-9_]`.
  - `macro_rules! code` — `code!("db")` expands to `{ const C: Code = Code::new("db"); C }`; re-exported `pub(crate) use code;`.
  - `pub fn body(code: Code) -> Json<Value>` → `{"error": code}`.
  - `pub fn body_with(code: Code, args: &[(&'static str, Value)]) -> Json<Value>` → `{"error": code, arg…}`; debug-asserts no arg is named `error` or `detail`.
  - `pub fn body_with_detail(code: Code, detail: &str) -> Json<Value>` → `{"error": code, "detail": detail}`.

- [ ] **Step 1: Write the failing tests** in `api_error.rs`'s test module:
  - `is_code_accepts_snake_case`: `is_code("db")`, `is_code("not_in_pool")`, `is_code("http_502")` all true.
  - `is_code_rejects_prose_and_camel_case`: `""`, `"admin token requis"`, `"NotInPool"`, `"bad-request"`, `"héros"` all false.
  - `body_shapes`: `body(code!("db")).0 == json!({"error":"db"})`; `body_with(code!("too_many_folders"), &[("max", json!(20))]).0 == json!({"error":"too_many_folders","max":20})`; `body_with_detail(code!("parse_failed"), "bad header").0 == json!({"error":"parse_failed","detail":"bad header"})`.
  - `no_hand_built_error_bodies`: walks `src/` (`env!("CARGO_MANIFEST_DIR")`), skips `api_error.rs`, files named `tests.rs`, and every line from a file's first `#[cfg(test)]` onward; fails on any line matching `"(error|message|detail)"\s*:` inside a `json!`, listing `file:line`. Files in `const NOT_YET_CONVERTED: &[&str]` are skipped; a listed file with no match also fails ("remove it from NOT_YET_CONVERTED"), so the list can only shrink.
- [ ] **Step 2: Run** `cargo test -p storm-codex-server api_error` — expected: compile errors (module missing).
- [ ] **Step 3: Implement** the module; set `NOT_YET_CONVERTED` to exactly the files the scan reports today (expected: the 25 files in the survey, minus test-only ones).
- [ ] **Step 4: Run** `cargo test -p storm-codex-server api_error` and `cargo clippy --workspace --all-targets -- -D warnings` — expected: PASS, clean.
- [ ] **Step 5: Commit** — `feat(server): one constructor for error bodies, codes checked at compile time`. No contract changes yet, so no spec diff; the commit message says so.

### Task 2: Convert the prose and ad-hoc error sites

**Files:** `auth.rs`, `builds.rs`, `read.rs`, `read/chat.rs`, `manage.rs`, `admin.rs`, `goal.rs`, `overlay_layout.rs`, `players/api.rs`, `scouting/api.rs`, `lobby/api.rs`, `live/api.rs`, `standalone/api.rs`, `insights/api.rs`, `rank.rs`, `upload.rs` (all under `crates/storm-codex-server/src/`); their tests; `web-rs/app/tests/confirmed-identity.cjs`; `docs/spec/05-api.md`.

**Interfaces:**
- Consumes: Task 1's `code!`, `body`, `body_with`.
- Produces: the code list below — Task 5's table keys on exactly these strings.

Every local helper that took `&str`/`String` (`err`, `bad`, `error`, `session_error`, `refus_admin`, `db_err`) takes a `Code` instead, so the compiler finds every caller. `LayoutError` gets `fn code(&self) -> Code`, replacing `self.to_string()` in the body.

| Today | Code | Args |
|---|---|---|
| `admin token requis` (9 sites) | `admin_required` | |
| `e.to_string()` of a `sqlx::Error` (`builds.rs` `db_err`) | `db` — log the error with `tracing::error!` | |
| `build inconnu` | `unknown_build` | |
| `joueur absent de ce match` | `player_not_in_match` | |
| `héros non renseigné pour ce joueur sur ce match` | `hero_not_recorded` | |
| `aucun talent enregistré pour ce joueur` | `no_talents_recorded` | |
| `match inconnu`, `partie inconnue` | `unknown_match` | |
| `brief_voice must be fr, en or off` | `bad_brief_voice` | |
| `objet attendu` | `object_expected` | |
| `token inconnu` | `unknown_token` | |
| `kind must be wins_today or games_today` | `bad_goal_kind` | |
| `target must be a positive integer` | `bad_goal_target` | |
| `invalid layout id` / `invalid layout JSON` / `layout not found` / `invalid stored overlay layout` | `bad_layout_id` / `bad_layout_json` / `layout_not_found` / `bad_stored_layout` | |
| `joueur inconnu` | `unknown_player` | |
| `rapport inconnu` | `unknown_report` | |
| `title requis` | `title_required` | |
| `target_team ∈ {0, 1, null}` | `bad_target_team` | |
| `faits pas encore calculés` | `facts_pending` | |
| `aucun lobby courant` | `no_current_lobby` | |
| `X-Build invalide` / `X-Offset manquant ou invalide` / `X-Session manquant ou trop long` / `X-Stream doit valoir tracker ou game` | `bad_build_header` / `bad_offset_header` / `bad_session_header` / `bad_stream_header` | |
| `unexpected Host header` / `cross-origin requests are not allowed` | `bad_host` / `cross_origin` | |
| `could not read replay folder identity` / `could not confirm the identity` / `could not unconfirm the identity` | `identity_read_failed` / `identity_confirm_failed` / `identity_unconfirm_failed` | |
| `too many folders (at most {MAX_EXTRA_FOLDERS})` | `too_many_folders` | `max` |
| `not an existing folder: {folder:?}` | `not_a_folder` | `folder` |
| `could not read the folders` / `could not save the folders` | `folders_read_failed` / `folders_save_failed` | |
| `folders saved, but the import worker is not running; …` / `the import worker is not running` | `folders_saved_worker_stopped` / `worker_stopped` | |

Values that are already codes (`db`, `io`, `xlsx`, `not_found`, `bad_filter`, `perspective_required`, `unauthorized`, `bad_json`, insights' `bad(..)` codes, rank's validation codes) keep their spelling and only move to `code!`. `upload.rs`'s stored `error_msg` `statut storm-stats {n}` becomes `storm-stats status {n}` (English rule; diagnostic, untranslated).

- [ ] **Step 1: Write the failing tests**:
  - `builds.rs`: `db_error_does_not_leak_sqlx_text` — `db_err(sqlx::Error::PoolTimedOut).1 .0 == json!({"error":"db"})`.
  - `standalone/api.rs`: update the existing folder tests to assert `{"error":"not_a_folder","folder":…}` and `{"error":"too_many_folders","max":<MAX_EXTRA_FOLDERS>}`.
  - Every existing test asserting a French or English message asserts its code instead.
- [ ] **Step 2: Run** `cargo test -p storm-codex-server` — expected: the new and updated assertions FAIL.
- [ ] **Step 3: Convert the sites**; remove each converted file from `NOT_YET_CONVERTED`. Update `confirmed-identity.cjs` (`admin token requis` → `admin_required`).
- [ ] **Step 4: Update `docs/spec/05-api.md`**: every prose error it quotes becomes its code; add one paragraph at the top of the errors convention: "`error` is always a `^[a-z0-9_]+$` code; other top-level fields are arguments for the client's message; `detail`, when present, is untranslated diagnostic text."
- [ ] **Step 5: Run** `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` — expected: PASS, clean.
- [ ] **Step 6: Commit** — `feat(server)!: error bodies carry codes, never prose` (body: lists the renamed codes; `BREAKING`: API error values changed, the SPA in the same release reads them).

### Task 3: Cast and draft codes to snake_case, `message` to `detail`

**Files:** `cast/mod.rs` (`CastError::code`), `cast/api.rs`, `cast/replay.rs`, `draft/mod.rs`, `draft/api.rs`, `draft/replay_api.rs` and their tests; `web-rs/core/src/castctl.rs` (`friendly_error`'s match arms only); `docs/spec/05-api.md`.

**Interfaces:**
- Produces: `CastError::code(&self) -> Code` → `unknown_map`, `not_in_pool`, `duplicate_decider`, `map_not_chosen`, `unknown_game`, `winner_already_set`, `not_last_game`, `game_has_result`, `map_already_played`, `series_inactive`, `side_mismatch`, `series_changed`. New `DraftError::code(&self) -> Code` → `hero_unavailable`, `draft_complete`, `nothing_to_undo`, `no_game`, replacing `format!("{e:?}")` in `draft/api.rs` and `draft/replay_api.rs`.

- [ ] **Step 1: Update the tests first**: every `assert_eq!(v["error"], "NotInPool")`-style assertion takes the snake_case code; `cast/api.rs`'s `conflict(e)` table test covers all 12 variants; a new `draft/api.rs` test `draft_errors_are_codes` maps each `DraftError` variant; the replay `422` tests assert a `detail` key and no `message` key.
- [ ] **Step 2: Run** `cargo test -p storm-codex-server cast draft` — expected: FAIL.
- [ ] **Step 3: Implement**; the two `422` sites use `body_with_detail`. Remove the cast and draft files from `NOT_YET_CONVERTED` — it must now be empty; replace the list with an empty `const` and a comment that it stays empty.
- [ ] **Step 4: Rename `castctl::friendly_error`'s match arms** to the new codes so `/cast` keeps its text until Task 5 replaces the function; update its tests (`friendly_error("not_in_pool")`).
- [ ] **Step 5: Update `docs/spec/05-api.md`**: the cast code list (line ~206), every `409 NotInPool`-style mention, the draft errors, and `{"error", "message"}` → `{"error", "detail"}` (line ~248).
- [ ] **Step 6: Run** root `cargo test --workspace` + clippy, and in `web-rs/` `cargo test -p storm-web-core castctl` — expected: PASS.
- [ ] **Step 7: Commit** — `feat(server)!: cast and draft error codes in snake_case`.

### Task 4: Watcher rejection reasons as codes

**Files:** `crates/storm-codex-watcher/src/upload.rs` (`classify`, `parse_failed_class`) and its tests; `docs/spec/05-api.md` (the `rejected` entry of `GET /api/standalone/status`).

**Interfaces:**
- Produces: `UploadResult::Rejected(reason)` where `reason` is one of: the `error` code of a JSON `{"error": code}` body when `is_code` holds; `not_imported_<class>` for a 2xx `parse_failed` body (class as today); otherwise `http_<status>`. `MAX_REASON_CHARS` stays as a guard.

- [ ] **Step 1: Write the failing tests** in `upload.rs`: `rejection_uses_the_server_code` (`classify(400, r#"{"error":"bad_json"}"#.into())` → `Rejected("bad_json")`); `rejection_without_a_code_is_http_status` (`classify(413, "<html>…".into())` → `Rejected("http_413")`); `rejection_with_a_prose_error_is_http_status` (`{"error":"some prose"}` → `http_400`); `parse_failed_is_not_imported_class` (`not_imported_incomplete`).
- [ ] **Step 2: Run** `cargo test -p storm-codex-watcher upload` — expected: FAIL.
- [ ] **Step 3: Implement**. The watcher must not depend on the server crate: copy `is_code` as a private 5-line function with a comment naming its twin.
- [ ] **Step 4: Update `05-api.md`**: `rejected[].reason` is a code (`<server code>`, `not_imported_<class>`, `http_<status>`); entries written before this release may hold text.
- [ ] **Step 5: Run** `cargo test --workspace` + clippy — expected: PASS.
- [ ] **Step 6: Commit** — `feat(watcher): rejection reasons are codes`.

### Task 5: The SPA turns codes into catalog text

**Files:**
- Create: `web-rs/core/src/api_error.rs` (declare in `lib.rs`)
- Modify: `web-rs/core/src/net.rs` (`get_json_counted`), `web-rs/core/src/standalone.rs` (`error_message`), `web-rs/core/src/castctl.rs` (delete `friendly_error` and `replay_error_text`; their texts become catalog entries), `web-rs/app/src/pages/cast/api.rs`, `web-rs/app/src/pages/cast/mod.rs`, `web-rs/app/src/pages/scouting_report.rs:~1099`, the rejected-replay rendering in `web-rs/app/src/standalone.rs` and `web-rs/app/src/pages/welcome.rs`
- Modify: `web-rs/i18n/en.json`, `web-rs/i18n/fr.json`, `web-rs/i18n-allowlist.txt` (stale entries the lint reports), `docs/spec/08-frontend.md`

**Interfaces:**
- Consumes: plan 1's `t_key`, `tk`, `t_args`, `Key`; the codes from Tasks 2–4.
- Produces:
  - `pub const ERROR_KEYS: &[(&str, Key)]` — one `(code, t_key("error.<code>"))` per code the server and watcher can send, sorted by code.
  - `pub fn error_text(code: &str, args: &[(&str, &str)]) -> String` — known code → its catalog text with args; `not_imported_<class>` → `error.not_imported` with `class`; `http_<n>` → `error.http` with `status`; other code-shaped input → `error.generic` with `code`; anything else (legacy prose) → returned unchanged.
  - `pub fn error_text_from_body(status: u16, body: &str) -> String` — JSON with a string `error` → `error_text` with every other top-level string or number field as an argument (`detail` excluded); otherwise `error.http` with `status`.

English texts: one sentence, plain, naming what the user can do where there is something to do. Carry over `castctl`'s existing texts verbatim (they were reviewed). New keys `error.http` = `"Request failed (HTTP {status})"`, `error.not_imported` = `"Not imported ({class})"`. French: written for each key; the operator reviews it.

- [ ] **Step 1: Write the failing tests** in `api_error.rs`:
  - `known_code_uses_the_catalog`: `error_text("not_in_pool", &[])` == the English catalog text.
  - `unknown_code_is_generic_with_the_code`: `error_text("from_the_future", &[])` == `"Something went wrong (from_the_future)"`.
  - `legacy_prose_passes_through`: `error_text("admin token requis", &[])` and `error_text("HTTP 400", &[])` unchanged.
  - `numeric_argument_is_substituted`: `error_text_from_body(400, r#"{"error":"too_many_folders","max":20}"#)` contains `20`.
  - `non_json_body_is_http_status`: `error_text_from_body(502, "<html>Bad gateway</html>")` == `"Request failed (HTTP 502)"`.
  - `prefixed_codes`: `not_imported_incomplete` → contains `incomplete`; `http_413` → contains `413`.
  - `every_server_code_has_a_key`: reads `../../crates/storm-codex-server/src/**/*.rs` and `../../crates/storm-codex-watcher/src/**/*.rs` (from `CARGO_MANIFEST_DIR`), collects every `code!("…")` literal, asserts each is in `ERROR_KEYS`; also asserts `ERROR_KEYS` is sorted and has no duplicates.
- [ ] **Step 2: Run** `cd web-rs && cargo test -p storm-web-core api_error` — expected: compile error, then FAIL.
- [ ] **Step 3: Implement** the module and the catalog entries.
- [ ] **Step 4: Wire the consumers** — each place that showed a raw `error` string calls `error_text` / `error_text_from_body`; `/cast` uses `error_text` where it used `friendly_error`; rejected replays render `error_text(&r.reason, &[])`.
- [ ] **Step 5: Update `docs/spec/08-frontend.md`**: one paragraph under the i18n section — server errors are codes, `api_error` maps them, unknown codes show the generic text, legacy text shows as written, `detail` is never displayed alone.
- [ ] **Step 6: Run the web-rs gates**: `cargo fmt --all -- --check`, `cargo clippy -- -D warnings`, `cargo clippy --target wasm32-unknown-unknown -- -D warnings`, `cargo test`; the i18n lint and `scripts/prose-baseline-check.py` (from the repo root, as in CI); `trunk build --release` in `overlay`, `sources`, `app`, then the three size checks. Expected: all green; record the three bundle figures.
- [ ] **Step 7: Commit** — `feat(web-rs): server errors render in the UI language`, with the bundle figures in the body and in `08-frontend.md`'s budget line.

### Task 6: Close out

**Files:** `docs/STATUS.md`.

- [ ] **Step 1:** Acceptance criterion 3 by command: `grep -rnE '"error"\s*:' crates/storm-codex-server/src | grep -v -e api_error.rs -e tests.rs` shows only test-module lines; the scan test passes with an empty `NOT_YET_CONVERTED`.
- [ ] **Step 2:** Manual check against a running server, in English and French: an admin action without the token, a bad folder in Admin → This PC (standalone), a cast action with no series running. Each shows catalog text in the active language.
- [ ] **Step 3:** STATUS.md entry: what shipped, the renamed codes, the bundle figures, what was not tested.
- [ ] **Step 4: Commit** — `docs(status): record the server error codes`.

## Done when

All six tasks are committed, CI is green, and acceptance criterion 3 holds: no prose error payload remains in `crates/storm-codex-server/src/`, and the scan test proves it.
