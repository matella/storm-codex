# More UI languages — amendment to the i18n design

Status: **draft, awaiting operator approval.** Date: 2026-12-03.
Amends `docs/specs/2026-12-01-i18n-and-first-run-design.md` (approved 2026-12-01), referred to below as
"the i18n spec". Everything this document does not change stays as approved there.

## Intent

The operator asked for "as many languages as you can" (2026-12-03). The i18n spec lists "any locale beyond
`enus` and `frfr` in this release" as a non-goal, so adding them is a scope change and needs this
amendment.

"As many as we can" has a natural ceiling: **the 12 locales of the HotsPatchNotes dataset**. Past them, hero,
talent, battleground and patch names would have no translation, and the UI would be half one language and
half English on every page that names a hero. So this amendment adds the ten dataset locales that do not
ship yet:

| UI code | Language (endonym, as shown in the picker) | Dataset locale | Formatting tag | Script |
|---|---|---|---|---|
| `de` | Deutsch | `dede` | `de-DE` | Latin |
| `es` | Español (España) | `eses` | `es-ES` | Latin |
| `es-MX` | Español (México) | `esmx` | `es-MX` | Latin |
| `it` | Italiano | `itit` | `it-IT` | Latin |
| `pl` | Polski | `plpl` | `pl-PL` | Latin |
| `pt-BR` | Português (Brasil) | `ptbr` | `pt-BR` | Latin |
| `ru` | Русский | `ruru` | `ru-RU` | Cyrillic |
| `ko` | 한국어 | `kokr` | `ko-KR` | Hangul |
| `zh-Hans` | 简体中文 | `zhcn` | `zh-CN` | Han (simplified) |
| `zh-Hant` | 繁體中文 | `zhtw` | `zh-TW` | Han (traditional) |

UI codes are BCP 47 tags, used as catalog file stems and `?lang=` values; English and French keep `en` and `fr`.

## Who translates, and what that means

