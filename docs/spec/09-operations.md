# Operations — dev, deployment, backups

## Local dev (Windows gaming PC)

```bash
docker compose -f docker-compose.dev.yml up -d   # Postgres 17 :5433 + Redis :6380
cp .env.example .env                             # DATABASE_URL etc.
cargo run -p storm-codex-server                  # automatic migrations, :8088
```

Front-end (`web-rs/`, needs `rustup target add wasm32-unknown-unknown` and `trunk`): `trunk build --release` in `web-rs/overlay`,
`web-rs/sources` and `web-rs/app` (output in `web-rs/dist`), then run the server with `WEB_DIR=web-rs/dist`: every page is at `/`
(`/cast/overlay`, `/draft/overlay`, `/ticker`, `/widget`, `/queue` for the OBS sources), exactly as in production. The server
reads the pages at each request, so a rebuild needs no restart.

**Production:** the Docker image builds the three bundles (stage `web`, pinned Trunk), copying the
existing `desktop/icons/32x32.png` into the build stage for the app favicon, then runs
`node scripts/precompress-web.mjs` (with the stage's `dist` path) to make Brotli quality 11 and gzip
level 9 siblings next to top-level JS, CSS and WASM. Node is build-only; the image sets `WEB_DIR=/app/web`
and ships both representations and originals. Keep them together from the same Trunk build. React was removed after
the switch of 2026-11-12 (last commit with it: `2134853`), so there is no `WEB_ROOT` rollback switch any more: rolling back means deploying
the previous image tag (`sha-<commit>`).

Tests: `cargo test` (the projection test is skipped without `DATABASE_URL`); parity:
`tools/parity-harness/`; benches: `storm-stats-dump --bench`, `backfill_bench.py`.

⚠️ **The local clone may be behind**: development also happens from the Mac/box.
`git fetch origin` **before** reading the code or planning; after a pull,
rebuild the bundles with `trunk build --release` if `web-rs/` changed.

## Self-hosted server

- `docker-compose.yml` is the maintainer's deployment example. It serves the Rust/Wasm frontend and API, persists replay archives and reference assets under `/data`, and uses PostgreSQL. For a separate installation, configure your own volumes, network, and credentials.
- Keep PostgreSQL private and treat the app as trusted-network software. Open Admin mode is for local use only. For remote access, use a trusted VPN or an authenticated HTTPS reverse proxy and configure admin and upload credentials. See [SECURITY.md](../../SECURITY.md).
- Keep secrets outside the repository. After an update, verify `/api/health`, check the app and archive access, and keep the previous image tag available for rollback.

## Uploader (gaming PC)

`client-rs` (**Hots-Overlay** repo): root `.env` with `SERVER_URL=http://192.168.129.85:5102`
+ `AUTH_TOKEN=<personal token>`. At launch: **complete** backfill of what has not been uploaded
(oldest-first, idempotent — persisted set + server 409), then watches the replays folder.

## CI — `ci.yml` (checks, tests, audit, then image publication) and `release-desktop.yml`

`release-desktop.yml` builds and publishes the desktop installer on a `desktop-v*` tag: see "Releasing the desktop
app" below. `pages.yml` deploys the download page: see "Download page (GitHub Pages)" below. Everything else is `ci.yml`.

**Jobs** (push to `main`, `v*` tags, PRs, manual run):
- `checks`: `cargo fmt --all -- --check` (root workspace only — `web-rs/` and `desktop/` are separate
  workspaces, formatted by their own jobs); the unit tests of the download page generator
  (`scripts/test_build_pages.py`), of the desktop release notes generator (`scripts/test_release_notes.py`), of
  the i18n prose scanner (`scripts/test_prose_scan.py`) and of the `qps` pseudo-locale generator
  (`scripts/test_gen_pseudo_locale.py`); the **prose baseline check** (`scripts/prose-baseline-check.py`, with
  its own tests), which fails if an English string present at the i18n baseline has vanished from both the
  source and `web-rs/i18n/en.json`, or was reclassified as non-prose without an entry in its committed
  exceptions file (`08-frontend.md`, "Internationalisation");
  **frozen migrations** (`scripts/check-migrations.sh`):
  rejects any change, deletion or rename of a migration already present in the comparison base
  (the target branch for a PR, the previous commit for a push; skipped cleanly on `workflow_dispatch`, with
  event refs passed through `env:`). sqlx checks the
  checksum of every applied migration: rewriting one makes startup fail
  (`VersionMismatch`) for every database that already applied it. A schema change = a
  **new** migration. Modifying a migration added in the same PR is still allowed.
  `checks` also outputs `desktop=true/false` so PRs that do not touch desktop/supervisor/watcher/migration/Cargo
  or `ci.yml` files skip the Windows/macOS desktop jobs (pushes to `main`, `v*` tags, and manual runs always
  run both). `ci.yml` cancels superseded PR runs via `concurrency` while keeping `main`/tag runs intact, and
  every job sets an explicit `timeout-minutes`.
- `rust`: strict clippy (`-D warnings`) + `cargo test --workspace` against a **Postgres 17
  service** (DB-gated integration tests actually run; the `refdata` tests create and drop their own
  throwaway databases on it). Before the tests it restores (or downloads and caches per
  `desktop/referential-pin.txt`) six data files (`manifest.json`, `game.json`,
  `enus.json`, `frfr.json`, `patches.json`, `assets.json`) of the HotsPatchNotes dataset release pinned
  in `desktop/referential-pin.txt` into `REFDATA_DATASET_DIR`, so the full-release `refdata` tests
  (counts, French hero/map labels, corpus talent-hero diff) run too. The supervisor's real-Postgres tests need
  Postgres **binaries** (`PG_BIN_DIR`), not a server: here they skip or stay ignored; the `desktop`
  job runs them.
- `desktop` (windows-latest): the desktop shell (`desktop/`, own `Cargo.lock`) —
  `cargo fmt --manifest-path desktop/Cargo.toml --check`, strict clippy `--all-targets`, then
  `cargo test --manifest-path desktop/Cargo.toml -- --include-ignored` and
  `cargo test -p storm-codex-supervisor -- --include-ignored` with `PG_BIN_DIR` set to the pinned
  Postgres 17 binaries (`scripts/fetch-postgres.ps1`, SHA-256 checked, cached with `actions/cache`
  under a key derived from `desktop/postgres-pin.txt`). So the real-Postgres tests of the
  supervisor and the shell's export → import roundtrip run on every push/PR. Not a `publish` gate
  (the Docker image does not contain the shell).
- `desktop-macos` (macos-latest): the same desktop shell and real-Postgres tests of `desktop` and
  `storm-codex-supervisor`, running against the pinned macOS universal (`x86_64` + `arm64`) Postgres
  17 binaries (`desktop/postgres-macos-pin.txt`, `scripts/fetch-postgres-macos.sh`, verified by
  `scripts/check-macho-imports.sh` and cached per pin). Not a `publish` gate.
- `audit`: `cargo audit` (RustSec database) across all three workspace lockfiles (`Cargo.lock`,
  `web-rs/Cargo.lock`, and `desktop/Cargo.lock`). Ignored advisories are listed in
  `.cargo/audit.toml`, each with its reason; only crates that are in a lockfile but compiled for
  no target qualify. `.github/dependabot.yml` ignores `ureq >= 3.6.0` (held at `3.5.2`) because
  `ureq 3.6.0` switches default `rustls` from `ring` to `aws-lc-rs`, pulling in `aws-lc-sys` +
  `cmake`, which is not installed in `Dockerfile`'s `rust:1-slim` builder stage.
- `web-rs`: the Rust front-end (`web-rs/`, its own workspace). Static checks first, so they fail before
  the builds: `cargo fmt --all -- --check`; the **i18n lint** (`scripts/prose-scan.py --mode lint`, ten checks, driven by
  `web-rs/i18n/manifest.json`: unwrapped prose, catalog keys and placeholders per tier, per-locale plural categories,
  hardcoded locale tags, stale allowlist entries, manifest and catalog files in sync, with a coverage line per
  best-effort catalog; the list is in `08-frontend.md` § Internationalisation); the **OBS catalogs check**
  (`scripts/prose-scan.py --mode emit-obs-catalogs --manifest web-rs/i18n/manifest.json --out web-rs/i18n-obs`,
  failing if `git status --porcelain web-rs/i18n-obs` reports any drift so the committed OBS subsets stay in sync with
  the main catalogs and Dockerfile/desktop builds need no Python); the **fonts
  check** (`scripts/vendor-fonts.sh` verifies every woff2 against `fonts/SHA256SUMS` and its pin in
  `fonts/SOURCES` and regenerates `fonts.css`, then the step fails if `git status --porcelain web-rs/app` reports any
  change or new file — `git diff` would miss an untracked file, such as a deleted face the script re-downloads — no
  network is used when the files are present). Then clippy native (`core`) and wasm32 (every crate),
  `cargo test` (core), `trunk build --release` of the `overlay`, `sources` and `app` bundles, and their size
  budgets (`scripts/check-web-rs-size.sh`): `overlay` and `sources` <= 300 kB gzip each, `app` <= 1.35 MB
  brotli (`SIZE_CODEC=br`). It is a `publish` gate (the Docker image builds the same bundles).
- `publish`: **only on push** (or manual run) **and only if the four previous jobs
  are green** (`needs`). Pushes the image to `ghcr.io/matella/storm-codex` with the
  tags `sha-<first 12 characters of the commit>` (always — allows rollback),
  `latest` (push to `main`) and the git tag name (`v*` tag). Docker build cache: GitHub
  Actions (`type=gha`).

**Action pins.** Every action of every workflow (`ci.yml`, `release-desktop.yml`, `pages.yml`) is pinned to a
full commit SHA with the version in a comment (`uses: owner/repo@<sha> # vX.Y.Z`). Dependabot's `github-actions`
ecosystem (`.github/dependabot.yml`) proposes the bumps and rewrites SHA and comment together. Exception:
`dtolnay/rust-toolchain` has no version tags; it is pinned to a commit of its `stable` branch (date in the comment),
which Dependabot does not track, so refresh it by hand (`gh api repos/dtolnay/rust-toolchain/commits/stable --jq
.sha`). Since a SHA ref no longer selects the toolchain, every use passes `toolchain:` explicitly (`stable` in
`ci.yml`, the pinned `RUST_TOOLCHAIN` in the release). Pinning a new action or a bump by hand: `gh api
repos/<owner>/<repo>/commits/<tag> --jq .sha` (dereferences annotated tags).

The box can update itself with `docker pull ghcr.io/matella/storm-codex:latest` (or go back to
a specific version with `:sha-…`) instead of a local build — the box's current compose uses `build: .`.

### Dependency updates and security

Dependabot checks active Cargo workspaces, GitHub Actions, Docker and the npm parity harness weekly. Review its PRs normally; do not auto-merge them or bypass CI. Keep the RustSec audit in CI and preserve the full-commit SHA pins of every workflow (see "Action pins" above). Review manually pinned tools, binary checksums and reference snapshots separately; a Dependabot PR does not update those as a unit.

GitHub private vulnerability reports, dependency and secret alerts, and CodeQL findings are triaged by the maintainer. Do not paste sensitive findings or secrets into public work items. Use [SECURITY.md](../../SECURITY.md) for disclosure.

## Download page (GitHub Pages)

The download page uses the Nexus D icon from the Windows package and the same Dragon Shire map
asset as the replay interface. The Pages build packages both locally with the stable release metadata.

`https://matella.github.io/storm-codex/` (spec `docs/specs/2026-11-19-github-pages-download.md`). Repository
setting: Pages source **GitHub Actions** (no `gh-pages` branch).

- **Content**: `site/index.html` + `site/style.css` + `site/platform.js` + `site/i18n/<locale>.json` (12
  locales matching `web-rs/i18n/manifest.json`), static, no web fonts, no analytics, no third-party
  requests, strict CSP (`default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'`).
  `scripts/build-pages.py` (accepting `--base-url`, default `https://matella.github.io/storm-codex/`)
  selects the highest published stable `desktop-vX.Y.Z` from paginated GitHub Releases, renders
  English at `/` and the other 11 locales under `/<locale>/` (sharing CSS, script, and images),
  copies `desktop/icons/128x128.png` as `icon.png`, renders 3 pure-static English SEO guide
  sub-pages (`site/pages/*.html`: `/replay-analyzer/`, `/obs-overlays/`, `/self-hosting/` — zero JS,
  strict CSP, `BreadcrumbList` + `SoftwareApplication` or `TechArticle` JSON-LD, linked from all 12
  locale pages via 3 additive `site/i18n/*.json` keys), and generates `robots.txt` + `sitemap.xml`
  (**15** pages total: all 12 locales with `<lastmod>` and 13 `xhtml:link` `hreflang` alternates +
  the 3 sub-pages). Each rendered page emits `<link rel="canonical">`, OpenGraph (`og:*`,
  `replay-preview/fight.jpg` 640×443), Twitter Card (`summary_large_image`), and escaped JSON-LD
  (on landing pages: `SoftwareApplication` + 5-item localized `FAQPage` matching 4 semantic
  capability cards and `<details>` FAQ). Mobile (`<= 640px`) enforces `min-height: 32px` on
  `.site-brand` (inline, no wrap), `.lang-banner-actions > a`, `.lang-banner-close`,
  `.faq-item summary`, and `#other-platforms a`. `site/platform.js` runs in
  `<head>` with zero layout shift to promote the visitor's OS (Windows or macOS) to the single
  primary download button and tailored unsigned-launch instruction while keeping a 1-click link for
  the other OS (Linux, mobile, and no-JS visitors fall back to both buttons), and offers a
  non-blocking dismissible localized banner on `/` instead of an automatic JS redirect (skipped when
  `navigator.webdriver` is true) so crawlers index `/` cleanly while preserving manual `.lang-menu`
  selection. A keyboard-friendly three-moment replay sample uses captured frames of a real Storm
  League Hanamura Temple match rendered with the battleground minimap and hero portraits
  (`site/replay-preview/*.jpg`).
  The page exposes banner, main and content-info landmarks, prioritizes the logo and keeps the download
  button text at WCAG AA contrast in default and hover/focus states.
- **Stable release rule**: tag `desktop-vX.Y.Z` and exactly one Windows asset `StormCodex_X.Y.Z_x64-setup.exe`
  with an `https://github.com/` URL (plus, on dual-platform releases `0.3.0+`, exactly one macOS Universal
  DMG `StormCodex_X.Y.Z_universal.dmg` and updater archive `StormCodex_X.Y.Z_universal.app.tar.gz` + `.sig`).
  Then the page shows a **Download for Windows (x64)** button and, when published on the release, a
  **Download for macOS (Universal)** button linking the GitHub Releases assets (installers are never copied
  to Pages), with version, date, sizes and release-notes link. Otherwise it says no stable installer is
  published and shows no button. An invalid selected release or API error fails the live build before
  deployment. It checks the selected manifest's version, exact installer/updater URLs, and signatures
  against the release artifacts — `windows-x86_64` (including any NSIS-specific target that Windows would
  prefer) and, when macOS assets are present on the release, both `darwin-aarch64` and `darwin-x86_64`.
  The tag must use canonical version numbers and every signature must contain both complete minisign
  packets before Pages publishes a copy at `desktop/latest.json`. The installer bytes still come from
  GitHub Releases.
- **Updates, no manual edit**: `pages.yml` runs on site changes pushed to `main`, after every successful
  `release-desktop` run (`workflow_run`: the release is created with `GITHUB_TOKEN`, which emits no `release`
  event), on manual release changes (`release` events) and manually (Actions → `pages` → Run workflow). It always
  renders `main`. Dry runs (drafts) redeploy the same page.
- **Local preview**: `python3 scripts/build-pages.py --repo matella/storm-codex --out /tmp/site`
  (`--release-json FILE` renders a saved API response), then open `/tmp/site/index.html`.
- **Checks after a change**: the run's summary prints what was offered; open the page at desktop and mobile widths
  and follow the button (it must resolve to the installer).

## Docker image (`Dockerfile`)

- **Rust dependency cache: cargo-chef.** The `planner` stage computes a recipe of the
  workspace's dependencies; the `server` stage compiles them (`cargo chef cook`) in a layer that
  is only rebuilt if `Cargo.toml`/`Cargo.lock` change. Measured on 2026-11-07: after a
  code-only change, full rebuild in **91 s**, `cargo chef cook` layer cached. The final server
  build also copies the Serde-only overlay layout wire module from `web-rs/core`; it does not
  add the browser crates to the server dependency graph.
- **Non-root user** (`storm`, uid **10001**). `/data` belongs to it in the image. A
  volume created by an older (root) image is handed back to that uid by the
  `storm-codex-init` service in `docker-compose.yml` (busybox, `chown -R 10001:10001 /data`, once per
  startup, before the server). Verified: root-owned volume → non-root server that writes
  to `/data/archive`, `raw-cache`, `images`.
- `stop_grace_period: 20s` in the compose file: `docker stop` lets the server finish in-flight
  requests (graceful shutdown, see 04-serveur.md).
- **Low-RAM VPS override (`docker-compose.low-ram.yml`)**: layers over `docker-compose.yml`
  (`docker compose -f docker-compose.yml -f docker-compose.low-ram.yml up -d`) to run on a 1–2 GB
  VPS without local Rust builds — uses prebuilt `ghcr.io/matella/storm-codex:latest`
  (`pull_policy: always`), tunes Postgres 17 (`shared_buffers=64MB`, `work_mem=4MB`,
  `maintenance_work_mem=32MB`, `max_connections=30`, `jit=off`, `max_parallel_workers=2`,
  `max_parallel_workers_per_gather=1`), sets `RAW_CACHE_MAX_BYTES=536870912`,
  `DB_MAX_CONNECTIONS=6`, `PARSE_CONCURRENCY=1`, `INSIGHTS_LAZY=1`, and caps container memory
  (`postgres: 384m`, `server: 256m`).

## Backups

Overlay layouts (migration 0020) are user-authored, not recoverable from the replay archive. The
existing whole-database exports include both layout tables. Desktop data-only imports restore
layout rows before their dependent widget rows, preserving layout UUIDs, placements and valid
settings. An invalid widget settings row fails the staged import before promotion, leaving the
active database untouched.
An export made before 0020 migrates forward with empty layout tables. An older server binary
cannot start against the migrated database; for a binary rollback, use a separate pre-0020
backup and retain a current backup so the user-authored layouts can be recovered.

`scripts/backup.sh [dest]`: `pg_dump` → timestamped `.sql.gz`, retention 14. Replay-derived data
is **rebuildable from the raw archive** (re-upload / reprocess). Keep the raw archive (the volume's
`/data/archive`) and a database backup for user-authored data that cannot be rebuilt.

## Standalone desktop app

A new browser profile can open the five-step Windows setup wizard from the home page. Its account,
folder, and reference steps call the same settings controls. It directs users to Welcome when the
import needs attention or is still running. The installer and Windows taskbar use the Nexus D icon.

The offline startup window and web app use the same Nexus D activity CSS. Replay
import progress is reported after the app mounts using the existing job status.
The standalone orchestrator also polls `TempWriteReplayP1/replay.server.battlelobby` (overridable via
`STORM_CODEX_LOBBY_DIR`) for automatic `/companion` loading-screen detection and tails
`replay.tracker.events` / `replay.game.events` to `/live` without a separate watcher binary.

Design: `docs/specs/2026-11-12-standalone-installer-design.md` (Windows) and
`docs/specs/2026-12-07-macos-universal-app-design.md` (Universal macOS `x86_64` + `arm64`). Both
desktop apps bundle their own Postgres 17; the supervisor crate `crates/storm-codex-supervisor`
drives it.

**Bundled Postgres binaries.** `desktop/postgres-pin.txt` pins the EnterpriseDB Windows x64
Postgres 17 binaries zip (`url=`, `sha256=`), and `desktop/postgres-macos-pin.txt` pins the matching
EnterpriseDB macOS universal (`x86_64` + `arm64`) Postgres 17 binaries zip. On Windows,
`pwsh scripts/fetch-postgres.ps1 [-Destination <dir>] [-ZipPath <zip>]` downloads it, verifies
SHA-256, and extracts `bin/`, `lib/`, `share/` and `server_license.txt` into `target/postgres`. On
macOS, `bash scripts/fetch-postgres-macos.sh [--dest <dir>] [--zip <zip>]` verifies SHA-256 and
safe archive/symlink paths, extracts `bin/`, `lib/`, `share/` and `server_license.txt` into
`target/postgres-macos`, removes build-only static archives (`lib/*.a`, `pgxs`) and unused
LanguagePack extension dylibs (`plperl`/`plpython3`/`pltcl`), and runs
`scripts/check-macho-imports.sh` to verify that every Mach-O binary/dylib is universal (`x86_64` +
`arm64`) and links only to macOS system libraries or `@rpath`/`@loader_path` libraries present in
`lib/` (no Homebrew or external path leaks). Neither script installs anything, creates a service, or
touches `PATH`. EDB publishes no checksum: both pins are computed on first download
(trust-on-first-use). Upgrading the minor version = change both lines in the same commit; the major
stays **17**.

**macOS runtime specifics.** On macOS, `storm-codex-watcher` scans
`~/Library/Application Support/Blizzard/Heroes of the Storm/Accounts` (falling back to `Documents`),
`desktop/src/supervise.rs` passes `HOME` and `TMPDIR` in the Unix `SERVER_ENV_PASSTHROUGH`
allow-list and keeps an open stdin pipe (`STORM_PARENT_STDIN_EOF=1`) to `storm-codex-server` so a
crash or Force Quit closes the pipe and triggers graceful server shutdown (releasing port 8088),
`desktop/src/main.rs` installs a minimal macOS app/Edit menu (`Cmd+Q` and `WKWebView`
clipboard shortcuts), registers `.on_download(...)` so WKWebView exports save into the user's
Downloads folder without clobbering existing files, handles `RunEvent::Reopen` so clicking the Dock
icon restores a hidden window, and stops the stack cleanly on explicit `Cmd+Q` / Quit while
keeping window-close hidden in the menu bar for OBS. `storm-codex-supervisor` recognizes orphaned
`postgres` processes running against the same `-D <data_dir>` even if the `.app` bundle moved
(App Translocation or DMG move). Packaging uses `desktop/icons/icon.icns` and
`desktop/tauri.macos.bundle.conf.json`.

**VC++ runtime (app-local).** The EDB binaries import the Visual C++ runtime: every `bin/` and
`lib/` binary imports `VCRUNTIME140.dll` (some `VCRUNTIME140_1.dll`), the ICU libraries also
`MSVCP140.dll` (159 PE files, 168 unresolved imports before the fix). A clean Windows install has
no VC++ redistributable and the per-user installer cannot install one (no admin), so
`fetch-postgres.ps1` copies `vcruntime140.dll`, `vcruntime140_1.dll` and `msvcp140.dll` into
`bin/` from the Visual Studio redistributable folder (`-VcRedistDir`, else
`$env:VCToolsRedistDir\x64\Microsoft.VC14*.CRT`, else the newest
`VC\Redist\MSVC\<ver>\x64\Microsoft.VC14*.CRT` of the installations `vswhere` lists; these files
are the ones Microsoft allows to be redistributed app-locally) and fails when the folder or a
file is missing. `lib/` modules are loaded by `postgres.exe`, whose folder is searched first, so
the copies in `bin/` serve them too. It then runs **`scripts/check-pe-imports.ps1 -Path <bin>,
<lib> -ResolveDir <bin>`**: it reads the import and delay-load import tables of every `.exe` and
`.dll` (no loading) and fails on a `vcruntime*`/`msvcp*`/`concrt*`/`vccorlib*` import not found
next to the file or in `-ResolveDir` (the Universal CRT is part of Windows 10+ and not checked).
The CI cache key of the Postgres folder includes both scripts. App-local copies are not
serviced by Windows Update: when Microsoft ships a security fix to the VC++ runtime (new MSVC
redistributable on the runner), cut a new desktop release so installed apps get it.
**Server: static CRT in the release.** `release-desktop.yml` builds `storm-codex-server` with
`RUSTFLAGS=-C target-feature=+crt-static` (that step only: dev and CI builds keep the dynamic CRT)
and checks with `check-pe-imports.ps1` that the server imports no VC++ runtime and that the
Postgres folder resolves all of its imports. The Tauri shell already links the CRT statically
(`tauri-build` `static_vcruntime`).

**Lifecycle (`Postgres`, `postgres.rs`).** All tools run from the bundled `bin/` through
`std::process::Command` (no shell, no console window on Windows, inherited `PG*` variables removed,
`LC_MESSAGES=C`), each with a wall-clock limit (pg_ctl 90 s, psql/createdb 60 s, dump/restore
30 min) after which the process is killed and `PgError::Timeout` is returned. Subprocess stdout
and stderr capture (`output_limited`) is bounded to **32 MiB** (killing the child on overflow),
and `pg_restore`'s temporary `import.toc` is written in the private data directory beside
`pg-password` rather than `%TEMP%`.
- **Paths the Postgres tools cannot take (`toolpath.rs`, `ToolPaths`).** Postgres for Windows is a
  narrow-char program: its `argv` is converted to the system ANSI code page and it finds `share/`
  through its own module path, so a Windows user named in a script outside that code page
  (Cyrillic on a Western Windows) put both the installed binaries and the data root out of reach
  (`initdb` failed: "could not open file …\????…\pg-password", or "invalid binary"). Every path
  given to a Postgres tool, **the executable included**, goes through `ToolPaths`. It first
  drops a Win32 verbatim prefix (`\\?\C:\…` → `C:\…`, `\\?\UNC\srv\share\…` → `\\srv\share\…`):
  the installed app can get its resource folder in that form, and `initdb` started by it ran
  `"//?/C:/…/postgres.exe" -V` through the shell, which cannot open it ("program \"postgres\" is
  needed by initdb but was not found"; first installer, 2026-11-18; IT
  `verbatim_bin_and_data_paths_work`). Then: (1) kept when it already meets the need below; (2)
  else its 8.3 short form (`GetShortPathNameW` of the deepest existing ancestor + the missing
  tail), which is ASCII and so meets either need; (3) else (8.3 names disabled on the volume,
  or the folder created while they were) a **directory junction** `%ProgramData%\StormCodex-<user
  SID>\<16 hex FNV-1a of the folder>` → the deepest folder whose name does not do, plus the rest
  of the path. That alias folder is created by the app with owner = the user and a **protected
  DACL** (the user and SYSTEM only). `is_private_dir` opens the handle with
  `FILE_FLAG_OPEN_REPARSE_POINT`, rejects reparse points, requires a protected non-null DACL owned
  by the current user, and inspects every ACE to allow only the current user SID, `SYSTEM`, and
  `Administrators`, so no other account can plant or redirect a junction; a
  junction of ours pointing elsewhere is replaced. The junction holds no data: the cluster, logs,
  dumps and archive stay in the data root, so export/import, the uninstaller's delete-data option
  and a later change between the three forms (e.g. 8.3 names turned off) see the same files.
  Ownership (`postmaster.pid`) compares canonical paths, which resolve short names and junctions:
  a postmaster started through either form is still recognised as ours.
  **Two needs, two entry points.** A path a tool only *opens* (data directory, `pg-password`,
  dump, log) goes through `ToolPaths::map` and need only survive the code page
  (`WideCharToMultiByte`, `WC_NO_BEST_FIT_CHARS`; an ANSI code page of UTF-8 holds everything).
  The path a tool is *started by* goes through `ToolPaths::map_tool` and must do more: its
  code-page **bytes must themselves be valid UTF-8**, i.e. plain ASCII unless the ANSI code page
  is UTF-8. Reason: `initdb` derives `share/` from its own module path and loads the share files
  through SQL the bootstrap backend reads as UTF-8
  (`COPY information_schema.sql_features FROM E'<share>/sql_features.txt'`, same for the
  description files). An accented profile fits a Western code page perfectly (`é` → `0xe9`), so
  nothing was rewritten, and the first clean install under `C:\Users\Stéphanie\AppData\Local\Programs\Storm Codex`
  died on `initdb` with `FATAL: invalid byte sequence for encoding "UTF8": 0xe9 0x70 0x68`
  (2026-11-30, desktop v0.1.7; upstream PostgreSQL bug #16926, open — the project declined a
  Windows-only fix, so the path has to be ASCII on our side). Tests: `toolpath`
  unit tests (ASCII path untouched for both needs, accented path kept for data and made ASCII for
  the tools with short names *and* with a forced junction, short form, forced junction, reuse,
  replacement, refused non-private alias folder) and ITs `data_root_outside_the_ansi_code_page_works`,
  `binaries_outside_the_ansi_code_page_work` (binaries copied under a Cyrillic folder),
  `binaries_under_an_accented_path_work` (the clean-install failure above),
  `data_dir_with_spaces_and_accents_works` (an accented data root stays as it is),
  `without_short_names_a_junction_alias_is_used_and_modes_can_switch`.
  The NSIS hooks pass `pg_ctl` and the cluster as short paths too (`GetFullPathName /SHORT`; with
  8.3 names disabled they fall back to the long path, which fails for such names: the app's next
  start still recovers the cluster).
- **Authentication: generated password.** On first init a random password (32 bytes from the OS
  CSPRNG, hex) is written to `<data root>/pg-password`, next to (not inside) the cluster
  directory, and reused afterwards (written atomically: temp file, sync, rename, so an
  interrupted first run never leaves an empty password file). `initdb -U storm -A scram-sha-256 --pwfile=<that file>
  -E UTF8 --locale=C`: every connection, local or TCP, needs the password, so other local
  accounts cannot log in as superuser. The password is a secret: child tools get it through
  `PGPASSWORD` (never on the command line), and it never appears in errors or logs.
  `database_url` contains it, so do not log that URL.
- Cluster in `<data root>/pg`: init skipped when `PG_VERSION` exists; a cluster of another major
  version is refused (`WrongMajorVersion`). Init is crash-safe: `initdb` runs in
  `<data root>/pg.init` (wiped first when a previous attempt was interrupted), its
  `postgresql.conf` gets `listen_addresses = '127.0.0.1'` and no Unix socket, and only then is
  the folder renamed to `pg`, so `PG_VERSION` in `pg` always means a finished cluster.
- Pid-file ownership: `postmaster.pid` is "ours" only if its PID is alive, runs
  `<bin>/postgres.exe` and was started with `-D <our pg dir>`. A confirmed dead PID or a PID
  confirmed to belong to another process is stale: the file is deleted and the process is
  never signalled. If required process metadata is missing or process existence cannot be
  confirmed, ownership is unknown. On Windows an exited process can still have open handles;
  a signalled process handle confirms exit. On Unix a zombie/dead process waiting to be reaped
  is likewise confirmed dead, so a hard kill leaves a safely removable PID file.
  Only the first line (PID) is read, as bytes: on Windows line 2 holds the data directory in the
  ANSI code page, which is not UTF-8 for accented paths.
- `clean_stale`: deletes a stale `postmaster.pid`; preserves it when the process is ours or
  ownership is unknown. If process inspection cannot initialize, the supervisor returns an
  error and preserves the file.
- `start`: removes a stale pid file, stops our own running server (so it comes back on the
  requested port), then `pg_ctl start -w -t 60 -o "-p <port> -c listen_addresses=127.0.0.1 …"` with
  `DESKTOP_PG_OPTIONS` (`shared_buffers=32MB`, `work_mem=4MB`, `maintenance_work_mem=32MB`,
  `max_connections=25`, `jit=off`, `max_parallel_workers=2`, `max_parallel_workers_per_gather=1`,
  preserving `synchronous_commit=on` durability while cutting baseline shared buffers and avoiding
  LLVM JIT spikes on low-end PCs).
  The server log goes to `<data root>/logs/postgres.log` (rotated to `postgres.prev.log` before
  `pg_ctl start` when exceeding `MAX_POSTGRES_LOG_BYTES = 5 MiB` via `rotate_log_if_large`) and
  pg_ctl's own output to `logs/pg_ctl.log`. `init_start_stop_roundtrip` in `postgres_it.rs`
  verifies all `DESKTOP_PG_OPTIONS` and durability settings (`synchronous_commit=on`, `fsync=on`)
  via `SHOW` on both initial start and restart.
- `stop`: `pg_ctl stop -m fast -w -t 60` for our server only; a stale pid file is removed; no-op
  when there is none. Start and stop refuse an unknown PID with an error and preserve the file.
- Client tools (`psql`, `createdb`, `pg_dump`, `pg_restore`) run with `-w` (never prompt: there
  is no console), `PGCONNECT_TIMEOUT=10`, `PGOPTIONS=-c search_path=pg_catalog,pg_temp`.
  A wrong or missing password fails at once with `CommandFailed`.
- `ensure_database(name)`; `database_url(db)` = `postgres://storm:<password>@127.0.0.1:<port>/<db>`.
- `dump(out)`: `pg_dump -Fc --data-only` of the `storm_codex` database (rows and sequence
  values only, the migration ledger `_sqlx_migrations` included; no schema). There is no plain
  `restore`: a dump is only ever restored through `stage_import` (see Export / import).

**Tests.** `cargo test -p storm-codex-supervisor` always runs the binary-free tests: wrong major
version, missing binary, stale pid cleanup, foreign live PID treated as stale, non-UTF-8 pid
file, password file, URL, name validation. The real-server tests run only when `PG_BIN_DIR` is
set; the import tests are `#[ignore]`d and **fail** (never skip) without it: roundtrip, data
path with spaces and accents, stale pid, hard-kill recovery, foreign Postgres PID never
signalled, password required and reused, wrong password fails fast, data-only dump, staged
import (same, older and newer version, schema objects refused, what the import role cannot do,
large object refused):
`$env:PG_BIN_DIR = "$PWD\target\postgres\bin"; cargo test -p storm-codex-supervisor --test postgres_it -- --include-ignored --test-threads=1`.
Windows CI runs the supervisor tests serially so each fresh cluster can use the runner's disk
for `initdb` within the same 60-second deadline as the desktop application.
CI runs them in the `desktop` job (see CI above).
The import tests play the server's `migrate` with psql over `crates/storm-codex-server/migrations`
(same ledger table, deterministic checksums).

**Desktop shell (`desktop/`, Tauri v2).** Not a workspace member (own `Cargo.lock`): checks are
`cargo clippy --manifest-path desktop/Cargo.toml --all-targets -- -D warnings`,
`cargo fmt --manifest-path desktop/Cargo.toml --check` and
`cargo test --manifest-path desktop/Cargo.toml` (supervision order and failure paths, the updater
state machine and install flow, backup validation/zip-slip/import orchestration with fakes; no
Postgres needed). With `PG_BIN_DIR` set and `-- --include-ignored`,
`export_then_import_roundtrip_preserves_a_settings_row` also runs a real Postgres 17 export →
fresh migrated cluster → import.
- **Folders.** Data root = Tauri `app_local_data_dir()` (`%LOCALAPPDATA%\com.matella.stormcodex`,
  covered by the uninstaller's "delete app data" option): `pg/`, `pg-password`, `server-port`
  (written only when `8088` is occupied), `archive/`,
  `raw-cache/`, `images/`, `logs/`, `uploaded.json`. Resources (next to the exe once packaged):
  `storm-codex-server.exe`, `postgres/{bin,lib,share}`, `web/` (= `web-rs/dist`, including `.br` and `.gz` siblings), `minimaps/`
  (= `assets/minimaps`). The Tauri identifier `com.matella.stormcodex`
  determines the data root `%LOCALAPPDATA%\com.matella.stormcodex`; changing it orphans the
  users' data, so it must stay stable (packaging keeps it).
- **Start (`Stack::start`).** `DataDir::ensure` → Postgres port (`pick_port(54329)`) →
  `clean_stale` → password check → `init_if_needed` → `start` → `ensure_database("storm_codex")`
  → server port (`pick_server_port(8088, <data>/server-port)`) → spawn the server (no console window, cwd = data root,
  stdout/stderr → `logs/server.log`, the previous run kept as `logs/server.prev.log`) → poll
  `GET /api/health` until 200 (60 s). **Port choice (`pick_port` / `pick_server_port`):** the preferred port is kept
  only if 127.0.0.1 can be bound **and** nothing accepts a connection on `[::1]` (250 ms probe);
  when `8088` is free, any stale `<data>/server-port` file is removed. When `8088` is occupied,
  `pick_server_port` first retries the persisted non-privileged fallback port in `<data>/server-port`
  if it is still free on both loopbacks; otherwise it picks a new OS-assigned port passing the same
  test and writes it atomically to `<data>/server-port` (best-effort). Persisting the fallback port
  keeps the WebView origin (`localStorage`: setup state, language, preferences) and OBS Browser
  Source URLs stable across restarts. Reason for the `[::1]` probe: `http://localhost:<port>` resolves
  to `::1` first on Windows, and Windows lets the server bind 127.0.0.1 while another program of
  the same user listens on `[::]` (seen on the operator's PC: qBittorrent's web UI on `[::]:8088`
  answered `http://localhost:8088/cast/overlay` with 404 while the app was on 127.0.0.1:8088).
  The URLs the app shows use `127.0.0.1` (the page origin). Server environment: `STANDALONE=1`,
  `BIND_ADDR=127.0.0.1:<port>`, `DATABASE_URL` (holds the password: never logged),
  `ARCHIVE_DIR`, `RAW_CACHE_DIR`, `IMAGES_DIR`, `LEDGER_FILE=<data>/uploaded.json`,
  `WEB_DIR=<res>/web`, `MINIMAPS_BUNDLE_DIR=<res>/minimaps`. The supervisor sets
  `REFERENTIAL_FILE=<res>/referential.tar.gz` only if that path is a file (legacy installs and
  local test resources). **Allow-list:** the child starts from an empty
  environment (`env_clear`) and gets only these plus, when the shell has them, `SystemRoot` and
  `windir` (Winsock/CNG/COM need them), `TEMP`, `TMP`, `USERPROFILE` (`std::env::temp_dir()`; the
  server extracts the referential and decodes cast replays there), `PATH` (system DLL search)
  and `RUST_LOG`. Nothing else of the shell's environment reaches it (`ADMIN_TOKEN`,
  `AZURE_PUSH_*`, a parent `DATABASE_URL`, ...); `LOCALAPPDATA`/`APPDATA` are not passed (every
  data path is explicit; the replay folders come from the Documents known-folder API). Tested by
  `server_env_is_an_allow_list` and `child_process_inherits_no_unlisted_variable` (runs
  `cmd /C set` with the server's command while the test process holds secrets). Any failure stops what was started (server
  killed, then Postgres stopped) and shows a native error dialog naming the log folder; the app
  then exits. A cluster whose `pg-password` is missing is refused with a clear error (never
  silently re-initialised).
- **Stop (`Stack::stop_with(budget)`, idempotent).** `POST /api/standalone/shutdown` on
  `http://127.0.0.1:<port>`, wait for the server to exit, kill it only as a last resort,
  **then** `pg_ctl stop -m fast`. Budget `Full` (tray **Quit**, `RunEvent::ExitRequested`/`Exit`):
  up to 20 s (its import task flushes the ledger first, up to 10 s), request I/O limited to 5 s.
  Budget `SessionEnd` (Windows shutdown/logoff, which force-closes apps after a few seconds): up
  to 3 s counted from before the request (request I/O 1 s), then kill; Postgres crash recovery
  covers what is cut short. Session end is seen through `WM_QUERYENDSESSION`/`WM_ENDSESSION` on
  a hidden top-level window (a GUI process gets no console-control event); from
  `WM_QUERYENDSESSION` on, every stop uses the `SessionEnd` budget (cleared if the session end
  is cancelled).
- **Serialized stop attempts (`lifecycle.rs`).** Other callers wait for the active attempt.
  A failed stop only confirms Postgres is left running if the server itself was confirmed down
  first; if the server kill also fails, Postgres is left running too and is recovered the same
  way as a hard kill of the shell (`Postgres::start` finds it is ours on the next launch).
  A failed attempt retains the stack for retry; a failed server stop retains the child handle
  and does not proceed to Postgres. The in-app updater requires a confirmed stop before handing
  off to the installer. A stop requested while the stack
  is still starting waits for the start, then stops what was started, and the window is not
  opened. Tray Quit, updater shutdown, session end and the exit events share a single terminating stop attempt.
  After it finishes, an exit event proceeds even if that attempt failed.
- **Hard kill of the shell.** The server is in a kill-on-close job object, so it dies with the
  shell (no orphan holding the port or the ledger). Postgres keeps running until the next launch,
  where `Postgres::start` finds it is ours and restarts it (the new port may differ).
- **Windows and tray.** A small bundled `ui/loading.html` window (localized across all 12 release
  locales by `ui/loading.js` reading `?lang=<code>` from `<data>/ui-locale`; `role="status"` +
  `aria-live="polite"`, `body.activity-startup { padding-inline: 1.5rem; }`, and
  `p[role="status"] { min-height: 3em; }` to prevent edge-hugging and layout shift, verified by
  `loading_ui_matches_all_release_locales_and_csp`) shows during startup; once
  healthy the `main` window opens on `http://127.0.0.1:<port>/` (`WebviewUrl::External`) and the
  loading window is destroyed. The close button hides to the tray (the server keeps running for
  OBS). Tray: left click shows/focuses the window; menu **Open Storm Codex**, **Open Companion**
  (below Open Storm Codex — checks `shell.life.can_show_window()` so it never navigates during
  quit/session end, logs `navigate` errors via `shell.log`, navigates `main` to
  `http://127.0.0.1:<port>/companion`, and shows/focuses it), **Restart to update** (disabled
  until the updater enables it), **Quit** — initialized and updated live in the saved UI locale
  (`desktop/src/locale.rs`, logging `MenuItem::set_text` errors and `start_updater` spawn failures
  via `shell.log` instead of discarding or printing to stderr). One instance per user
  (`tauri-plugin-single-instance`, registered first): a second launch focuses the first
  while it is running. Window activation is suppressed once a stop is requested.
- **IPC (`commands.rs`).** `app.withGlobalTauri: true` (the web UI detects `window.__TAURI__`).
  Commands: `update_status`, `app_version`, `check_for_update_now`, `install_update`, `export_data()`,
  `import_data()`, `pick_replay_folder()`, `set_autostart(enabled)`, `get_autostart`, `set_ui_locale(locale)`
  (list in `src/command_names.rs`, read by `build.rs`).
  `export_data`, `import_data`, and `pick_replay_folder` take **no argument**: the page can neither
  choose a path nor confirm; the shell opens the native dialogs itself (see Export / import). `build.rs` declares
  the commands with `tauri_build::AppManifest::commands`, so each one is **denied** unless a
  capability grants its generated `allow-<command>` permission (without it every registered
  command is allowed for every window). There is **no capability file**: the shell adds one
  capability at runtime (`Manager::add_capability`, `commands::main_capability`) right before it
  opens the `main` window, once the server port is known: window `main`, remote origin exactly
  `http://127.0.0.1:<port>` (no port wildcard: a page or iframe served on another local port,
  e.g. a dev server, gets no IPC), `local: false`, exactly those ten `allow-*` permissions: no
  `core:*`, no plugin permission (the dialog, updater and autostart plugins' own JS commands are
  refused: checked live, e.g. `plugin:updater|check` → "not allowed"). Tauri cannot express the
  exact port in a static file because the port is chosen at startup (`8088` or the next free
  one); the runtime capability needs the default `dynamic-acl` feature. The loading window has
  no capability. `capability_is_the_exact_origin_and_the_shell_commands_only` fails if the grant
  list differs from the command list, if the origin pattern matches another port, host or
  scheme, or if a `capabilities/` folder reappears. Long commands are `async` and run on a
  blocking task (a sync command runs on the UI thread).
- **Navigation guard.** The `main` window's `on_navigation` lets only `http://127.0.0.1:<port>`
  (same scheme, host, port; no userinfo) load in the window, the only origin the capability
  trusts. This keeps other sites out of the top-level window; it does not make the app page
  safe by itself: any script running in that origin (an XSS in the web UI, or content the
  server serves there) can call the six commands, which is why they take no path or
  confirmation from the page. Other `http(s)` links open in the system
  browser (`open::that_detached`, Rust side only: no opener plugin, no JS command); other schemes
  are dropped and logged. `window.open` / `target=_blank` (`on_new_window`) never create a
  webview: same treatment, then `Deny`.
- **CSP.** `app.security.csp` is strict (`default-src 'self'; script-src 'self'; style-src 'self'
  'unsafe-inline'; img-src 'self' data:; connect-src ipc: http://ipc.localhost; object-src 'none';
  base-uri 'none'; form-action 'none'; frame-ancestors 'none'`). Tauri injects it only into the
  assets it serves itself (the bundled `ui/loading.html`, with hashes/nonces for its inline
  code); it does **not** apply to a `WebviewUrl::External` page, so the app page on
  `http://127.0.0.1:<port>` is governed by the server's own headers, and protected here by the
  navigation guard and the command-only capability.
- The update banner clears an earlier attempt's error when the shell changes phase or version.
  A failed install remains visible while the same version is still ready.
- **Updater (`updater.rs`, `tauri-plugin-updater`).** State machine `none → downloading → verifying →
  ready(version)` behind the `UpdateSource` trait (fakes in tests). The first check runs once the
  main window is up, then every 6 h on an `updater` thread: `check()`; an announced update is
  `download()`ed (signature verified; **not** `download_and_install`) and its bytes kept in
  memory (the installer's size, tens of MB, held until install or exit: accepted; streaming it
  to a file is deferred); then `ready`, and the shell attempts to enable the tray item **Restart to update**.
  A check failure returns to `none`. A failed download or signature verification is kept as
  `failed` so the app can show a retry action. Both can be retried manually or on the next tick.
  Manual `check_for_update_now` uses the same cycle as the scheduled check. Only one cycle may
  check or download at a time. While a manifest check is in progress, another manual request is
  rejected with a fixed busy message; during download it returns `downloading`, and while an update
  is ready or installing it returns `ready` without checking again. A successful check that finds
  no update returns `none`. Check and download failures reject the manual command with fixed
  messages (no source details); diagnostic details remain in the existing shell log. For either path,
  the shell logs whether tray enablement succeeded, failed, or the item was unavailable. An unavailable
  or failed tray item does not change `ready` or prevent restarting from the in-app banner.
  `update_status` is a passive snapshot (still `none` during the manifest check) and
  answers `{state, version, notes, progress?}`. Progress carries downloaded bytes and an
  optional total. The Tauri download completion callback transitions to signature verification.
  The answer is camelCase JSON (the web banner's
  contract in `08-frontend.md`; `notes` is the manifest's `notes` as `Update::body`, trimmed, `null` when
  missing or blank). `install_update` (banner or tray item, same path) is refused
  with a clear message unless `ready`, and a second install while one runs is refused; otherwise:
  stop the stack (`Lifecycle::stop`, `Full` budget: server then Postgres, waiting for an export
  or import in progress), `Update::install(bytes)` (NSIS `passive` mode: progress bar, no
  questions; on Windows it launches the installer and exits the process, the installer
  relaunches the app with the same arguments), `app.restart()` on other platforms. Migrations
  run at the next start. **Shutdown failure:** the installer is skipped. A native error dialog
  reports that shutdown could not be confirmed and asks the user to restart before retrying.
  **Installer failure after a confirmed stop:** the dialog says the data is unchanged and asks
  the user to start the current version again. In both cases the shell exits with code 1.
  `tauri.conf.json` enables updater artifacts. The first endpoint is
  `https://matella.github.io/storm-codex/desktop/latest.json`. The legacy
  `https://github.com/matella/storm-codex/releases/latest/download/latest.json` is the
  fallback. Keep marking desktop releases as Latest while supporting older installed clients.
  `windows.installMode: "passive"`, `pubkey` = the operator's minisign public key (key id
  `D4E8640964B9ACDE`, set 2026-11-18; generated with `cargo tauri signer generate`; the private key
  and its password are the repository secrets `TAURI_SIGNING_PRIVATE_KEY` /
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, never committed; see "Releasing the desktop app"). Builds
  made before that date carried a placeholder. With a placeholder (or any value that is not base64 of a minisign
  public key, `pubkey_is_usable`) the shell never checks: `update_status` stays `none`, one log
  line "updates disabled: this build has no updater public key".
