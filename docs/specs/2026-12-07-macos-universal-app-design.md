# Universal macOS desktop app — design

Status: **approved by the operator, 2026-12-07** (target release: **`0.3.0`**). Date: 2026-12-07.

Extends `docs/specs/2026-11-12-standalone-installer-design.md` (which scoped v1 to Windows x64) to ship a native **Universal macOS** desktop app supporting both **Apple Silicon (`arm64`)** and **Intel (`x86_64`)** Macs from the same repository, release tag (`desktop-vX.Y.Z`), and updater pipeline.

---

## 1. Intent

Give macOS Heroes of the Storm players the same zero-configuration standalone experience Windows users already have: one `.dmg` download, drag `Storm Codex.app` to `Applications`, launch, and everything runs locally (Rust SPA, `storm-codex-server`, bundled Postgres 17, and automatic replay watcher) with no account, no terminal, and no manual Postgres setup.

---

## 2. Goals

1. **Single Universal macOS installer**: one `StormCodex_X.Y.Z_universal.dmg` that runs natively on both Apple Silicon (`arm64`) and Intel (`x86_64`) Macs (no Rosetta 2 required).
2. **Automatic macOS replay detection**: automatically finds local HotS replay folders under `~/Library/Application Support/Blizzard/Heroes of the Storm/Accounts/<id>/<toon>/Replays/Multiplayer` (while keeping manual extra folders supported).
3. **Native macOS shell ergonomics**: tray/menu-bar icon, Dock icon click reopens hidden window (`RunEvent::Reopen`), closing the window hides to menu bar so OBS sources stay alive, and `Cmd+Q` / Quit cleanly stops `storm-codex-server` and Postgres before exiting.
4. **Same release & download experience**: built automatically alongside Windows in `release-desktop.yml` on `desktop-vX.Y.Z` tags, listed on the GitHub Pages download site (`https://matella.github.io/storm-codex/`), and wired into Tauri's signed `latest.json` updater manifest.
5. **Zero-cost default signing path, clean upgrade path**: works today **without** an Apple Developer ID ($99/yr), matching Windows's unsigned SmartScreen model, while supporting full Apple Developer ID signing and notarization automatically whenever secrets are added later.
6. **Same security & offline invariants**: loopback-only `127.0.0.1`, allow-listed child environment, no telemetry, user data stored outside the `.app` bundle (`~/Library/Application Support/com.matella.stormcodex`), never deleted on app replacement or update.

---

## 3. Non-goals

- No Linux `.AppImage`/`.deb` desktop package in this spec (Linux users continue to self-host via Docker/source).
- No Mac App Store sandbox build (App Store sandboxing forbids spawning bundled Postgres and reading arbitrary user replay folders).
- No move to SQLite (tracked separately in `#31`; both desktop platforms share the same Postgres 17 schema and queries).
- No mandatory Apple Developer ID purchase before v1 ships (see D4 below).
- No separate release tag scheme for macOS: one `desktop-vX.Y.Z` tag builds and publishes both Windows and macOS together.

---

## 4. Verified technical facts (checked 2026-12-07)

- **`desktop/` already builds and tests cleanly on macOS**: `cargo clippy --manifest-path desktop/Cargo.toml --all-targets -- -D warnings` passes with zero warnings, and `cargo test --manifest-path desktop/Cargo.toml` passes **76/76** tests natively on macOS.
- **`crates/storm-codex-supervisor` already supports Unix**: `libc` dependency, extensionless `pg_ctl`/`initdb`/`postgres`/`psql`/`pg_dump`/`pg_restore`, and `toolpath.rs` no-op pass-through are already implemented under `#[cfg(unix)]`.
- **EnterpriseDB's official macOS Postgres 17.12-2 zip is ALREADY Universal Fat (`x86_64` + `arm64`) and relocatable**:
  - Verified directly via Mach-O header and `otool -L` / `otool -l` inspection of `https://get.enterprisedb.com/postgresql/postgresql-17.12-2-osx-binaries.zip` (448,842,681 bytes, same `17.12-2` patch level as Windows):
    - `pgsql/bin/postgres`: Universal Fat (`x86_64`, `arm64`)
    - `pgsql/bin/pg_ctl`: Universal Fat (`x86_64`, `arm64`)
    - `pgsql/lib/libpq.5.dylib`: Universal Fat (`x86_64`, `arm64`)
    - Shared library linkage uses `@rpath/*.dylib` with `LC_RPATH = @loader_path/../lib` — no `install_name_tool` rewriting or `DYLD_LIBRARY_PATH` workarounds are required.
