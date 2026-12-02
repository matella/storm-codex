# i18n Foundation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the runtime catalog layer, locale resolution, language chip, CI lint, locale-aware
formatting and per-script font layer, and prove them by moving one area's strings across — so that every
later area is a mechanical repeat and a new language is a catalog file.

**Architecture:** A hand-rolled runtime catalog in `storm-web-core`. English is `include_str!`-compiled
in as the always-present fallback; other locales are JSON fetched from an `i18n/` subdirectory beside
`fonts/`, which keeps them outside the top-level size gate. Locale resolution is a pure function over
`(query string, stored value, shipped manifest)` so it unit-tests natively; only the storage and fetch
edges are wasm. Changing language persists and reloads once, which keeps all ~969 call sites plain
`&str` expressions rather than closures.

**Tech Stack:** Rust 2021, Leptos 0.8 (CSR/wasm, Trunk), `serde_json`, `web-sys`/`js-sys`,
`gloo-net`; Fontsource woff2 subsets; `sh`/Python for the scanner and font vendoring.

**Spec:** `docs/specs/2026-12-01-i18n-and-first-run-design.md` (approved 2026-12-01)

## Scope — this is plan 1 of 5

The approved spec covers five subsystems. Each is a plan of its own and each ships working software.

| # | Plan | Spec decisions | Depends on |
|---|---|---|---|
| **1** | **i18n foundation — this plan** | D1, D2, D5, D8, D11, D12, baseline prerequisite | — |
| 2 | Server error codes | D3 (+ the `client-rs` check) | — |
| 3 | Game vocabulary: `locale` columns, `frfr` ingest, `dim_maps` | D4 | — |
| 4 | String extraction per area, incl. OBS bundles and the brief | D6, D9, D10 | 1 |
| 5 | The `/setup` wizard | D7 | 1 |

Plans 2 and 3 are independent of this one and can run in parallel. Plans 4 and 5 need the layer this
plan builds. Write each as it becomes next; do not write them ahead of their predecessor landing.

## Global Constraints

- **Rule no. 0:** a file carrying a contract (endpoint, migration, projection, event, page/route, env,
  CI, perf budget) may not change without its `docs/spec/` section changing **in the same commit**.