- **Updater manual E2E (two signed builds; done with packaging).** Build N and N+1 with the real
  key (`TAURI_SIGNING_PRIVATE_KEY` set, `createUpdaterArtifacts` gives the `.exe` + `.sig`);
  downloaded installers stream to an anonymous temporary file (`Payload::File`) rather than
  pinning the full binary in memory, and `tick()` clears its in-flight guard on panic;
  install N; serve a `latest.json` naming N+1 (url + signature) from a local static server and
  point a test build's endpoint at it (or publish a pre-release); start N: within seconds the
  log shows "update N+1 downloaded … ready", the banner shows **Restart to update** and the tray
  item is enabled; click: the app stops the stack, the passive installer runs, the app restarts
  on N+1, the data is intact and the migrations ran (server log). Repeat with the click during a
  backfill: after the restart the import resumes and no replay is uploaded twice.
- **Export / import (`backup.rs`).** File `storm-codex-backup-YYYY-MM-DD.stormcodex` (UTC date),
  a zip with `db.dump` (`pg_dump -Fc --data-only`: rows only, with the migration ledger that
  says which schema version they belong to) and `archive/<relative path>` for every file of the
  archive folder, all `Stored` (replays and the custom-format dump are already compressed; zip64
  for files ≥ 4 GiB), streamed (never loaded in memory). Export and import run through
  `Lifecycle::with_running`: one at a time, and a Quit or session end waits for them to finish.
  Web UI: "Backup" block of the "This PC" settings (`08-frontend.md`), which calls both commands
  without arguments.
  - **Export (`export_data()`).** The shell opens the native save dialog (default name above;
    cancel → "export cancelled"). Windows' save dialog asks before replacing an existing file
    (`FOS_OVERWRITEPROMPT`, the default of the dialog plugin's `rfd` backend); nothing else
    ever replaces a file. UNC, device (`\\?\`, `\\.\`), relative paths and mapped network
    drives (`GetDriveTypeW` = remote) are refused (`backup::check_local_path`). Postgres and the
    server keep running: the dump is taken first, then the archive copied (a replay imported
    meanwhile is an orphan file, harmless). The zip is written to a unique temporary file
    next to the destination and atomically replaces the chosen path once complete. A partial
    file from a previous export is left alone and does not block another export.
  - **Import (`import_data()`).** The shell opens the native open dialog, refuses a non-local
    path as above, then always asks for an explicit OK in a native confirmation ("replaces all
    Storm Codex data on this PC", naming the replays already there if any). Then
    (`backup::import_into`): if either `import-journal` or `archive.old` already exists, refuse
    before creating or changing any import work files or staging database. A leftover
    `archive.old` without a pending import must be moved aside before retrying.
    1. **Private copy.** The chosen file is copied (exact size read first; refused if it
       changes meanwhile; free space ≥ its size + 1 GiB) to `<data>/import-work/backup.zip`;
       everything below reads only that copy, so the file cannot be swapped between the check
       and the use.
    2. **Validation** of the copy — exactly one `db.dump` starting with `PGDMP`; every other
       entry under `archive/`; no `\`, `:`, NUL, absolute path, empty/`.`/`..` component,
       Windows device name (`CON`, `nul.txt`, `con .txt`, `CONIN$`, `CONOUT$`, `CLOCK$`,
       `COM1`–`9`, `LPT1`–`9`, `COM¹`–`³`, `LPT¹`–`³`) or trailing dot/space; no symlink or
       encrypted entry; ≤ 200,000 entries, ≤ 256 GiB per entry, deflated entries ≤ 200×
       expansion both per entry (16 KiB floor) and across all deflated entries combined — and free
       space ≥ unpacked size + 3 × dump size (the staging database
       beside the current one) + 1 GiB.
    3. **Unpack** into `import-work` within the validated budget (entry count, total bytes,
       file count, one dump of the validated size; symlink/encryption re-checked; buffered writes;
       files created new with exact declared sizes; `db.dump` always synced, archive files synced
       per-file on Unix).
    4. **Staged restore** while the server keeps running (`Postgres::stage_import`, see below).
       A refused or failed restore (a backup from a newer app included) changes nothing.
    5. **Commit.** `<data>/import-journal` records `staging`, then the server is stopped
       (graceful, `Full` budget with short request I/O; Postgres stays up). If Windows confirms
       session end during the stop, the server wait switches to `SessionEnd`. The import exits
       before swapping and leaves the staged restore and work directory for startup recovery. After rechecking that
       `archive.old` is absent, the journal advances to `swap-ready` before renaming `archive` →
       `archive.old` and the unpacked folder → `archive`. On Windows, access-denied and
       sharing-violation rename errors are retried with backoff for up to 30 seconds per rename.
       Once swapping starts, keep the journal recovery guarantees and skip restarting the
       server if Windows has confirmed session end. The `swap-ready` phase records intent,
       not completion: no journal update is required after either rename. Only after both
       renames and their durability barriers succeed does `promote_import` run: staging database
       settings reset, staging check run again, `storm_codex` → `storm_codex_previous` and
       `storm_codex_import` →
       `storm_codex` in **one transaction**, then `finish_import` (previous database and any
       leftover `storm_import` role dropped). Then the upload **ledger (`uploaded.json`) is
       reset**: it lists what the replaced database had imported, and a stale entry would make
       the watcher skip a replay the new database lacks (re-scanning is safe: uploads are
       deduplicated by content hash); the raw cache is kept (keyed by content). `archive.old`
       and the journal are removed and the server restarted on the same stack and port
       (`Stack::restart_server`); the command returns once `/api/health` answers.
       **App crash vs. power loss.** A synced temp file and atomic journal replacement keep
       the previous or new phase readable after an app crash. On Unix, the unpacked archive
       directories are synced bottom-up, and both affected parent directories (one if shared)
       are synced after each journal or archive rename, before proceeding. Rollback is synced
       before the journal is removed, and journal removal before dropping staging. This orders
       the filesystem changes against database promotion even on power loss on filesystems
       that honor these flushes. Windows has no equivalent directory flush in this implementation:
       PostgreSQL promotion and the first archive rename can survive power loss while the
       second rename does not. Without a recovery check, startup could silently delete both
       replay trees and serve an empty archive. Recovery now requires positive evidence in the
       live archive before destructive cleanup (see step 7). Full Windows power-loss durability,
       including equivalent ordering barriers, remains unimplemented and is a follow-up candidate.
    6. **Failure during the commit.** If stopping the server fails, the import aborts before
       swapping the archive or promoting the database. Rollback attempts to remove the journal
       and discard staging before restart. Restart checks the retained child without waiting:
       only a confirmed exit allows the handle to be cleared and a replacement started. A live
       child or an unreadable exit status blocks restart and leaves the handle available for a
       later stop attempt.
       Which side of the rename transaction a `promote_import` error happened on is read back
       (`staging_exists`):
       - **before the rename** (staging database still there): `archive.old` is put back, the
         journal removed, the staging database dropped, and the server restarted; the message
         says nothing was changed. If putting `archive.old` back fails, the server stays stopped and
         the error says to restart Storm Codex (the journal makes the next start roll back);
       - **after the rename committed** (the imported database is the app's): **never rolled
         back**. The import is completed (`finish_import`, ledger reset, `archive.old` and
         journal removed) and the command succeeds; if that cleanup fails too, the server is
         restarted on the imported data and the error says the backup was imported and is in
         use and that the cleanup is completed at the next start (the journal is kept);
       - **state unreadable**: everything (journal, staging, `archive.old`) is left as is, the
         server stays stopped, and the error says to restart Storm Codex, whose recovery
         decides.
       A swap that fails and leaves `archive.old` in place (for example, a failed rollback
       rename or directory sync) also keeps the journal and the staging database and leaves the
       server stopped: the next start rolls back. Only the cases that really changed nothing
       say "nothing was changed".
       While an import journal remains, another import is refused before changing any staging
       data. Restart Storm Codex to finish recovery before retrying.
    **Another PC or user profile.** The rows keep the `archived_path` they were exported
    with (absolute on data archived before the standalone app, e.g.
    `C:\Users\<old user>\…\archive\<sha>.StormReplay`); the server resolves every archived
    path under its own `ARCHIVE_DIR` by file name (`Config::archived_file`, see
    06-modele-donnees), so the raw dump, the 2D viewer, the resume of `pending` uploads and
    re-processing find the restored replays. No row is rewritten.
    7. **Crash recovery** (`backup::recover_import`, every start, after Postgres and before
       the server): journal + staging database → not promoted. A `staging` journal leaves both
       archive paths alone. With `swap-ready`, no `archive.old` means the first rename never
       happened or rollback already put the old archive back. If `archive.old` exists, it is
       restored, replacing the imported archive (or the empty folder created by startup after
       only the first rename). Recovery rolls back rather than promoting an uncommitted import.
       Previous journal formats remain readable: `swapped` also permits rollback; `swapping`
       can restore `archive.old` only into a missing or empty archive; an unphased journal with
       `archive.old` present cannot prove which archive is current. After safe rollback, the
       journal is removed and staging dropped. Journal without staging database → promoted:
       for a `swap-ready-empty` journal (written when the backup carried 0 replay files), no live
       replay files are expected and cleanup proceeds once `import-work/archive` is absent. For a
       non-empty backup (`swap-ready` / legacy markers), before cleanup require files in the live
       `archive` and no unpacked archive still at `import-work/archive`. This is a sanity check,
       not a completeness or integrity proof. If the check fails, refuse to start and keep
       `archive.old`, `import-work`, and the journal for assisted recovery. Otherwise finish the
       import (`finish_import`, ledger reset, `archive.old` and journal removed). No journal → a
       staging database is an orphan (dropped), and an `archive.old` next to an **empty**
       `archive` is put back (one next to a non-empty `archive` is left alone). `import-work`
       is removed after successful recovery.

       **If startup is blocked:** check `logs/desktop.log` for "an interrupted import could not
       be finished or rolled back". Resolve any file lock or permissions error and retry. For an
       ambiguous older journal or an unexplained mismatch after power loss, stop the app and
       bundled Postgres, preserve a copy of the entire data root (including the database, journal,
       and both archives), and seek assisted recovery or restore a known-good backup. Do not
       delete the journal or either archive to bypass the check.
    8. **Port during the commit.** While the server is stopped (seconds) another local program
       could bind the server port; the restart then fails its health check and the error names
       the log. Accepted: the window is short, the data is already committed, and the next start
       picks a free port.
  - **Untrusted dump: data only (`Postgres::stage_import`).** A backup may come from anyone,
    and the shell drives Postgres as a superuser. No schema object from the file is ever used:
    a backup holds **rows only**, and the schema they go into is built by the app's own
    migrations.
    1. **TOC filter.** `pg_restore -l` lists the entries; each must be exactly (kind compared
       as a whole, not as a prefix) `ENCODING`, `STDSTRINGS` or `SEARCHPATH` (schema `-`), or
       `TABLE DATA` / `SEQUENCE SET` in schema `public`. Anything else (a `TABLE`, `FUNCTION`,
       `DOMAIN`, `TYPE`, `TRIGGER`, `CONSTRAINT TRIGGER`, `DEFAULT ACL`, `BLOB`, `ACL`, an entry
       in another schema, an unparsable line) refuses the file before anything runs. The
       checked list, minus the migration ledger's own data, is passed to the restore with `-L`.
    2. **Version from the ledger.** The dump's `_sqlx_migrations` rows are read as text
       (`pg_restore --data-only -t _sqlx_migrations -f -`, parsed, nothing executed); every
       row must be successful; the highest version is the backup's version `N`.
    3. **Schema from the app.** A fresh `storm_codex_import` database (owned by the superuser,
       `CONNECT` revoked from `PUBLIC`) is migrated **by the server binary itself** up to `N`:
       `storm-codex-server migrate --to N` (`DATABASE_URL` = the staging database; exit 0 done,
       2 usage, **3 = `N` is newer than this build**, 1 other failure; output in
       `logs/migrate.log`, 30 min limit). Exit 3 refuses the import with "this backup was made
       by a newer version of Storm Codex; update Storm Codex, then import it again". The
       staging ledger must then equal the dump's (versions and checksums), else the backup is
       refused as incompatible.
    4. **Restore as a throw-away role.** The rows the migrations seeded are truncated, `CREATE`
       on schema `public` is revoked from `PUBLIC`, and a fresh role `storm_import` is created
       (`LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS NOINHERIT`, its
       **own** random password, never the superuser's; the `CREATE ROLE` goes through a private
       file in a session with `log_statement = none` and `log_min_error_statement = panic`, so
       the password reaches neither a command line nor the server log). It gets `CONNECT`,
       `USAGE` on `public`, `INSERT` on the app tables (not on `_sqlx_migrations`) and `UPDATE`
       on their sequences: no ownership, no `CREATE`, no `TEMP`, no `DELETE` or `TRUNCATE`.
       `pg_restore --data-only --no-owner --no-acl --exit-on-error --single-transaction -L`
       runs connected as that role.
    5. **Check, then the role is gone.** As the superuser, from the catalogs only: refused if
       anything is owned by `storm_import` (`pg_shdepend`), if any large object exists, or if
       the staging database has a setting. Then `ALTER ROLE storm_import NOLOGIN PASSWORD
       NULL`, `DROP OWNED BY storm_import` in the staging database and `DROP ROLE`.
    6. **Forward.** `storm-codex-server migrate` (no target) applies this build's remaining
       migrations: a backup from an older app is brought up to date like any database at
       server start.
    Any failure drops the staging database and the role. Tests (supervisor ITs): same-version
    import and swap, older backup migrated forward, newer backup refused, a full (schema) dump
    with a `DOMAIN … DEFAULT pg_read_file(…)` refused by the TOC filter before anything runs,
    SQL run as the import role (as a crafted entry would) failing to create a domain with a
    `lo_export` default, a function, a schema, a table or a temp table, to alter a table or
    the database, to write the ledger, `COPY … PROGRAM`/file, `pg_read_file`, `ALTER SYSTEM`
    and `CREATE ROLE`, its `GRANT … TO PUBLIC` having no effect, and the role gone (login
    refused) afterwards; a large object created during the restore refuses the import.
    **Residual risk** (accepted, documented): the SQL text of an allowed entry is not parsed,
    so a crafted backup can run arbitrary SQL **as `storm_import`**, which can only insert rows
    into the app tables and set sequence values in the staging database (and change its own
    role settings, discarded with the role). So a malicious backup can put arbitrary **data**
    in the app tables (wrong stats, very large tables, strings the web UI must escape like any
    other data), make the forward migrations process that data (this build's own static SQL,
    which treats rows as data), and use disk space and time during the restore. No function,
    type, domain, trigger, default or setting from the file ever exists in the database. This
    rests on Postgres enforcing an ordinary role's privileges; a Postgres privilege-escalation
    bug reachable by such a role would bypass it. Only import backups from a source you trust.
    **Compatibility:** backups in the earlier full-schema format are refused by the TOC filter;
    none were released.
- **Autostart.** `tauri-plugin-autostart` (Windows: per-user `HKCU\…\Run` value "Storm Codex",
  launched with `--minimized`). `AUTOSTART_DEFAULT = false`: on the first launch with a data
  folder the shell sets autostart to that default (also clearing a `Run` value an earlier
  install left behind) and writes `<data>/autostart-initialised`; later launches keep the user's
  choice (`set_autostart` / `get_autostart`). `--minimized` (parsed by `starts_minimized`, the
  program name excluded): `desktop/src/main.rs` skips `create_loading_window` and defers creating
  the `main` WebView2 window altogether (`should_defer_main_window`), registering IPC capabilities
  before `shell.port.set(port)` and still starting the updater loop. When the user clicks the tray
  icon or **Open Companion**, `ensure_main_window` claims a panic-safe `OpeningMainGuard` and spawns
  `open_main_window_at` off the tray `WM_COMMAND` callback thread (`open_companion_on_ready` ensures
  rapid clicks during startup aren't lost). Because `tauri-plugin-updater` forwards the running
  process's `--minimized` arg to NSIS (`/ARGS`) when restarting after an in-app update,
  `commands::run_install` writes a one-shot `open-after-update` marker (`normal` or `maximized`)
  into the data folder right after stopping the stack (cleared if install fails); the restarted
  process consumes it to override `--minimized`, restore maximized state, and focus the window,
  while later login autostarts still start in the tray.
- **Health polling & cold-start latency (`desktop/src/supervise.rs`).** `HEALTH_CONNECT_TIMEOUT =
  100 ms` (read/write stays `5 s`, shutdown connect cap stays `1 s`) and `POLL_INTERVAL = 50 ms`
  (matching `storm-codex-supervisor`), avoiding Windows' multi-second TCP SYN backoff against an
  unbound `127.0.0.1` port during server startup (`506.3 ms → 133.9 ms` simulated bind at `t = 70 ms`).
- **Release profiles.** Root `Cargo.toml` and `desktop/Cargo.toml` both configure
  `[profile.release]` with `lto = "thin"`, `codegen-units = 1`, and `strip = "symbols"`.
- **PostgreSQL 17 maintenance (`VACUUM ANALYZE`).** After any manual `VACUUM FULL`, always run
  `VACUUM ANALYZE` (never bare `ANALYZE`) so visibility-map all-visible bits stay set and the
  covering indexes from migration `0030` continue executing as Index-Only Scans.
- **Logs.** `logs/desktop.log` (shell), `logs/server.log`, `logs/postgres.log`,
  `logs/pg_ctl.log`.
- **Dev run (debug builds only, compiled out of release).** `STORM_CODEX_RESOURCE_DIR` replaces
  the resource folder and `STORM_CODEX_DATA_ROOT` the data root, e.g. a scratch folder holding
  the server exe, `postgres/` from `scripts/fetch-postgres.ps1`, `web/` and `minimaps/`:
  `$env:STORM_CODEX_RESOURCE_DIR="<res>"; $env:STORM_CODEX_DATA_ROOT="<tmp>"; desktop\target\debug\storm-codex-desktop.exe`.
  Icons in `desktop/icons/` are still placeholders (packaging uses them as they are; replace the
  files, same names, before a public release).

### Packaging (NSIS installer)

- **Config.** `desktop/tauri.conf.json` (always read): `bundle.targets: ["nsis"]`,
  `bundle.publisher`, `bundle.windows.nsis.installMode: "currentUser"` (installs under
  `%LOCALAPPDATA%`, no administrator prompt; per-user `HKCU` uninstall entry),
  `bundle.windows.nsis.installerHooks: "./windows/hooks.nsh"`, `bundle.createUpdaterArtifacts:
  true`, `bundle.active: false`. `desktop/tauri.bundle.conf.json` (passed only to the release build,
  `cargo tauri build --config tauri.bundle.conf.json`, merged over the main file) sets
  `bundle.active: true` and `bundle.resources`. They are kept apart because `tauri-build` copies
  `bundle.resources` next to the binary on **every** `cargo build` and fails when one is missing:
  in the main file, `cargo clippy`/`cargo test` of `desktop/` would need the whole release payload.
- **Resources** (map form, source relative to `desktop/` → path under the resource folder), exactly
  what `supervise.rs` resolves: `../target/release/storm-codex-server.exe` →
  `storm-codex-server.exe`; `../target/postgres/` (from `scripts/fetch-postgres.ps1`) →
  `postgres/`; `../web-rs/dist/` → `web/` (`app/`, `overlay/`, `sources/`); `../assets/minimaps/` →
  `minimaps/`. The default installer does not contain `referential.tar.gz`.
  `loading.html` is not a resource: it is `build.frontendDist` (`desktop/ui`), embedded in the executable.
- **Uninstall: keep or delete the data.** Tauri's NSIS template already provides it: the
  uninstaller's confirmation page has a **"Delete the application data"** checkbox, **unticked by
  default**; only when ticked does it remove `%LOCALAPPDATA%\com.matella.stormcodex` (the data root:
  database cluster, password file, archived replays, logs) and `%APPDATA%\com.matella.stormcodex`.
  The template skips that deletion in update mode (`/UPDATE`, used when an update replaces the
  installation), and a silent uninstall (`/S`) shows no page so the box stays unticked: **an
  update or a silent uninstall never deletes data**. No custom code deletes data.
- **Hooks (`desktop/windows/hooks.nsh`).** `NSIS_HOOK_PREINSTALL` and `NSIS_HOOK_PREUNINSTALL`
  stop the bundled Postgres of the current user's data root (`pg_ctl stop -D <data>\pg -m fast -w
  -t 30`, through `nsExec`, only when `postgres\bin\pg_ctl.exe` and `pg\postmaster.pid` exist,
  result ignored). Postgres may outlive a hard-killed shell and would keep `postgres\` locked, so
  an upgrade could not replace those files and an uninstall could not remove them. pg_ctl only
  signals the postmaster named in that cluster's own pid file. **Ask first:** the template runs
  these hooks *before* its own "app is running" check, so in an interactive run (not `/S`, not `/P`
  passive, not `/UPDATE`) the hook first looks for a running `<main binary>.exe` of **this
  Windows user** (`tasklist /FI "USERNAME eq %USERNAME%" /FO CSV`: another account's tray app is
  not ours to quit); if found it shows "Storm Codex is running. Quit it first (tray icon, then Quit)…" and
  aborts **without stopping anything** (tray Quit stops the server, then Postgres, cleanly). An
  update started by the app (`/P /UPDATE`) skips that question: the app has already stopped its
  stack and is exiting (the template closes it if it is still there), so stopping Postgres is a
  no-op or finishes what the app started.
- **SmartScreen.** The installer is **not code-signed** (no certificate, a non-goal of the spec):
  Windows SmartScreen shows "Windows protected your PC" on first download; users click **More
  info → Run anyway**. The updater signature (minisign, below) is unrelated: it protects updates,
  not the first install.

### Reference data and legacy snapshots

The approved `docs/specs/2026-11-19-standalone-reference-download.md` supersedes the installer
snapshot requirement. From 0.1.2, the desktop release build neither downloads the reference
dataset nor trims an archive for the installer. Runtime sync is separate from this packaging
change and from the signed application updater. Per `docs/specs/2026-12-03-i18n-more-languages-design.md`
(D-L7), standalone downloads only `enus` plus the active UI locale (~3 MB per chosen locale; a language
switch reuses verified local artwork instead of re-downloading `dataset.tar.gz`), never unchosen locales.

- **CI pin.** `desktop/referential-pin.txt` is kept for `ci.yml` full-release adapter tests, not used
  by `release-desktop.yml`. To refresh the fixture pin, update the dataset URL and SHA-256 together.
- **Legacy and local tests.** Existing imported rows and images are not removed. A local
  `referential.tar.gz` file found in the resource directory can still be ingested at startup
  (see `04-serveur.md`). To build a local fixture, obtain `dataset.tar.gz` with its `.sha256` and
  run `storm-codex-server refdata trim --from <dataset.tar.gz> --out <res>/referential.tar.gz`.
- **Size baseline.** The old trimmed archive was **66,237,721 bytes** for dataset release
  `data-d6776d73…`. This is the archive size, not the installer savings. Compare the official
  0.1.2 NSIS installer with the 0.1.1 draft baseline below.

### Releasing the desktop app (`release-desktop.yml`)

**One-time setup (operator).**
1. Generate the updater key pair on a trusted machine: `cargo tauri signer generate -w
   ~/.tauri/storm-codex.key` (asks for a password). It writes the private key and
   `storm-codex.key.pub`. Keep the private key and its password offline as well: **losing either
   means installed apps can never be updated again**.
2. GitHub → repository → Settings → Secrets and variables → Actions: secrets
   `TAURI_SIGNING_PRIVATE_KEY` (the private key file's content) and
   `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Never committed, never in logs.
3. Replace `plugins.updater.pubkey` in `desktop/tauri.conf.json` with the **content** of
   `storm-codex.key.pub` (one base64 line), commit. Builds made before that never check for updates.

**Dry run** (no tag, nothing reaches users): Actions → `release-desktop` → Run workflow. Same build,
published as a **draft** release `desktop-v<version>` targeting the commit (drafts are never
"latest" and are invisible to installed apps). Download the installer from the draft, install it,
check, fill in the measurements below, then delete the draft. Do it before tagging that version
(a draft with the tag of an existing release cannot be created). Dry-run checklist: the workflow's
`cargo tauri build` compiled `windows/hooks.nsh` (proves `nsExec`, `${FileExists}`, `${Silent}`,
`$PassiveMode`/`$UpdateMode` and `${MAINBINARYNAME}` resolve); installing while the app runs shows
the "Quit it first" message and leaves it running; installing over an app killed from Task Manager
(its Postgres still running) stops that Postgres (`logs/postgres.log` shows a fast shutdown) and
replaces `postgres\`; the uninstaller shows the "Delete the application data" box unticked and
keeps `%LOCALAPPDATA%\com.matella.stormcodex` when left unticked; the payload includes Postgres,
web assets and minimaps but no `referential.tar.gz`; installer size and first start are measured.

**Auto-draft preview** (`auto-draft-desktop.yml`, on code pushes to `main` — skips doc/site-only pushes via
`paths-ignore`, and its `decide` job on `ubuntu-latest` skips `draft` when `HEAD` already carries a
`desktop-v*` release tag via `git tag --points-at HEAD 'desktop-v*'`, avoiding a redundant preview
build alongside `release-desktop.yml`): a fully automatic version
of the dry run above, so a near-next-version installer is one click away without a manual
`workflow_dispatch`. Still never reaches users: it always publishes to the **fixed tag**
`desktop-main-auto` (never `desktop-v*`), always as `--draft`, and before replacing that one
release it checks it's actually a draft (refuses to touch a non-draft at that tag) then
deletes+recreates it, so it never accumulates and never collides with a real tag. **Unsigned on
purpose** — it never receives `TAURI_SIGNING_PRIVATE_KEY`/`_PASSWORD` and forces
`bundle.createUpdaterArtifacts` off for that run, so the production signing key's exposure isn't
multiplied by every push to `main` (and because it holds no signing secret and never ships to users,
it safely uses `Swatinem/rust-cache` and a pinned `actions/cache` for Postgres binaries to stay fast). The previewed version is the
higher of the committed `desktop/tauri.conf.json` version or one patch above the latest
**published** `desktop-v*` release — applied only to that run's checkout
(`desktop/tauri.conf.json`'s `version`, and `desktop/Cargo.toml`'s `[package]` version scoped so a
dependency table entry is never touched), never committed or pushed back to `main`: this workflow
cannot create a push loop and cannot influence what a real release later tags. `desktop/Cargo.lock`
is not touched by a manual `cargo update` step — the later `cargo tauri build` (no `--locked`)
syncs its own path-dependency entry automatically, no registry/network access needed. It
duplicates `release-desktop.yml`'s pinned-tool and packaging steps rather than sharing a workflow,
so it can misbehave or be edited without any risk to the signed, user-facing pipeline or its
secrets. Cutting a real release (below) is unaffected and still requires a human pushing a
`desktop-vX.Y.Z` tag.

**Supply-chain rules of the release workflow** (4 jobs: `build-web`, `build-windows`, `build-macos`, `publish`; only `publish` holds `contents: write`, and only the native build jobs hold the signing keys):
- every action pinned to a full commit SHA with the version in a comment (`actions/checkout`
  v7.0.1, `actions/upload-artifact` v7.0.2, `actions/download-artifact` v8.0.2, all Node 24;
  `dtolnay/rust-toolchain` at the commit of its `stable` branch tip on 2026-11-15 — the
  compiler for the release and preview builds is pinned to `1.100.1` via `RUST_TOOLCHAIN`). Bumping an action = resolve the new tag's commit
  (`gh api repos/<owner>/<repo>/commits/<tag> --jq .sha`, which dereferences an annotated tag) and replace
  SHA and comment together (Dependabot does it for tagged actions);
- **no build cache** (no `rust-cache`): a restored `~/.cargo/bin` or `target/` could supply a
  `cargo-tauri` or a build output to the step that holds the key. Clean build, releases are rare.
- Trunk (`TRUNK_LINUX_SHA256` in `build-web` for `trunk-x86_64-unknown-linux-gnu.tar.gz`) and tauri-cli
  (`TAURI_CLI_WIN_SHA256` / `TAURI_CLI_MAC_SHA256` in `build-windows` / `build-macos`) are the projects'
  official prebuilt binaries, each checked against a SHA-256 **committed** in the workflow and verified
  against GitHub release asset digests, and `cargo tauri --version` must print the pinned version. Bump
  each version and its hashes together.
- `actions/checkout` with `persist-credentials: false` (the token is not left in `.git/config`;
  `gh` gets it through `GH_TOKEN`) and `fetch-depth: 0` on `build-web` (history and tags, for the release notes);
- event values (`github.ref_name`, `github.event_name`, `github.sha`, `github.repository`) reach the
  scripts through `env:`, never interpolated inside `run:` (a tag name can contain `$(…)`).
`ci.yml` (no signing key; only `publish` writes) is SHA-pinned too (2026-11-19, see "Action pins" in the CI
section) but keeps the default `persist-credentials` and its build caches. Every action of the workflows runs on
Node 24 or is composite (2026-11-18: GitHub deprecated Node 20 actions).

**Release notes** (`scripts/release-notes.py`, stdlib, tests `scripts/test_release_notes.py` in the `checks` job).
Before the build, the workflow lists the releases (`gh api --paginate .../releases`) and the script takes the
conventional-commit subjects (`git log --no-merges`) from the previous **published** desktop release (highest
`desktop-vX.Y.Z` below the version being built, drafts and prereleases ignored) to the built commit. Without one,
it starts at the first commit touching `desktop/`, capped at the last 50 commits. Kept: `feat`, `fix`, `perf`,
grouped (Features, Fixes, Performance), scope stripped, first letter capitalised, a trailing `(#N)` turned into a PR
link, duplicates dropped. Dropped: every other type (`chore`, `ci`, `docs`, `test`, `build`, `refactor`…), any
`(deps)` scope and non-conventional subjects (merge commits included, so commits of a PR merged with a merge commit
appear without their PR number). Outputs:
- the GitHub Release body: Markdown, at most 25 entries then "…and N more changes.", a compare link
  `<previous tag>...<commit>` (a fallback sentence without a previous release), under the installer (or dry-run)
  line; also printed in the job summary;
- latest.json `notes`: plain text, at most 8 entries and 600 characters (`New:`/`Fixed:`/`Faster:` headers,
  `- ` items, no links, `+ N more (see the release page).`); "Maintenance release (no user-facing changes)." when
  nothing is kept.
The shell forwards `notes` (`Update::body`) in `update_status`; the web update banner shows them behind a "What's new"
toggle as plain text (white-space: pre-line) next to a link to the release page (`08-frontend.md`). A missing
previous tag in the clone fails the run rather than producing wrong notes. Local preview:
`gh api --paginate repos/matella/storm-codex/releases --jq '.[] | {tag_name, draft, prerelease}' > /tmp/rel.jsonl`
then `python3 scripts/release-notes.py --repo matella/storm-codex --version X.Y.Z --releases /tmp/rel.jsonl`.

**Cutting a release.**
1. Keep `version` (`X.Y.Z`) in `desktop/tauri.conf.json`, `desktop/Cargo.toml` and the
   `storm-codex-desktop` entry in `desktop/Cargo.lock` in sync. Commit and push.
2. `git tag desktop-vX.Y.Z && git push origin desktop-vX.Y.Z` (the tag must equal the config
   version, else the workflow fails).
3. `build-web` (`ubuntu-latest`, clean uncached build) validates `version` / tag match and refuses a
   placeholder updater pubkey, generates release notes, installs pinned Rust `1.100.1`
   (`wasm32-unknown-unknown`) and SHA-256-verified Linux Trunk `0.22.2` (`TRUNK_LINUX_SHA256`), builds
   and precompresses the three `web-rs` bundles once, and uploads `web-dist` + `release-meta`.
4. Two native build jobs then run in parallel (`needs: [build-web]`), downloading `web-dist` into
   `web-rs/dist` instead of compiling WASM twice:
   - `build-windows` (`windows-latest`): refuses missing signing secret; fetches pinned Windows
     Postgres 17 (SHA-256 checked + VC++ runtime); installs pinned Rust `1.100.1` and tauri-cli
     `2.13.0` (`TAURI_CLI_WIN_SHA256`); builds `storm-codex-server` with static CRT; verifies PE
     imports; runs `cargo tauri build --config tauri.bundle.conf.json` (producing
     `StormCodex_X.Y.Z_x64-setup.exe` and its `.sig`); and uploads `windows-assets`.
   - `build-macos` (`macos-latest`): refuses missing signing secret; fetches pinned universal macOS
     Postgres 17 (`scripts/fetch-postgres-macos.sh`, SHA-256 + Mach-O checked); installs pinned Rust
     `1.100.1` (`aarch64-apple-darwin`, `x86_64-apple-darwin`) and tauri-cli `2.13.0`
     (`TAURI_CLI_MAC_SHA256`); compiles `storm-codex-server` for both targets
     (`MACOSX_DEPLOYMENT_TARGET=12.0`), merges them with `lipo`, ad-hoc signs the universal binary
     and verifies Mach-O imports (`scripts/check-macho-imports.sh`); runs
     `cargo tauri build --target universal-apple-darwin --config tauri.macos.bundle.conf.json`
     (ad-hoc signing with `APPLE_SIGNING_IDENTITY=-` unless optional Apple Developer ID secrets
     `APPLE_CERTIFICATE` / `APPLE_SIGNING_IDENTITY` / `APPLE_API_*` are configured); verifies the
     resulting `.app` is universal and validly signed; and uploads `macos-assets`
     (`StormCodex_X.Y.Z_universal.dmg`, `StormCodex_X.Y.Z_universal.app.tar.gz`, and `.sig`).
5. `publish` (`ubuntu-latest`, `needs: [build-web, build-windows, build-macos]`, the only job with `contents: write`)
   downloads `release-meta`, `windows-assets`, and `macos-assets`, assembles one unified `latest.json`
   covering `windows-x86_64`, `darwin-aarch64`, and `darwin-x86_64` (both macOS targets point to the
   same signed universal `.app.tar.gz`), and publishes `desktop-vX.Y.Z` with `gh release create --latest`
   (or `--draft` on `workflow_dispatch`) and all six assets (`StormCodex_X.Y.Z_x64-setup.exe` + `.sig`,
   `StormCodex_X.Y.Z_universal.dmg`, `StormCodex_X.Y.Z_universal.app.tar.gz` + `.sig`, and `latest.json`).
   Installed apps read `releases/latest/download/latest.json`, so the desktop release must stay the
   repository's **latest** release.
6. Each build job's summary prints its installer/DMG size.

**Measurements** (no cap, per the spec):

| Measure | Value | Date / build |
|---|---|---|
| Installer size (`StormCodex_0.1.1_x64-setup.exe`) | **110,766,415 bytes** (GitHub draft asset metadata) | 2026-11-19, `desktop-v0.1.1` draft |
| 0.1.2 installer size and difference vs. 0.1.1 | pending official NSIS build | — |
| First reference sync transfer | pending installed-build measurement with runtime sync | — |
| First start, install → app window (clean profile, empty data) | not measured yet (installed build) | — |
| First start, empty data root → first page served (dev run: **debug** shell, release server, initdb + migrations + a tiny test snapshot) | 7.7 s and 8.8 s (2 runs) | 2026-11-14, `feat/standalone-installer` |
| Restart with existing data → first page served (same dev run) | 3.5 s and 3.6 s (2 runs; one after a hard kill) | 2026-11-14 |
| First start → import `ready`, operator's replays (3,427 files, 3.1 GB, 2024-08 → 2026-11) | ≈ 2.7 min of import time (63 s + 100 s, interrupted once by a hard kill) | 2026-11-14 |

Method and the other figures (parse, API p95): [`docs/standalone-acceptance.md`](../standalone-acceptance.md).

**Not verified for 0.1.2:** the Windows release workflow, NSIS payload and installed behavior
(including hooks, keep/delete prompt, and upgrade from 0.1.1).

## External dependencies (all best-effort)

| Service | Where | If missing |
|---|---|---|
| HotsPatchNotes | box :5001 (`host.docker.internal`) | no dim_* / image refresh (already replicated data kept) |

## Known risks & debt (audit 2026-08-03 — to redo periodically)

Accepted as is (context: self-hosted, LAN/Tailscale, one operator):
- **Empty `ADMIN_TOKEN` = open mode** — intended locally; set it if exposed (reverse proxy).
- **Init panics** in storm-stats (`constants.rs`, regexes in `src/process/`) — on data
  **embedded** at compile time: a failure = invalid build, a crash at startup is acceptable.
- Admin auth: factored into `auth.rs` (digest comparison, no early exit);
  cast/draft writes are guarded when `ADMIN_TOKEN` is set (2026-11-07).

Dependencies (operator decision of 2026-11-07: "fix all of it"):
- `cargo audit` runs in CI (`audit` job).

## Runbooks (detailed operator procedures)

`docs/runbooks/`: switchover/decommissioning of the Node overlay · reverse proxy + ntfy · crates.io
publication (`2026-06-13-publication-crates.md`).
