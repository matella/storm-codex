# Ten more UI languages — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship the ten remaining dataset locales (de, es, es-MX, it, pl, pt-BR, ru, ko, zh-Hans, zh-Hant) as selectable UI languages, translated for the 159 keys that exist today.

**Architecture:** `Locale` grows ten variants. `manifest.json` becomes the single description of each locale: its tier and its plural categories. The Python lint and a Rust test both read it, so the two plural implementations cannot drift. The top-bar chip becomes a native `<select>`. Chinese and Korean get system-font stacks in `theme.css`. Translations are static catalog files outside the size gate.

**Tech Stack:** Rust 2021, Leptos 0.8 (CSR, wasm, Trunk), Python 3 standard library (lint), CSS.

**Spec:** `docs/specs/2026-12-03-i18n-more-languages-design.md` (approved 2026-12-03), amending `docs/specs/2026-12-01-i18n-and-first-run-design.md`. This plan implements the spec's "Timing and order" step 1 only. **D-L4 (OBS catalogs) lands with plan 4, D-L7 (refdata) with plan 3**: neither is in scope.

**Base:** branch `i18n-more-languages`, cut from `i18n-2-error-codes` (PR #124), because 126 of the 159 keys are the server error messages that exist only there. If PR #124 is squash-merged first, merge `main` into this branch before opening its PR.

## Global Constraints

- UI codes, endonyms and formatting tags, exactly:

| `Locale` | `code()` | `bcp47()` | endonym (`lang.<code>`) | tier | plurals |
|---|---|---|---|---|---|
| `En` | `en` | `en-GB` | English | reference | one, other |
| `Fr` | `fr` | `fr-FR` | Français | maintained | one, other |
| `De` | `de` | `de-DE` | Deutsch | best-effort | one, other |
| `Es` | `es` | `es-ES` | Español (España) | best-effort | one, other |
| `EsMx` | `es-MX` | `es-MX` | Español (México) | best-effort | one, other |
| `It` | `it` | `it-IT` | Italiano | best-effort | one, other |
| `Pl` | `pl` | `pl-PL` | Polski | best-effort | one, few, many |
| `PtBr` | `pt-BR` | `pt-BR` | Português (Brasil) | best-effort | one, other |
| `Ru` | `ru` | `ru-RU` | Русский | best-effort | one, few, many |
| `Ko` | `ko` | `ko-KR` | 한국어 | best-effort | other |
| `ZhHans` | `zh-Hans` | `zh-CN` | 简体中文 | best-effort | other |
| `ZhHant` | `zh-Hant` | `zh-TW` | 繁體中文 | best-effort | other |

  Order is the picker order and the `RELEASE_LOCALES` order. Codes are matched exactly (case-sensitive): `es-mx` is not `es-MX`.
- Size caps (contract): app ≤ 1,250,000 bytes Brotli, `sources` / `overlay` ≤ 300,000 bytes gzip. Report app Brotli against **1,152,461** (`357d6be`).
- `scripts/check-web-rs-size.sh` must keep measuring top-level files only (catalogs and fonts sit in subdirectories, outside the gate). Do not change it.
- Rule no. 0: every task that changes a contract (CI lint, page UI, i18n layer) updates `docs/spec/08-frontend.md` § Internationalisation **in the same commit**.
- English everywhere in code, comments, commits; the UI strings are the catalogs' business.
- No new dependency, Rust or Python.
- **Context7:** before writing Leptos code (Task 4), query Context7 for Leptos 0.8 `<select>` binding (`on:change`, `prop:value`, `event_target_value`). If Context7 is not connected, say so in the task report rather than coding from memory.
- Commits are conventional, end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. **Polish or Russian count with a best-effort catalog missing that form** (e.g. `matches.few` absent): the user should see the English sentence, never the bare key `matches.few`. Task 2 pins it (`t_plural_falls_back_to_english_category`).
2. **`?lang=es-mx`, `?lang=zh-hans`, `?lang=zh`** (wrong case, or a bare prefix): ignored, falling through to the stored choice, never a 404 fetch. Task 1 pins it.
3. **A translator "translates" an endonym** (`"lang.de": "Allemand"` in `fr.json`): the picker would list German under a foreign name. Task 3's lint rejects any `lang.*` value that differs from English.
4. **A catalog file present on disk but missing from the manifest, or the reverse:** the first is never offered, the second 404s for every user who picks it. Task 3's lint fails on both.
5. **The picker on a phone-width top bar with "Português (Brasil)" selected:** it must not push the nav off-screen. Task 4 checks this at 375 px.

---

### Task 1: Ten `Locale` variants and the manifest as data

**Files:**
- Modify: `web-rs/core/src/i18n.rs` (enum `Locale`, `code()`, `bcp47()`, `RELEASE_LOCALES`, `DEBUG_LOCALES`, test `manifest_matches_the_release_locales`, locale tests)
- Modify: `web-rs/i18n/manifest.json`
- Modify: `docs/spec/08-frontend.md` § Internationalisation (locale table, manifest shape, "Adding a language" paragraph)

**Interfaces:**
- Produces: `Locale::{De, Es, EsMx, It, Pl, PtBr, Ru, Ko, ZhHans, ZhHant}`; `RELEASE_LOCALES` with all twelve in table order; manifest shape below, read by Task 2 (Rust test) and Task 3 (lint).

`manifest.json` becomes an array of objects, in table order:

```json
[
  {"code": "en", "tier": "reference", "plurals": ["one", "other"]},
  {"code": "fr", "tier": "maintained", "plurals": ["one", "other"]},
  {"code": "pl", "tier": "best-effort", "plurals": ["one", "few", "many"]}
]
```

(all twelve rows; values from the Global Constraints table).

- [ ] **Step 1: Write the failing tests** in `i18n.rs`'s test module:
  - `every_locale_has_its_code_and_tag`: a table of the twelve `(Locale, code, bcp47)` triples from Global Constraints, asserting `code()` and `bcp47()` for each.
  - `release_locales_are_the_twelve_in_picker_order`: `RELEASE_LOCALES.iter().map(|l| l.code())` equals `["en","fr","de","es","es-MX","it","pl","pt-BR","ru","ko","zh-Hans","zh-Hant"]`.
  - `manifest_matches_the_release_locales` (rewrite): parse the manifest as `Vec<{code, tier, plurals}>` (a test-local `#[derive(Deserialize)]` struct); codes equal `RELEASE_LOCALES` codes in order; `tier` is `reference` only for `en`, `maintained` for `fr`, `best-effort` for the other ten.
  - `resolve_locale_matches_hyphenated_codes_exactly`: with `shipped = RELEASE_LOCALES`, `?lang=es-MX` → `EsMx`, `?lang=zh-Hant` → `ZhHant`; `?lang=es-mx`, `?lang=zh-hans`, `?lang=zh`, `?lang=pt` each with stored `Some("de")` → `De`.
  - `catalog_url_uses_the_code_as_file_stem`: `catalog_url(Locale::ZhHans) == "/v2/app/i18n/zh-Hans.json"`.
- [ ] **Step 2: Run** `cd web-rs && cargo test -p storm-web-core i18n` — expected: compile errors / FAIL on the new variants.
- [ ] **Step 3: Implement** the variants and arms; `plural()` gets a temporary arm returning the English rule for the new variants (Task 2 replaces it). Rewrite `manifest.json`. `DEBUG_LOCALES` is `RELEASE_LOCALES` plus `Qps`.
- [ ] **Step 4: Run** `cd web-rs && cargo test` and `cargo clippy -- -D warnings` and `cargo clippy --target wasm32-unknown-unknown -- -D warnings` — all pass. The language chip now shows twelve buttons; that is expected until Task 4.
- [ ] **Step 5: Update `08-frontend.md`**: the locale table (code, tag, tier), the manifest's new shape, and "Adding a language" now naming `manifest.json`'s `tier` and `plurals` fields.
- [ ] **Step 6: Commit** `feat(web-rs): ten more locales in the Locale enum and manifest`

Catalog files do not exist yet. A user picking one before Task 5 lands gets the existing "could not be loaded" notice and English. That is acceptable between commits on a branch, not in a release.

### Task 2: CLDR plural rules and a fallback-safe plural lookup

**Files:**
- Modify: `web-rs/core/src/i18n.rs` (`plural`, new `t_plural`, tests)
- Modify: `docs/spec/08-frontend.md` § Internationalisation (plural paragraph)

**Interfaces:**
- Consumes: Task 1's variants and manifest.
- Produces: `pub fn plural(n: i64, locale: Locale) -> &'static str` returning `"one" | "few" | "many" | "other"`; `pub fn t_plural(base: &str, n: i64, args: &[(&str, &str)]) -> String`.

Rules, on `n.unsigned_abs()`:
- en, de, es, es-MX, it: `one` iff n = 1, else `other`.
- fr, pt-BR: `one` iff n ∈ {0, 1}, else `other`.
- pl: `one` iff n = 1; `few` iff n%10 ∈ 2..=4 and n%100 ∉ 12..=14; else `many`.
- ru: `one` iff n%10 = 1 and n%100 ≠ 11; `few` iff n%10 ∈ 2..=4 and n%100 ∉ 12..=14; else `many`.
- ko, zh-Hans, zh-Hant: always `other`.
- qps: English.

`t_plural`: look up `"{base}.{plural(n, active())}"` in the active catalog; when absent, use English's `"{base}.{plural(n, Locale::En)}"` (never the active locale's category against English, which has no `few`/`many`); then substitute `args` exactly as `t_args` does.