The operator maintains French. **Nobody maintains the other ten.** Their first translation is produced by
the AI agent and is unreviewed; German, Spanish, Italian, Portuguese and Polish are likely serviceable,
Russian, Korean and both Chinese catalogs need a native reader before they can be called good. The design
therefore has to stay honest and cheap when a catalog is incomplete or imperfect, and must not make every
future PR translate ten languages (the i18n spec's anti-goal).

## Goals

1. All twelve dataset locales are selectable, and each renders its UI strings, its game vocabulary (once
   plan 3 lands) and its number and date formats.
2. A new string never blocks a merge on ten translations: a missing key falls back to English, as the
   lookup already does.
3. A translation that is present is **structurally correct, provable in CI**: same placeholders as English,
   the plural categories its language needs, no key English does not have.
4. No size contract moves: app ≤ 1.25 MB Brotli, `sources` / `overlay` ≤ 300 kB gzip, at full extraction
   and with twelve locales.

## Non-goals

- Locales beyond the dataset's twelve.
- Professional or native review of the ten new catalogs — wanted, but outside what an agent can provide.
  Recorded per catalog (D-L6).
- Right-to-left scripts (none of the twelve needs one).
- A translation platform or contributor workflow (unchanged from the i18n spec).

## Anti-goals

- A plan-4 extraction PR that cannot merge until ten catalogs are updated.
- A Chinese or Korean user downloading several megabytes of fonts their system already has.
- An OBS overlay that flashes English on stream before switching language.

## Decisions

### D-L1 — Two tiers of catalog: maintained and best-effort

- **Maintained:** `en` (the reference) and `fr`. The i18n spec's lint rule stands for them: a key in `en.json`
  missing from `fr.json` fails CI.
- **Best-effort:** the ten new catalogs. A missing key is **reported, not failed**: the lint prints each
  catalog's coverage (keys present / keys in `en.json`). At runtime the existing lookup order — active
  catalog, then English — covers the gap.
- **Every catalog, both tiers, fails CI on:** a key absent from `en.json` (except plural forms, below); a
  value whose `{placeholders}` differ from the English value's; a plural key with a category the language
  does not use, or a used category missing when the key's other forms are present.
- The tier lives in `web-rs/i18n/manifest.json`, which becomes a list of objects
  (`{"code": "de", "tier": "best-effort"}`), so moving a language to maintained is a one-word change once
  someone owns it.

### D-L2 — Plural categories per language

`plural(n, locale)` returns `one`/`other` today. It gains the CLDR categories the new languages need, for
integers only (the app pluralises counts):

| Languages | Categories |
|---|---|
| de, es, es-MX, it, pt-BR | `one`, `other` (`pt-BR` treats 0 and 1 as `one`, like French) |
| pl | `one`, `few`, `many` |
| ru | `one`, `few`, `many` |
| ko, zh-Hans, zh-Hant | `other` only |

A plural key is the English base plus the category (`matches.one`, `matches.few`…); a catalog may carry
categories English does not have when its language needs them, which is the one exception to "no key
absent from `en.json`". The rules are written by hand from CLDR, with a test table per language. No new
dependency. CLDR's `many` for exact millions in Spanish, Italian, Portuguese and French is folded into
`other`, as French already does: the app never counts that high.

### D-L3 — The language picker becomes a list

The chip renders one button per shipped language; twelve do not fit the top bar. It becomes a **native
`<select>`** labelled "Language", options in endonyms, in the order of the table above (English first).
Native because it is accessible on every input method for free and costs no wasm. The switch behaviour is
unchanged: persist, reload once, clear a `?lang=` override, show the `role="status"` notice on failure.

The endonyms are `lang.*` keys holding the same value in every catalog, and the lint accepts that (a
language's own name is not translated).

### D-L4 — The OBS bundles fetch a per-bundle catalog, awaited before first render

**This reverses D6 and the matching non-goal of the i18n spec.** D6 compiles English and French into
`sources` and `overlay`. STATUS (plan 1) already measured that, at full extraction, English alone is
~44 kB gzip against ~36.6 kB of headroom in `sources` — D6 breaks the 300 kB contract even with two
languages, and twelve compiled in is not close.

Instead:

- English stays compiled into each bundle, as in the app, and is the fallback.
- The build emits, per bundle and per locale, a **catalog subset holding only the keys that bundle uses**
  (`i18n/obs/<bundle>/<code>.json`, outside the size gate like the app's catalogs). Which keys a bundle
  uses is computed from its sources by the same scanner the lint uses.
- A bundle with `?lang=` set **awaits** its catalog before mounting, bounded by the existing 2 s timeout,
  so a stream never shows English and then the chosen language. On timeout or failure it renders English,
  as the app does. The fetch is to the same local server that serves the bundle.
- A language costs those bundles nothing in their size gate; their only growth is the fetch code (measured,
  expected under 2 kB gzip).

D6's reason for avoiding a fetch — "an OBS browser source is a poor place for one" — is answered by
awaiting it: the risk was a visible swap, not the request itself.

### D-L5 — Chinese and Korean use system fonts; D12's CJK vendoring is dropped

D12 deferred vendoring Noto Sans SC and KR (~2.3 MB and ~1.1 MB at two weights; traditional Chinese adds a
similar amount, not measured) until a CJK catalog ships. This amendment ships three, and **chooses system
fonts instead of vendoring**:

- Every desktop a Chinese or Korean reader uses has a complete UI face: Microsoft YaHei / JhengHei and Malgun
  Gothic on Windows (the standalone app's WebView2), PingFang SC / TC and Apple SD Gothic Neo on macOS.
  D12 already relies on them for battletags and replay chat.
- `fonts.css` gains, per CJK locale, a `:lang()` font stack naming those faces after the vendored families,
  so simplified and traditional Chinese each get their regional glyph forms rather than whatever the
  browser guesses.
- **Cost: zero bytes** in the repository, the installer and the bundles. Vendoring stays possible later
  through D12's layer, as a data change, if a real gap is found (a Linux browser without CJK fonts on the
  box is the known one, and such a reader sees the system's fallback, not boxes, when any CJK font is
  installed).
- D12's other consequence still holds: CJK headings are upright, normal-width, not the condensed display
  face.

Russian needs nothing: its Cyrillic faces shipped with plan 1.

### D-L6 — First translations by the agent, marked unreviewed

- The ten catalogs are translated by the agent from `en.json`, with the French catalog as a second source
  for meaning, and the game's own terms (hero, talent, battleground, role names) taken from the dataset's
  locale files, so a Korean UI calls a battleground what the Korean client calls it.
- Each best-effort catalog's review state is recorded in `docs/spec/08-frontend.md` ("machine-translated,
  unreviewed" until a native reader signs it off). **No badge in the UI** — the picker lists languages
  plainly. *(Agent's call; a "machine-translated" hint in the picker is easy to add if the operator wants
  one.)*
- Text runs longer in German (~30% over English) than in French. The i18n spec's open question on OBS
  widget sizing therefore covers German too; the `qps` pseudo-locale at 130% is still the check.

### D-L7 — Game vocabulary for every shipped locale (extends D4)

Plan 3 makes the refdata adapter locale-parameterised for `frfr`. It ingests **every dataset locale whose
UI catalog ships**, with the same rules: `enus` mandatory, a missing translation falls back to `enus`, never
to another locale.

- **Box:** ingests all twelve at each sync.
- **Standalone:** syncs `enus` plus the **active UI locale only**, and fetches another locale when the user
  switches to it (labels show `enus` until it arrives). A standalone user never downloads a locale they did
  not choose (~3 MB each).

## Timing and order

1. **Now (one PR):** D-L1 lint tiers, D-L2 plural rules, D-L3 picker, D-L5 font stacks, the ten
   `Locale` variants with their formatting tags, and the ten catalogs translated for **the 159 keys that
   exist today** (nav, language chip, and the 126 server error messages).
   Visible result: a German user gets a German nav and German error messages; the rest of each page stays
   English until plan 4 extracts it. **That is true of French today as well.**
2. **Plan 3** (game vocabulary) ingests all shipped locales per D-L7.
3. **Plan 4** (extraction) adds English and French keys area by area, as planned. D-L4 lands with the
   first plan-4 PR that touches `sources` or `overlay`. Best-effort catalogs fall behind during plan 4 and
   are caught up by a **translation sweep after each area PR merges**, not inside it.
4. **Plan 5** (the wizard): step 1 shows all twelve languages.

## Acceptance criteria

1. The CI gates of the i18n spec, all green, including all three size gates. App Brotli reported against
   1,151,699 (plan 2's figure); the ten `Locale` variants are expected to cost a few kB.
2. The lint: zero keys missing from `fr.json`; per-catalog coverage printed for the ten best-effort
   catalogs; zero placeholder mismatches, unknown keys or plural-category errors in all twelve.
3. `plural` matches a per-language CLDR table test for 0, 1, 2, 5, 11, 12, 21, 22, 25, 101, 102, 111, 112.
4. Each locale renders, checked in a browser: the picker lists twelve endonyms; choosing each one reloads
   into that language for the nav; `<html lang>` carries its code; Russian renders in the vendored Cyrillic
   faces; Chinese (both) and Korean render in a system CJK face, not boxes or a Latin fallback.
5. An error message (an admin action without the token) shows in each language.
6. With `lang` unset, the baseline text is unchanged (the picker's markup is the one listed exception).
7. Documentation in the same commits (Rule no. 0): `08-frontend.md` (locales, tiers, review state, picker,
   font stacks, OBS catalogs when D-L4 lands), `04-serveur.md` and `09-operations.md` when D-L7 lands.

## Approaches considered

- **Strict completeness for every catalog** (the i18n spec's rule applied to all twelve). Rejected: every
  extraction PR in plan 4 would need ten translations before merging — the i18n spec's anti-goal — and
  an AI-produced catalog would block merges on text nobody can review.
- **Ship the new languages after plan 4**, when there is a full UI to translate. Rejected as the default:
  the structural work (plurals, picker, fonts, OBS catalogs, tiers) is the same size either way, and doing
  it first means plan 4's extraction meets a lint that already knows about twelve catalogs. The operator
  may still prefer to hide the ten from the picker until plan 4 ends; that is one line in the manifest.
- **Compile all catalogs into the OBS bundles** (D6 extended). Rejected on size: see D-L4.
- **Vendor CJK fonts** (D12 as written). Rejected on cost: ~5–6 MB of binary for faces every target
  desktop already has.

## Open questions for the operator

1. **Show the ten new languages in the picker now, or only once plan 4 has extracted most of the UI?**
   Recommended: now. Hidden languages remain reachable through `?lang=` for testing either way.
2. **A "machine-translated" hint in the picker?** Recommended: no (D-L6).

## References

- Amended: `docs/specs/2026-12-01-i18n-and-first-run-design.md` (D4, D6, D8, D12 and the non-goals)
- Measurements: `docs/STATUS.md`, i18n foundation entry (OBS catalog size) and server error codes entry
  (current bundle figures)
- Dataset locales: `docs/specs/2026-11-15-reference-dataset-adapter-design.md`