- App bundle ≤ **1,250,000 bytes Brotli**; `sources` and `overlay` ≤ **300,000 bytes gzip**. The
  spec's figures (1,118,011 / 262,565 / 217,757) were measured at `46bd1dc`; this branch is based on
  **`ca98204`**, three commits later, which includes a feature (#108). **Measure all three at the
  branch base before Task 4 and record them in the ledger**; those recorded numbers, not the spec's,
  are what later tasks report deltas against.
- **Never "fix" `scripts/check-web-rs-size.sh` to recurse into subdirectories.** Its top-level-only loop
  is what keeps catalogs and fonts outside the gate, and goal 1 of the spec depends on it.
- Docs, code comments, log and error messages, commit messages and UI copy are in **English**.
- Rust 2021+, strict clippy, typed errors (`thiserror`), **no `unwrap()` outside tests**.
- Leptos 0.8, CSR, wasm, Trunk. Already-applied SQL migrations are never edited.
- **Context7 was not authorised when the spec was drafted.** Before pinning any crate API, re-verify
  against current docs; if Context7 is still unavailable, say so rather than coding from memory.
- **Python tooling follows the project's existing pattern**, not pytest (which is not installed):
  tests live at `scripts/test_<name>.py`, use `unittest`, load the hyphenated script through
  `importlib.util.spec_from_file_location` (copy the preamble from `scripts/test_build_pages.py`), and
  run as `python3 -m unittest discover -s scripts -p 'test_<name>.py'`.
- Checks, run from the repo root unless stated: `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`; and in `web-rs/`: `cargo clippy -- -D warnings`, `cargo test`,
  `cargo clippy --target wasm32-unknown-unknown -- -D warnings`, and `trunk build --release` in
  `overlay`, `sources` and `app`.

## Review Focus

Five conditions the spec implies that no task's happy path exercises. Each has a test pinned to the task
that owns the code.

1. **`?lang=` carrying an unvalidated value** (`?lang=zh`, `?lang=../../fonts/x`, a 4 kB string). The
   locale code is interpolated into a fetch URL, so an unknown value must be rejected against the
   shipped manifest before any URL is built, never passed through. → Task 3.
2. **`localStorage` blocked or throwing** (private window, blocked site data). A write that silently
   fails must not trigger a reload, or the user clicks the chip and lands back on the same language
   forever. → Task 5.
3. **`fr.json` absent, 404, truncated or not an object.** The page must render English and stay usable;
   never a blank screen, never a panic. → Task 4.
4. **`t_args` given the wrong argument set** — a missing name, an extra name, a value containing `{` .
   Must not panic and must not drop surrounding text. → Task 2.
5. **A translated value that is the empty string.** Treated as missing, so the English string shows,
   rather than rendering an empty label. → Task 2.

---

## File Structure

| File | Responsibility |
|---|---|
| `web-rs/core/src/i18n.rs` | Create. `Locale`, `Catalog`, `t`/`t_args`/`plural`, locale resolution, the active-catalog cell. Pure logic native-testable; storage/fetch edges behind `cfg(target_arch = "wasm32")`. |
| `web-rs/core/i18n/en.json` | Create. The English catalog, `include_str!`-compiled into the layer. |
| `web-rs/app/i18n/fr.json` | Create. The French catalog, served as a static asset. |
| `web-rs/app/i18n/manifest.json` | Create. The locales actually shipped — drives the picker (D8). |
| `web-rs/core/src/net.rs` | Modify. Formatting follows the active locale (D11). |
| `web-rs/app/src/layout.rs:338` | Modify. The language chip in the top bar header. |
| `web-rs/app/fonts.css` | Modify (regenerate). Per-script `@font-face` rules, Cyrillic added. |
| `scripts/vendor-fonts.sh` | Create. Pinned, checksummed Fontsource downloads; regenerates `fonts.css`. |
| `scripts/prose-scan.py` | Create. One scanner serving both the baseline fixture and the CI lint. |
| `web-rs/tests/prose-baseline.txt` | Create. The committed English-text baseline from `46bd1dc`. |
| `web-rs/i18n-allowlist.txt` | Create. Areas not yet extracted; shrinks per PR (D10). |
| `scripts/gen-pseudo-locale.py` | Create. `qps` generator, dev artifact only. |
| `.github/workflows/ci.yml` | Modify. The lint step. |

---

## Task 1: The prose scanner and the text baseline

The spec's prerequisite: there is no regression net over ~969 strings, and criterion 4 needs one. There
is no browser job in CI, so the baseline is the **set of English prose reachable from the code**, which
is exactly what the D5 lint must compute anyway. One scanner, two consumers.

**Files:**
- Create: `scripts/prose-scan.py`
- Create: `web-rs/tests/prose-baseline.txt`
- Test: `scripts/test_prose_scan.py`

**Interfaces:**
- Consumes: nothing.
- Produces: `prose-scan.py --mode inventory <dir>...` prints **one raw prose string per line**, unique
  and sorted, to stdout — no hash, no prefix, no path, so the file diffs readably and Task 10 can
  compare it against catalog values directly. `--mode lint <dir>... --catalog <en.json> --allowlist <file>` exits
  non-zero with a report. Task 6 consumes the lint mode; Task 10 consumes the inventory mode.

- [ ] **Step 1: Write the failing test**

```python
# scripts/test_prose_scan.py — unittest, and the module is loaded through importlib
# because `prose-scan.py` has a hyphen. Copy the loader preamble from
# scripts/test_build_pages.py verbatim; it is the project's established pattern.

class TestLiterals(unittest.TestCase):
    def one(self, source: str) -> list[str]:
        with tempfile.TemporaryDirectory() as d:
            f = Path(d) / "a.rs"
            f.write_text(source, encoding="utf-8")
            return ps.literals(f)

    def test_extracts_prose_from_view_macro(self):
        got = self.one('view! { <p>"Hello world"</p> <b>{count}</b> }')
        self.assertEqual(got, ["Hello world"])

    def test_skips_non_prose_literals(self):
        # class names, hrefs, ids and route paths are not UI prose
        got = self.one('view! { <a class="ds-top" href="/hero" id="x">"Heroes"</a> }')
        self.assertEqual(got, ["Heroes"])

    def test_aria_label_and_title_are_prose(self):
        got = self.one('view! { <button aria-label="Help / what\'s new" title="Open help">"?"</button> }')
        self.assertEqual(sorted(got), ["Help / what\'s new", "Open help"])

    def test_collects_const_label_tables(self):
        got = self.one('const NAV: [(&str, &str); 1] = [("/live", "Live now")];')
        self.assertEqual(got, ["Live now"])
```

- [ ] **Step 2: Run the test to verify it fails**

Run: `python3 -m unittest discover -s scripts -p 'test_prose_scan.py' -v`
Expected: FAIL — `prose-scan.py` does not exist yet, so the importlib preamble raises.

- [ ] **Step 3: Implement `literals(path) -> list[str]` and the two modes in `scripts/prose-scan.py`**

Prose is a double-quoted Rust string literal that contains a space or is ≥ 3 characters **and** is not
in an attribute position (`class=`, `href=`, `id=`, `aria-*=` except `aria-label`, `node_ref=`), not a
format specifier, and not an `include_str!`/path argument. `aria-label` and `title` values **are**
prose. Decide attribute position lexically on the token preceding the literal; this is a lint, so a
false positive is fixed by the allowlist and a false negative by a later pass.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `python3 -m unittest discover -s scripts -p 'test_prose_scan.py' -v`
Expected: PASS, 4 tests, no warnings.

- [ ] **Step 5: Capture the baseline at the branch base (`ca98204`)**

The base is `ca98204`, **not** the spec's `46bd1dc`: three commits later, and one of them (#108, match
chat) adds UI and therefore prose. Capturing at `46bd1dc` would leave #108's strings invisible to the
lint. The branch base is already checked out, so nothing needs to be fetched or re-checked-out:

```bash
python3 scripts/prose-scan.py --mode inventory \
  web-rs/app/src web-rs/core/src web-rs/sources/src web-rs/overlay/src \
  > web-rs/tests/prose-baseline.txt
wc -l web-rs/tests/prose-baseline.txt
```

Expected: **2,451 lines** (measured; the figure every later task compares against). The spec's "969 in `app` + `core`" counted only literals inside `view!`
macros and attributes; it undercounts by roughly 1.9x, because `format!` strings, toast and error text
and `core/`'s const label tables are all user-visible prose too. Those belong in the baseline — spec
goal 2 is "every user-visible string", and a `view!`-only net would let a French UI ship with English
error messages. Three classes are **not** prose and are filtered out: HTML fragment literals,
PascalCase single tokens with no space, and CSS declaration strings. Record the exact number in the
commit message; it is the figure every later task is measured against. Run this **before** making any other edit, so
the file describes the base and nothing else.