- [ ] **Step 1: Write the failing tests:**
  - `plural_matches_cldr_for_integers`: for each locale, the categories at `[0, 1, 2, 5, 11, 12, 21, 22, 25, 101, 102, 111, 112]`:
    - pl: `many one few many many many many few many many few many many`
    - ru: `many one few many many many one few many one few many many`
    - pt-BR, fr: `one one other …` (`other` from 2 on)
    - de/es/es-MX/it/en: `other one other …`
    - ko/zh-Hans/zh-Hant: all `other`
  - `plural_categories_match_the_manifest`: for each manifest row, the set of `plural(n, locale)` over `n in 0..=200` equals the row's `plurals` set.
  - `t_plural_falls_back_to_english_category`: install an active `Pl` catalog with `matches.one` only; `t_plural("matches", 5, &[("count","5"),("map","X")])` equals `"5 matches on X"` (English `matches.other`).
  - `t_plural_uses_the_active_category`: active `Pl` catalog with `matches.few = "{count} mecze na {map}"`; `t_plural("matches", 22, …)` returns the Polish text with `22`.
- [ ] **Step 2: Run** `cd web-rs && cargo test -p storm-web-core plural` — expected FAIL.
- [ ] **Step 3: Implement** `plural` and `t_plural` in `i18n.rs`.
- [ ] **Step 4: Run** the web-rs test suite and both clippy targets — pass.
- [ ] **Step 5: Update `08-frontend.md`**: plural categories per locale, the manifest as their single source, `t_plural`'s English-category fallback.
- [ ] **Step 6: Commit** `feat(web-rs): CLDR plural categories for the new locales`

