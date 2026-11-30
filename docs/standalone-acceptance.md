# Standalone installer — acceptance

Spec: `docs/specs/2026-11-12-standalone-installer-design.md` ("Acceptance"). Plan:
`docs/plans/2026-11-12-standalone-installer.md`, Task 10. Operations contract:
`docs/spec/09-operations.md` ("Standalone desktop app").

**State on 2026-11-14:** the code is complete on `feat/standalone-installer`, but **v1 is not
accepted yet**. What can run on the operator's PC without an installer was run (below). The
installer, the clean-VM run and the real update need the operator: the checklist at the end is
**not run**.

| Spec acceptance item | State |
|---|---|
| 1. Clean Windows 11 profile (VM): install, start, real replay folder imported with no manual step | **Not run** (no installer built, no VM). Without an installer: passed on the operator's PC (dev run below) |
| 2. A replay played afterwards appears without restarting | **Passed in the dev run** (2.6 s); not run on an installed build |
| 3. All six OBS sources render from `http://localhost:<port>` | **HTTP 200 on all six in the dev run** (after the port fix below); not checked in OBS itself |
| 4. Update N → N+1 keeps data, migrations run; kill mid-import loses nothing and resumes | Kill + resume: **passed in the dev run**. Update N → N+1: **not run** (needs two signed builds) |
| 5. Perf budgets on the operator's PC; first start and installer size recorded | Parse, API p95, backfill and first start (dev build) **measured**; installer size **not measurable** (not built) |

## Dev run on the operator's PC (2026-11-14)

