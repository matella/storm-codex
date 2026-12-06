# Internationalisation and first-run setup — design

Status: **draft, awaiting operator approval.** Date: 2026-12-01.

## Intent

Issue [#107](https://github.com/matella/storm-codex/issues/107) asked whether the app could support
other languages. Today it cannot. `docs/spec/08-frontend.md` states "UI language: **English**", and the
approved adapter spec (`docs/specs/2026-11-15-reference-dataset-adapter-design.md`) listed the dataset's
12 locales as an explicit non-goal — "These become possible later, but are not part of this spec" and
"No translation work: the app stays in English (`enus`)." This spec reopens that decision.

**Storm Codex ships in English and French.** The machinery is built so that a thirteenth language is a
catalog file, not a refactor — but French ships with it, so the mechanism is exercised by a real locale
rather than left to bit-rot behind a single-language picker.

French is deliberate, not arbitrary: it is latin-script, so it needs no new typography at all, and the
operator maintains it, which settles for this release the question of who keeps a translation current.
The typography for other scripts is handled separately and partly in this release — see D12.

In the same conversation the first-run language screen grew into a **setup wizard** that also covers
account detection, replay folders and game reference data. That is in this spec because it is the same
screen: the language choice has to be the first thing a new user sees, and the app already has three
overlapping first-run surfaces that should become one.

Mockups: <https://claude.ai/artifact/7ohiNytudPHGxrgzX9J5nH> — private to the operator.

## Goals

1. A new language is **a catalog file plus its dataset locale**: no refactor, no wasm rebuild for other
   languages, no size-gate churn.
2. Every user-visible string resolves through a catalog, **provable in CI**.
3. **English and French both ship**, complete, including hero, talent, battleground and patch names.
4. First run is **one wizard** in the "Codex cover" look, in both deployments, with steps that do not
   apply simply absent.
5. An existing English user sees no change except where this spec says so explicitly.

## Non-goals

- Any locale beyond `enus` and `frfr` in this release.
- **Runtime catalog fetching in the OBS bundles** — they compile both catalogs in (see D6).
- **Vendoring the CJK faces.** The per-script font layer and the Cyrillic faces ship here; the Chinese
  and Korean faces wait for a Chinese or Korean catalog (D12).
- Translating `README.md`, `docs/`, or the GitHub Pages download page.
- A translation platform (Crowdin, Weblate) or contributor workflow.
- A native folder picker for wizard step 3 (still absent, still needs shell IPC).

## Anti-goals

- The app bundle crossing **1.25 MB Brotli**, or `sources` / `overlay` crossing **300 kB gzip**.
- Every future PR needing translation work before it can merge.
- A first run slower or more confusing than today's.
- Any first-run step that blocks on a network call.

## Constraints

- **Bundle caps are a contract** (`08-frontend.md`): app ≤ 1,250,000 bytes Brotli — 1,118,011 used at
  `46bd1dc`, about 130 kB headroom — and `sources` / `overlay` ≤ 300,000 bytes gzip (262,565 and 217,757
  used, so about 37 kB and 82 kB of headroom).
- **`scripts/check-web-rs-size.sh` measures only top-level files** in each dist folder
  (`for f in "$dir"/*; do [ -f "$f" ] || continue`). A catalogs **subdirectory** therefore sits outside
  the gate. This is relied upon by goal 1 and must be stated in the plan so nobody "fixes" the script
  later and silently breaks the premise.
- **Fonts** are self-hosted latin and latin-ext only (220 kB), already split per script by
  `unicode-range` in `web-rs/app/fonts.css`. French is covered. Cyrillic and CJK are not, but the
  splitting mechanism to add them exists — see D12.
- **The desktop app is offline at runtime** except update checks and the optional reference download.
- **On the box, `GET /api/standalone/status` returns 404**: no folders, no account detection.
- Leptos 0.8, CSR, wasm, Trunk.
- **Context7 was not authorised** when this was drafted: crate facts came from crates.io and the web and
  must be re-verified before anything is pinned.

## Current state, as measured

| Thing | Today |
|---|---|
| UI strings | **2,451 unique prose strings** across `web-rs/app`, `core`, `sources` and `overlay`, measured at `ca98204` — see the correction below |
| Interpolation | 745 `format!` strings with placeholders in `app` + `core` |
| Server error payloads | 16 codes, 28 prose — about ten French (`builds.rs`: `"admin token requis"`, `"build inconnu"`, `"joueur absent de ce match"`) |
| Game vocabulary | Adapter reads `locales/enus.json` only (`refdata/mod.rs`, `DATA_FILES`); upstream publishes 12 locales including `frfr` |
| Hero identity | `refdata/load.rs`: `INSERT INTO dim_heroes (id, name, …) VALUES ($1,$1,…)` — **the English name is the primary key**, and the join key for `match_players.hero` and the `/hero/{hero}` route |
| Battlegrounds | **Never persisted.** No `dim_maps` table; `refdata::build` reads battlegrounds only for count validation and image slugs. `MAPS: [&str; 14]` is hardcoded in `web-rs/core/src/castctl.rs` |
| Number/date formatting | `net.rs` formats numbers and times `fr-FR`, dates `en-GB` — a leftover from the removed React front-end |
| Butler brief | `BriefVoice::{Fr, En, Off}`, **default `Fr`** — French is what an existing install emits today; two hand-written phrase banks, rendered in `sources` as well as the app |
| First-run surfaces | Onboarding `<dialog>` (`app/src/layout.rs`, `onboarding_done`); `/welcome` (import progress, folder editor, operator names); Admin → "This PC" |
| Browser tests | **None in CI.** `.github/workflows/ci.yml` has no Playwright step; the `.cjs` harnesses are run by hand |
| Text baseline | **None exists.** No route-parity fixtures (`tools/parity-harness/` is storm-stats vs hots-parser; `fixed-sources.cjs` compares two `sources` builds) |

### Correction, 2026-12-01 (after approval)

The "~969 unique prose literals" above was measured by counting string literals inside `view!` macros
and attributes. Building the plan's prose scanner showed that undercounts by about 1.9x: the real
real figure, now **measured rather than estimated**, is **2,451** at `ca98204` — 2.5x the original
count — once `format!` strings, toast and error text, and the const label tables in `core/` are
included. Those are all user-visible, so goal 2 covers them. (A mid-flight estimate of ~1,660 appears
in the session record; the scanner's final figure supersedes it, after two defects were fixed that had
been hiding lowercase one-word labels and every string inside a `vec![]`.)

Roughly 700 of the 2,451 are non-prose tokens from `core/src/sanitize.rs`'s HTML allowlist and
`app/src/card.rs`'s CSS tables. They are harmless in the baseline — a string that stays in the source
also stays in the live scan, so it can never raise a false "lost string" — and are excluded from the
lint by allowlisting those two files, since no shape rule can tell a sanitizer's `"abbr"` from a UI
label.

What this changes: nothing in this design, and nothing in the foundation work — the machinery is the
same whatever the string count. It changes the **size of the extraction work** (D10), which is roughly
1.7x what this table implied. Recorded here rather than silently absorbed, because it affects how that
stage is scheduled.

## Approaches considered — UI strings

1. **Compile-time typed catalog — `leptos_i18n` 0.6.4** (updated 2026-11-23, 0.6.x targets Leptos 0.8).
   Build-time key checking. **Rejected**: catalogs compile into the wasm, one public spike measured about
   +61 kB gzip for the layer alone, and every language re-opens the size gate.
2. **Runtime JSON catalogs, thin hand-rolled layer. — CHOSEN.** A language costs zero wasm bytes.
   Trade-off: no compile-time key checking, so CI carries that check instead (D5).
3. **Fluent — `leptos-fluent` 0.3.1.** Real ICU plural rules, but last released 2025-12-29, a year stale
   against a fast-moving Leptos, and heavier. French plurals are one/other; D1 covers them.

The operator chose 2 on 2026-12-01.

## Approaches considered — the first-run screen

**A** full-screen "Nexus gate", one language per row; **B** dossier modal reusing the existing
`<dialog>`, cheapest; **C** cinematic "Codex cover". The operator chose **C** on 2026-12-01 and extended
it into a wizard covering the rest of setup; steps 2–5 were then mocked in C's look and accepted.

## Decisions

### D1 — The catalog layer

- `t(key)` / `t_args(key, args)` in `storm-web-core`.
- **English compiled in** as the fallback (`include_str!`), so the app always renders with no network.
- **French fetched at startup** from `<base>/i18n/fr.json`, a static asset in a **subdirectory** beside
  `fonts/` — which is what keeps it outside the size gate.
- **Named placeholders**: `{count}`, `{hero}`. Substitution by name, not position.
- **No ICU plural syntax.** Plural-sensitive strings get sibling keys (`matches.one`, `matches.other`)
  and a `plural(n, locale)` selector with CLDR categories. French: `0` and `1` take `one`.
- **Fallback is per key**: a key missing from French renders the English string. A key missing from
  `en.json` fails CI (D5).

### D2 — Language is chosen per browser, and changing it reloads

- `localStorage` key `lang`; **per browser** by design, so the OBS sources and the cast control room can
  differ from the app — which matters for casting in one language on a machine set to another.
- `?lang=<locale>` query override, for OBS browser-source URLs.
- **Changing the language persists the choice and reloads the page once** (operator decision,
  2026-12-01). Live swapping would turn all ~969 call sites into closures and rework 136 `&'static str`
  signatures and the const label tables — the single largest multiplier on the job, for a control used
  roughly once.
- **No server-side language setting.** D3 and D9 are what make that true.

### D3 — The server returns codes, never prose

Prose in an API response cannot be translated by the client. Every `{"error": …}` payload becomes a
`^[a-z0-9_]+$` code; the SPA maps codes to catalog keys, and an unrecognised code renders a generic
message with the raw code in brackets (matching `friendlyError` on `/cast`). The French strings in
`builds.rs` go with it.

User-visible server prose **outside** the `error` key is in scope too: `Rejected.reason`, `error_class`,
and the validation messages (`"target must be a positive integer"`). They become codes on the same rule.

**Not in scope:** `rank.rs`'s wire enum values `valide` / `indisponible`. Those are contract enum values,
not prose, documented in `05-api.md` and consumed by the private `client-rs` uploader.

**Prerequisite task:** the error-code contract in `05-api.md` is consumed by `client-rs`, which is a
separate repository. Confirm its error handling before this lands; if it reads prose anywhere, a
dual-emit window is needed. This is a check to perform, not an open question.

### D4 — Game vocabulary

- **Translations are display-only.** The English name is the primary key of `dim_heroes` and the join
  key for `match_players.hero` and `/hero/{hero}`. Keys never change; only labels do. `/api/dim/*` gains
  a display-name field for the active locale.
- `DATA_FILES` becomes locale-parameterised. `locales/enus.json` stays **mandatory** as the fallback;
  `frfr.json` is ingested alongside it.
- `dim_heroes`, `dim_talents`, `dim_patches`, `patch_hero_sections` gain a `locale` column in the
  primary key; the migration backfills existing rows as `enus`.
- **A missing translation falls back to `enus`, never to another locale** — the inherited rule from the
  2026-11-15 spec, now load-bearing.
- **New work item, not previously listed:** battleground names are never persisted. A `dim_maps` table,
  its loader rows and a read endpoint are part of this work.
- `MAPS: [&str; 14]` in `castctl.rs` is deleted, but **the cast rail keeps the curated 14-map set** —
  only the names come from refdata. The dataset's battleground list would otherwise drag ARAM, brawl
  and rotated-out maps into the pool.
- The dataset's `missingTranslations` count per locale is surfaced in Admin → This PC.
- The standalone installer's trimmed dataset grows by one locale file (~3 MB).

### Correction, 2026-12-03 (plan 3)

Made by the agent while planning plan 3 (`docs/plans/2026-12-03-i18n-3-game-vocabulary.md`), under the operator's
delegation of the i18n programme. Each point is a fact found in the code or the dataset that the decision above did
not account for:

- **Patches stay English.** The dataset publishes patch `contents` only under `enus`, and a patch `name` is a plain
  string (release `data-d6776d73…`: the 234 patches with content are all `enus` only). `dim_patches` and
  `patch_hero_sections` therefore get **no** `locale` column: it would store the same English text twelve times. The
  adapter adds one when the dataset ships other locales. Patch-type labels ("Hotfix Patch", "Balance Update") are UI
  vocabulary and move to the catalogs in plan 4.
- **The installer line is superseded.** Since 0.1.2 the installer bundles no dataset; standalone downloads it at
  runtime (`docs/specs/2026-11-19-standalone-reference-download.md`). D-L7 of the 2026-12-03 amendment governs:
  standalone syncs `enus` plus the active UI locale.
- **`MAPS` stays, as a list of keys**, renamed `CAST_MAPS`; only its labels come from refdata. Reference data is
  optional on standalone (it can be switched off), and deleting the list would empty the cast rail whenever it is.
- **A standalone language switch runs a normal sync round**, which re-reads `game.json` and `patches.json` (about
  26 MB) but not the images, instead of a second, locale-only write path. It happens once per switch.

### D5 — Proving every string is wrapped

**A static source scan in CI** (operator decision, 2026-12-01): a lint that fails on unwrapped prose
literals in `view!` macros and in the const label tables, per area, with a shrinking allowlist (D10).
It also fails on a key used in a view but absent from `en.json`, and on any key present in `en.json`
but missing from `fr.json`.

The project has **no browser job in CI** and adding one would need a seeded Postgres, replay fixtures
and a route inventory — a work item comparable to the catalog layer itself. That is out of scope.

A **`qps` pseudo-locale** (bracketed, accent-padded to ~130% length) is still generated from `en.json`
for **manual** layout checks before a language ships. It is a dev artifact, never in a release build.

### D6 — The OBS bundles compile both catalogs in

`sources` and `overlay` take their prose from `storm-web-core`, so wrapping core's strings reaches them
whether or not we intend it — and a French streamer's overlay is the most viewer-facing surface in the
product. Both bundles therefore **compile in English and French** and honour `?lang=`, with **no runtime
fetch** (an OBS browser source is a poor place for one).

Affordable: both have headroom (~37 kB and ~82 kB) and their own string sets are small (39 and 24, plus
the shared core strings). The size gate is an acceptance criterion, not an assumption.

*(This reverses an earlier draft decision that would have left the OBS bundles English-only; the builder
check surfaced that it contradicted D2's `?lang=` override.)*

### D7 — First run becomes one wizard

A route `/setup`, in **both** deployments. Steps: **1 Language · 2 Accounts · 3 Folders · 4 Game data ·
5 Ready**. With two languages shipping, step 1 is a real choice and the wizard ships visible everywhere.

- **Box mode:** status 404s, so steps 2–4 are absent and the wizard is steps 1 and 5. The step bar shows
  only steps that exist.
- **Step 1 renders before the standalone status is known**, since detection decides the rest of the flow.
- **Absorbs the onboarding modal.** The key becomes `setup_done`; **an existing `onboarding_done` counts
  as done**, so upgraders are never sent through setup. The tour survives as "Show me around first" on
  step 5.
- **`/welcome` keeps import progress only**; the `no-folders` phase redirects to `/setup` step 3.
- **Admin → "This PC" is unchanged** and stays where these settings are changed later. Step 5 says so.
- Every step is skippable; skipping leaves today's default behaviour. No step blocks on the network.

### D8 — The language picker is driven by catalogs present

The list comes from a manifest of catalogs actually shipped: English and French in this release. A
locale with no catalog is never offered. The twelve locales in the mockups are the end state.

### D9 — `BriefVoice`'s French bank is dropped, and the brief joins the catalog

The butler brief defaults to **`Fr`** today, so French is what an existing install emits — a server-side
language setting that D2 says will not exist, and a second language shipping in disguise.

The operator chose to **drop the French phrase bank** (2026-12-01). Reconciling that with French now
shipping as a UI language:

- The brief's **text moves into the catalogs** as `brief.*` keys and follows `lang` like everything else.
  The existing hand-written French idiom is the seed for `fr.json`'s entries, so nothing written is lost.
- `BriefVoice` becomes **`{On, Off}`**; the Admin selector loses its Français/English choice, because the
  UI language now decides it.
- `PUT /api/admin/settings` keeps accepting `fr`/`en`/`off` for one release, mapping `fr` and `en` to
  `On`, so an existing `app_settings` row does not break.
- **Visible change for the operator's own install**, and roughly 15 tests asserting French brief strings
  are rewritten. Called out in the release notes.

### D10 — Staged landing

Extraction lands per area behind an allowlist that shrinks, rather than all ~969 strings in one change.
Each area's PR removes its entry from the allowlist, so the lint is always green and the work is
reviewable. Suggested by the builder check and accepted.

### D11 — Number, date and time formatting

`net.rs` currently formats numbers and times `fr-FR` and dates `en-GB`. Formatting follows the active
locale: **`en-GB`** for English — matching the dates the app already renders, not `en-US` — and
**`fr-FR`** for French. The existing French number formatting therefore becomes correct for French users
and changes for English ones. Acceptance criterion 4 is explicitly exempted for this.

### D12 — A per-script font layer, with Cyrillic vendored and CJK deferred

`fonts.css` already declares each family twice, once per `unicode-range` (latin, latin-ext), under one
`font-family` name. Another script is therefore added by more `@font-face` rules under the same name
with the new range — and because `unicode-range` is lazy, a reader of English never fetches them.
Combined with the size gate measuring only top-level files, the cost of a script is disk and installer
weight, not bundle budget.

Measured from the Fontsource CDN, 2026-12-01 (woff2, per weight):

| Script | body — Figtree has none | display — Big Shoulders has none | mono | Total |
|---|---|---|---|---|
| Cyrillic | Noto Sans, 7.1 kB x3 | Oswald, 6.8 kB x3 | JetBrains Mono already ships it, 5.3 kB x2 | **~52 kB** |
| Chinese | Noto Sans SC, 1.14 MB | same face | — | **~2.3 MB** at two weights |
| Korean | Noto Sans KR, 542 kB | same face | — | **~1.1 MB** at two weights |

The decision, three parts:

1. **Build the per-script font layer in this release** — regenerate `fonts.css` and add a vendoring
   script, so a new script is a data change rather than a design change.
2. **Vendor Cyrillic now**, at ~52 kB. `Oswald` is condensed like Big Shoulders and is **already
   vendored** under `web-rs/overlay/fonts/`, so Russian headings keep the Nexus Codex look; its top
   weight is 700 against Big Shoulders' 900, so headings read slightly lighter. Noted, accepted.
3. **Defer the CJK faces to the release that ships a CJK catalog.** 2.3 MB of committed binary, carried
   in the installer and in a 33 MB `.git`, buys nothing while there is no `zh.json` behind it. Adding it
   later is one commit against a layer that already works.

Two consequences to record:

- **CJK headings cannot keep the display face.** Noto has no condensed CJK, and neither does anything
  else open-source. Chinese and Korean headings will be upright and normal-width — correct and legible,
  off-brand. This is inherent to the scripts, not a budget choice, and does not apply to Cyrillic.
- **Arbitrary user text keeps falling back to the system font, by design.** CJK battletags and replay
  chat render today in Microsoft YaHei on Windows and PingFang on macOS. No vendored subset can cover
  user data, so this behaviour stays whatever the UI language is.

## Prerequisite before any string moves

**Capture a text-snapshot baseline at `46bd1dc`**: every route's rendered text, stored as fixtures. An
earlier draft of this spec claimed "existing route-parity fixtures" — there are none, and without a
baseline there is no regression net over ~969 strings. Building it is the first task, not a check.

## What is left to the builder

- Catalog key naming scheme (namespaced by page, by component, or flat).
- Whether the French catalog fetch is awaited or swapped in after first paint. Recommended: render
  English immediately and swap, since English is compiled in and the fetch is local.
- Extraction mechanics — by hand, or a script with review.
- Where the lint and the `qps` generator live.
- Wizard component structure; steps as routes or in-page state.
- Test placement, following the existing native/wasm split.

## Acceptance criteria

1. `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`; in `web-rs/`,
   clippy native and `--target wasm32-unknown-unknown`, `cargo test`, and `trunk build --release` for
   `overlay`, `sources` and `app`. **All size gates green**, app Brotli reported as a delta against
   `46bd1dc` (1,118,011), and `sources` / `overlay` reported against 262,565 and 217,757 — the French
   catalog compiled into both is the figure to watch.
2. The CI lint reports **zero unwrapped prose literals** outside the allowlist, zero keys missing from
   `en.json`, and **zero keys present in `en.json` but missing from `fr.json`**.
3. **No prose error payload remains** in `crates/storm-codex-server/src/`; a test asserts every
   `{"error": …}` value matches `^[a-z0-9_]+$`. `rank.rs`'s enum values are exempt.
4. With `lang` unset, **every page's text matches the baseline fixtures** captured at `46bd1dc`, except
   the formatting changes of D11 and the brief changes of D9, which are listed explicitly.
5. A refdata sync ingests `enus` and `frfr`; `dim_*` carries both; a row whose French translation is
   missing falls back to `enus`; the cast rail still offers exactly the curated 14 maps.
6. Switching to French and back leaves no English string on any route, checked manually with the `qps`
   pass as the layout check.
7. First run on a clean desktop install reaches the app through `/setup` with folders detected and
   accounts offered; the box shows steps 1 and 5; an upgrading user with `onboarding_done` never sees it.
8. **Cyrillic renders in the vendored faces, not a system fallback**: a page forced to Cyrillic text
   shows Noto Sans for body, Oswald for headings and JetBrains Mono for monospace, and the app's
   top-level Brotli figure is unchanged, proving the fonts subdirectory stays outside the gate.
9. Documentation updated in the same commits, per Rule no. 0: `08-frontend.md` (the `/setup` route, the
   wizard, the i18n layer, the per-script font layer, the language chip, new bundle figures, UI language
   no longer "English"),
   `04-serveur.md` (locale-parameterised adapter), `05-api.md` (error codes, `dim_maps`),
   `06-modele-donnees.md` (the `locale` column, `dim_maps`), `09-operations.md` (This PC, installer size).

## Open questions for the operator

1. **OBS widget sizing — now live in this release.** The overlay widgets are fixed-size and French runs
   roughly 15–20% longer than English. D6 puts French on the overlays, so this needs a real OBS pass
   before release; the `qps` pseudo-locale at 130% is the cheap way to find the overflows first.
2. **Who maintains French after this release?** Assumed to be the operator. If a contributor workflow is
   ever wanted, that is its own spec.

## References

- Issue: <https://github.com/matella/storm-codex/issues/107>
- Mockups: <https://claude.ai/artifact/7ohiNytudPHGxrgzX9J5nH>
- Prior decision reopened: `docs/specs/2026-11-15-reference-dataset-adapter-design.md`
- Contracts touched: `docs/spec/04-serveur.md`, `05-api.md`, `06-modele-donnees.md`,
  `08-frontend.md`, `09-operations.md`