### Task 3: Lint tiers driven by the manifest

**Files:**
- Modify: `scripts/prose-scan.py` (`lint`, `main`, docstring)
- Modify: `scripts/test_prose_scan.py`
- Modify: `.github/workflows/ci.yml` (the "i18n lint" step)
- Modify: `docs/spec/08-frontend.md` § Internationalisation (the lint's check list)

**Interfaces:**
- Consumes: Task 1's manifest shape.
- Produces: CLI `prose-scan.py --mode lint <dirs> --manifest web-rs/i18n/manifest.json --allowlist web-rs/i18n-allowlist.txt`. `--catalog` and `--translation` are removed. Catalogs are read as `<manifest dir>/<code>.json`; the `reference` row is the English catalog.

Checks, replacing today's 3, 6 and 7 (1, 2, 4, 5 unchanged):
- **3 (maintained only):** a key of `en.json` absent from a `maintained` catalog fails, as today. `""` still counts as present.
- **3b (best-effort):** no failure; print one line per best-effort catalog, `coverage de: 169/169 (100%)`. An English key counts as covered when the catalog has it non-empty, or, for an English plural form (`base.one`, `base.other`), when the catalog has every category of its own `plurals` for that base. So Polish `matches.one/few/many` covers both English `matches.*` keys. These lines go to stdout and do not change the exit code.
- **6 (all non-reference catalogs):** placeholder multiset differs from English. For a plural form `base.cat`, compare against English `base.other`.
- **7 (all catalogs):** in a catalog, a plural base present in any form (`base.<cat>`, where English has `base.one` and `base.other`) must have every category of that catalog's `plurals` and none outside it. English keeps its own one/other sibling rule.
- **8 new (all non-reference catalogs):** a key that is neither in `en.json` nor a plural form `base.<cat>` of an English plural base with `cat` in this catalog's `plurals`.
- **9 new:** a `lang.*` key whose value differs from `en.json`'s.
- **10 new:** a manifest row with no `<code>.json`, a `*.json` in the folder other than `manifest.json` and `qps.json` with no manifest row, a manifest without exactly one `reference` row, or a `tier` outside `reference | maintained | best-effort`.

- [ ] **Step 1: Write the failing tests** in `test_prose_scan.py`, each building a temp folder with `manifest.json` and small catalogs:
  - `test_best_effort_missing_key_reports_coverage_not_failure`: `de` missing one of two keys → exit 0, stdout has `coverage de: 1/2 (50%)`.
  - `test_maintained_missing_key_fails`: `fr` missing a key → exit 1.
  - `test_best_effort_placeholder_mismatch_fails`
  - `test_plural_form_compared_to_english_other`: `pl` `x.few` with `{count}` while English `x.other` has `{count}` → ok; dropping it → fails.
  - `test_polish_plural_needs_its_three_forms`: `pl` with `x.one`, `x.few` only → fails naming `x.many`; with `x.other` added → fails as outside `plurals`.
  - `test_unknown_key_fails`: `de` has `y.z` absent from English → fails.
  - `test_translated_endonym_fails`: `fr` with `lang.de: "Allemand"` → fails.
  - `test_catalog_without_manifest_row_fails` and `test_manifest_row_without_catalog_fails`.
  - `test_qps_json_is_ignored`.
  - Existing tests that pass `--translation` move to the manifest form.
- [ ] **Step 2: Run** `python3 -m unittest discover -s scripts -p test_prose_scan.py` — expected FAIL.
- [ ] **Step 3: Implement** the checks in `lint`. Keep each a separate loop so they never stop at the first, as today.
- [ ] **Step 4: Run** the unit tests (pass), then the real lint with the new CLI. Expected: exit 1 listing the ten missing catalog files (check 10). That is correct until Task 5. To prove the rest is green, run it once against a temp copy of `web-rs/i18n` whose manifest is cut to `en` and `fr` → `i18n lint: ok`.
- [ ] **Step 5: Update** the CI step to the new CLI, and `08-frontend.md`'s lint check list (tiers, coverage line, checks 6–10).
- [ ] **Step 6: Commit** `feat(i18n): lint tiers and per-locale plural checks from the manifest`

CI is red on this commit (check 10) until Task 5. Tasks 3–5 land in one PR, so this never reaches `main`.

### Task 4: The language picker becomes a `<select>`

**Files:**
- Modify: `web-rs/app/src/layout.rs` (`LangChip`, lines ~360–429)
- Modify: `web-rs/app/ds.css` (`.ds-lang` rules, lines ~350–361)
- Modify: `web-rs/i18n/en.json`, `web-rs/i18n/fr.json` (`lang.<code>` endonyms for the ten new codes, identical in both)
- Modify: `web-rs/core/src/i18n.rs` (test)
- Modify: `web-rs/tests/prose-baseline.txt` if the baseline check reports the chip's text change (list the change in the commit body)
- Modify: `docs/spec/08-frontend.md` § Internationalisation (the chip becomes a select)

**Interfaces:**
- Consumes: `i18n::shipped()`, `i18n::switch_is_noop`, `switch_outcome`, `store_locale`, `href_without_lang`, `chip_notice`, all unchanged.
- Produces: no new public API.

Behaviour: one `<select class="ds-lang-select" aria-label=t("lang.switch")>` with one `<option value=code>` per `shipped()` locale, label `t("lang.<code>")`, the option for `requested` (the resolved choice, not `active()`) selected. `on:change` maps the value back to a `Locale` by exact match against `shipped()` codes (never trusting the DOM value further) and calls the existing `pick`. The `role="status"` note stays a sibling, unchanged. Under `debug_assertions` `Qps` appears labelled with its code `qps`, not through `t()` (it has no catalog key).

- [ ] **Step 1: Write the failing test** in `i18n.rs`: `every_release_locale_has_an_endonym_key`. For each `RELEASE_LOCALES` entry, `english(&format!("lang.{}", l.code()))` is not the key itself, and it equals the endonym in the Global Constraints table.
- [ ] **Step 2: Run** it — FAIL (ten keys missing).
- [ ] **Step 3: Add** the ten `lang.*` keys to `en.json` and `fr.json`. Query Context7 for the Leptos 0.8 select pattern, then rewrite `LangChip`'s view. Restyle `.ds-lang` for a select that matches the top bar: mono 10px, `--kicker` colour, `--line-2` border, no fixed width, `max-width: 16ch` with ellipsis below 480 px.
- [ ] **Step 4: Run** the web-rs tests, both clippy targets, `trunk build --release` in `app`, and the baseline check. Then browser-check a static build, at desktop and at 375 px:
  - twelve endonyms listed in order;
  - picking Deutsch reloads with `localStorage.lang == "de"`;
  - `?lang=ko` selects 한국어 and picking English clears the parameter;
  - the nav stays on-screen with Português (Brasil) selected.
- [ ] **Step 5: Update `08-frontend.md`** (the chip paragraph becomes the select) and commit `feat(web-rs): the language chip becomes a select of twelve languages`.

### Task 5: The ten catalogs

**Files:**
- Create: `web-rs/i18n/{de,es,es-MX,it,pl,pt-BR,ru,ko,zh-Hans,zh-Hant}.json`
- Modify: `docs/spec/08-frontend.md` § Internationalisation (review state per catalog)

**Interfaces:**
- Consumes: the full key set of `en.json` (159 keys after Task 4 adds ten endonyms, so 169), Task 3's lint, Task 2's plural categories.

Translation rules for the translator (agent):
- Source is `en.json`; read `fr.json` alongside for meaning where English is terse (error messages especially).
- Every key, every placeholder kept verbatim (`{count}`, `{max}`, `{code}`…). Do not translate placeholder names.
- `lang.*` values are copied from `en.json` unchanged.
- Plural bases (`matches`): emit exactly the categories of the locale's `plurals` (pl, ru: `one`, `few`, `many`; ko, zh-*: `other` only).
- Game terms use Heroes of the Storm's official localisation for that language (Heroes, Talents, Battlegrounds, Draft, Ranked, Quick Match, Hero League…). Where unsure, keep the term the game's client uses in that language, not a dictionary translation.
- Register: the app's English is short and plain; match it. Address the user the way the game's own client does in that language; where unsure, pick one form per catalog, use it consistently, and name the choice in the task report.
- es-MX differs from es-ES where usage differs (e.g. "computadora" vs "ordenador"); do not produce two identical files by copy.
- zh-Hans and zh-Hant are written separately, not character-converted: vocabulary differs (e.g. 服务器 / 伺服器).
- Unicode text, UTF-8, 2-space indent, keys in `en.json` order.

- [ ] **Step 1: Write the European catalogs** (de, es, es-MX, it, pl, pt-BR).
- [ ] **Step 2: Write the remaining catalogs** (ru, ko, zh-Hans, zh-Hant).
- [ ] **Step 3: Run the lint** with the CI command. Expected: `i18n lint: ok` and ten `coverage <code>: 169/169 (100%)` lines.
- [ ] **Step 4: Run** `cd web-rs && cargo test`, because `shipped_*_catalog_parses_with_the_runtime_parser`-style tests extend to every manifest code. Add `every_shipped_catalog_parses_with_the_runtime_parser`, iterating the manifest, if the existing test covers French only.
- [ ] **Step 5: Update `08-frontend.md`**: a table of the ten best-effort catalogs, "machine-translated (agent), unreviewed, 2026-12-03".
- [ ] **Step 6: Commit** `feat(i18n): German, Spanish, Italian, Polish, Portuguese, Russian, Korean and Chinese catalogs`

### Task 6: CJK font stacks, and the whole-branch check

**Files:**
- Modify: `web-rs/app/theme.css` (after the `--display/--body/--mono` tokens, line ~38)
- Modify: `docs/spec/08-frontend.md` § Internationalisation (per-script font layer: CJK uses system faces)
- Modify: `docs/STATUS.md` (new entry at the top)

Font stacks, keyed on `<html lang>` (which carries `bcp47()`):

```css
:root:lang(zh-CN) { --body: "Figtree", "Microsoft YaHei", "PingFang SC", "Noto Sans CJK SC", sans-serif;
                    --display: "Big Shoulders Display", "Microsoft YaHei", "PingFang SC", "Noto Sans CJK SC", sans-serif;
                    --mono: "JetBrains Mono", "Microsoft YaHei", "PingFang SC", monospace; }
:root:lang(zh-TW) { /* same, with "Microsoft JhengHei", "PingFang TC", "Noto Sans CJK TC" */ }
:root:lang(ko-KR) { /* same, with "Malgun Gothic", "Apple SD Gothic Neo", "Noto Sans CJK KR" */ }
```

Latin glyphs keep the vendored faces because they come first; Han and Hangul glyphs fall through to the regional system face.

- [ ] **Step 1: Add the stacks** to `theme.css` (not `fonts.css`, which `vendor-fonts.sh` generates).
- [ ] **Step 2: Browser-check** a release build with `?lang=zh-Hans`, `?lang=zh-Hant`, `?lang=ko` and `?lang=ru`:
  - the nav renders in a CJK system face. Check with `document.fonts` / computed `font-family`, and screenshot each.
  - `?lang=ru` still loads `noto-sans-cyrillic-*` and `oswald-cyrillic-*` from `fonts/`.
  - an error message renders in each of the twelve languages (spec acceptance criterion 5): an admin action without the token against a dev server. Without a server, add a native test, `every_catalog_renders_admin_token_required`, that installs each manifest catalog and checks `error_text("admin_token_required", …)` is that catalog's value. Say which was done.
- [ ] **Step 3: Run the full gates**, as CI:
  - root: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`;
  - web-rs: fmt, clippy native and wasm, `cargo test`;
  - Python suites, the i18n lint, the baseline check, the fonts check;
  - the three size gates, with app Brotli reported against 1,152,461.
- [ ] **Step 4: Write the STATUS entry**. Cover what shipped, the measured sizes, the checks run and not run, and the review state ("ten catalogs machine-translated, unreviewed; ru, ko, zh-* need a native reader first"). Next step: plan 3 (game vocabulary for all shipped locales, spec D-L7).
- [ ] **Step 5: Commit** `feat(web-rs): Chinese and Korean use system CJK fonts` (the stacks, the STATUS entry, the `08-frontend.md` font paragraph).