- [ ] **Step 6: Commit**

```bash
git add scripts/prose-scan.py scripts/test_prose_scan.py web-rs/tests/prose-baseline.txt .github/workflows/ci.yml
git commit -m "test(web-rs): prose scanner and the English text baseline at ca98204"
```

---

## Task 2: The catalog layer

**Files:**
- Create: `web-rs/core/src/i18n.rs`
- Create: `web-rs/core/i18n/en.json`
- Modify: `web-rs/core/src/lib.rs` (add `pub mod i18n;`, alphabetically after `herodetail`)

**Interfaces:**
- Consumes: nothing.
- Produces:
  - `pub enum Locale { En, Fr }` with `pub fn code(self) -> &'static str` (`"en"` / `"fr"`) and
    `pub fn bcp47(self) -> &'static str` (`"en-GB"` / `"fr-FR"`).
  - `pub struct Catalog` with `pub fn from_json(s: &str) -> Result<Catalog, CatalogError>` and
    `pub fn get(&self, key: &str) -> Option<&str>`.
  - `pub fn t(key: &str) -> String`, `pub fn t_args(key: &str, args: &[(&str, &str)]) -> String`,
    `pub fn plural(n: i64, locale: Locale) -> &'static str` returning `"one"` or `"other"`.
  - `pub const RELEASE_LOCALES: &[Locale] = &[Locale::En, Locale::Fr]` — the locales a release build
    ships. Task 4 tests `manifest.json` against it; Task 7 adds a debug-only locale beside it.
  - `pub fn set_active(locale: Locale, catalog: Option<Catalog>)` — Task 4 calls it after the fetch —
    and `pub fn active() -> Locale`, which Task 8 formats against.

- [ ] **Step 1: Write the failing tests**

```rust
// in web-rs/core/src/i18n.rs, #[cfg(test)] mod tests
#[test]
fn falls_back_to_english_per_key() {
    set_active(Locale::Fr, Some(Catalog::from_json(r#"{"a":"Aa"}"#).unwrap()));
    assert_eq!(t("a"), "Aa");
    assert_eq!(t("nav.live"), english("nav.live")); // present in en.json, absent from fr
}

#[test]
fn empty_translation_counts_as_missing() {
    set_active(Locale::Fr, Some(Catalog::from_json(r#"{"nav.live":""}"#).unwrap()));
    assert_eq!(t("nav.live"), english("nav.live"));
}

#[test]
fn unknown_key_renders_the_key_itself() {
    assert_eq!(t("no.such.key"), "no.such.key");
}

#[test]
fn substitutes_named_placeholders() {
    // en.json: "matches.other" = "{count} matches on {map}"
    assert_eq!(
        t_args("matches.other", &[("count", "12"), ("map", "Braxis")]),
        "12 matches on Braxis"
    );
}

#[test]
fn missing_arg_leaves_the_placeholder_and_keeps_surrounding_text() {
    assert_eq!(t_args("matches.other", &[("count", "12")]), "12 matches on {map}");
}

#[test]
fn extra_args_are_ignored_and_values_are_not_rescanned() {
    assert_eq!(
        t_args("matches.other", &[("count", "{map}"), ("map", "Braxis"), ("zz", "x")]),
        "{map} matches on Braxis"
    );
}

#[test]
fn french_plural_puts_zero_and_one_in_one() {
    for (n, want) in [(0, "one"), (1, "one"), (2, "other")] {
        assert_eq!(plural(n, Locale::Fr), want);
    }
}

#[test]
fn english_plural_puts_zero_in_other() {
    for (n, want) in [(0, "other"), (1, "one"), (2, "other")] {
        assert_eq!(plural(n, Locale::En), want);
    }
}

#[test]
fn malformed_catalog_json_is_an_error_not_a_panic() {
    assert!(Catalog::from_json("{").is_err());
    assert!(Catalog::from_json("[]").is_err());          // not an object
    assert!(Catalog::from_json(r#"{"a":1}"#).is_err());  // value not a string
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cd web-rs && cargo test -p storm-web-core i18n`
Expected: FAIL, module `i18n` not found.

- [ ] **Step 3: Implement the layer in `web-rs/core/src/i18n.rs`**

English is `include_str!("../i18n/en.json")`, parsed once into a `OnceLock<Catalog>`; the active locale
and its optional catalog live in a `RwLock`-free single-threaded cell (wasm is single-threaded — use
`thread_local!` with `RefCell`, not `static mut`). `t` resolves active → English → the key itself.
Substitution is a single left-to-right pass over the template that copies text and, at each `{name}`,
appends the matching argument's value verbatim; values are never rescanned, which is what makes test
`extra_args_are_ignored_and_values_are_not_rescanned` pass. Add `fn english(key: &str) -> &'static str`
for the tests.

- [ ] **Step 4: Seed `web-rs/core/i18n/en.json`**

The keys this plan needs, flat and dot-namespaced: `nav.*` for the top-bar labels in `layout.rs`;
`matches.one` = `"{count} match on {map}"` and `matches.other` = `"{count} matches on {map}"` — pinned
verbatim, because this task's own tests assert on that exact text; and `lang.en` / `lang.fr` (`"English"`, `"Français"` — a language is
always named in its own language, never translated). Plus `error.generic` =
`"Something went wrong ({code})"` for the D3 consumer in plan 2.