**Setup.** `cargo build --release -p storm-codex-server`, `cargo build --manifest-path
desktop/Cargo.toml` (**debug** shell: the only build where `STORM_CODEX_RESOURCE_DIR` and
`STORM_CODEX_DATA_ROOT` work). Resource folder in a scratch directory outside the repository: the
server exe, `postgres/` (Postgres 17.12 from `scripts/fetch-postgres.ps1`), `web/` (=
`web-rs/dist`), `minimaps/`, and a **tiny test `referential.tar.gz`** (built against a fake API,
631 bytes: the real snapshot does not exist yet). Data roots in the same scratch directory. The
replay folders are found through the Documents known-folder API, which cannot be redirected per
process: the app read the operator's real `Documents\Heroes of the Storm` folders **in place,
read only** (the watcher only reads replays; its ledger lives in the data root). Nothing was
copied into or written to those folders; files used for the live test were copied into a scratch
extra folder. Port 8088 was held by another program on `[::]` (qBittorrent's web UI), which is
how the port finding below showed up. Everything was stopped and the scratch folders deleted
afterwards.

| Check | Result | Evidence |
|---|---|---|
| Data root with spaces and accents (`…\Mätt é Test\data`) | **Pass** | initdb, Postgres, server, import all fine; `dataDir` in the status shows the path intact. **Scope:** the *data root* only — the binaries sat under an ASCII path here, which is why the row below was missed |
| Binaries under an accented path (`C:\Users\Stéphanie\AppData\Local\Programs\Storm Codex`) | **Not covered by this campaign — found in the field 2026-11-30, fixed** | clean install of v0.1.7: `initdb` failed with `FATAL:  invalid byte sequence for encoding "UTF8": 0xe9 0x70 0x68` (`éph` in code page 1252). `initdb` loads the `share/` files through SQL the bootstrap backend reads as UTF-8, so the path it is started by must be ASCII even when the accent fits the code page (upstream bug #16926). Fixed by `ToolPaths::map_tool`; **still to re-check on a real accented profile** |
| Data root with Cyrillic (`…\Пользователь é\data`) | **Fail before the fix, Pass after** (L1) | before: `desktop.log` "startup failed: Postgres: `initdb` failed … could not open file "…\???????????? �\data\pg-password"" (ANSI code page 1252). After the fix, an install-shaped run with **both** the resources (`…\Пользователь é\AppData\Local\Programs\Storm Codex`, Postgres binaries copied there) and the data root (`…\AppData\Local\com.matella.stormcodex`) under the Cyrillic folder: first start 9.3–10 s, Postgres runs as `…\A494~1\…\postgres.exe -D …\COMMAT~1.STO\pg` (8.3 forms), import of 3,427 replays `ready` in 201 s, hard kill mid-import → relaunch recognised the orphan as ours (fast shutdown, restart, "4 pending upload(s) resumed"), clean stop leaves nothing running, restart `ready` with 3,345 matches / 3,425 uploads (same as the accented run); no `%ProgramData%\StormCodex-*` alias needed |
| First launch imports with no manual step, progress shown | **Pass** | status `importing`, total 3,427, done rising (1,190 after ~40 s); the Welcome page (read over WebView2 CDP) shows "100% · 2127 of 2127 replays … 17 ALREADY KNOWN 0 REJECTED 0 FAILED" at the end |
| Hard kill of the shell mid-import (`Stop-Process -Force`, at 1,315 of 3,427) | **Pass** | server died with the shell (job object); Postgres and its `postmaster.pid` stayed (by design). DB: 1,319 uploads, ledger 1,300 entries, 3 `pending` |
| Relaunch after the kill: no leftover postmaster, import resumes, no data loss | **Pass** | `postgres.log`: fast shutdown of the orphan, then a new start (port 54329 → 49728, see L4); `server.log`: "3 pending upload(s) resumed at startup"; import `ready` 100 s later. Final: 3,425 uploads = **3,425 distinct source files** (SHA-256 of all 3,427; 2 byte-identical copies), 3,345 matches, 80 `parse_failed` (see L5), ledger 3,427 entries, 3,425 archive files, 0 `pending` |
| New replay copied in afterwards appears without restart | **Pass** | extra folder `…\Extra Пользователь é` added with `PUT /api/standalone/folders` (Cyrillic **replay** path works: the watcher is Rust, Unicode paths throughout); one game removed from the scratch DB, its replay copied in under a new name → new match in `matches` after **2.63 s**, visible in `GET /api/matches` |
| Six OBS routes on the running port | **Pass after fix** | before: 200 on `127.0.0.1:8088`, but `http://localhost:8088/...` → 404 from qBittorrent (`::1` first). After the `pick_port` fix: port 51042, all six (`/cast/overlay`, `/draft/overlay`, `/ticker`, `/now-playing`, `/widget`, `/queue`) 200 on both `127.0.0.1` and `localhost` |
| Second launch | **Pass** | second process exited with code 0 in 0.19 s; still 1 shell / 1 server; first window visible, not minimised, foreground |
| Clean stop | **Pass** | `WM_QUERYENDSESSION` + `WM_ENDSESSION` to the session watcher: `desktop.log` "stopped (Windows session end, SessionEnd budget)", no server or Postgres left, no `postmaster.pid` |
| Saved extra folders survive a restart | **Pass** | after a relaunch the status lists the saved Cyrillic extra folder |

Not covered by the dev run: the tray menu clicked with the mouse, a real Windows logoff/shutdown,
a machine without HotS (covered only by `detector_returns_empty_when_no_install`), the installer,
the uninstaller, the updater.

## Measurements (no cap except the existing budgets)

| Measure | Value | Method |
|---|---|---|
| Parse (decode + stats), budget < 150 ms | median **140.3 / 138.5 / 140.7 ms** (3 runs; a first cold run gave 179.9 ms); p95 254–274 ms | `storm-stats-dump --bench corpus/spike50` (release, built at HEAD), 50 replays, single-threaded, nothing else running |
| API p95, budget < 100 ms | **p95 39.3 ms**, median 27.4 ms, max 47.6 ms | 260 GETs (20 rounds × `/api/matches?limit=50`, `/api/heroes`, `/api/players?limit=50`, 10 × `/api/matches/{id}`) on the standalone server with the operator's 3,345 matches |
| Backfill, budget < 5 min for ~3 years | **≈ 2.7 min** for 3,427 files / 3.1 GB / 2024-08 → 2026-11 (≈ 2.3 years) | upload `created_at` windows: 63 s (killed at 1,319) + 100 s (2,105 more); excludes the 3.5 s restart in between |
| First start, empty data root → first page | **7.7 s, 8.8 s** | dev run, **debug** shell + release server; process start → `GET /` 200; includes initdb, migrations and a tiny snapshot (a real snapshot with images will add its unpack time) |
| Restart with data → first page | 3.5 s, 3.6 s | same |
| Installer size | **not measured** | no installer built (no `cargo tauri build` here; the first dry run records it) |

## Final review fixes (2026-11-14)

The whole-branch review (`.superpowers/sdd/2026-11-12-standalone-installer/final-review.md`) found
one critical and five important gaps; all are fixed on the branch, with automated tests where
code changed. What they change for the checklist below:
- **C1 VC++ runtime.** `postgres\bin` now ships `vcruntime140.dll`, `vcruntime140_1.dll`,
  `msvcp140.dll` (copied by `fetch-postgres.ps1`, checked by `scripts/check-pe-imports.ps1`: 159
  PE files, 0 unresolved imports); the release server is built with a static CRT. Verified only
  by import-table scans on this PC (which has the redistributable): step 0 is the real proof.
- **I1 backups across PCs.** Archived paths are stored relative to the archive and older
  absolute ones are resolved under the current archive (step 12).
- **I2 / I3 updates.** A newer bundled reference snapshot is ingested, and replays parsed by an
  older parser are re-processed in the background with progress on the Welcome page (step 6).
- **I4 local-only API.** Host and Origin checks cover the whole app in standalone mode (step 3).
- **I5 Start with Windows.** A checkbox in Settings → This PC (step 7b).
- **Minors.** The player's in-game names are detected after the first import and editable on the
  Welcome page (step 1); import error dialogs no longer carry runs of spaces.

## Operator acceptance checklist (not run)

Do these on a **clean Windows 11 VM** (fresh local user) unless said otherwise. Record the
result and date next to each step, and copy the measurements into `docs/spec/09-operations.md`.

For the platform audit, verify the installed `web/` contains each bundle's original CSS, JS and
WASM plus the `.br` and `.gz` siblings. Check that WebView2 receives Brotli WASM from loopback,
and smoke all six Browser Sources in OBS Studio 31 or later (including local fonts on the Nexus
and Tactical draft skins). A Linux Chromium smoke does not substitute for either check.

**Before (one time, see 09-operations "Releasing the desktop app"):** generate the updater key
pair, set `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, replace
`plugins.updater.pubkey`, run the release workflow as a **dry run** (draft) and download the
installer. Record the installer size.

0. **VM without the VC++ redistributable** (check *Apps → Installed apps*: no "Microsoft Visual
   C++ 2015-2022 Redistributable (x64)"; `C:\Windows\System32\vcruntime140.dll` absent). Do steps
   1–3 on it. *Expected:* `initdb`, Postgres and the server start (no `0xC0000135`); the
   installed `postgres\bin` holds `vcruntime140.dll`, `vcruntime140_1.dll`, `msvcp140.dll`.
1. **Install (acceptance 1).** Copy a real `Documents\Heroes of the Storm\Accounts\…` tree (or
   install HotS and log in) into the VM user's Documents. Run the installer (SmartScreen: More
   info → Run anyway). *Expected:* no admin prompt; app starts; loading window, then the Welcome
   page with a progress bar; import reaches `ready` with no click; the page shows where the data
   lives (`%LOCALAPPDATA%\com.matella.stormcodex`). Time install-finished → window and → `ready`.
   Once `ready`, the Welcome page's "Your in-game names" shows the VM user's main HotS name (not
   `matella`) and the stats pages use it.
2. **Live game (acceptance 2).** With the app running, play a game (or copy a replay that is not
   in the folder yet, with a new file name). *Expected:* the match is in Matches within ~5 s, no
   restart.
3. **OBS (acceptance 3).** In OBS, add browser sources `http://localhost:<port>/cast/overlay`,
   `/draft/overlay`, `/ticker`, `/now-playing`, `/widget`, `/queue` (port = the one in the app's
   OBS URLs). *Expected:* each renders (no 404, no blank page). Repeat with another program
   listening on 8088 (e.g. `python -m http.server 8088 --bind ::`) before starting the app:
   the app takes another port and `localhost` still reaches it. From a normal browser tab on
   another site, `fetch('http://127.0.0.1:<port>/api/admin/reprocess', {method: 'POST', mode:
   'no-cors'})` must be refused (403 in `logs/server.log`, nothing re-processed).
4. **Kill mid-import (acceptance 4).** Start from an empty data root (uninstall with "Delete the
   application data" ticked, reinstall), and during the import end `storm-codex-desktop.exe` in
   Task Manager. Relaunch. *Expected:* import resumes, ends `ready`; the number of matches equals
   a clean import's; Task Manager shows one Postgres group only.
5. **Power cut mid-import.** Same as 4 but reset the VM (hard power off). *Expected:* same as 4
   (Postgres crash recovery in `logs/postgres.log`).
6. **Update N → N+1 (acceptance 4).** Two signed builds (dry runs), N installed and populated.
   Publish N+1's `latest.json` (or point a test build at a local one, see 09-operations "Updater
   manual E2E"). *Expected:* banner and tray item "Restart to update"; click → app restarts on
   N+1; all matches still there; `server.log` shows the migrations. Repeat with the click during
   a backfill: resumes, nothing uploaded twice. Also run N+1's installer by hand over N: data kept.
   If N+1 raises `PARSER_VERSION`: the Welcome page shows "Updating your stats for this version:
   n of m" until done, and `uploads.parser_version` ends at the new value. For 0.1.1 → 0.1.2,
   verify that existing reference rows and cached artwork remain usable offline.
7. **Installer hooks.** Run the installer while the app runs: "Quit it first" message, app left
   running. Kill the app in Task Manager (Postgres keeps running), run the installer: it stops
   that Postgres (`postgres.log` fast shutdown) and replaces `postgres\`.
7b. **Start with Windows.** Settings → This PC → tick "Start with Windows", sign out and in:
   the app starts in the tray, no window; untick: no start at the next sign-in. Default (fresh
   install) is unticked.
8. **Uninstall.** Uninstall with the box unticked: `%LOCALAPPDATA%\com.matella.stormcodex` kept;
   reinstall: data back. Uninstall with the box ticked: folder gone.
9. **Profile name with spaces and accents** (e.g. user `Mätt Test`). *Expected:* works (passed in
   the dev run with a data root of that shape).
10. **Profile name in Cyrillic** (e.g. `Пользователь`) on an English/French Windows. *Expected:*
    install, import and restart work (fixed, L1); `logs/postgres.log` and Task Manager's command
    line show 8.3 short paths. Repeat on a volume with 8.3 names disabled if one is at hand
    (`fsutil 8dot3name query`): a `%ProgramData%\StormCodex-<SID>` folder with a junction
    appears and everything still works.
11. **No HotS install.** VM user without a `Heroes of the Storm` folder. *Expected:* phase
    `no-folders`, the Welcome page asks for a folder; adding one in settings starts the import.
12. **Export / import.** Export from the operator's PC, import on the VM (a different Windows
    user name). *Expected:* same matches; the replay archive restored; a match's raw dump
    (`/api/matches/<id>/raw?stream=header`) and the 2D viewer work for an imported match (the
    rows' old absolute paths are resolved under the VM's archive).
13. **Perf on the operator's PC with the installed build:** first start → window and → `ready`
    on the real replays; API p95 with the installed build.
14. **Reference-free installer (0.1.2).** Inspect the official NSIS payload: the server,
    Postgres, web bundles and minimaps are present, with no `referential.tar.gz`. Record the
    exact installer size and compare it with the 0.1.1 draft (**110,766,415 bytes**). With WebView2
    available and networking disabled, install on a fresh profile, import a real replay and browse
    it. See `docs/specs/2026-11-19-standalone-reference-download.md` for runtime sync acceptance.
15. **Match card download (spec `docs/specs/2026-11-19-match-card.md`).** Offline, open a match and
    click "Save as image" (names toggle off, then on). *Expected:* a PNG named
    `storm-codex-<map>-<YYYY-MM-DD>-<id>.png` is saved where WebView2 says (Downloads or its prompt);
    it opens, shows no player name with the toggle off. "Download started" in the app is not proof
    of a saved file. **If no file is saved**, the spec's
    `save_card` native save-dialog fallback must be built (not built yet).

## Known limitations (v1, accepted or deferred)

Findings of the 2026-11-14 run (severity for a v1 user):
- **L1 — fixed: paths outside the ANSI code page.** Postgres' Windows tools take `char*`
  arguments and find `share/` from their own module path, so a profile named in Cyrillic (or any
  script outside the ANSI code page) broke both the installed binaries and the data root. Every
  path handed to a Postgres tool now goes through `ToolPaths::map`: unchanged when it fits, else
  its 8.3 short form, else a junction in a private `%ProgramData%\StormCodex-<SID>` folder (see
  09-operations "Paths outside the ANSI code page"). Remaining limits: the NSIS hooks have only
  the short-path form (8.3 disabled + Cyrillic profile + app killed before an upgrade = the
  upgrade may find `postgres\` locked); the junction fallback is covered by integration tests,
  not by a real 8.3-disabled volume.
- **L2 — fixed: port held on `[::]` by another program.** `pick_port` now also refuses a port
  that accepts connections on `[::1]` (`localhost` → `::1` first); test
  `pick_port_falls_back_when_taken_on_ipv6_loopback_only`.
- **L3 — fixed: `extraFolders` empty while seeding.** Saved extras are loaded before the server
  listens; DB-backed tests added (see 04-serveur).
- **L4 — Low:** after a hard kill, the next start picks the Postgres port before stopping the
  orphan Postgres, so the port moves (54329 → another). Harmless (the URL is rebuilt each start).
- **L5 — fixed: replays that give no match are listed.** The watcher now reads the server's
  `200 {"status":"parse_failed","error_class":c}` as a rejection `not imported: c`: on the
  operator's replays the Welcome page lists 81 (37 too_old, 28 stats_failure, 14
  unsupported_mode, 1 computer_player, 1 projection). The list covers the current run only (a
  restart with nothing left to import shows none). The 28 `stats_failure` replays deserve a
  parser look (outside this project).
- **L8 — Low (server, pre-existing):** two byte-identical replays uploaded at the same moment:
  the second resets the shared `uploads` row to `pending` and its projection fails on the
  unique match fingerprint, so the run lists one `not imported: projection` although the game
  is imported once (seen once on 3,427 files).
- **L6 — Low:** after a resume, progress shows only the files left ("2127 of 2127"), not the
  whole folder.
- **L7 — Low:** the ledger is keyed by file name: a replay whose name is already recorded from
  another folder is skipped without being counted.

Deferred minors carried from the task reviews (ledger
`.superpowers/sdd/2026-11-12-standalone-installer/progress.md`), still open:
- Supervisor: `pick_port` check-then-use race; an interrupted first initdb is not self-healing;
  `start()` restarts a running cluster; ownership check fails open if the process' exe/cmdline
  is unreadable; `pg-password` ACL inherits the data root's; crash mid password write leaves a
  partial file; a superuser (not a dedicated role) runs the app database.
- Watcher/server: live `Retryable` uploads are retried only at the next start or rescan; no
  circuit breaker on repeated failures; no ledger-error counter in the status; the watcher does
  not re-arm when a folder disappears; status shows no "unknown" when free space cannot be
  measured; repeated rescans restart the backfill.
- Web UI: standalone users skip onboarding step 1 (in-game names); Import tab stale after an
  import; Rescan has no busy guard; duplicate folder detection is exact-string; `busy` stays on
  after a successful `install_update` until reload.
- Shell: tray menu clicked with the mouse and a real logoff/shutdown never exercised; a panic
  inside `stack.stop` leaves `stopping` set; Quit ignored after a startup-failure dialog; session
  end during startup waits for the start; relaunch after an update keeps `--minimized`; the
  update is held in RAM; leftover `storm_import` role if the staging DB is gone; placeholder icons.
- Release: NSIS hooks never compiled; release workflow never run; `ci.yml` actions on movable
  refs; updater pubkey and referential pin are placeholders.

Out of scope (spec follow-ups): a code-signing certificate (SmartScreen warning on first
install), runtime refresh of the reference snapshot, the HotsPatchNotes snapshot publication
(matella/HeroesOfTheStormPatchNotes#1), SQLite instead of bundled Postgres (matella/storm-codex#31).