- **Minimum macOS version**: macOS 12 Monterey or newer (`x86_64` and `arm64`), matching EDB Postgres 17 and Tauri v2's `WKWebView` / `SMAppService` support.

---

## 5. Design decisions (D-M1 to D-M8)

### D-M1 — Single Universal `.dmg` (`StormCodex_X.Y.Z_universal.dmg`)
Ship one universal `.dmg` rather than separate `aarch64` and `x64` disk images:
- Tauri shell: `cargo tauri build --target universal-apple-darwin --config tauri.macos.bundle.conf.json`.
- `storm-codex-server`: compiled for both `aarch64-apple-darwin` and `x86_64-apple-darwin`, merged into a single fat binary via `lipo -create`, placed in bundle resources as `storm-codex-server`.
- Bundled Postgres 17: extracted from pinned `desktop/postgres-macos-pin.txt` (`postgresql-17.12-2-osx-binaries.zip`, SHA-256 verified) keeping only `bin/`, `lib/`, `share/`, and `server_license.txt`.
- Verification gate (`scripts/check-macho-imports.sh`, mirroring Windows `scripts/check-pe-imports.ps1`): checks that `storm-codex-server` and every Mach-O executable/dylib under `postgres/bin` and `postgres/lib` contains **both** `x86_64` and `arm64` slices (`lipo -archs`) and references only system libraries (`/usr/lib/`, `/System/Library/`) or `@rpath` / `@loader_path` libraries present in `postgres/lib` (zero `/opt/homebrew` or `/usr/local` leaks).

### D-M2 — macOS HotS replay folder detection & server environment
- `crates/storm-codex-watcher/src/detector.rs`:
  - Keep Windows detection (`dirs::document_dir()/Heroes of the Storm/Accounts`).
  - On `#[cfg(target_os = "macos")]`, scan `dirs::data_dir()/Blizzard/Heroes of the Storm/Accounts` (`~/Library/Application Support/Blizzard/Heroes of the Storm/Accounts`) **and** fall back to `dirs::document_dir()/Heroes of the Storm/Accounts` (in case a user copied or synced replays there), deduplicating results.
  - Keep `detect_replay_dirs_in` pure and unit-tested for both layouts.
- `desktop/src/supervise.rs`:
  - Extend `SERVER_ENV_PASSTHROUGH` on `#[cfg(unix)]` to include `HOME` and `TMPDIR` (alongside `PATH` and `RUST_LOG`), so `dirs::data_dir()`, `dirs::document_dir()`, and `std::env::temp_dir()` work inside the clean-environment child server without leaking secrets.

### D-M3 — macOS shell lifecycle, Dock reopen, `Cmd+Q`, and bundle icon
- `desktop/src/main.rs`:
  - Handle `#[cfg(target_os = "macos")] RunEvent::Reopen { has_visible_windows: false, .. } => show_window(handle)` so clicking the Dock icon restores a hidden window.
  - Fix `RunEvent::ExitRequested` on macOS: closing the window is already intercepted by `WindowEvent::CloseRequested` (`api.prevent_close(); window.hide()`), so `RunEvent::ExitRequested` on macOS only fires on explicit quit (`Cmd+Q`, Dock Quit, menu Quit, or logout). On macOS, let `ExitRequested` proceed to `stop_stack(&shell, "exit requested", StopBudget::Full)` instead of calling `api.prevent_exit()`.
  - Add a standard minimal macOS application menu (`Storm Codex` → Quit `Cmd+Q`, Edit → Cut/Copy/Paste/Select All so standard clipboard shortcuts work in `WKWebView` inputs!).
- `desktop/icons/icon.icns`:
  - Generate `desktop/icons/icon.icns` from the existing `desktop/icons/icon.png` (using `iconutil` / `sips` on macOS) and add `"icons/icon.icns"` to `desktop/tauri.conf.json`'s `bundle.icon` array.
- `desktop/tauri.macos.bundle.conf.json`:
  - Separate from Windows `desktop/tauri.bundle.conf.json` so Windows builds never look for extensionless `storm-codex-server` and macOS builds never look for `.exe`.
  - Sets `bundle.targets: ["dmg", "app"]`, `bundle.macOS.minimumSystemVersion: "12.0"`, and maps `../target/universal/storm-codex-server`, `../target/postgres-macos/`, `../web-rs/dist/`, and `../assets/minimaps/`.