- [ ] **Step 5: Run the tests to verify they pass**

Run: `cd web-rs && cargo test -p storm-web-core i18n && cargo clippy -- -D warnings`
Expected: PASS, no warnings.

- [ ] **Step 6: Commit**

```bash
git add web-rs/core/src/i18n.rs web-rs/core/src/lib.rs web-rs/core/i18n/en.json
git commit -m "feat(web-rs): runtime catalog layer with per-key English fallback"
```

---

## Task 3: Locale resolution

**Files:**
- Modify: `web-rs/core/src/i18n.rs`

**Interfaces:**
- Consumes: `Locale` from Task 2; `net::search()`, `net::storage_get`/`storage_set` (wasm only).
- Produces:
  - `pub const LANG_KEY: &str = "lang";`
  - `pub fn resolve_locale(search: &str, stored: Option<&str>, shipped: &[Locale]) -> Locale` — pure,
    native-testable, mirroring `net::skin_from_search`'s shape.
  - `pub fn store_locale(l: Locale) -> bool` (wasm) — `false` when the write did not stick.

- [ ] **Step 1: Write the failing tests**

```rust
const SHIPPED: &[Locale] = &[Locale::En, Locale::Fr];

#[test]
fn query_beats_storage_beats_default() {
    assert_eq!(resolve_locale("?lang=fr", None, SHIPPED), Locale::Fr);
    assert_eq!(resolve_locale("?lang=en", Some("fr"), SHIPPED), Locale::En);
    assert_eq!(resolve_locale("", Some("fr"), SHIPPED), Locale::Fr);
    assert_eq!(resolve_locale("", None, SHIPPED), Locale::En);
}

#[test]
fn a_locale_not_shipped_is_refused() {
    // D8: a locale with no catalog is never offered, and never accepted either
    assert_eq!(resolve_locale("?lang=fr", None, &[Locale::En]), Locale::En);
}

#[test]
fn hostile_and_unknown_lang_values_fall_back_to_english() {
    for s in [
        "?lang=zh",
        "?lang=../fonts/x",
        "?lang=%2e%2e%2ffr",
        "?lang=fr%00",
        "?lang=FR..",
        "?lang=",
        "?lang=en+fr",
        "?other=1&lang=nope",
    ] {
        assert_eq!(resolve_locale(s, None, SHIPPED), Locale::En, "{s}");
    }
    let long = format!("?lang={}", "f".repeat(4096));
    assert_eq!(resolve_locale(&long, None, SHIPPED), Locale::En);
}

#[test]
fn a_corrupt_stored_value_falls_back_to_english() {
    assert_eq!(resolve_locale("", Some("../../x"), SHIPPED), Locale::En);
}

#[test]
fn lang_is_matched_as_a_whole_parameter_not_a_substring() {
    assert_eq!(resolve_locale("?mylang=fr", None, SHIPPED), Locale::En);
    assert_eq!(resolve_locale("?x=1&lang=fr&y=2", None, SHIPPED), Locale::Fr);
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cd web-rs && cargo test -p storm-web-core resolve_locale`
Expected: FAIL, `resolve_locale` not found.

- [ ] **Step 3: Implement `resolve_locale` and `store_locale`**

Resolution is **matching against `shipped`, not parsing**: split the query on `&`, take the pair whose
key is exactly `lang`, and compare its raw value against each shipped locale's `code()`. Anything that
does not equal a shipped code — unknown, encoded, padded, empty, oversized — yields `Locale::En`. No
percent-decoding, no normalisation, no case folding: an exact match is the whole rule, and it is what
guarantees Task 4 can never build a URL from attacker-controlled text. Review Focus 1.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cd web-rs && cargo test -p storm-web-core resolve_locale`
Expected: PASS, including every hostile value.

- [ ] **Step 5: Commit**

```bash
git add web-rs/core/src/i18n.rs
git commit -m "feat(web-rs): locale resolution from query and storage, matched against shipped catalogs"
```

---

## Task 4: Fetch the French catalog at startup

**Files:**
- Modify: `web-rs/core/src/i18n.rs`
- Create: `web-rs/app/i18n/fr.json`, `web-rs/app/i18n/manifest.json`
- Modify: `web-rs/app/index.html` (add `<link data-trunk rel="copy-dir" href="i18n" />` beside `fonts`)
- Modify: `web-rs/app/src/main.rs` (await the catalog before mount)

**Interfaces:**
- Consumes: `resolve_locale`, `set_active`, `Catalog::from_json`.
- Produces: `pub async fn load_active_catalog(l: Locale) -> Locale` — fetches
  `<public_url>i18n/<code>.json`, installs it, and returns the locale actually in force (`En` on any
  failure). `pub fn shipped() -> &'static [Locale]`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn catalog_url_is_built_only_from_a_shipped_code() {
    assert_eq!(catalog_url(Locale::Fr), "/v2/app/i18n/fr.json");
    assert_eq!(catalog_url(Locale::En), "/v2/app/i18n/en.json");
}

