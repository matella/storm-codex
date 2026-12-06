# i18n plan 3 — Game vocabulary Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Hero, talent and battleground names show in the active UI language, from the reference dataset, while every
key (hero parser name, talent `tree_id`, English map name) stays English.

**Architecture:** The `refdata` adapter reads `locales/<code>.json` for each wanted dataset locale next to the mandatory
`enus`. Translated names are stored as extra rows (`locale` column) in `dim_heroes` and `dim_talents` and in a new
`dim_maps` table. Every existing reader filters `locale = 'enus'`. `/api/dim/{heroes,talents,maps}?lang=<ui code>` adds a
`displayName` that falls back to `enus`. The SPA, `sources` and `overlay` pass `?lang=` and show the labels. The box
ingests all twelve locales. Standalone ingests `enus` plus the locale the SPA reports.

**Tech Stack:** Rust (axum, sqlx/Postgres, serde_json), Leptos 0.8 CSR wasm (`web-rs/`), Python lint unchanged.

**Spec:** `docs/specs/2026-12-01-i18n-and-first-run-design.md` D4 and acceptance criterion 5, as amended by
`docs/specs/2026-12-03-i18n-more-languages-design.md` D-L7. Task 1 adds a dated correction to D4 (below).

## Global Constraints

- Keys never change: `match_players.hero` = `dim_heroes.id`/`name` (enus row), `/hero/{hero}`, talent `tree_id`, the
  English map name in `matches.map`, cast pools, the draft `map` and `/api/cast/pool/map`. Image slugs stay derived
  from English names.
- "A missing translation falls back to `enus`, never to another locale." This applies to absent rows and to empty text.
- `locales/enus.json` stays mandatory. Any other locale is optional: a wanted locale missing from the manifest is
  skipped with a `tracing::warn!`, never an error.
- UI code → dataset code (the only mapping; it lives in server code, `refdata::locale`):
  en→enus, fr→frfr, de→dede, es→eses, es-MX→esmx, it→itit, pl→plpl, pt-BR→ptbr, ru→ruru, ko→kokr, zh-Hans→zhcn,
  zh-Hant→zhtw.
- Already-applied migrations are never edited. The new migration is `0026_refdata_locales.sql`.
- Rule no. 0: the `docs/spec/` section of every changed contract is updated in the same commit
  (04-serveur, 05-api, 06-modele-donnees, 08-frontend, 09-operations).