- Data folder on macOS: `app.path().app_local_data_dir()` resolves to `~/Library/Application Support/com.matella.stormcodex` (standard macOS location, outside `/Applications/Storm Codex.app`, preserved across updates and app drags).

### D-M4 — Signing, Gatekeeper & Notarization (zero-cost default, secret-gated upgrade)
- **Default mode (no Apple Developer ID secrets set)**:
  - The app bundle and embedded binaries (`storm-codex-server`, `postgres/bin/*`, `postgres/lib/*.dylib`) are **ad-hoc signed** (`codesign --force --sign -`) so Apple Silicon (which requires valid Mach-O code signatures on `arm64`, even ad-hoc) executes every binary cleanly.
  - macOS Gatekeeper will warn on first launch because the `.dmg` is not notarized. The download page (`site/index.html`) shows a clear, honest one-time note next to the macOS download button (just as Windows documents SmartScreen): right-click → Open / **System Settings → Privacy & Security → Open Anyway** (or `xattr -dr com.apple.quarantine "/Applications/Storm Codex.app"`).
- **Signed + Notarized mode (automatic when secrets exist)**:
  - If `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, and App Store Connect API secrets (`APPLE_API_ISSUER`, `APPLE_API_KEY`, `APPLE_API_KEY_PATH`) are configured in GitHub Actions, `cargo tauri build` signs and notarizes the `.app` and `.dmg` natively with zero workflow edits.

### D-M5 — Updater (`latest.json`) & macOS auto-update behavior
- Reuse the existing Tauri minisign key (`TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`) so Tauri produces `StormCodex_X.Y.Z_universal.app.tar.gz` and `.app.tar.gz.sig`.
- The unified `latest.json` published on `desktop-vX.Y.Z` carries all three platform entries:
  - `windows-x86_64` → `StormCodex_X.Y.Z_x64-setup.exe` + `.sig`
  - `darwin-aarch64` → `StormCodex_X.Y.Z_universal.app.tar.gz` + `.sig`
  - `darwin-x86_64` → `StormCodex_X.Y.Z_universal.app.tar.gz` + `.sig`
- Note: on unsigned macOS installs, Tauri's minisign verification works identically to Windows, though replacing an unsigned `.app` in `/Applications` requires write access to `/Applications` (which standard admin macOS users have) and may re-prompt macOS privacy permissions once per update until Developer ID signing is enabled. This limitation is documented in `docs/spec/09-operations.md`.

### D-M6 — Release & CI pipelines (`ci.yml`, `release-desktop.yml`, `auto-draft-desktop.yml`)
- **`ci.yml`**: add a `desktop-macos` job (`runs-on: macos-latest`) that caches the pinned macOS Postgres 17.12-2 binaries (`scripts/fetch-postgres-macos.sh` + `scripts/check-macho-imports.sh`), runs `cargo fmt --manifest-path desktop/Cargo.toml --check`, `cargo clippy --manifest-path desktop/Cargo.toml --all-targets -- -D warnings`, and runs the real-Postgres tests for `desktop` and `storm-codex-supervisor` (`--include-ignored --test-threads=1`) against the bundled macOS Postgres binaries!
- **`release-desktop.yml`** (refactored cleanly into 3 jobs with the same supply-chain rules — SHA-pinned actions, no build cache, SHA-256 verified pinned tools):
  1. `build-windows` (`windows-latest`): existing signed NSIS build → uploads artifact `windows-assets`.
  2. `build-macos` (`macos-latest`): builds `web-rs` bundles + precompression, compiles `storm-codex-server` for `aarch64-apple-darwin` & `x86_64-apple-darwin` + `lipo`, fetches & verifies universal Postgres 17.12-2, runs `cargo tauri build --target universal-apple-darwin`, uploads artifact `macos-assets` (`StormCodex_X.Y.Z_universal.dmg`, `StormCodex_X.Y.Z_universal.app.tar.gz`, `.sig`).
  3. `publish` (`ubuntu-latest`, `needs: [build-windows, build-macos]`, only job holding `contents: write`): merges Windows + macOS into one `latest.json` and publishes the single `desktop-vX.Y.Z` GitHub Release (or draft on `workflow_dispatch`).
- **`auto-draft-desktop.yml`**: keep Windows-only initially (or add macOS once `release-desktop.yml` has proven stable) to keep per-push Actions minutes low.

### D-M7 — GitHub Pages download site (`site/index.html`, `scripts/build-pages.py`)
- Update `scripts/build-pages.py` to:
  - Detect both `StormCodex_X.Y.Z_x64-setup.exe` (required) and `StormCodex_X.Y.Z_universal.dmg` (optional on older releases like `0.2.0`, required once macOS assets are present in `latest.json`).
  - Validate the minisign signature for **every** platform entry present in `latest.json` (`windows-x86_64`, `darwin-aarch64`, `darwin-x86_64`) against its matching `.sig` release asset.
  - Render both **Download for Windows (x64)** and **Download for macOS (Universal)** buttons in `site/index.html`, updating the kicker (`Heroes of the Storm · Windows & macOS`), requirements note (including the one-line Gatekeeper note for unsigned builds), and moving `#other-platforms` to *"Using Linux or self-hosting?"*.