#[test]
fn a_failed_or_malformed_fetch_leaves_english_active() {
    // install_fetched is the seam the async fetch calls; None = network failure
    assert_eq!(install_fetched(Locale::Fr, None), Locale::En);
    assert_eq!(install_fetched(Locale::Fr, Some("{")), Locale::En);
    assert_eq!(install_fetched(Locale::Fr, Some("[]")), Locale::En);
    assert_eq!(install_fetched(Locale::Fr, Some(r#"{"nav.live":"En direct"}"#)), Locale::Fr);
    assert_eq!(t("nav.live"), "En direct");
}

#[test]
fn manifest_matches_the_release_locales() {
    // RELEASE_LOCALES, not shipped(): Task 7 adds a debug-only locale to shipped(), and the
    // manifest describes what a release ships.
    let m: Vec<String> = serde_json::from_str(include_str!("../../app/i18n/manifest.json")).unwrap();
    let mut want: Vec<String> = RELEASE_LOCALES.iter().map(|l| l.code().to_string()).collect();
    want.sort();
    let mut got = m.clone(); got.sort();
    assert_eq!(got, want);
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cd web-rs && cargo test -p storm-web-core i18n`
Expected: FAIL, `catalog_url` and `install_fetched` not found.

- [ ] **Step 3: Implement the fetch, with `install_fetched` as the testable seam**

`catalog_url` formats `Locale::code()`, which Task 3 guarantees is one of a fixed set of `&'static str`
— so no caller-supplied text ever reaches the URL. `install_fetched` is the whole decision: parse, and
on any error keep English and return `Locale::En`. `load_active_catalog` is the thin wasm wrapper doing
the `gloo-net` GET. Review Focus 3.

- [ ] **Step 4: Write `fr.json` and `manifest.json`, and wire `main.rs`**

`fr.json` translates every key seeded in Task 2. `manifest.json` is `["en","fr"]`. In `main.rs`, resolve
the locale, `await load_active_catalog`, then mount — the fetch is a local static asset, so the wait is
a few milliseconds and avoids an English flash. If this measurably delays first paint, fall back to the
builder's option in the spec: mount on English and swap.

- [ ] **Step 5: Run the checks**

Run, in `web-rs/`: `cargo test -p storm-web-core i18n`, `cargo clippy -- -D warnings`,
`cargo clippy --target wasm32-unknown-unknown -- -D warnings`, then `cd app && trunk build --release`.
Then from the root: `SIZE_CODEC=br sh scripts/check-web-rs-size.sh web-rs/dist/app 1250000`.
Expected: tests PASS; `ls web-rs/dist/app/i18n/` lists both catalogs; the size figure is **within a few
hundred bytes of 1,118,011** — proof the catalogs sit outside the gate.

- [ ] **Step 6: Commit**

```bash
git add web-rs/core/src/i18n.rs web-rs/app/i18n web-rs/app/index.html web-rs/app/src/main.rs
git commit -m "feat(web-rs): fetch the French catalog from i18n/, English on any failure"
```

---

## Task 5: The language chip

**Files:**
- Modify: `web-rs/app/src/layout.rs:338` (beside the `ds-help` button, before `ds-live`)
- Modify: `web-rs/app/ds.css`

**Interfaces:**
- Consumes: `i18n::{shipped, store_locale, Locale, t}`.
- Produces: nothing for later tasks.

- [ ] **Step 1: Write the failing test**

```rust
// web-rs/core/src/i18n.rs tests — the decision, not the markup
#[test]
fn switching_without_working_storage_does_not_ask_for_a_reload() {
    // Review Focus 2: a write that cannot stick must not reload, or the chip loops forever
    assert_eq!(switch_outcome(Locale::Fr, false), SwitchOutcome::Blocked);
    assert_eq!(switch_outcome(Locale::Fr, true), SwitchOutcome::Reload);
}

#[test]
fn switching_to_the_active_locale_does_nothing() {
    set_active(Locale::En, None);
    assert_eq!(switch_outcome(Locale::En, true), SwitchOutcome::NoChange);
}
```

- [ ] **Step 2: Run the test to verify it fails**

Run: `cd web-rs && cargo test -p storm-web-core switch_outcome`
Expected: FAIL, `switch_outcome` not found.

- [ ] **Step 3: Implement `switch_outcome(target, stored_ok) -> SwitchOutcome` in `i18n.rs`**

`pub enum SwitchOutcome { NoChange, Reload, Blocked }`. The chip calls `store_locale` then
`switch_outcome`, and only reloads on `Reload` (`window().location().reload()`). On `Blocked` it leaves
the chip on the active language and sets `title` to `t("lang.blocked")`. Add **both** `lang.blocked` and
`lang.switch` (used in step 4) to `en.json` **and** `fr.json` — Task 6's key-presence check covers every
file, allowlisted or not, so a key used here and missing from either catalog fails CI.

- [ ] **Step 4: Add the chip to the header**

A `<span class="ds-lang">` holding one `<button>` per `shipped()` locale, labelled with the locale's
own `code()` uppercased (`EN` / `FR`), `aria-pressed` on the active one, and an `aria-label` of
`t("lang.switch")`. Style it in `ds.css` to match `.ds-live`'s weight — it sits next to it.

- [ ] **Step 5: Run the checks and look at it**

Run, in `web-rs/`: `cargo test -p storm-web-core`, both clippy targets, `cd app && trunk build --release`.
Then start the dev server and confirm by hand: the chip shows `EN FR`; clicking `FR` reloads once into
French; reloading again stays French; `?lang=en` overrides it for that load; a private window still
renders and the chip does not loop.
Expected: all of the above.

- [ ] **Step 6: Commit**

```bash
git add web-rs/core/src/i18n.rs web-rs/app/src/layout.rs web-rs/app/ds.css
git commit -m "feat(web-rs): language chip in the top bar, persisting and reloading once"
```

---

## Task 6: The CI lint

**Files:**
- Modify: `scripts/prose-scan.py` (the `lint` mode)
- Create: `web-rs/i18n-allowlist.txt`
- Modify: `.github/workflows/ci.yml` (a step after the existing size checks, around line 167)
- Test: `scripts/test_prose_scan.py`

**Interfaces:**
- Consumes: `literals()` from Task 1; `en.json`, `fr.json`.
- Produces: the gate every PR in plan 4 shrinks by one line.

- [ ] **Step 1: Write the failing tests**

```python
# scripts/test_prose_scan.py, a second unittest.TestCase beside TestLiterals.
# Each builds a temp tree and asserts on lint()'s return: (exit_code, [messages]).
def test_lint_passes_when_the_file_is_allowlisted(self): ...        # exit 0
def test_lint_fails_on_an_unwrapped_literal_outside_the_allowlist(self): ...  # exit 1
def test_lint_fails_on_a_key_used_in_a_view_but_absent_from_en(self): ...     # exit 1
def test_lint_fails_on_a_key_in_en_but_missing_from_fr(self): ...             # exit 1
def test_lint_reports_every_failure_not_just_the_first(self): ...   # 3 messages, not 1
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `python3 -m unittest discover -s scripts -p 'test_prose_scan.py' -v`
Expected: the four `TestLiterals` tests still pass; the five new lint tests FAIL.

- [ ] **Step 3: Implement the `lint` mode**

Three independent checks, all reported before exiting non-zero: unwrapped literals in non-allowlisted
files; `t(...)`/`t_args(...)` keys absent from `en.json`; keys in `en.json` absent from `fr.json`. The
allowlist is one path prefix per line with a comment naming the plan-4 area that will remove it.

- [ ] **Step 4: Seed the allowlist and add the CI step**

Seed it with every area except the one Task 10 extracts. In `ci.yml`:

```yaml
      - name: prose scanner tests (scripts/prose-scan.py)
        run: python3 -m unittest discover -s scripts -p 'test_prose_scan.py'
      - name: i18n lint
        run: python3 scripts/prose-scan.py --mode lint web-rs/app/src web-rs/core/src
             web-rs/sources/src web-rs/overlay/src
             --catalog web-rs/core/i18n/en.json --translation web-rs/app/i18n/fr.json
             --allowlist web-rs/i18n-allowlist.txt
```

Put the test step beside the existing `test_build_pages.py` / `test_release_notes.py` steps (ci.yml
lines 29-32), and the lint step after the size budgets.

- [ ] **Step 5: Run the tests and the lint itself**

Run: `python3 -m unittest discover -s scripts -p 'test_prose_scan.py' -v` then the lint command above.
Expected: tests PASS; the lint exits 0 against the seeded allowlist.

- [ ] **Step 6: Commit**

```bash
git add scripts/prose-scan.py scripts/test_prose_scan.py web-rs/i18n-allowlist.txt .github/workflows/ci.yml
git commit -m "ci(web-rs): lint unwrapped prose and catalog key parity"
```

---

## Task 7: The `qps` pseudo-locale

**Files:**
- Create: `scripts/gen-pseudo-locale.py`
- Test: `scripts/test_gen_pseudo_locale.py`

**Interfaces:**
- Consumes: `en.json`.
- Produces: `web-rs/app/i18n/qps.json`, **git-ignored**, generated on demand for manual layout checks.

- [ ] **Step 1: Write the failing tests**

```python
# scripts/test_gen_pseudo_locale.py — unittest, same importlib preamble
class TestPseudo(unittest.TestCase):
    def test_wraps_in_brackets_and_pads_to_about_130_percent(self):
        out = gen.pseudo("Heroes")
        self.assertTrue(out.startswith("[") and out.endswith("]"))
        self.assertTrue(1.25 <= (len(out) - 2) / len("Heroes") <= 1.45)

    def test_placeholders_survive_untouched(self):
        self.assertIn("{count}", gen.pseudo("{count} matches"))
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `python3 -m unittest discover -s scripts -p 'test_gen_pseudo_locale.py' -v`
Expected: FAIL.

- [ ] **Step 3: Implement `pseudo(s)` and the file generator**

Accent the letters outside `{...}` runs, pad with repeated vowels to ~130%, wrap in brackets. Add
`web-rs/app/i18n/qps.json` to `.gitignore`.

`shipped()` returns `&[Locale]`, so `qps` needs a variant: add `Locale::Qps` with `code() == "qps"` and
`bcp47() == "en-GB"`, the variant itself gated on `#[cfg(debug_assertions)]`. `shipped()` returns
`RELEASE_LOCALES` in a release build and `RELEASE_LOCALES` plus `Qps` under `debug_assertions`;
`manifest.json` and Task 4's test stay bound to `RELEASE_LOCALES` and do not change. A release build therefore cannot name it, cannot resolve `?lang=qps`
(Task 3 matches against `shipped()`), and cannot offer it in the chip — which is what "never in a
release build" means in D5. Extend Task 3's `a_locale_not_shipped_is_refused` test with `?lang=qps`
against a release-shaped `shipped()` to pin it.

- [ ] **Step 4: Run the tests and generate once**

Run: `python3 -m unittest discover -s scripts -p 'test_gen_pseudo_locale.py' -v` then
`python3 scripts/gen-pseudo-locale.py`
Expected: PASS; `web-rs/app/i18n/qps.json` exists and `git status` does not list it.

- [ ] **Step 5: Commit**

```bash
git add scripts/gen-pseudo-locale.py scripts/test_gen_pseudo_locale.py .gitignore web-rs/core/src/i18n.rs
git commit -m "test(web-rs): qps pseudo-locale generator for manual layout checks"
```

---

## Task 8: Locale-aware number, date and time formatting

**Files:**
- Modify: `web-rs/core/src/net.rs:82-87` (`fmt_n`), `:149-156` (`fmt_time`), `:451` (`hhmm`),
  `:461` (`long_date`), `:476` (`fmt_date_short`), `:489` (`date_block`), `:330-336`

**Interfaces:**
- Consumes: `i18n::Locale::bcp47()`.
- Produces: nothing new; the existing signatures are unchanged.

The mapping itself (`Locale::En.bcp47() == "en-GB"`, not `en-US`) is already pinned by Task 2. What is
untested is that `net.rs` *consults* it, and `net.rs` is wasm-only, so the check is a grep plus a
rendered comparison rather than a unit test. Steps 1 and 2 are therefore a guard, not a red/green pair.

- [ ] **Step 1: Write the guard test**

```rust
// web-rs/core/src/i18n.rs tests — fails if anyone reintroduces a hardcoded locale in net.rs
#[test]
fn net_rs_holds_no_hardcoded_locale() {
    let src = include_str!("net.rs");
    assert!(!src.contains("\"fr-FR\""), "net.rs still hardcodes fr-FR");
    assert!(!src.contains("\"en-GB\""), "net.rs still hardcodes en-GB");
}
```

- [ ] **Step 2: Run it to verify it fails**

Run: `cd web-rs && cargo test -p storm-web-core net_rs_holds_no_hardcoded_locale`
Expected: FAIL on both assertions — there are six such literals today.

- [ ] **Step 3: Replace every hardcoded locale string in `net.rs` with `active().bcp47()`**

Six call sites, all currently literal `"fr-FR"` or `"en-GB"`. This is the change that makes English
number formatting switch from French grouping to British — intended, and the reason criterion 4 exempts
it.

- [ ] **Step 4: Run the checks**

Run, in `web-rs/`: `cargo test -p storm-web-core`, `cargo clippy -- -D warnings`,
`cargo clippy --target wasm32-unknown-unknown -- -D warnings`.
Expected: the guard test now PASSES and no warnings — the only BCP 47 strings left in the crate are the
two in `i18n.rs`.

- [ ] **Step 5: Commit**

```bash
git add web-rs/core/src/net.rs
git commit -m "fix(web-rs): format numbers, dates and times in the active locale"
```

---

## Task 9: The per-script font layer, with Cyrillic

**Files:**
- Create: `scripts/vendor-fonts.sh`
- Modify: `web-rs/app/fonts.css` (regenerated), `web-rs/app/fonts/` (new woff2 files)

**Interfaces:**
- Consumes: nothing.
- Produces: `sh scripts/vendor-fonts.sh` — reproducible, checksum-verified vendoring; adding a script
  later is a data change in this script.

- [ ] **Step 1: Write the vendoring script**

Pinned Fontsource versions, resolved 2026-12-01: **`noto-sans@5.3.0`**, **`oswald@5.3.0`**,
**`jetbrains-mono@5.3.0`** (corrected during execution: `v42`/`v57`/`v24` are the Fontsource API's
*typeface* versions and 404 on the CDN, which serves npm package versions). Fetch from
`https://cdn.jsdelivr.net/fontsource/fonts/<font>@<version>/cyrillic-<weight>-normal.woff2`, write a
`fonts/SHA256SUMS` manifest, and **fail on any checksum mismatch**. The script also regenerates
`fonts.css` from a table of (family, weight, subset, file) so nobody hand-edits it — the existing header
already says "Generated once, do not edit."

The Cyrillic mapping, chosen in D12:

| Nexus Codex family | Weights in use | Cyrillic face | Files |
|---|---|---|---|
| Figtree (body) | 400, 500, 600 | **Noto Sans** | `noto-sans-cyrillic-{400,500,600}-normal.woff2` |
| Big Shoulders Display (headings) | 600, 800, 900 | **Oswald** (condensed) | `oswald-cyrillic-{600,700}-normal.woff2`; 800 and 900 both map to 700 |
| JetBrains Mono | 400, 600 | **JetBrains Mono** itself | `jetbrains-mono-cyrillic-{400,600}-normal.woff2` |

Range: `unicode-range: U+0301,U+0400-045F,U+0490-0491,U+04B0-04B1,U+2116;` declared under the **existing
`font-family` names**, so no component changes.

- [ ] **Step 2: Run it and verify the weight it adds**

Run: `sh scripts/vendor-fonts.sh && du -sh web-rs/app/fonts && sha256sum -c web-rs/app/fonts/SHA256SUMS`
Expected: 7 new files, directory grows from 220 kB to roughly **272 kB**, all checksums OK.

- [ ] **Step 3: Verify the bundle gate is untouched**

Run: `cd web-rs/app && trunk build --release` then from the root
`SIZE_CODEC=br sh scripts/check-web-rs-size.sh web-rs/dist/app 1250000`.
Expected: the figure is **unchanged from Task 4's** — fonts live in a subdirectory, so none of this
counts. This is acceptance criterion 8's second half.

- [ ] **Step 4: Confirm the faces actually render**

Generate `qps.json` with Cyrillic text substituted for a few keys, load the app with `?lang=qps`, and
check in devtools that the computed font for body text is Noto Sans and for an `<h1>` is Oswald — not a
system fallback. Acceptance criterion 8's first half.

- [ ] **Step 5: Commit**

```bash
git add scripts/vendor-fonts.sh web-rs/app/fonts web-rs/app/fonts.css
git commit -m "feat(web-rs): per-script font layer with the Cyrillic faces vendored"
```

---

## Task 10: Extract the first area, and the docs

Proves the whole layer against real code and sets the pattern every plan-4 PR repeats. The area is
**the navigation label tables in `web-rs/core/src/route.rs`** — `NAV`, `NAV_STATS` and `NAV_TOOLS`
(lines 283-304), which `layout.rs` renders. 31 strings, every one a genuine UI label.

**Scope corrected during execution (ruling R29).** The plan originally named `layout.rs` and described
"the `NAV` const label table plus the inline nav labels". Two errors: the tables live in `route.rs`,
not `layout.rs`; and measuring `layout.rs` by removing it from the allowlist shows 43 findings of
which roughly 20 are **not prose** — `onboarding_done` and `whatsnew_seen` (storage keys),
`(prefers-reduced-motion: reduce)` (a media query), `a[href]` and `.ds-navgroup` (CSS selectors),
`click`/`download`/`open`/`Escape` (DOM names), and class strings built inside closures.

D10 assumed an area is either fully wrapped or fully exempt; a mixed file cannot be cleared, because
wrapping `onboarding_done` in `t()` is absurd and leaving it unwrapped pins the file to the allowlist.
Solving that needs either `NON_PROSE_FNS` extended with the DOM/storage API surface, or closure-aware
attribute detection — **a prerequisite for plan 4's first mixed area**, and out of scope here.
`route.rs` has no such noise, so it proves the layer without inventing a suppression mechanism at the
end of a plan.

**Files:**
- Modify: `web-rs/app/src/layout.rs`, `web-rs/core/i18n/en.json`, `web-rs/app/i18n/fr.json`,
  `web-rs/i18n-allowlist.txt`
- Modify: `docs/spec/08-frontend.md`

**Interfaces:**
- Consumes: everything above.
- Produces: the worked example plan 4 follows.

- [ ] **Step 1: Move the nav labels into the catalogs**

`NAV`'s `&'static str` labels become keys; the render site calls `t(key)`. Keys follow `nav.<slug>`.
Every English value is copied **verbatim** from the current source — no rewording, which is what keeps
the baseline comparison meaningful.

- [ ] **Step 2: Remove `layout.rs` from the allowlist and run the lint**

Run: the lint command from Task 6.
Expected: exits 0 — no unwrapped prose left in `layout.rs`, every new key in both catalogs.

- [ ] **Step 3: Verify the English text is unchanged against the baseline**

Run:
```bash
python3 scripts/prose-scan.py --mode inventory web-rs/app/src web-rs/core/src \
  web-rs/sources/src web-rs/overlay/src > .superpowers/after.txt
python3 scripts/prose-baseline-check.py
```

`scripts/prose-baseline-check.py` **does not exist yet** — the plan introduced the name without
assigning it to a task. Create it here: read `web-rs/tests/prose-baseline.txt`, read the live
inventory, read `en.json`'s values, and print the baseline strings present in neither. Exit non-zero
if any are missing, so it can serve as a check rather than a report.

Note the baseline was captured at `ca98204` before `i18n.rs` existed, so the live inventory carries a
handful of lines the baseline lacks. That direction is expected and harmless — the check looks only
for strings that went **missing**.
Expected: **`lost: []`** — every English string still reachable, now from the catalog. Acceptance
criterion 4 for this area.

- [ ] **Step 4: Run the full check set**

Run, from the root: `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`;
in `web-rs/`: `cargo clippy -- -D warnings`, `cargo clippy --target wasm32-unknown-unknown -- -D warnings`,
`cargo test`, and `trunk build --release` in `overlay`, `sources` and `app`; then all three size gates.
Expected: everything green; report the app Brotli figure as a delta against **1,118,011**, and
`sources` / `overlay` against **262,565** and **217,757**.

- [ ] **Step 5: Update `docs/spec/08-frontend.md` in this commit (Rule no. 0)**

The sections this plan changes the contract of: **UI language is no longer "English"** (English and
French, picked per browser, `lang` in `localStorage`, `?lang=` override, reload on change); the i18n
layer and the `i18n/` asset subdirectory and **why the size gate does not see it**; the per-script font
layer and the Cyrillic faces; the language chip in the top bar; the new bundle figures. The `/setup`
route belongs to plan 5 and is not documented here.

- [ ] **Step 6: Commit**

```bash
git add web-rs/app/src/layout.rs web-rs/core/i18n/en.json web-rs/app/i18n/fr.json \
        web-rs/i18n-allowlist.txt docs/spec/08-frontend.md
git commit -m "feat(web-rs): translate the top-bar navigation, first area off the allowlist"
```

---

## Done when

- The language chip switches the app between English and French and the choice survives a reload.
- `?lang=` honours only shipped locales and refuses everything else, proven by Task 3's hostile-value test.
- A missing or malformed `fr.json` renders English, proven by Task 4's test.
- The CI lint is green and the allowlist has one fewer entry than it started with.
- All three size gates green, the app figure within a few hundred bytes of **1,118,011**.
- `docs/spec/08-frontend.md` matches what the code does.