- English for code comments, logs and commit messages; conventional commits ending with
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. No `unwrap()` outside tests. Typed errors.
- Size caps: app ≤ 1,250,000 bytes Brotli (1,152,562 at #125), `sources` / `overlay` ≤ 300,000 gzip
  (263,771 / 218,455).
- New UI strings go through `t()`. Add each key to `en.json` and `fr.json`, and translate it in the ten best-effort catalogs.
- Context7 is not connected in this session. Follow patterns already in the codebase for axum, sqlx and Leptos.
  Do not pick up a library API that the code does not already use.
- Database tests need `DATABASE_URL`. No Postgres is available locally (Docker daemon down), so they run in CI only.
  Every implementer says which DB tests they could not run.

## Review Focus

1. **Double counting after the migration**: once a second locale is ingested, `players/search.rs` role counts,
   `/api/hero-changes/heroes` counts, `/api/dim/heroes` keys and `project.rs` talent lookups must be identical to an
   enus-only ingest. Task 3 pins this with a two-locale ingest test.
2. **Upgrade at an unchanged dataset version**: a box or standalone install already on the current `datasetVersion`
   must ingest the new locales after the upgrade, without waiting for a new release. Tasks 3 and 5 pin it.
3. **Reference data disabled or absent** (standalone with sync off, or a first run before sync): the cast rail
   still offers the 14 maps with English labels, and every hero name still shows. Tasks 6 and 7 pin it.
4. **A translation with an empty `text` or a missing entry** shows the English name, never a blank or another
   locale. Tasks 2 and 4 pin it.
5. **A key is used as a label or a label as a key**: a translated name must never reach a URL, a filter value, a
   cast pool or the draft `map`. Tasks 6 and 7 pin it with tests on the stored/sent value.

---

### Task 1: Spec correction for D4

**Files:**
- Modify: `docs/specs/2026-12-01-i18n-and-first-run-design.md` (append a `### Correction, 2026-12-03 (plan 3)`
  subsection right after D4's bullet list)

Content (four bullets, wording yours, facts these):
- **Patches stay English.** The dataset publishes patch `contents` only under `enus`, and `Patch.name` is not
  localized (release `data-d6776d73…`: 234 patches with content, all `enus` only). `dim_patches` and
  `patch_hero_sections` therefore get no `locale` column. The adapter adds one only when the dataset ships other
  locales. Patch-type labels ("Hotfix Patch"…) are UI vocabulary and belong to plan 4.
- **The installer line is superseded.** Since 0.1.2 the installer bundles no dataset, and standalone downloads at
  runtime (`docs/specs/2026-11-19-standalone-reference-download.md`). D-L7 governs: standalone syncs `enus` plus the
  active UI locale.
- **`MAPS` stays as a key list**, renamed `CAST_MAPS`. Only its labels come from refdata. Reference data is optional
  on standalone, and deleting the list would empty the cast rail whenever sync is off.
- **A standalone locale switch runs a normal sync round.** It re-reads `game.json` and `patches.json`, about 26 MB,
  rather than adding a second, locale-only write path. Images are not fetched again. This happens once per language
  switch.

- [ ] **Step 1: Write the subsection.**
- [ ] **Step 2: Commit** — `docs(spec): plan-3 corrections to i18n D4`

### Task 2: Locale-parameterised dataset and label rows (pure)

**Files:**
- Create: `crates/storm-codex-server/src/refdata/locale.rs`
- Modify: `crates/storm-codex-server/src/refdata/mod.rs` (`Manifest`, `parse_manifest`, `Dataset`, `DATA_FILES`,
  `build`, `Rows`), `crates/storm-codex-server/src/refdata/load.rs` (`asset_name`, `prepare`, `is_data_file`,
  `dataset_from`), `crates/storm-codex-server/src/refdata/standalone.rs` (call sites only)
- Create: `crates/storm-codex-server/tests/fixtures/refdata/dataset/locales/frfr.json` (a cut, see Step 1)
- Modify: `crates/storm-codex-server/tests/fixtures/refdata/dataset/manifest.json` (`locales`, `files`,
  `missingTranslations`)
- Test: `crates/storm-codex-server/src/refdata/tests.rs`

**Interfaces:**
- Produces, in `refdata::locale`:
  - `pub const LOCALES: [(&str, &str); 12]`: (UI code, dataset code) in picker order (en first).
  - `pub fn dataset_code(ui: &str) -> Option<&'static str>` (exact match on the UI code).
  - `pub const ENUS: &str = "enus";`
  - `pub fn locale_path(code: &str) -> String` → `locales/<code>.json`.
- Produces, in `refdata` (mod.rs):
  - `Manifest { dataset_version, files, locales: Vec<String>, missing: BTreeMap<String, u64> }`, where `locales` =
    manifest `locales` (default `["enus"]` when absent) and `missing` = `missingTranslations` (default empty).
  - `Dataset { manifest, game, enus, others: BTreeMap<String, J>, patches, assets }`.
  - `Dataset::from_files(manifest, wanted: &[&str], get)`: reads the four base files as today, then each `wanted`
    code other than `enus` that the manifest lists at `locale_path(code)`. Unlisted wanted codes are skipped
    (not an error). Each read file is hash-checked as today.
  - `DATA_FILES` keeps the four base files. `asset_name("locales/<x>.json")` = `<x>.json` for every locale.
  - `pub struct HeroLabel { pub locale: String, pub id: String, pub name: String }`,
    `pub struct TalentLabel { pub locale: String, pub hero_id: String, pub tier: i32, pub tree_id: String, pub name: String }`,
    `pub struct MapRow { pub id: String /* English name */, pub slug: String, pub data: J /* {key, mapId} */ }`,
    `pub struct MapLabel { pub locale: String, pub id: String /* English name */, pub name: String }`.
  - `Rows` gains `hero_labels: Vec<HeroLabel>`, `talent_labels: Vec<TalentLabel>`, `maps: Vec<MapRow>`,
    `map_labels: Vec<MapLabel>`, `locales: Vec<String>` (enus + ingested others, sorted) and
    `missing: BTreeMap<String, u64>` (manifest counts restricted to `locales`).
  - Labels exist only for non-enus locales and only where `loc_text` returns `Some` (read-time fallback does the
    rest). Hero label lookup uses the same dataset hero key as the enus row (`data.key`). Talent labels use the same
    `linkId` lookup as the enus name. Map rows cover **every** battleground with an English name (35 in the real
    release), keyed by that name. `data.key` is the dataset id.
  - Talent rows' `data` gains `linkId` (the dataset talent link id), so labels can be traced back.
- `load::prepare(src, last, wanted: &[&str])`. The skip rule stays with the caller (Task 3).
- Legacy bundles (`stage_bundle`, `trim`) stay enus-only. `is_data_file` additionally accepts any `locales/*.json`,
  so a bundle that carries one still loads. `trim` still writes only enus (the `trim_keeps_only…` count is unchanged).

- [ ] **Step 1: Build the fixture.** Download `frfr.json` from the release the fixture was cut from
  (`data-c8d8ff8f…`). If that release is gone, use the pinned `data-d6776d73…` (`desktop/referential-pin.txt`).
  Download into a fresh scratch directory and process with `python3 -I`. Keep only the fixture's 9 heroes, their
  talents and the 3 battlegrounds, with the same top-level keys as the fixture's `enus.json` (`missing: []`).
  **Blank one hero's `name.text`** (make it `""`) and **delete one talent entry**, to exercise the fallback. Add the
  file and its SHA-256 to the fixture manifest. Set `"locales": ["enus","frfr"]` and
  `"missingTranslations": {"enus":0,"frfr":0}`.
- [ ] **Step 2: Write failing tests** in `refdata/tests.rs`:
  - `locale_table_maps_every_ui_code`: `dataset_code("zh-Hant") == Some("zhtw")`, `dataset_code("es-MX") == Some("esmx")`,
    `dataset_code("en") == Some("enus")`, `dataset_code("EN") == None`, `LOCALES.len() == 12`, first is `("en","enus")`.
  - `manifest_reads_locales_and_missing_counts`: fixture manifest gives `locales == ["enus","frfr"]`, `missing["frfr"] == 0`.
    A manifest without `locales` gives `["enus"]`.
  - `build_emits_french_labels_with_gaps`: build with `wanted = ["frfr"]` gives a `HeroLabel` for 8 of 9 heroes
    (the blanked one is absent). `TalentLabel`s number the fixture talent count minus one. `MapLabel`s give 3,
    one being `alterac_pass` → `"La passe d’Alterac"` if the cut kept it. `rows.locales == ["enus","frfr"]`.
  - `build_without_wanted_locales_matches_today`: `wanted = []` gives the same heroes, talents, patches and
    sections as before, and empty label vecs.
  - `unlisted_wanted_locale_is_skipped`: `wanted = ["dede"]` on the fixture succeeds with `rows.locales == ["enus"]`.
  - `map_rows_cover_every_battleground`: 3 `MapRow`s in the fixture, `id` = English name, `slug` = today's
    `map_slug` result.
- [ ] **Step 3: Run** `cargo test -p storm-codex-server refdata::tests` → the new tests fail (compile errors count).
- [ ] **Step 4: Implement** `locale.rs` and the mod.rs/load.rs changes. Update callers (`refresh`, standalone
  `round_with`, `stage_bundle`, `trim`) to pass `wanted` (box `refresh`: all twelve dataset codes for now;
  standalone: `[]` until Task 5). Existing tests take `wanted = []` unless they test locales.
- [ ] **Step 5: Run** `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`. New tests
  pass. DB tests are reported as not run if `DATABASE_URL` is unset.
- [ ] **Step 6: Commit** with `docs/spec/04-serveur.md` (adapter section: locale files, `enus` mandatory, wanted
  locales, fallback) — `feat(refdata): read dataset locale files and build label rows`

### Task 3: Migration 0026, writer, readers and the box skip rule

**Files:**
- Create: `crates/storm-codex-server/migrations/0026_refdata_locales.sql`
- Modify: `crates/storm-codex-server/src/refdata/load.rs` (`write_rows`, `refresh`), `src/read.rs`, `src/project.rs`,
  `src/players/search.rs`, `src/scouting/api.rs`, `src/main.rs` (the `dim_heroes` emptiness check), plus any other
  reader `grep -rn "dim_heroes\|dim_talents" crates/storm-codex-server/src` finds
- Modify: `.github/workflows/ci.yml` (the "reference dataset (pinned release)" loop gains `frfr.json`)
- Test: `crates/storm-codex-server/src/refdata/tests.rs`

**Interfaces:**
- Migration 0026 (comments in English):
  - `dim_heroes`: `ADD COLUMN locale TEXT NOT NULL DEFAULT 'enus'`, primary key becomes `(id, locale)`.
  - `dim_talents`: `ADD COLUMN locale TEXT NOT NULL DEFAULT 'enus'`, primary key becomes `(locale, hero_id, tier, name)`.
    The `tree_id` index becomes `(tree_id, locale)`.
  - `CREATE TABLE dim_maps (id TEXT NOT NULL, locale TEXT NOT NULL, name TEXT NOT NULL, slug TEXT, data JSONB NOT NULL DEFAULT '{}', PRIMARY KEY (id, locale))`.
    `id` = English name. The `enus` row has `name = id`, `slug` and `data`. Label rows have `slug` NULL and `data` `{}`.
- `write_rows` writes enus rows as today (plus `locale = 'enus'`), then the label rows (`dim_heroes`: `role`,
  `universe` NULL, `data '{}'`; `dim_talents`: `tree_id` and `data '{}'`), then `dim_maps`, all inside the same transaction.
  It also upserts `app_settings` `refdata_locales` (JSON array, `rows.locales`) and `refdata_missing` (JSON object,
  `rows.missing`).
- **Every reader of `dim_heroes`/`dim_talents` adds `locale = 'enus'`** (in `WHERE` or the `JOIN` condition). The
  explorer list: `read.rs` dim_heroes, dim_talents; `project.rs` `reference_lut` and `talent_lookup`;
  `players/search.rs` role join; `scouting/api.rs` role read and `repair_reference_heroes`; `main.rs` emptiness
  check; `project::repair_reference_heroes`.
- Box skip rule: `prepare` returns `None` only when the version equals `last` **and** the stored `refdata_locales`
  equals the locales the round would ingest (`enus` + wanted ∩ manifest). Expose as
  `pub fn unchanged(manifest: &Manifest, last: Option<&str>, stored: &[String], wanted: &[&str]) -> bool`.

- [ ] **Step 1: Write failing tests** (DB tests, `DATABASE_URL`):
  - `two_locale_ingest_keeps_every_count`: ingest the fixture with `wanted = []`, record `/api/dim/heroes` key
    count, `/api/dim/talents` key count, `/api/hero-changes/heroes` counts and the `players/search` role counts
    (seed one match as the existing tests do, or call the query helper directly). Re-ingest with `["frfr"]`. All
    four are identical. `SELECT count(*) FROM dim_heroes WHERE locale='frfr'` = 8. `dim_maps` has 3 enus and 3 frfr rows.
  - `unchanged_requires_same_locales`: `unchanged(m, Some(v), &["enus"], &["frfr"])` is false when the manifest
    lists frfr. It is true with `stored = ["enus","frfr"]`, and true when wanted is not in the manifest and
    `stored = ["enus"]`.
  - `refresh_at_same_version_picks_up_new_locale`: seed via `refresh` with `wanted = []`, then `refresh` with
    `["frfr"]` at the same `datasetVersion`. The second round downloads the data files (`DirSource` records) and
    stores frfr labels.
  - Extend `endpoints_keep_their_shape_and_old_ids_resolve` only if its snapshot changes (it should not here).
- [ ] **Step 2: Run** them → fail.
- [ ] **Step 3: Implement** the migration, the writer, the reader filters and `unchanged`. The box passes all twelve
  dataset codes as `wanted`. Add `frfr.json` to the CI download loop, and assert in `full_release_counts` that
  frfr labels exist for at least 90 of 91 heroes.
- [ ] **Step 4: Run** clippy and tests (DB tests in CI; say so).
- [ ] **Step 5: Commit** with `docs/spec/06-modele-donnees.md` (the `locale` column, `dim_maps`, the two
  `app_settings` keys, migration 0026), `docs/spec/04-serveur.md` (skip rule, box ingests all twelve) and
  `docs/spec/09-operations.md` (CI dataset step adds `frfr.json`) — `feat(refdata): store translated names per locale`

### Task 4: `/api/dim/*?lang=` display names and `/api/dim/maps`

**Files:**
- Modify: `crates/storm-codex-server/src/read.rs` (`dim_heroes`, `dim_talents`, new `dim_maps`), `src/main.rs` (route)
- Test: `crates/storm-codex-server/src/refdata/tests.rs` (endpoint tests next to the shape snapshot)

**Interfaces:**
- Query `?lang=<ui code>` on all three. It goes through `refdata::locale::dataset_code`. An absent, unknown or `en`
  value means enus. Never an error.
- `GET /api/dim/heroes` → `{ "<parser name>": {universe, role, icon, displayName} }`, where `displayName` = the
  label in the requested locale, else the enus `name`.
- `GET /api/dim/talents` → `{ "<tree_id>": {name, tier, hero, icon, displayName} }` (`name` stays enus). The label
  is joined on `(hero_id, tree_id)`.
- `GET /api/dim/maps` → `{ "<English name>": {slug, displayName} }` for every `dim_maps` enus row.
- Responses vary by query string only (no `Vary` needed). Keep `jsonb_object_agg` single-query style.

- [ ] **Step 1: Write failing tests**: after a fixture ingest with `["frfr"]`:
  - `dim_heroes_display_name_follows_lang`: `?lang=fr` gives a French `displayName` for a translated hero and the
    English name for the blanked one. No `lang`, `?lang=xx` and `?lang=en` all give `displayName == key`.
  - `dim_talents_display_name_falls_back`: the deleted talent's `displayName` equals its `name` under `?lang=fr`.
  - `dim_maps_lists_every_battleground`: 3 keys, `?lang=fr` gives French labels, and `slug` equals today's `map_slug`.
  - The shape snapshot in `endpoints_keep_their_shape…` gains `displayName` (heroes, talents) and a `/api/dim/maps` entry.
- [ ] **Step 2: Run** → fail. **Step 3: Implement.** **Step 4: Run** clippy and tests.
- [ ] **Step 5: Commit** with `docs/spec/05-api.md` (the three endpoints, `lang`, fallback) —
  `feat(api): localized display names on /api/dim and /api/dim/maps`

### Task 5: Standalone syncs `enus` plus the active locale; This PC shows missing translations

**Files:**
- Modify: `crates/storm-codex-server/src/refdata/standalone.rs` (`Active`, `Status`, `round_with` skip rule, new route)
- Modify: `web-rs/core/src/standalone.rs` (`ReferenceStatus`), `web-rs/app/src/reference.rs` (report the locale;
  the This PC block), `web-rs/i18n/*.json` (new keys)
- Test: `crates/storm-codex-server/src/refdata/standalone/tests.rs`; native tests in `web-rs/core`

**Interfaces:**
- `PUT /api/standalone/reference/locale` with body `{"locale":"<ui code>"}` (`deny_unknown_fields`). An unknown code →
  400 with error code `unknown_locale`. It is standalone-only (404 on the box), guarded like the existing `PUT`.
  It stores the **UI code** in `app_settings.standalone_reference_locale` and, when the value changed, bumps the
  epoch and notifies the worker exactly as `set_enabled` does.
- Worker `wanted` = `[]` for `en`, else `[dataset_code(ui)]`. `Active` gains `locales: Vec<String>` (dataset codes,
  serde default `["enus"]`). The skip at `round_with` also requires `active.locales == enus + wanted ∩ manifest`.
- `Status` gains `locale: String` (the UI code asked for, `"en"` by default) and `locales: Vec<LocaleCount>` with
  `LocaleCount { code: String /* UI code */, missing: u64 }` for the active generation (from `rows.missing`,
  saved in `Active`, mapped back to UI codes). Serialize camelCase like the existing fields.
- SPA: `ReferenceStatus` gains `#[serde(default)] locale: String` and `#[serde(default)] locales: Vec<LocaleCount>`.
  After the first status read, the SPA sends one `PUT …/locale` when `status.locale != active().code()`. When the
  next activation bumps the revision, labels refetch through `fetch_reference` as today. Until then, labels show enus.
- This PC block: one line per entry of `locales`, e.g. "Français — 0 missing translations". Use the endonym key
  `lang.<code>` and a new key `reference.missing_translations` (`t_plural` with `{count}`; English `one`/`other`).
  Teach `scripts/prose-scan.py` `t_plural` now (carried item from STATUS): `LOOKUP_FNS` gains `t_plural`, which
  requires `<base>.one` and `<base>.other` in `en.json`. Add its test in `scripts/test_prose_scan.py`.
- New keys: `error.unknown_locale` and `reference.missing_translations.{one,other}` (plus each locale's plural
  categories) in all twelve catalogs. English: "This language is not supported." / "{count} missing
  translation" / "{count} missing translations".

- [ ] **Step 1: Write failing tests**:
  - Server (`standalone/tests.rs`, DB): `locale_switch_triggers_a_round_with_that_locale`: activate with enus, PUT
    `{"locale":"fr"}`, run a round. `DirSource` records `frfr.json`, `Active.locales == ["enus","frfr"]`, and the
    revision changed. A second round with nothing new downloads only `manifest.json`.
  - `put_locale_rejects_unknown_code` → 400 `{"error":"unknown_locale"}`. `put_locale_is_404_on_the_box`.
  - `active_without_locales_field_reads_as_enus`: deserialize an `Active` JSON from before this change.
  - Core: `reference_status_reads_locales_and_defaults`: old JSON without the fields parses, and new JSON parses.
  - Lint: `t_plural_requires_one_and_other` in `scripts/test_prose_scan.py`.
- [ ] **Step 2: Run** → fail. **Step 3: Implement.** **Step 4: Run** root clippy and tests, `web-rs` clippy native and
  wasm, `cargo test`, `python3 scripts/test_prose_scan.py`, and the lint command from `09-operations.md`.
- [ ] **Step 5: Commit** with `docs/spec/05-api.md` (the new route, `Status` fields), `docs/spec/04-serveur.md`
  (standalone wanted locale, skip rule), `docs/spec/08-frontend.md` (This PC block, locale report),
  `docs/spec/09-operations.md` (the standalone download per locale) — `feat(standalone): sync the active UI locale's game vocabulary`

### Task 6: SPA plumbing — labels in `Dim`, talents, maps, portraits and the cast rail

**Files:**
- Modify: `web-rs/core/src/heroes.rs` (`DimHero`, `Dim`), `web-rs/core/src/herodetail.rs` (`DimTalent`),
  `web-rs/core/src/castctl.rs` (`MAPS` → `CAST_MAPS`), new `web-rs/core/src/maps.rs` (or the closest existing
  module) for `DimMap`/`MapLabels`, `web-rs/core/src/i18n.rs` (only if a helper is needed)
- Modify: `web-rs/app/src/ui.rs` (`provide_dim`, `use_talents`, `Portrait`, `Avatar`, a maps resource),
  `web-rs/app/src/pages/cast/rail.rs`, `web-rs/app/src/pages/cast/draft.rs`, `web-rs/sources/src/frame.rs`,
  `web-rs/sources/src/feeds.rs`, `web-rs/overlay/src/dim.rs`, the talent-name sites (`pages/hero.rs`,
  `pages/match_detail.rs`, `replay.rs`)
- Test: native tests in `web-rs/core`

**Interfaces:**
- `pub fn dim_url(path: &str) -> String` in core: appends `?lang=<active().code()>` unless the active locale is `en`.
  Every `/api/dim/{heroes,talents,maps}` fetch in app, sources and overlay uses it.
- `DimHero` gains `#[serde(default, rename = "displayName")] display_name: Option<String>`.
  `Dim::label(&self, hero: &str) -> String` returns the display name, else the key itself (unknown hero or old server).
- `DimTalent` gains the same field. `DimTalent::label(&self) -> &str` returns the display name, else `name`.
- `DimMap { slug: Option<String>, display_name: Option<String> }`, plus
  `MapLabels(HashMap<String, DimMap>)` with `label(&self, map: &str) -> String` that falls back to the key.
  App: `provide_maps()`/`use_maps()` in `ui.rs`, the same shape as `provide_dim`. The OBS bundles fetch maps only
  where they display a map name.
- `CAST_MAPS: [&str; 14]` (same 14 English names, doc comment: "keys, never shown; labels come from `MapLabels`").
  The rail and draft show `labels.label(m)` while storing and sending `m`.
- `Portrait`/`Avatar`: `title`, `alt` and initials use `dim.label(hero)`. URLs and `slug` use the key.

- [ ] **Step 1: Write failing native tests**:
  - `dim_label_falls_back_to_key`: a `Dim` from JSON with and without `displayName`, and an unknown hero.
  - `dim_talent_label_prefers_display_name`.
  - `map_labels_fall_back_to_key`: an empty `MapLabels` gives `"Sky Temple"`.
  - `dim_url_adds_lang_only_off_english`: with `set_active(Locale::Fr)`, the URL ends `?lang=fr`. With `En`, no
    query. Follow how existing i18n tests set the active locale.
  - `cast_maps_are_the_curated_fourteen`: `CAST_MAPS.len() == 14`, and it contains "Hanamura Temple" and not
    "Checkpoint: Hanamura".
  - Where the rail or draft builds the value it stores, a test asserts the stored or sent value is the English key
    even when a label is present. Extract a small pure helper in core if the logic lives in a view.
- [ ] **Step 2: Run** `cargo test` in `web-rs` → fail. **Step 3: Implement.**
- [ ] **Step 4: Run** `web-rs` clippy native and wasm, `cargo test`, `trunk build --release` for app, sources and
  overlay, and `scripts/check-web-rs-size.sh`. Report the three sizes.
- [ ] **Step 5: Commit** with `docs/spec/08-frontend.md` (dim labels, `?lang=` on dim fetches, cast rail labels) —
  `feat(web-rs): show hero, talent and map names in the UI language`

### Task 7: Display sweep — every hero and map name a user reads

**Files:**
- Modify: the files listed by
  `grep -rln -E "\.hero\.clone\(\)|\.map\.clone\(\)|hero\}|\{.*\.map\}" web-rs/app/src web-rs/sources/src web-rs/overlay/src`
  (about 22 files: `pages/heroes.rs`, `hero.rs`, `hero_changes.rs`, `maps.rs`, `matches.rs`, `matchui.rs`,
  `match_detail.rs`, `scouting_report.rs`, `player.rs`, `live.rs`, `compare.rs`, `session.rs`, `records.rs`,
  `chat.rs`, `cast/pool.rs`, `replay.rs`, the OBS feeds…)

**Interfaces:**
- Consumes `Dim::label`, `MapLabels::label`, `use_maps()` from Task 6.
- Rule per site: **text a user reads → label; anything stored, sent, compared, sorted as identity, put in a URL,
  used as an `href`, a `value`, a filter key or an image slug → key.** Sorting a displayed list by name may use the
  label. Say which you chose in the report.
- Hero filters in `hero_changes.rs` (`Dim::names()`): the option text is the label, and the `value` stays the key.

- [ ] **Step 1: Write failing tests** where a site's logic is in core (`aggregates.rs`, `session.rs`, `logic.rs`).
  A function that builds display rows takes the labels and is tested so that `row.label` is French and `row.key`
  is English. Pure view sites have no test; the Task 8 browser check covers them.
- [ ] **Step 2: Implement** the sweep, file by file.
- [ ] **Step 3: Run** `web-rs` clippy native and wasm, `cargo test`, the three trunk builds, the size script and the
  i18n lint.
- [ ] **Step 4: Commit** with `docs/spec/08-frontend.md` (one line: names are labels, keys unchanged) —
  `feat(web-rs): label hero and map names across pages and OBS sources`

### Task 8: Verification, STATUS and PR

- [ ] **Step 1:** Run every gate from `gads/PROJECT.md` and record the exact outcomes.
- [ ] **Step 2: Browser check** on a static release build (`spa_server.py` setup). It cannot show labels without a
  server, so it checks only that nothing regressed: the nav, the cast rail with no reference data (14 English
  maps) and no console errors. The label rendering itself is covered by Tasks 4, 6 and 7 tests and by CI. State
  this in STATUS and the PR.
- [ ] **Step 3:** `docs/STATUS.md`: a top entry for plan 3 (what changed, the D4 correction, checks not run, the
  next step = plan 4). Remove the "carried to plan 4: t_plural lint" note, since Task 5 did it.
- [ ] **Step 4:** Commit `docs(status): i18n plan 3 — game vocabulary`, push, and open the PR (squash).