### D-M8 — Existing Windows contract stays untouched
- Windows asset names (`StormCodex_X.Y.Z_x64-setup.exe`), NSIS hooks, `desktop/postgres-pin.txt`, `desktop/tauri.bundle.conf.json`, and existing Windows `latest.json` fields (`windows-x86_64`) do not change. Installed Windows `0.2.0` apps update seamlessly to `0.3.0` (or `0.2.1`).

---

## 6. Acceptance criteria

1. **Local macOS smoke test** (on an Apple Silicon or Intel Mac): launching the built `Storm Codex.app` from `/Applications` initializes Postgres 17 in `~/Library/Application Support/com.matella.stormcodex/pg`, starts `storm-codex-server`, detects macOS HotS replay folders, serves the UI and OBS URLs on `127.0.0.1:<port>`, hides to the menu bar on window close, reopens on Dock icon click, and stops both `storm-codex-server` and Postgres cleanly on `Cmd+Q` (zero lingering `postgres` or `storm-codex-server` processes).
2. **Architecture & linkage verification**: `scripts/check-macho-imports.sh` passes on `storm-codex-server` and every binary/dylib under `postgres/bin` and `postgres/lib` (all universal `x86_64` + `arm64`, zero external Homebrew/local dylib references).
3. **Backup portability**: a `.stormcodex` backup exported on Windows imports cleanly on macOS and vice versa.
4. **CI green on both platforms**: `ci/desktop` (Windows) and `ci/desktop-macos` (macOS) both pass clippy + real-Postgres integration tests; `scripts/test_build_pages.py` covers both Windows-only (legacy `0.2.0`) and dual-platform (`Windows + macOS`) releases.
5. **Dry-run release verification**: manual `workflow_dispatch` on `release-desktop.yml` produces a valid draft release with Windows `.exe`/`.sig`, macOS `.dmg`/`.app.tar.gz`/`.sig`, and a merged `latest.json` validated by `scripts/build-pages.py`.

---

## 7. Implementation breakdown (3 PRs after approval)

1. **PR 1 — macOS runtime & CI foundation**: `detector.rs` macOS path, `supervise.rs` Unix env passthrough (`HOME`, `TMPDIR`), `main.rs` Dock reopen + `Cmd+Q` + Edit menu, `desktop/icons/icon.icns`, `desktop/postgres-macos-pin.txt`, `scripts/fetch-postgres-macos.sh`, `scripts/check-macho-imports.sh`, `desktop/tauri.macos.bundle.conf.json`, `ci.yml` `desktop-macos` job, plus `docs/spec/` updates.
2. **PR 2 — Unified Windows + macOS release pipeline & Pages site**: refactor `release-desktop.yml` into `build-windows` + `build-macos` + `publish` with merged `latest.json`, update `scripts/build-pages.py`, `scripts/test_build_pages.py`, `site/index.html`, and `docs/spec/09-operations.md`.
3. **PR 3 — Dry-run validation, measurements & release**: run `release-desktop` dry run (`workflow_dispatch`), test the `.dmg` locally on macOS, record bundle/DMG size and startup measurements in `docs/spec/09-operations.md`, then cut the next release tag when ready.

---

## 8. Operator sign-off (2026-12-07)

1. **D-M1–D-M8**: Approved as written (single Universal `.dmg`, ad-hoc signed by default with optional Apple Developer ID secrets later, macOS 12+ minimum, 3-PR rollout).
2. **Target release version**: **`0.3.0`**.
