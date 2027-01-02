# Frontend — SPA & OBS overlays

`web-rs/`: Rust (Leptos 0.8, client-side rendering, WebAssembly), built with Trunk, served by the binary (`WEB_DIR`, see `04-serveur.md`).
The previous React/Vite front-end (`web/`) was removed once the Rust one covered everything; its last commit is `2134853`
(`git show 2134853:web/src/App.tsx`), and the "Port of `web/src/...`" comments in `web-rs/` refer to it. **Nexus Codex · Dossier**
design (spec `docs/specs/2026-09-27-design-dossier-app-design.md`): tokens in `web-rs/app/theme.css`, global `ds-` classes in
`web-rs/app/ds.css`. **Self-hosted** fonts (`app/fonts/`, Fontsource files, SIL OFL: Big Shoulders Display, Figtree, JetBrains
Mono, `unicode-range`) — no Google Fonts request from the app. The `body` keeps its original font: OBS sources do not change.
UI language: **English and French**, plus ten best-effort machine-translated catalogs, chosen per browser (see "Internationalisation" below).

## Security and performance audit fixes (2026-12-06)

- **HTML & CSS sanitization**: `storm_web_core::sanitize::SafeHtml` filters inline `style`
  attributes through an explicit CSS property allowlist (blocking `image-set()`, `cross-fade()`,
  and `var()` values). Offline scouting HTML exports (`reportexport.rs`) allow only raster `data:`
  image URIs (rejecting `image/svg+xml`) and validate hex ring colors. Overlay/source CSS
  `background-image: url(...)` bindings quote and validate URLs with `url_safe`.
- **Replay 2D & clip export**: `resolve_color` caches computed CSS custom properties; `TalentStrip2D`
  reads precomputed `Memo<HashMap<(String, i64), String>>` talent names and memoized per-cell
  `taken` states; `saved_anchor` is memoized; `raf_loop` clears its closure reference when stopped;
  minimap `Image` listeners clean up on unmount and guard disposed signals with `try_set`/`try_update`;
  calibration pointer moves guard zero-size boxes; `clip::Recording` releases `MediaRecorder`
  callbacks on drop and defers blob URL revocation.
- **WebSocket & lifecycle hygiene**: `net::follow_live` waits for `State::Open` before emitting
  `"open"`, emits `"close"` on disconnect (so the top-bar online indicator drops immediately), and
  uses exponential backoff (2 s–30 s). `net::observe_width` returns a RAII `WidthObserver`
  disconnected on cleanup. `Layout` view-transition navigation uses `Closure::once_into_js` instead
  of leaking closures. Scouting report refreshes retain the last loaded report so child panels and
  modals do not unmount on save; matches list uses keyed `<For>`.
- **Low-end GPU & rendering optimizations (2027-01-01)**: removed all `backdrop-filter: blur(...)`
  rules in `web-rs/app/ds.css` (replaced with high-opacity Nexus fills so integrated GPUs and
  WebView2 avoid per-frame backdrop compositing); added `content-visibility: auto` +
  `contain-intrinsic-size` on `.ds-mrow` (`auto 56px`), `.ds-table tbody tr` (`auto 44px`),
  `.ds-herowall > *` (`auto 168px`), and `.ds-sec` (`auto 600px`); added `decoding="async"` on
  `Portrait` and `Avatar` `<img>` elements (`ui.rs`); upgraded `Replay2D` (`replay.rs`) to a
  stack-only `Copy` `enum Projection` (zero per-frame heap closure allocation), `MAX_DPR = 1.5`
  capped backing store (`ctx.set_transform`), `raf_loop` stop on pause with epsilon `t` guard, and
  `DrawKey` dedup to skip redundant canvas draws.
- **Cycles 2–6 UX, WCAG AA, mobile `>= 32px` & OBS polish (2027-01-01)**:
  - Contrast & form labels: raised `--kicker` in `theme.css` `#7b8197` → `#848aa1` (`5.04:1` on `th` `#171a29`); raised `/cast` `ON AIR` (`.cr-air`) to `#c43231` (`5.46:1` with `#fff`); replaced opacity-dimmed disabled `.ds-btn` styles with `#8f94a8` (`5.73:1` on `#171a29`) and disabled primary `#9a9fb5` on `#232636` (`5.71:1`); added `aria-label` across 14 controls on `/companion`, `SearchSelect` (`matchui.rs`), `/admin`, and `standalone.rs` plus 3 controls on `/scouting` and `/records` (0 unlabeled inputs).
  - Responsive & mobile `>= 32px` touch targets: fixed desktop scoreboard scroll (`.ds-panel.flush.scroll` moved after `.ds-panel.flush { overflow: hidden }`), mobile `.ds-pool` (`minmax(min(100%, 460px), 1fr)`), `/scouting/1` roster wrap, `/?s=-1` grouping `<select>`, and `/hero-changes` patch `<select>`; set `min-height: 32px` under `@media (max-width: 640px)` on `.ds-brand`, `.ds-help`, `.ds-lang-select`, `.ds-pill`, `.ds-nav a/button`, `.ds-btn`, `.ds-rename-btn`, `/cast` controls incl. `.cr-scene` and `.cr select.ds-input` (`32px–37px` verified at `390×844`).
  - Empty states & missing-asset guard: hid `See games ›` on `/hero/:name` when `games == 0`, added standalone `/live` waiting copy (`live.waiting_sub_standalone`), added `<h1>` (`scouting.report_not_found`) on `/scouting/999`, and guarded `ui.rs::map_art()` (plus `match_detail.rs`, `card.rs`, `export.rs`, `replay.rs`, `scouting_report.rs`, `session.rs`) with `has_map_art` (zero missing-minimap 404s).
  - `/overlay-builder`: converted all `.btn` controls across `mod.rs`, `canvas.rs`, and `inspector.rs` to `.ds-btn`, fixed waiting URL wrapping (`width: min(100%, 42rem)`), and set `.ob-canvas iframe { background: transparent; color-scheme: light; }` so Chromium renders the transparent checkerboard instead of a white `color-scheme` mismatch backdrop.
  - OBS sources (`web-rs/sources`, `web-rs/overlay`): switched `OverlayFrame` outer wrapper to `inset:0` and `top:clamp(12px,calc(100vh - 72px),{t}px)` (keeps `top:250px` at `1920×1080` while placing `/ticker` cleanly on-canvas at `top:128px` on `800×200`), raised `--kicker` in `sources/base.css` to `#8a92ad` (`6.15:1` on `/queue`) and dropped placeholder `opacity:.55`, suppressed hard-clipped outer card shadows inside `.custom-stage`, added `<link rel="icon" href="data:," />` to both OBS `index.html` files (zero `/favicon.ico` 404s), and switched the hero W–L separator to en-dash `"–"`.

## Production UI audit fixes (0.1.4)

- Stats and Tools are plain link disclosures, not ARIA menus. Both accept pointer input at desktop
  and compact widths. Leaving a group with Tab or Shift+Tab closes its disclosure without moving
  focus away from the destination. Escape closes the disclosure and restores its trigger only if
  focus was in it.
- Archive mode, outcome and MVP filters are native buttons with URL-driven `aria-pressed` states.
  Reset moves focus to the always-present **All** mode button before clearing the filters and
  disappearing. Clearing a text filter returns focus to its input.
- Match tabs and export actions wrap on narrow screens. Replay 2D controls stay in the viewport;
  intrinsically wide score tables scroll within their own region, not the document.
- The app shell's font preloads use the canonical app **asset** base `/v2/app/`, independent of the
  current page path. Trunk fingerprints the existing desktop 32px PNG as the app favicon.
- The review follow-up's app release bundle measured 1,099,710 bytes Brotli against the 1,250,000-byte cap.

## Web-audit App slice (2026-11-19, branch `fix/web-audit-app`)

Spec `docs/specs/2026-11-19-web-audit-fixes.md` ("App slice"), approved. Fixes A1–A23 scoped to the web app
(platform fixes — precompressed bundles, fonts, OBS, privacy headers — are a sibling branch `fix/web-audit-platform`).

- **Keyboard (A1/A7/A8).** Click targets that were `<span>`/`<div>` with `on:click` only are now native
  `<button type="button">` (toggle pills, the `?` help button, rename titles, scouting roster/game-log actions,
  match tabs, the fight-row expander kept as `<tr tabindex="0" role="button">` since a table row can't become a
  `<button>`) or real `<a href>` rows (`ui::Link`, patches list, hero wall, matches list, player's recent games).
  Button-style classes (`ds-btn`, `ds-pill`, `.pill`, `ds-help`) get an `appearance: none` / `background` reset so
  the native button box doesn't show through (`.pill` previously relied on `<span>` having no UA background —
  without the reset the converted "got it"/"New report" buttons failed axe `color-contrast`, caught and fixed in
  review). `aria-pressed` on the shared `AggFilterBar` and match-detail toggle pills; `AggFilterBar`/Heroes/Hero
  changes/Patches/Records pills converted. The `/records` battleground `<select>` and the hero-changes patch
  `<select>` get `aria-label`.
- **Focus and titles (A5/A6).** One global `:where(a,button,[tabindex]:not([tabindex="-1"]),summary,input,select,textarea):focus-visible`
  ring in `ds.css` replaces the scattered `outline:none` rules (`ds.css`, `theme.css`, `cast.css`), while
  `:where(main, h1, h2, .ds-title)[tabindex="-1"]:focus` suppresses the focus rectangle on programmatically
  focused page headings and `<main>` (keeping rings on interactive controls including roving-tabindex `<button tabindex="-1">` tabs). `core::route::page_title`
  (tested) maps the app path to a label; `Layout` sets `document.title` to `"<label> · Storm Codex"` on every
  route change and focuses the page's `<h1>`/`.ds-title` (`tabindex="-1"` added if missing). A skip link
  (`.ds-skip`, visible only on focus) jumps to `<main id="main" tabindex="-1">`. Nav gets `aria-label="Main"` and
  `aria-current="page"` on the active tab.
- **Dark platform UI (A3/A12).** `:root{color-scheme:dark}` + `<meta name="color-scheme" content="dark">` (so the
  pre-WASM blank frame and WebView2 chrome — scrollbars, selects, date inputs, autofill — render dark); thin
  themed scrollbars (`scrollbar-width:thin; scrollbar-color:...`) replace `scrollbar-width:none` on `.ds-nav`/`.ds-topnav`.
- **Contrast (A2).** `--kicker` raised from `#5d6275` (3.0:1 on `--panel-2`) to `#7b8197` (4.75:1 on `--panel-2`,
  4.95:1 on `--panel`, 5.21:1 on `--bg`; verified against the WCAG relative-luminance formula) — kept as one token
  since it also colours rules/borders, per the spec's "whichever keeps the hierarchy" choice.
- **Dialogs (A4).** Onboarding, What's new and the scouting import modal are `<dialog>` + `showModal()`/`close()`
  (`NodeRef<html::Dialog>`, Esc and focus return are native dialog behaviour; a click on the dialog element itself,
  not a descendant, is treated as a backdrop click and closes it). `::backdrop` replaces the rgba overlay div.
- **Loading (A9/A11/A15/A16/A22/A23).** `Portrait` gained `eager` (`loading="eager" fetchpriority="high"` vs
  `loading="lazy"`) and `captioned` (`alt=""` when the hero name is already printed next to the portrait) props;
  applied to the Heroes wall's first 8 tiles (first visible row). `index.html` preloads the three above-the-fold
  font files and adds `theme-color`/`color-scheme`/`description` meta. `body`'s never-bundled `Inter` fallback
  replaced by `var(--body)` (Figtree, already self-hosted). `.ds-app`'s fixed radial-gradient background moved
  from `background-attachment:fixed` to a `position:fixed` `::before` pseudo-element (paints once instead of on
  every scroll). `.ds-sec{content-visibility:auto; contain-intrinsic-size:auto 600px}`. The cover stagger keeps
  its `:nth-child` selectors (`sibling-index()` isn't Baseline yet) but now sets a `--i` custom property per child
  and computes `animation-delay: calc(var(--i) * .06s)` from it.
- **Polish (A14/A18/A19/A20).** `prefers-reduced-motion` scope widened from `.ds-page` to `.ds-app`.
  `text-wrap: balance` on titles/headings, `text-wrap: pretty` on prose/quote/overview blocks. `.ds-title`'s
  gradient-clipped text falls back to `CanvasText` under `forced-colors: active`. `captioned` portraits (above).
- **View transitions (A21).** `Layout` installs one capture-phase `click` listener on the app root (ahead of the
  router's own delegated click handling) that, only when `document.startViewTransition` is a function (feature-
  detected via `js_sys::Reflect`; the pinned `web-sys` has no typed binding for this newly-available API yet) and
  `prefers-reduced-motion` is not `reduce`, intercepts an internal `<a href>` click and performs the navigation
  inside `startViewTransition`'s callback; unsupported browsers and the reduced-motion case fall through to the
  router's normal click handling, unchanged. Since 2026-11-22 the same listener first hands any same-origin link
  outside the app's routes (`storm_web_core::route::is_app_route`: outside the base, `/api/...`, `/images/...`,
  or an OBS-source page) to the browser as a full load, in every browser: neither it nor the router may treat an
  export or API link as an in-app navigation. Export anchors also carry `download` (CSV, pack `.md`/`.xlsx`).
  Since 2026-11-30 the navigation it performs carries the link's **fragment** as well as its search string:
  `/match/42#msg-4821` comes from the chat search and names a row of that match's chat feed, and dropping the
  hash would open the page without the anchor.

### Verified

Docker `storm-dev:latest`, no DB needed (no server/migration changes): `cargo fmt --all -- --check`,
`cargo clippy --locked --target wasm32-unknown-unknown --workspace -- -D warnings`, `cargo clippy --locked
--all-targets -- -D warnings` (native, `core`), `cargo test --locked` (181 native tests, up from before by the new
`page_title` test), `trunk build --release` for `overlay`/`sources`/`app`, and `cargo clippy --locked --workspace
--all-targets -- -D warnings` on the main server workspace (untouched by this branch, still green). App bundle
1,046,738 bytes Brotli (budget 1.25 MB; overlay/sources unchanged at 217,943/181,362 bytes gzip).

Browser-checked in Chromium (axe-core 4.9.1 + manual keyboard/JS probes) against the built `app` bundle served
standalone (no backend — pages render their loading/empty states): `color-scheme` computes to `dark`; the
Onboarding dialog opens via native `showModal()`, Esc closes it and moves focus to the page `<h1>`; `document.title`
is per-route ("Matches · Storm Codex" etc.); skip link is a real `<a>`, help button a real `<button>`, nav has
`aria-label`/`aria-current`; `theme-color`/`color-scheme` meta and the three font preloads are present. **0
axe serious/critical violations** on Session, Matches, Match (`/match/1`, not-found state), Heroes, Maps, Records,
Patch notes, Scouting, Admin (an initial `.pill`-button contrast regression on the WhatsNew "got it" button and an
onboarding-link `link-in-text-block` violation were caught by this pass and fixed, see above).

**Not verified** (no backend in this pass, no browser Lighthouse run, no cross-browser/WebView2 check): axe/keyboard
probes against pages with real data (Match with a real id, Scouting report detail, the roster/game-log rows, the
import dialog, the eager-loaded hero portraits' actual `loading`/`fetchpriority` attributes on real icons), a full
keyboard Tab-order walk per page, Lighthouse accessibility scores, and any performance regression measurement.
`eager`/`captioned` were only wired into the Heroes wall and not retroactively into every other portrait call site
(player/match/hero cover portraits, `Avatar`, scoreboard rows) — a reasonable next slice, not done here to stay
surgical. Windows WebView2 and real-OBS acceptance are out of scope for this web-only commit.



## Nexus workspace

The application uses a shared desktop rail and a narrow-screen menu. Session, Live, replay
analysis, research, broadcast, and Settings share the slate surfaces and lavender focus states.
Blue and red identify teams, green and red identify results, and gold identifies a replay moment.
The [Nexus design](../specs/2026-12-03-nexus-interface-rollout.md) links to the approved mockups.

`/setup` offers language and readiness on a server installation. On Windows/desktop it orders
`Language → Replay folders → Accounts → Game data → Ready` (using the existing controls), makes the
stepper pills clickable links once standalone detection completes, and switches its sidebar link and
`<h1>` from **First launch** (`nexus.first_run`) to **Setup** (`nav.setup`) after setup is completed.
Intra-`/setup` step clicks skip `document.startViewTransition` (and `::view-transition` uses
`pointer-events: none`) so rapid **Continue** clicks are never intercepted by overlapping transition
layers. Step 1 (`Language`) renders
immediately without blocking on `/api/standalone/status` (an inline status appears in the footer
until detection finishes; only deep links to later steps wait for detection). Clicking the active
requested language on Step 1 does not reload the page (it persists an unstored `?lang=` choice
when needed and syncs it to the desktop shell), and Step 1 surfaces `lang.blocked` / `lang.unavailable`
status notices when applicable. `FolderEditor` renders a native **Browse…** button (`pick_replay_folder`)
when running inside the desktop shell. On **Accounts**, pressing `Enter` saves manual in-game names (as on `/welcome`
and `/admin`), trailing BattleTag `#<digits>` discriminators are stripped automatically, and navigating
away or finishing `/setup` saves any dirty manual-names draft automatically. Completing or skipping
setup writes `setup_done` to `localStorage` and `sessionStorage` and sets
`standalone_welcome_decided` in `sessionStorage` so a slow startup status poll cannot redirect away
from the destination; **Skip setup** goes directly to `/`, while Step 5 (**Open Storm Codex**)
still opens `/welcome` when importing or when the library is empty. First-run gating and `WhatsNew`
accept either `setup_done` or legacy `onboarding_done` so existing upgraders skip `/setup`. Step 5
(`Ready`) notes that every setting can be changed later under Admin → This PC (desktop) or Admin
(server) and offers a "Show me around first" button that completes setup, navigates to `/`, and
opens the `<Onboarding />` guided-tour dialog (whose steps 1–2 adapt to desktop standalone mode
instead of showing box uploader/token instructions). `/welcome` continues to show import progress; once
setup is complete, a standalone startup in `Phase::NoFolders` redirects to `/setup?step=folders`
while `Seeding`, `Importing`, and `DiskFull` open `/welcome`. Settings and the navigation can reopen
Setup. First-run and import redirects preserve a language-only query (including when the target URL
already has a query parameter such as `/setup?step=folders`). A session link or fragment opens its
requested destination directly.

`/match/:id?moment=<seconds>` opens Replay 2D at the requested time. The Session hero panel offers
the detected fight with the largest takedown difference. Review in Cast carries the viewer's
current playhead, including after scrubbing or jumping to an event. The Cast workspace links
back to that time and keeps independent controls for OBS scenes. The D mark also appears on the
match PNG and the offline scouting HTML.

The setup Ready step and Welcome query the real replay archive as import counters advance.
A slow archive read can finish across import polls. The first review link stays on the same
match as more files arrive. A failed lookup offers a retry. A review shortcut opens the
first available result in Replay 2D while imports continue. Empty
libraries expose the folder editor and link to the public download page's replay sample.
Once a scan is ready, its archive lookup also decides whether Finish opens the session or
the empty-library recovery. Scan totals count files processed in this run.
Replay review jumps to the previous or next fight, objective, or camp. A timestamp can be
copied, or selected manually if the browser blocks clipboard access. Match detail offers a
return link to the archive's last filter URL in the same browser tab. The active archive
page records that URL so a route change cannot clear the remembered filters.
Loading account settings preserves the match playhead. In shared player pickers, changing
the name clears previous results and allows a new search immediately. Only hits for the
current input can be selected, with mouse or keyboard.

## Routes (source of truth: `web-rs/app/src/main.rs` and `web-rs/core/src/route.rs`)

> The behaviour descriptions in this section and in the other tables were written against the React app and are reproduced by the
> Rust one; the component and file names they cite (`*.tsx`, `castState.ts`...) are the React originals, kept in git history
> (`2134853`). The Rust counterpart of each is named in the table "Rust front-end" below.

Replay-search paging follow-up (2026-11-19): the app bundle measured **1,010,441 bytes Brotli**
(+680 bytes compared with the initial replay-search implementation), within the 1.25 MB cap.

### Pages (under `Layout` — topbar + nav)

| Route | Page | Contents |
|---|---|---|
| `/` | Dashboard | **dossier**: cover of one play session of the operator — the latest by default (`GET /api/sessions?limit=1`), or `?s=<id>` (first match id, `GET /api/sessions/{id}`); sessions split server-side where game starts are more than 3 h apart; "Tonight" if it is the latest and today, "Last session" for the latest, "Session" otherwise; "‹ Previous session / Next session ›" links in the kicker — very large record, pips, latest game (portrait, award, link), winrate / K/D/A / MVP / hero tiles; **01 Review** (spec `docs/specs/2026-11-19-session-review.md`): win rate vs the usual one (90 days before, same game modes), streak at the end + longest win / loss streaks, wall-clock span + time in game, mean per-game delta of 7 stats vs the player's average (same hero with ≥ 5 baseline games, else overall; green = better, deaths inverted), one row per hero and per map (session W–L, usual win rate and games, small-sample flag), best and worst game cards only if at least two games have comparable stats (`GameCard`, count based on the rounded deltas returned by the server), "Small sample" note under 20 baseline games; **02** cards of the session's games; **03** "Your form" (unchanged: last 30 results, winrate, last 10, per mode, most-played heroes, from `GET /api/matches?limit=500`). Wire types and formatting in `core/review.rs` (tests); `core::dashboard::last_session` stays for the OBS sources. An unknown `?s=` shows "Session not found" with a link to the latest. An empty session list prompts towards Admin; transport and server errors show "Unable to load session" instead |
| `/live` | Live | **dossier**: game in progress read as it happens (`GET /api/live`, invalidated by the `live.updated` WS + re-read every 15 s). Standalone component **`components/LiveGame.tsx`** (also intended for the "in game" state of `/companion`): banner (game clock since the gates, status live / game over / unreadable / interrupted after 60 s without data, map, stats and ability delays, note of the assumed protocol), team levels, visibility selector **Me + scoreboard** (default) / **+ Allies** / **Everything** (warning shown; choice remembered per browser), "I am" selector (auto via lobby, remembered per game), scoreboard in two teams (portrait, current talents per tier — a Sandbox reset replaces the choices —, takedowns/deaths, "you"), ability presses per visible player (unnamed identifier, counter, histogram of the last 3 minutes, "key presses, not confirmed casts"), event feed (most recent first). When idle: "Waiting for a game". Pure logic `src/live.ts` (tests). Spec `docs/specs/2026-10-24-feed-live-en-partie-design.md` |
| `/matches` | Matches | **dossier**: "Archive" cover (number of games from `X-Total-Count`, "showing N" when more are available, operator's record over the loaded games) with URL-driven filters (mode, result, MVP, map, **my hero** (`my_hero`), account, dates, reset, CSV/JSON export; pressing `/` focuses the map filter via `ui::use_slash_focus`); a **More filters** disclosure (open while one of its filters is active): any player's hero (`hero`), one stat row "stat [select] ≥ n ≤ n" (`min_<stat>`/`max_<stat>`; switching the stat moves its bounds), length min/max in minutes, Played with / Played against pickers (`/api/players/search`, reused from Compare); its active filters show as chips with native Remove buttons. The URL uses the API parameter names (spec `2026-11-19-replay-search`). Dense list (date, short mode, portrait toned for win/loss, map + heroes, result, MVP, duration, map art as background); **Load more** is a native button and reads 100 at a time (operator decision, 2026-11-19: 100-row pages, p95 <= 65 ms accepted, worst measured 61 ms). It advances the server `offset` by the number of rows received, even if duplicate IDs are hidden. Filter, live import, reference revision and operator changes start a new generation at offset zero and drop all stale responses. Failed reads can retry the same offset; a page that makes no visible progress offers Reload results. `perspective_required` / `bad_filter` are explained. Entry points: Player nav "Games with ›" / "Games against ›" and each Compare card's "your games with › / against ›" open `/matches?with=` / `?against=` |
| `/match/:id` | MatchDetail | **dossier** (**APM** column per player in the scoreboard): cover (cropped minimap, mode, VICTORY/DEFEAT verdict from the operator's point of view — otherwise "BLUE/RED TEAM WINS" —, local performance **Score** badge (`performance_scores`) and optional post-game Storm League **rank** badge `<rank> · <pts> pts` (`ds-tag award`) plus signed `points_delta` tag (`+N` green / `-N` red) when `GET /api/matches/{id}` includes a linked `rank`, takedowns, level, first objective/fort/keep, **Chat** = number of chat messages; the colour follows the actual team, the operator's team first), Score / Replay 2D tabs, 1-click **Copy summary** (`.ds-btn.small` in `.ds-tabs`, `format_match_summary` via `net::copy_text` with 2.5 s generation-guarded inline confirmation `match.summary_copied`), **Save as image** + "Show player names" toggle (shareable PNG card, spec `docs/specs/2026-11-19-match-card.md`: 1200×675 canvas drawn locally from the match detail, `/insights` fights, minimap and portraits; names off by default, never `#tag`, toon, chat or file name; keyboard-operable names toggle kept in `localStorage` `matchCard.showNames`; turning names off discards a pending named export even if turned back on; without a known winner the PNG says "Result unavailable"; file `storm-codex-<map-slug>-<YYYY-MM-DD>-<id>.png` via `<a download>`; setup failures are reported and "Download started" does not confirm a file was saved) + raw dump link. Under the tabs, a **sticky section bar** (`.ds-nav`, same pattern as `/player/:toon` and `/scouting/:id`): one chip per section of the Score tab, numbered like the section it scrolls to — the chat chip carries its message count (`09 Chat (98)`). The chips are **buttons**, not `#anchor` links, because the layout's capture-phase click handler would take a same-route link over as a navigation and drop the hash; `.ds-sec { scroll-margin-top }` keeps the heading clear of the sticky bars. Sections: Draft (struck-through bans with phase, resolved via `/api/dim/hero-attributes`, `no ban` for a skipped turn; picks in order, FIRST PICK, YOU), Scoreboard (gauges relative to the game's max, basic/advanced stats, local **Score** 0–100 column, party stack tags from `party_sizes`, `Dead %` & `Globes` from `vitals`, named talents, awards, total; a **💬 N badge** next to a player who spoke — never a `0` — opens the chat section filtered on that player), stacked **XP sources** bar (`xp_breakdown`), toggleable match **Death Heatmap**, Level advantage (step SVG, first fort marked), Team XP, **Team fights** (table; click a fight → time window), **Time window** (`?from=&to=` in seconds in the URL, m:ss inputs; levels, XP, buildings, camps, objectives per team, takedowns/deaths per player, whole-game teamfight damage marked as such), **Camps** (count per reason and team) — `app/src/pages/match_insights.rs`, `GET /api/matches/{id}/insights` —, Timeline (track + list), **Match chat** — the feed plus the filters that make a long game readable: free-text search (case- and accent-insensitive, `core::matchdetail::fold`, which also folds the stroke letters NFD leaves alone: ł, ø, ß…), one chip per **player who spoke** with their message count (blue team first, then the loudest; a silent player gets no chip), `blue only` / `red only`, one `to all` / `to allies` / `to obs` chip **per recipient the replay actually carries**, and the existing `pings (N)` / `callouts (N)` toggles. Pings and callouts are what the feed shows, not filters over it: they are left out of `reset filters` and of the `shown / total messages` counter, which appears as soon as a filter narrows the feed. A text search hides pings and callouts, which carry no text. **Copy text** / **Copy Markdown** put the shown messages on the clipboard as `[12:04] Name (Hero): text`, led by a `map — date — duration` line; the Markdown form fences the lines so a renderer does not eat the `*`, `_` and `#` of chat. Each row carries `id="msg-<loop>"`, and its **clock is a button** that brings the Replay 2D tab forward and shows that moment (`Replay2D`/`Viewer` take an optional `seek: RwSignal<Option<f64>>`, cleared once honoured; without it playback behaves exactly as before). Two distinct empty states: a replay with no message at all says so **and** that observer messages are discarded when the replay is parsed (hots-parser parity), which is what makes an observed custom game look silent; a filter that hides everything offers to reset. Pure rules and their tests in `core/matchdetail.rs` (`chat_count`, `chat_counts_by_toon`, `fold`, `ChatFilter`, `chat_matches`, `chat_shown`, `chat_transcript`); spec `docs/specs/2026-11-30-chat-visibility-design.md` —, Taunts & pings, Full data |
| `/players` | Players | **player search**: single field (250 ms debounce, `?q=` in the URL, ≥ 2 characters; pressing `/` focuses it via `ui::use_slash_focus`), current name **and former names** ("was "…"" label, fragment highlighted literally), medallion rows: roles, games, last game, winrate. Coverage = players seen in replays (excluding scouting) |
| `/chat` | Chat | **cross-match chat search** (`GET /api/chat`): one field, `?q=` in the URL (back button and shared links safe, 250 ms debounce, ≥ 2 characters), results **grouped by game** in the order the server returned them (newest first) — one panel per game with its mode tag, map, date and hit count. Each hit shows the message with the matched fragment in `<mark>` (case- and accent-insensitive, `core::chatsearch::highlight`; the whole line unhighlighted rather than a wrong highlight), its author team-coloured, and the messages **before and after** it in the same game, muted. The clock links to `/match/:id#msg-<loop>`, which the match page's chat feed scrolls to on arrival. When `X-Total-Count` exceeds the page (100), the counter says how many are hidden instead of letting the page look complete. States: "Type at least 2 characters", "Searching…", "Nobody ever said that in your games.", and the server's error code. Wire types, grouping and highlight in `core/chatsearch.rs` (tests). Reachable from the **Stats** group of the top nav (`NAV_STATS`), which is the point of the page: a feature with no entry in the top bar is invisible |
| `/player/:toon` | Player | **dossier**: cover with the portrait of the most-played hero (universe ring), aliases (first 3 + "+N more"), "Also plays as X →" line **only** for a confirmed link or a HIGH suggestion; filter bar (`mode`, `map`, `from`, `to`, `hero`); **Deep Summary** (`GET /api/players/{toon}/deep`: KPIs, Roles, Battlegrounds, Friends & Foes, Awards & medals, Party sizes) and **Player Talents** (`GET /api/players/{toon}/talents`); **Insights** tab (`?tab=insights`, `GET /api/players/{toon}/insights`: thrown leads, comebacks, deaths outside fights, nemesis, best/worst maps and heroes, small-sample warning), "Compare ›" link; **Stats** tabs (winrate / K/D/T / hero tiles; hero pool as bars (top 18, "show all"); recent games) and **Identity** (`?tab=identity`): dated names (3 recent + "show all N", scrolling list), **Hotkey profiles** (non-generic profile names, dated, only if there are any), **Avg APM** tile (mean of measured games) and APM pip per recent game, **Chat** section of the Stats tab (messages per game, team/all share, early/mid/late, recurring words; "not enough games" under 5 games; never the text), guessed accounts (HIGH/LOW badge + score + reasons, top 5 + "show all"), Confirm / Not the same person buttons (admin Bearer; 401 → message pointing to Admin), confirmed links. Permanent "estimate" banner; **no merge button** |
| `/heroes` · `/hero/:name` | Heroes / Hero | **dossier**: `/heroes` offers `Table`/`Wall` toggle, compact hero name search (`/` shortcut via `ui::use_slash_focus`, matching localized + English key), `?map=` filter, role filter, aggregate filters, Draft Meta columns (`Ban %`, `Pop %`, `Influence` from `GET /api/draft-meta`), and **Role Compositions** panel (`GET /api/compositions`); `/hero/:name` shows large portrait with universe halo, tiles (winrate, K/D/T, best map ≥ 5 games), "See games" (hidden when `games == 0`), **Draft Meta** strip, shared **`TalentTreePanel`** (left-to-right 7-column tree with icons, `#1..#5` corner slot numbers, conditional tier filtering, HotS `[T...,Hero]` codes, presets, description inspector, **Pin to Companion**, and link to `/talents?hero=`), 2×2 **Matchups** (`GET /api/hero/{hero}/matchups`: Strong/Weak against, Best/Worst with), maps as minimap tiles (green ≥ 55 %, red < 45 %), winning builds as horizontal icon strips (`render_build_row`), expandable patch history (content via `SafeHtml`) |
| `/talents` | Talents | **dossier**: dedicated Talent Builder (`web-rs/app/src/pages/talents.rs`) across all 91 heroes — searchable hero rail (`/` focuses search via `ui::use_slash_focus`), `AggFilterBar`, `?hero=` / `?code=` share-link hydration, shared **`TalentTreePanel`** (`show_saved=true`) with Saved Builds CRUD (`GET`/`POST /api/builds`, `PUT`/`DELETE /api/builds/{id}`: Load, Copy build, Make default, Delete) |
| `/synergies` | Synergies | **dossier**: 4-panel breakdown (`Teammates`, `Against heroes`, `Ally heroes`, `Recurring opponents`) with aggregate filters (`mode`, `map`, `from`, `to`, `account`) and sort by winrate / games |
| `/patches` · `/patch/:id` | Patches / Patch | **dossier**: dated list (date block, type, "Community notes" tag when `communityOnly`, heroes/maps), type filter, "Changes by hero" access; detail (`:id` = dataset id or an old HotsPatchNotes id, resolved by the server): cover (kicker adds "· Community notes" when `communityOnly`), sticky table of contents (classifications, hero links), content as styled prose — headings converted by `patchHeadings` (`src/patchHtml.ts`, tests) then sanitised by `SafeHtml` (`keepIds`); lazy chunk |
| `/hero-changes` | HeroChanges | **dossier**: per-hero view (portrait, number of changes, latest classification, expandable history) or chronological (offset-based pagination); hero / type / live-patch (PTR excluded) filters; shared `PatchEntry` entries (`components/ds/patch.tsx`) |
| `/maps` | Maps | **dossier**: one tile per map on its art (your record and winrate, games, blue-side wins, average duration), click → Matches filtered on the map; aggregate filters; **Minimap Death Heatmap** (`GET /api/maps/{map}/deaths`, rendering exact dots or adaptive weighted clusters via `MapDeathPoint.weight` & `death_cluster_radius(weight)` with exact per-team weight totals and localized `maps.deaths_cluster_title` tooltip); **Early leads** block under the tiles (`EarlyLeadsBlock`, `GET /api/maps/early-leads` with the same filter): win % of the team that got first blood / level 10 / first fort / level 20, your rate when your team got it, then one row per map |
| `/records` | RecordsPage | **dossier**: top 5 single games per stat (`GET /api/records`), mode pills + "My games only"; rows link to the player and the game, the operator's rows highlighted (`ds-me`). Tab "Records" after Maps |
| `/compare?a=&b=` | ComparePage | head to head: **Players** mode (`?a=&b=`, two player pickers via `/api/players/search`, never the first hit taken silently; cards, together/against records, shared games from `GET /api/compare`) and **Hero vs Hero** mode (`?kind=hero&ha=&hb=`, `<h1>` **"Compare two heroes"** via `compare.hero_title`, side-by-side hero cards with full stat parity — Hero Damage, Siege Damage, Healing, and XP averages alongside K/D/T, obsolete `compare.hero_kda_note` disclaimer removed —, head-to-head matchup from `GET /api/hero/{ha}/matchups`, and per-battleground breakdown; uses guarded `fetch_opt_reference_json` so zero stray `/api/compare` or `/api/hero/` calls fire when empty or in the wrong mode, and reactive `<select>` hydration once `/api/heroes` loads). Entry: "Compare ›" on the Player page |
| `/trends` | Trends | **dossier**: histogram of your winrate per patch (last 24, 50 % line), detailed patch table (games, blue side, duration), **Storm League rank history** inline chart (`.ds-rank-svg`, `GET /api/rank/history`), and **Party size** breakdown table (`GET /api/party-stats`) |
| `/leagues` | Leagues | **dossier**: one section per league, team cards (name, roster as chips); managed in Admin |
| `/draft` | redirect | `<Navigate to="/cast?scene=draft" replace />` (`LEGACY_REDIRECTS` table in `web/src/legacyRoutes.ts`, used by `App.tsx` and tested): the draft console lives in the control room (Draft scene, `cast/DraftWorkspace.tsx` / `cast/DraftReplayPanel.tsx`; the old `pages/Draft.tsx` / `DraftReplay.tsx` pages are deleted). Navigation: the Layout's "Draft" tab is removed, "Cast" leads there |
| `/draft/replay` | redirect | same as `/draft` → `/cast?scene=draft`; the replay remote control is the **Replay** sub-mode of the control room's Draft workspace (`cast/DraftReplayPanel.tsx`, body unchanged: drop of a Custom `.StormReplay`, queue, ↑↓ ✕, **fearless**, rail of the 12 phases, Back / **Next** (Space, shortcut active while the Replay sub-mode is mounted) / Reset, **Auto**). Pure logic: `draftReplay.ts`. Spec `docs/specs/2026-10-25-draft-replay-design.md` |
| `/cast` | Cast | **cast control room** (layout B, dossier look). **Ergonomics (2026-10-31, spec `docs/specs/2026-10-31-cast-usage-ux-design.md`)**: permanent "OBS source" block under the header (`cast/ObsSource.tsx`) — copyable `…/cast/overlay?skin=…` URL, skin selector (nexus/glass/tactical/mono, preference in `localStorage` guarded by try/catch); the chosen scene = **working tab** only, a "Put <scene> on air" button broadcasts it (no more broadcasting on a simple click); rail: step bar `1 Series · 2 Teams & players · 3 Maps & games` (`setupSteps`, `nextHint`), reason shown under "New series" without a pool, mention of unsaved teams; server errors in plain words (`friendlyError`, raw code in brackets only if known); current slide computed from the server anchor (`useSlideTick`, `slideTick`) and no longer by a local timer; labels: "Before series / Between games", "On-screen badge". English interface kept (choice to be confirmed). Scene bar `Lineups / Series / Draft / In-game / Hide` (`SceneTabs`: full tabs pattern — `role=tab`, `aria-selected` = **local** working tab, `aria-controls` → the workspace's `role=tabpanel`, roving tabindex, **manual activation**: ←/→/Home/End only move the focus (`tabKeyTarget`), never a scene on air; click / Enter / Space = selects the working tab **only** (no broadcast); broadcasting is the "Put … on air" button → `POST /api/cast/scene` (R26); text indicator **ON AIR** on the server's scene; the working tab is **local**: `?scene=<lineups|series|draft|ingame|hide>` picks it at load without touching the on-air scene — target of the `/draft` redirect; `sceneFromSearch` in `castState.ts`, any other value ignored; choosing a tab does not change what is on air; working tab ≠ on air = dotted outline, the "Put … on air" button broadcasts), 210 px left rail (`cast/SeriesRail.tsx`) — **Series** (score, Bo 1/3/5/7, fearless/standard/normal format, pool checkboxes taken from `MAPS`, **New series** with confirmation if a series is running; **a single call** `POST /api/cast/series` carries the complete teams entered in the rail with Bo/format/pool — R10, no intermediate state on air) and **Teams & lineups** (name, logo by file upload or URL, record, 5 players name + tagline entered by hand, captain toggle, "Save teams" — one team per `cast/TeamEditor.tsx`; resync from the server (other tab, WS) by `resyncTeam`: the input is replaced by the new server version if it equals the last server version seen (nothing modified, or modification cancelled), kept otherwise; "Save teams" active while the input differs from the server; **player picker** `cast/PlayerPicker.tsx` on each row: name entered → "Find" (or Enter) → `GET /api/players/search?q=` → list (name, "was …" if a former name, games, last seen) → the operator's **choice** sets `player.toon` + current name; no result = "unlinked" player with the entered name, **never the 1st result taken silently**; retyping the name breaks the link and invalidates the in-flight search; only the **last search issued** applies (`latestGuard`); Enter respects the disabled state of "Find" (`canSearch`); "unlink"). Main column: preview `cast/ScenePreview.tsx` (`<iframe src="/cast/overlay">` 1920×1080 scaled by `transform: scale` to the pane width, measured before the first paint; until it is: 16:9 frame and hidden iframe — `previewStyles`, no image at an arbitrary scale), workspace per scene (`ingame`: score steppers → `POST /api/cast/score`, "Back to computed score", reminder of what the badge shows; `hide`: nothing; `series`: `cast/SeriesWorkspace.tsx` — game whose data is shown (`castSlide {game}`; "Latest (auto)" option = `game: 0` → unpin), current slide ‹ k / n › (n = `slideCount`: 1 without a summary, 5 with one; ‹ › send `(k ± 1) mod n`, slide name shown: Maps / Hero damage / Healing / Siege / Takedowns; **in auto** the label says "auto" and "rotating n slides" — the preview and the OBS source are synced to the server anchor: the control room shows the slide actually on air; ‹ › then set the starting slide — `slideLabel`. Switching Auto/Manual or the interval sends the displayed slide, so that what is on air does not jump), Auto/Manual toggle and interval in seconds, input bounded to 1–3600 s (`intervalSeconds`, R25; `castSlide`), and **per game** a state ("replay loaded · blue won · 15–7 · 15:12" / "no replay") + "Swap sides" checkbox (→ `?swap=1`: the series' Blue played as the replay's 2nd team; unchecked after each upload attempt; if the server answers `forced_against_evidence`, a visible note says so — `replayNote`) + "Load replay" / "Replace replay" file field → `castGameReplay` (`POST /api/cast/games/{n}/replay`, raw bytes); server error codes (`not_custom`, `parse_failed`, `incomplete`, `unknown_game`…) are shown in the error banner, `side_mismatch` with the instruction to tick "Swap sides" or check the winner (`replayErrorText`); `lineups`: `cast/LineupsWorkspace.tsx` — **Auto / A / B** mode (`castLineupMode`, server override) + per-player preview of what the effective mode shows (A: recent heroes via `useCastLineup` → `GET /api/cast/lineup`, "hidden (unlinked)" / "hidden (under 5 recent games)", "loading…" / "recent heroes unavailable (error)" while the request is loading or has failed — `modeAHint`; request invalidated on `cast.updated`, `staleTime` 60 s; B: heroes played in the series, "awaiting game data" without a summary); `draft`: `cast/DraftWorkspace.tsx` — **Live / Replay** toggle (`aria-pressed` button group, `.cr-subtabs` styles in `cast.css`, so styled in both sub-modes); Live = operator console extracted from the old `/draft` (cover with format / map / first pick / Bo / score / Next game / New series bar — **New series disabled during an active series** (the series is managed from the rail; a click would have cleared the Fearless bans on air), Next game stays active (the only way to accumulate Fearless bans between two games), Undo / Reset phase banner, manual pre-bans, fearless series bans, Blue/Red columns, Pick/Pre-ban picker); **R19**: active series (`useCast().active`) → team names, player names, score and Bo **read-only** (edited in the rail, the series owns them; the server answers 409 `series_active` on `/api/draft/teams|score`), format selector frozen on `series.format`; without an active series, the previous editing (`POST /api/draft/teams|score|config`) is kept; Replay = `cast/DraftReplayPanel.tsx`) and `cast/PoolPanel.tsx` (pool maps on their `mapImage` art, Ban Blue / Ban Red / Pick Blue / Pick Red / Decider / Reset buttons (`aria-label` "<action> <map>", `aria-pressed` = current status), "Start game" among the picked/decider maps without a game, "Blue/Red won" per game (`aria-label` "Game n: Blue won", disabled according to `canSetWinner`); **R21** (misclick): "Change winner" on a hand-entered winner without a replay summary (gives the win to the other side), "Remove game" (with confirmation) on the last game with no winner or summary → `DELETE /api/cast/games/{n}`, the map becomes startable again; `canChangeWinner` / `canRemoveGame`). Any server error (409: `not_in_pool`, `series_inactive`, `map_already_played`, `duplicate_decider`…) is shown in a banner, never swallowed. Pure logic in `castState.ts`: `MAPS` (single list, also used by the Draft console), `togglePool`, `startableMaps`, `canSetWinner`, `canChangeWinner`, `canRemoveGame`, `shownGame` / `slideCount` / `slideIndex` (slideshow) (tests) |
| `/scouting` | Scouting | "dossier" style: cover (team name + title → New report), list of reports (most recent first: team in display type, title, record, number of replays, period, status) |
| `/scouting/:id` | ScoutingReport ("Their players" card: compact "Chat …" line via `/api/players/{toon}/chat`, computed on **the operator's** games in which that account appears — not on the scouted replays — so absent for an opponent never met; absent from the HTML export) | **"dossier" page**, same visual language as the HTML export: cover (team and title editable in place, record + pips, first pick, duration, small-sample warning, roster medallions, status, Copy pack / .md / .xlsx / Import analysis / **Export HTML** / Delete actions), sticky section bar (one chip per card), banners (ambiguous batch → anchor, excluded replays, stale plan, no plan), then numbered sections: Draft identity, Map choice, **Map by map** (draft table per map: minimap, confidence, We ban / We pick / They will likely pick, Consider, what they played/banned), Any map, Their players, What they faced, Game flow, **Replays** (drag-and-drop upload, game log; clicking a side = manual scouted side, `auto` / `remove`), **Roster** (roster checkboxes, ⚓ anchors, Save roster). Components `components/ds/`, `ds-` classes (`src/ds.css`). Spec `docs/specs/2026-09-26-rapports-scouting-design.md` |
| `/admin` | Admin | **dossier**: cover (admin token or local mode), numbered sections — operator identity (+ Jarvis brief toggle: On/Off, `brief_voice`, language follows the UI language), **daily goal** (kind selector, target, Save/Clear — sets/clears `/api/admin/goal`, shown live on the `/goal` OBS source), upload health as tiles (per status, failures per class, parser_version, reprocess), upload tokens (new token shown once), teams (editable league) and collections; in standalone mode a last section **This PC** (see "Standalone (desktop) mode" below) |
| `/welcome` | Welcome | **standalone (desktop) mode only** — import progress, see "Standalone (desktop) mode" below. On the box (status 404) it only says the screen belongs to the desktop app |

On Session, `?s=<id>` accepts a signed integer. The unfiltered dashboard prefers the open manual window
(`GET /api/sessions?limit=1&prefer_open=true`) and shows Start/End and an open-session link even while
viewing history. Manual sessions default to “Manual session”; rename with the labeled form (clear to
restore the default). Empty sessions show an empty cover without review statistics. The game-card
grouping form can choose a manual window, force automatic grouping, or restore time-window assignment.
After a successful write the list, selector and review are re-read; failures are announced without
optimistic changes. Hosted writes reuse the token saved in Admin. `?account=<name or toon:handle>`
keeps navigation scoped and hides mutation controls and unfiltered recent form. The standalone and
composed OBS recap use the same preferred session and refresh on match events or the 10-second poll;
empty recap is blank. The standalone source ignores responses superseded by a newer refresh.
Stream pool explicitly keeps its legacy automatic-only review; other sources are unchanged.

### Custom OBS layouts and builder preview

The `sources` bundle serves `/overlay/custom?id=<uuid>` (also `/v2/overlay/custom`), reading the
named layout with the public `GET /api/overlay-layouts/{id}`. An unknown or missing UUID shows
“Layout not found”; a failed request or invalid saved response shows “Unable to load layout”. The app
bundle serves `/overlay-builder` at the root and under `/v2`; its in-app routing is the editor slice.

Both outputs use the same transparent 1920×1080 stage. Placement uses 24 px grid cells, clips each
widget (including shadows/animation overflow) to its rectangle, and paints by ascending z-order
then by instance ID. Queue keeps its fixed 1920×1080 scene and existing fit. For every other
widget instance, a `ResizeObserver` measures the unscaled layout box on mount and when its
content changes size. The renderer scales uniformly from the rectangle's top left by the smaller
of the width and height ratios, refitting when either the measurement or the placement changes.
Empty widgets stay blank, and any extra space from an aspect-ratio mismatch stays on the right
or bottom. The editor measures the canvas with a ResizeObserver and applies its width ratio to the
fixed 1920×1080 iframe. Preview readiness and sizing are independent. Tests assert visible
content and dimensions after reloading a saved layout and after resize.
The widget-fill release measured 259,326 bytes gzip for `sources` (254,925 before; cap 300,000).

The app loads `route::app_href("/overlay/custom") + "?preview=1"` in a same-origin iframe. The child
posts `{type: "storm-overlay-preview-ready", version: 1}` to its parent and accepts complete
`{type: "storm-overlay-preview", version: 1, widgets: [ …WidgetInstance ]}` snapshots from that
parent only. Both check the exact origin and peer window and specify the target origin. Preview does
not fetch a layout, read tokens, write to the API, or touch browser storage. Invalid snapshots leave
the last good snapshot intact. IDs must be stable, unique, nonempty strings; the 100-widget limit,
grid bounds, and per-kind settings match the saved wire contract. Changes to geometry or order keep
widget owners; changes to settings remount that widget's content.

For a selected Patch Banner, Nemesis or Record Flash placement, the inspector's **Simulate**
toggle shows “Sample Patch 2.58”, “SampleRival” (2W–5L), or “Kills · 14”, respectively. Each kind
has a separate in-memory flag, shared by its placements; deselecting preserves it. Removing a
placement clears that kind's flag, and replacing the draft or leaving the editor clears all flags.
The editor shares the flags with the canvas, which posts
`{type: "storm-overlay-simulate", kind: "patch-banner" | "nemesis" | "record-flash", active: bool}`
on changes and on the guarded ready handshake. The preview ignores unknown kinds and non-boolean
values. Only the preview iframe listens; flags are not saved or sent to the server. The sample
replaces rendered content, not live data, and stays visible until cleared. The real Record Flash
timer continues to run behind its sample, so turning simulation off shows the current real state.

Each composition owns its shared WebSocket, polling, and feeds. Music uses one poll (2 s if any
widget uses Reveal, otherwise 5 s); other active live data have a 10 s safety poll. Patch banner
acknowledgement in OBS is isolated by layout and widget UUID (`custom_overlay_patch:<layout>:<widget>`);
preview uses only in-memory visibility, and the fixed source keeps its original key.

### Standalone OBS sources (transparent background, outside Layout)

| Route | OBS use |
|---|---|
| `/widget?me=<name>` | post-game: W/L, hero, map, K/A/D + KP, Jarvis sentence (rendered from the active UI language's `brief.*` catalog keys, unaffected by `brief_voice`, see `/queue` below) |
| `/queue` | between-games scene 1920×1080 (session panel, cam/game slots); the Jarvis line now covers 10 priority-ordered triggers — MVP this game (win or loss) · beat the tracked nemesis (win) · win streak >= 3 · session-best KDA tonight (win) · no-death win · >= 15-takedown win · plain win · loss streak <= -3 · high-death loss (>= 8) · plain loss — toggled by `app_settings.brief_voice` (`on` default — legacy `fr`/`en` rows also mean `on` — renders from the active UI language's `brief.*` catalog keys; `off` omits the line; admin toggle on `/admin`, spec `docs/specs/2026-12-01-i18n-and-first-run-design.md` D9). The nemesis trigger always reads `false` here: `/queue` has no live `/api/lobby` subscription and no persisted "current nemesis" toon, so it degrades gracefully per the spec rather than adding a new live dependency for one line; the toon-intersection logic itself (`core::session::beat_nemesis`) is implemented and unit tested for when that becomes available |
| `/ticker` | scrolling banner — the pill gets a brief glow/scale pulse + "X-game win/loss streak" caption when the streak length crosses 3/5/7/10 (spec `docs/specs/2026-11-20-streamer-widgets.md`, widget 1), then settles back to the quiet pill; unchanged layout at rest |
| `/recap` | session recap card: record, streak, best hero this session, standout game (server-scored, `GET /api/sessions?limit=1` → `GET /api/sessions/{id}` `Review`, same endpoints as the app's Session page) (widget 2) |
| `/stream-pool` | "Played this stream" hero pool: compact bar list (portrait, games, W–L) for every hero in the current session (`Review.heroes`), up to 12 rows (widget 4) |
| `/patch-banner` | banner for the latest patch, shown for up to 7 real-world days unless already displayed once (`localStorage` "last seen" id — no dismiss button, OBS sources are not clicked); reads `GET /api/patches` (widget 6) |
| `/record-flash` | "NEW RECORD" flash (~8 s) when the newest game sets a personal best: `GET /api/records?mine=true&limit=1`, compared against the newest match id of `frame::recent_matches` (`match.parsed`). Spec `docs/specs/2026-11-20-streamer-widgets.md` item 3 |
| `/nemesis` | grudge-match badge during Draft/loading: `GET /api/lobby` resolves the opponent toons (not `GET /api/live`, which never serialises toon handles — see implementation note in the spec), `GET /api/matches?against=<toon>[&result=win]&limit=1` (`X-Total-Count`) gives the operator's record against each; flagged at <= 35% over >= 3 games, debounced to once per lobby. Spec `docs/specs/2026-11-20-streamer-widgets.md` item 5 |
| `/draft/overlay` | 1920×1080 draft overlay (state via the `draft.updated` WS), rendered by `cast/DraftScene.tsx` (`DraftScene`, `?skin=` nexus/glass/tactical/mono) — **the same component** as the `draft` scene of `/cast/overlay`. Replay mode: "Draft ready — waiting" banner while nothing is revealed, timer bar driven by the next auto-play tick (`draftOverlay.ts`); unrevealed bans dotted; player names hidden by the API until the hero is revealed |
| `/cast/overlay?skin=` | 1920×1080 cast control room overlay (`useCast()` state, `cast.updated` WS, re-read on WS reconnect + `refetchInterval` safety net of 10 s). One scene at a time (`scene`: `ingame` / `hide` / `draft` / `series` / `lineups`), fade-in ≈ 300 ms **and fade-out**: the outgoing scene stays **mounted (same React instance, no remount: each layer has a stable `id` assigned when it becomes current, used as `key`, only the `.out` class changes — its local state, e.g. the slideshow tick, is kept)** ≈ 300 ms, rendered with the state snapshot that displayed it, then is unmounted (`sceneTransition` / `shownScene` in `castState.ts`, also towards `hide` or an inactive series); `hide` = nothing; inactive series = nothing **except the Draft scene** (R19: the draft is edited without a series — `overlayVisible` in `castState.ts`, the control room preview too). **In-game**: two rectangular tabs (square corners, vertical inner edge) anchored by `web/src/cast/anchors.ts` (`INGAME_ANCHORS`: blue top inner corner x=39.2 %, red x=59.65 %, y=9.9 %, height 4.6 %, max width 26 % — reference points taken from `docs/specs/2026-10-25-cast-mockups/ingame.webp`), name truncated with an ellipsis, series score (`score_override`, otherwise winners), `BO n` / `GAME k` / format badge in uppercase (`badgeGameNumber`, **R9**: game in progress = its number, otherwise last + 1; **R22**: decided series — one side at ≥ ⌈bo/2⌉ on the displayed score, override included — = number of the **last** game, never n+1; same rule for the Series header's "GAME k"). **Series** (`cast/SeriesScene.tsx`): "BEST OF n · GAME k" header + team names + series score (`seriesScore`), strip of all the pool's maps (`mapImage` art, gradient fallback on 404; name; `mapCardView` label with team names: "banned by <name>", "picked by <name>", `decider`) — `WON` in the winning team's colours **without any number**, gold `NEXT` (first picked/decider map without a game), banned ones greyed out and struck through; strip depending on the pool size (`stripLayout`): ≤ 6 maps = one row, 7–10 = two rows of five, 11 and more = rows of five with shorter cards (three for 11–15) — everything fits in the frame; opaque Nexus background (`cast/SceneBackdrop.tsx`: radial gradient + stars, shared by the full-screen series/lineups scenes; ingame/hide stay transparent); **full-frame slideshow (R15)**: slide 0 = header + map strip; slides 1..4 = **post-game breakdown** (`cast/PostGameSlide.tsx`, styles `cast/postgame.css`, mockup `postgame-breakdown.html`) of the game shown (`slide.game`, otherwise the latest) **if it has a summary** — otherwise only slide 0 exists. Active tab = slide (1 HERO DAMAGE, 2 HEALING, 3 SIEGE, 4 TAKEDOWNS). Manual: the server's `slide.index` modulo the number of slides; auto: overlay timer (`interval_ms`), starting at `slide.index`, reset on every slideshow change; fade on every slide. Breakdown: header (logo/initials, name, WIN/LOSS, team takedowns, duration m:ss, "GAME n · MAP"), "BEST OF n · SERIES a – b · TAKEDOWNS" banner, comparison column (K/D/A = sums of the players' `kills`/`deaths`/`assists`, TEAM LEVEL, FORTS · KEEPS, MERC CAMPS, MAP OBJECTIVES, SIEGE DAMAGE, HERO DAMAGE = player sums, BANS as portraits) — **a `null`/empty value drops its row** —, per-player bar panel (portrait + value, sorted descending per team, scale = max of the 10 players), XP lead curve (`xp_lead`, blue area above / red below, hidden under 2 points). Portraits: `useDimHeroes()` called by `CastOverlay`. **Lineups** (`cast/LineupsScene.tsx`, on the opaque `SceneBackdrop`, mockup `team-cards.html`): two cards (logo or initials, name, entered record, 5 players: name + free tagline, `CAPTAIN` marker). Effective mode = `effectiveLineupMode` (auto: A as long as no game has a winner, then B). **A**: up to 3 portraits of recent heroes (`heroIcon`, initials fallback) for linked players with ≥ 5 recent games; unlinked player or no data = no row; **no percentage or "win"**. **B**: heroes actually played in the series per player, read (defensively) from `games[].summary.players` (`PlayerSummary`, R14: matching by identical linked `toon`, then identical name trimmed/case-insensitive **unless player and row each have a toon and they differ**, **never by position**; row without a match = "awaiting game data"); in Fearless, those of previous games are dimmed (`.lk`), the latest stays highlighted; without a summary: "awaiting game data". Data: `useCastLineup` (`GET /api/cast/lineup`, `staleTime` 60 s). **Draft**: `DraftSceneLive` (`cast/DraftScene.tsx`) — the draft Timeline (`useDraft()` state, `?skin=` honoured) on its own `.stage` background, so without `SceneBackdrop` |

## Rust front-end (`web-rs/`)

Port of the former React front-end, page by page, per `docs/specs/2026-11-09-rust-frontend-migration-design.md`; since the switch
(2026-11-12) it answers every page at `/` and React was removed. Bundle files stay under `/v2/<bundle>/` (Trunk `public_url`), and
`/v2/...` pages still work: the router base is decided at startup from the loaded URL (`route::init_base`: `/v2` or empty). Own Cargo
workspace (`web-rs/Cargo.toml`, own lockfile), built with Trunk for `wasm32-unknown-unknown`:

| Crate | Role |
|---|---|
| `core` (`storm-web-core`) | framework-free: wire models (`model.rs`), pure logic ported from `castState.ts` (`logic.rs`, `scenes.rs`), minimalist companion helpers (`companion.rs`: tier order, team split, map-hero ranking, alternate build selection, enemy matchup split, talent decamelization), Replay 2D v8 model & Pro engine (`replay2d.rs`, `replay2d_ext.rs`: `Camera 1×–12×`, `FightWindow` / `detect_fights` / `director_target`, `effective_speed`, motion/telemetry queries, `spacing_analysis`, `xp_timeline_points`, `WorldStroke`), the match-list helpers of the session sources (`session.rs`: mode badge, awards, operator lookup, streak, session totals, Jarvis line, `toFixed`), the lobby-toon resolution and grudge threshold for `/nemesis` (`nemesis.rs`), URL routing and query parameters (`route.rs`), hero reference data (`heroes.rs`), browser I/O (`net.rs`, wasm only: fetch, `/ws` with reconnection, 10 s poll). Native unit tests |
| `overlay` (`storm-web-overlay`) | cast and draft overlays, output `web-rs/dist/overlay` served at `/v2/overlay/`. The cast overlay with its five scenes (`ingame`, `series` + post-game slides, `lineups`, `draft`, `hide`) and the stand-alone draft overlay (Timeline view, `?skin=`); the three stylesheets are copied unchanged from `web/src/cast/` |
| `sources` (`storm-web-sources`) | session and daily-goal sources, output `web-rs/dist/sources` served at `/v2/sources/`: `/ticker`, `/widget` (`?me=`), `/queue`, `/recap`, `/stream-pool`, `/patch-banner`, `/record-flash`, `/nemesis` and `/goal` (streamer widgets 1-7, spec `docs/specs/2026-11-20-streamer-widgets.md`; `/goal` polls `GET /api/goal/progress` every 10 s, blank transparent frame with no goal set). Shared tokens in `base.css` (subset of `theme.css`) |
| `app` (`storm-web-app`) | the app, output `web-rs/dist/app` served at `/v2/app/`: `leptos_router` with a base decided at startup, `/v2` or empty (`main.rs`, `route::app_base`), top bar + live channel + toast + onboarding / what's new modals (`layout.rs`), shared pieces (`ui.rs`: shared reference data and operator names, `Portrait`, `SecHead`, `Link`, `AggFilterBar`, `fetch`), one module per page (`pages/`). CSS copied unchanged from `web/src` (`theme.css`, `ds.css`); the fonts are self-hosted (`fonts/`, `fonts.css`: latin, latin-ext and cyrillic woff2 of the Fontsource files, `fonts.css` generated by `scripts/vendor-fonts.sh`) |

Each OBS bundle picks its page from the URL path (`route.rs`); the server routes each path to its bundle (`04-serveur.md`).
The nine fixed `sources` pages adapt their existing frame, input feeds and URL options to frameless
widget views (the queue retains its own 1920×1080 scene). The Phase A [implementation notes](../specs/2026-11-20-overlay-builder.md#implementation-notes--phase-a-widget-slice)
cover the composition lifecycle, preview storage isolation, and the fixed-route browser regression.
A same-toolchain release comparison measured **232,191 bytes gzip** for `sources` after the split,
versus **230,027 bytes gzip** at `0c33e75` (+2,164 bytes; cap 300,000).

**App.** Links are plain `<a>` with the real href including the base (`/v2/...` or none) (`ui::Link`, `route::app_href`): the router takes
over the click, and middle-click / copy link keep working. Data of a page is read with `ui::fetch` (a `LocalResource`): it reads the
signals of the page's filter and of `layout::LiveBus` (one counter per kind of live event: matches, patches, draft, cast, live, lobby), so
it is read again when they change, as `invalidateQueries` did. The pure rules (tabs, redirects, live-event effects, aggregates,
changelog) are in `core` with native tests (`route.rs`, `live.rs`, `aggregates.rs`, `dashboard.rs`, `players.rs`, `whatsnew.rs`).

| Page | Status (checked in the browser against React, normalised DOM, real data) |
|---|---|
| layout, top bar, `/draft` redirects | ported; the active tab, client-side navigation and the redirect were checked |
| Heroes, Maps, Patch Notes, Leagues | ported, DOM identical to React (Leagues only on the empty list: there are no teams in the dev database) |
| Session (dashboard), Matches | ported, DOM identical to React on real data; the Matches URL filters, reset, CSV/JSON links and row navigation were exercised. Logic in `core/dashboard.rs`, game pieces in `app/src/matchui.rs`. Since the session review (2026-11-19) the Session page reads `/api/sessions` instead of computing the session client-side (no longer a React port); checked in the browser on a copy of the box DB (latest, `?s=`, previous / next links, unknown id) |
| Players, Player (Stats tab, chat habits), Synergies | ported, DOM identical to React on real data (two accounts for Player, one with 90 heroes); search debounce, URL `?q=`, show-all pill, tab switch and match links exercised. Logic in `core/players.rs`. The Player **Identity tab** (links between accounts, written with the admin token) shows a placeholder: it comes with the interactive pages (step 4) |
| Hero, Trends, Hero changes, Patch | ported. Hero, Trends and Hero changes (By hero, Timeline, class and patch filters, Load more, unfolded history) are DOM identical to React on real data; the Hero filter lives in the URL both ways. Logic in `core/herodetail.rs`, `core/trends.rs`, `core/patchnotes.rs` (heading conversion, classes, table of contents). **Patch detail** is only checked on its "not found" path: the dev database returns `null` for every patch, so the table of contents and the sanitised content are exercised through the patch history of Hero and Hero changes (same `SafeHtml`), not through `/patch/:id` itself |
| Live, Match | ported. **Match** (scoreboard with the advanced-stats toggle, level-advantage SVG, team XP, timeline, chat filters, BM table, full data) was DOM identical to React on real data (match 2746, SVG attributes included) at the time of the port; the section bar, the scoreboard chat badges and the chat filters of 2026-11-30 are deliberate additions beyond the React DOM; the **Replay 2D** tab is ported (next row). **Live** is DOM identical to React for the idle state and for a synthetic game served by a mock `/api/live` (the only differences: the "last data Ns ago" clock and the `selected` attribute, set as an attribute instead of a property). Match JSON is read as dynamic `serde_json::Value` with `preserve_order` (server key order drives the scoreboard order); logic in `core/matchdetail.rs` and `core/livegame.rs`. Talent names are loaded lazily and shared (`ui::provide_talents`) |
| Companion (`/companion`) | minimalist Draft & Loading-screen helper (`app/src/pages/companion.rs`, `core/src/companion.rs`, `.cmp-*` styles in `nexus.css`). Listed in `TABS` (17) and `NAV` (14) between `/` and `/live`. In Draft mode (no lobby): `CAST_MAPS` pills, ranked comfort picks via `GET /api/heroes?mine=true&map=`, hero selector with 7-tier talent strip (`GET /api/lobby/hero-build/{hero}` with alternate build `.ds-pill` tabs, `history_build` fallback, and 1-click **Pin default build** via `POST /api/builds`), **Enemy matchups** two-column section (switches to hero-specific **Hero counters** via `GET /api/hero/{hero}/matchups` when a hero is picked, otherwise `split_matchups` from `GET /api/synergies` `enemies`, splitting `≥ 55%` / `≤ 45%` with `≥ 3` games, up to 4 per column), and Quick Draft Player Scout (`GET /api/lobby/scout?q=`). In Loading-screen mode (active lobby): 5v5 Allies vs Enemies with W–L record, `NEMESIS` badge (`is_grudge`), color-coded **Party Stack** pills (`.cmp-stack-{a,b,c,d}` from `party_size` / `party_group` when `party_size >= 2`), top 3 comfort heroes, 1-click `⇄` team swap button per player with a `battletag` via `POST /api/lobby/teams`, map/hero pickers (`POST /api/lobby/map`, `POST /api/lobby/hero`, with alternate build `.ds-pill` tabs), **Clear** (`DELETE /api/lobby`), and `/live` + `/match/{id}` links. Refreshes on `LiveBus.lobby` (`lobby.detected` triggers a clickable `live.toast_lobby` toast navigating to `/companion` via `flash_to`, `lobby.updated` silent) |
| `SafeHtml` (patch notes) | **Decision**: no `ammonia` (about 300 kB gzip, see STATUS of the spike). The HTML is parsed into an inert `<template>`, walked against allowlists (`core/sanitize.rs`, native tests: tags, attributes, link schemes, styles) and the cleaned fragment replaces the children (`app/src/safehtml.rs`). Active content (`script`, `style`, `iframe`, `svg`, forms...) is removed with its content, unknown tags are unwrapped, `on*` attributes, `target` and `javascript:` / `data:` links are dropped, styles with `url(`, `expression` or escapes are dropped; `id` is kept only for the section anchors. Differs from DOMPurify in being stricter (no `target`, no SVG/MathML) |
| Scouting, Admin | ported (step 4). DOM identical to React on real data (only React's empty `value=` attribute on controlled inputs differs). Writes go through `net::write` (admin token Bearer from `localStorage`, same contract as `scoutingWrite` / `adminFetch`); the Admin create/delete of a team was exercised on the dev database. Logic in `core/scouting.rs` |
| Scouting report | ported (step 4), DOM identical to React on real data (report 3, 2,256 lines). In place rename, roster and anchors, replay upload and side/removal, Import analysis modal, Copy pack and the `.md` / `.xlsx` links. **Export HTML** is ported: `core/reportexport.rs` is the pure generator (escaping, asset sheet filtered to base64 `data:image` URIs, `report_style.css` via `include_str!`, 6 tests) and `app/export.rs` is the browser part (portraits cropped square ≤128 px and minimaps ≤900 px, shrunk to WebP 0.82 through a canvas, minimap → battleground art fallback, download through a temporary `<a download>`, object URL released after 10 s). On report 3 the file equals React's except the order of the asset rules (React: download completion order, Rust: sorted) and three minimap encodes that differ by under 0.5 % in size. Types, `humanize`, `compactEvidence` and the map grouping live in `core/scouting.rs` (9 tests); `net::write_raw`, `copy_text`, `confirm` and file reading support the writes |
| Player Identity tab | ported (step 4): names with the "show all" pill, hotkey profiles, other-account suggestions (Confirm / Not the same person through `PUT /api/players/{toon}/links/{other}` with the admin token) and confirmed links; DOM identical to React on real data (one player; the pill and the writes were not exercised because the dev data has no hidden names and no safe test link). Types and `seen_range` / `recent_names` in `core/players.rs` |
| Replay 2D | ported & expanded (**Replay 2D Pro**, `VIEWER_VERSION = 8`, cache `{match_id}-replay2d-v8-split2.json`; `app/src/replay.rs` + `app/src/replay_draw.rs`, pure logic in `core/replay2d.rs` + `core/replay2d_ext.rs`, webm export in `app/src/clip.rs`). Canvas 640 px (long side, `MAX_DPR = 1.5` backing-store cap with `ctx.set_transform`), minimap/art background, **2-layer offscreen cached rendering** (`bg_layer` + `struct_layer`) at `zoom <= 1.01` and **direct GPU-cropped native-resolution sub-rect rendering** from the minimap `HtmlImageElement` with screen-space crisp vectors at `zoom > 1.01`. Zero-allocation stack `Copy` `enum Projection` from the two cores (baked table of 13 maps < saved `minimap_anchors` setting < calibration being edited), calibrated via `Projection::map_norm`/`unmap_norm`. Broadcast **HUD bar** (top canvas, team levels with gold talent-tier highlights, alive counts, clock, fight dot, zoom badge — baked into WebM exports), interactive corner **Minimap PiP** (`zoom > 1.15`), **Theater** mode (`T`/`Esc`), **Camera modes** (`Free`/`Director`/`Follow`) with wheel zoom-to-cursor, drag-pan, dblclick reset, click-to-follow hero, and `1×`/`2×`/`4×`/`8×`/`12×` presets. Structures (Core hexagon, Fort/Keep square, Tower circle, Gate diamond, Wall, Moonwell teal cross, optional `8.5`-tile aggro rings), Boss (gold diamond), Merc (amber triangle), Summon (team diamond), batched lane minions; zoom-scaled hero portraits, spotlight dimming, facing chevron, mount halo (`>= 5.4` tps), heroic `R` pulse (`1.2s`), cast flash (`0.6s`), cast target vectors, move-click ghosts (followed hero), death skulls & respawn countdown badges, kill/assist curved arcs (`2.5s`), concentric map pings (`3s`), timed chat bubbles (`4s`). Tactical overlays: Trails (`Off`/`5s`/`30s`, life-interval clipped), Spacing links & isolation rings, half-res offscreen Fog-of-War (`Off`/`Blue`/`Red`, `destination-out`), live Distance/Range Ruler (`Shift+Drag` or tool, `5.5`/`7`/`11` tile reference rings), and world-anchored **Telestrator** (`Pen`/`Arrow`/`Circle`, 4 colors, `Undo`/`Clear`). `44px` interactive **Pro Timeline canvas** (XP sparkline, fight bands, Lv 10/20 gold lines, death ticks, objective diamonds, A–B bracket, playhead), **Fights Strip** with 1-click `Export fight`, `A↔B` loop (`L`), speed (`0.25×`–`8×`) + Auto slow-mo, step `<`/`>` + guarded keyboard shortcuts (`Space`, `←`/`→`/`,`/`.`, `R`, `T`, `Esc`, `L`, `+`/`-`, `1`/`2`/`4`/`8`), `TalentStrip2D`, optional lifted `match_data`/`insights` & `use_minimap_anchors()` (zero duplicate API fetches), WebM export (`MediaRecorder`, vp9, `replay-<id>-<in>-<out>.webm` capturing zoom/HUD/overlays/telestrator), calibration mode (`PUT /api/admin/minimap-anchors`), and `window.__cal(slug, [bx, by], [rx, ry])` dev hook |
| Cast control room | ported (`app/src/pages/cast/`: `mod.rs` page, scene bar, OBS source, preview, In-game; `rail.rs` series rail, team editor, player picker, batch replay import; `workspace.rs` Series and Lineups; `pool.rs`; `draft.rs` Draft Live console and Replay panel; `api.rs` calls; `app/cast.css` = `cast.css` + the two inline Draft styles). Pure logic in `core/castctl.rs` (9 tests) on top of `logic.rs` / `scenes.rs`. DOM identical to React on the real dev state for the page and for the Lineups, Series, Draft (Live and Replay) and In-game workspaces (only serialisation differences: rounded `px`, quoted `url()`). Behaviour checked on the dev server: working tab vs on air, arrow-key focus, score override and back, lineup mode, Draft search, role tabs, pre-ban toggle (all restored). Differences: a successful action reads the series again instead of putting the response in a cache; the writes were then exercised on an isolated empty database (New series, pool marks, start / remove game, winner and change winner, per-game replay load with the derived winner, takedowns and the five slides, batch import with its proposal, Draft pick / undo / reset, Draft replay queue with Auto at 2 s per phase) |

Known differences from React, all intended: the "online" pill and the toasts are as in React except that a draft update no longer
flashes "new replay" (it was a mistake in `Layout.tsx`); the "What's new" and onboarding texts are in English (the UI is English by
rule); the requests of `gloo-net` carry a trailing `&` after an existing query string (ignored by the server).

Status: the six OBS sources are built and checked in the browser against React on real and synthetic data (normalised
DOM identical for ticker, widget with and without MVP, queue with mixed modes / awards / two operator accounts / a streak,
draft overlay with a skin, cast overlay).
**Use OBS Studio 31 or later (CEF Chromium 127 minimum); real-OBS acceptance is pending.**
The Latin subsets of JetBrains Mono (400/600 in `sources`, 700 in `overlay`), Cinzel (700/800) and
Oswald (500/700) are served locally from the two bundles' `fonts/` directories, with their OFL
licenses. Cinzel and Oswald are from Fontsource 5.3.0. No font CDN is used. Both OBS documents
declare `lang="en"` and fall back to system fonts. The active draft slot pulses by animating only
the opacity of a separate glow. Existing operator-supplied media URLs are unaffected.
Contract: **OBS bundles stay <= 300 kB gzip; the app bundle stays <= 1.35 MB brotli** (cap raised from 1 MB to 1.25 MB by the operator on 2026-11-19 with 995,946 bytes used, then raised from 1.25 MB to 1.35 MB by the operator on 2026-12-07 during Plan 4 i18n extraction once the embedded English catalog grew past 1,400 keys — Plan 4 PR 5 measured **1,251,559 bytes app Brotli**, `sources` 279,100 and `overlay` 231,661 bytes gzip; earlier milestones: 911 kB on 2026-11-11, 937 kB on 2026-11-13 with the standalone screens, 943 kB on 2026-11-14 with the startup toggle, 977 kB on 2026-11-18 with the local insights pages, 982 kB with standalone folder identity, 994,513 bytes with standalone reference sync, 994,763 bytes with repair-sensitive refetches, 1,007,131 bytes with the match card after integrating desktop update notes, 1,009,761 bytes with replay search, 1,016,321 bytes with the session review after integrating desktop update notes, 1,016,390 bytes on the branch merging the web-audit platform fixes with the session review, 1,027,189 bytes with both the match card and the session review integrated together, 1,026,938 bytes with the match card, session review and web-audit platform fixes all merged together on `fix/web-audit-platform`, 1,030,208 bytes on `feat/replay-search` after merging `origin/main` and reducing the Matches page size from 200 to 100 rows (operator decision, 2026-11-19), **1,041,779 bytes after merging `origin/main` (web-audit platform fixes #61, match card #59, session review #60) into `feat/replay-search`** (overlay 217,951 bytes gzip, sources 181,343 bytes gzip); **1,046,738 bytes on `fix/web-audit-app` (web-audit App slice, this branch)** (overlay 217,943 bytes gzip, sources 181,362 bytes gzip, both unchanged); then, on three separate branches built from that baseline for the streamer-widgets spec (`docs/specs/2026-11-20-streamer-widgets.md`): **1,047,110 bytes app / 208,614 bytes sources gzip on `feat/streamer-widgets-recap`** (items 1, 2, 4, 6: streak flash, session recap, stream hero pool, patch banner), **app unchanged at 1,046,738 bytes / sources 199,574 bytes gzip on `feat/streamer-widgets-flash`** (items 3, 5: record flash, nemesis badge), and **1,050,106 bytes app / 185,111 bytes sources gzip on `feat/streamer-widgets-goal`** (item 7: Admin "Daily goal" block + `/goal` source); all three merged together and verified on `feat/streamer-widgets` (combined 7-widget build, 2026-11-20): **1,049,799 bytes app Brotli** (well under the cap; combined delta over the 1,046,738-byte pre-widgets baseline is +3,061 bytes, less than the sum of the three branches' individual app deltas since the recap/flash/goal branches each linked some of the same shared `core` modules) and **229,936 bytes `sources` gzip** (combined delta +48,574 bytes over the 181,362-byte baseline, also less than the sum of the individual deltas for the same shared-code reason; still well inside the 300 kB cap); `overlay` unchanged at 217,951 bytes gzip; the server negotiates brotli; `SIZE_CODEC=br` in the script) (`scripts/check-web-rs-size.sh`, enforced in CI; `overlay` 229 kB and `sources`

Manual play sessions build (`feat/manual-play-sessions`, 2026-11-22, measured in `storm-dev:latest` with `scripts/check-web-rs-size.sh`): **1,116,562 bytes app Brotli** (cap 1,250,000), overlay 218,086 and sources 256,177 bytes gzip (cap 300,000). Not compared against a same-container pre-change build.
191 kB on 2026-11-11). Putting the session and music sources in the overlay bundle gave 314 kB (the view machinery is linked once per
bundle), hence two bundles: an OBS source only loads the bundle of its family. Patch-note HTML is sanitised
in an inert template; images have `referrerpolicy="no-referrer"` and `loading="lazy"` set before insertion,
not copied from input. Image URLs are not proxied. One bundle per page family: the sanitiser
(`ammonia`, about 300 kB) must never be linked into an OBS bundle.

SEO + 7 local HeroesProfile analytics features + 3-pass potato optimization & WASM headroom build (2027-01-01, `trunk 0.22.0-beta.1`, `stable` toolchain, top-level compressed sizes matching `scripts/check-web-rs-size.sh`, **2,047** keys in `en.json` with 100% coverage across all 10 best-effort catalogs): **`app` 1,348,410 bytes Brotli** (cap 1,350,000; 1,590 B headroom; wasm 4,865,234 B raw / 1,309,039 B br — converting `Deserialize` wire types in `web-rs/core/src/{herodetail,aggregates,scouting,players,review,session,livegame,patchnotes,standalone,chatsearch,trends,heroes,maps}.rs` to `serde_json::Value` `from_json` readers + boxing `fetch*` URL closures in `ui.rs` kept the full analytics suite under cap), **`overlay` 248,880 bytes gzip** (cap 300,000; 51,120 B headroom), and **`sources` 296,620 bytes gzip** (cap 300,000; 3,380 B headroom).

Final Cycle 6 verified build & i18n count (2027-01-01, `trunk 0.22.0-beta.1`, `stable` toolchain, **2,051/2,051 = 100%** across all 10 best-effort catalogs, `web-rs/i18n-obs/` synced; `overlay_builder` & `core/net.rs` `serde_json::Value` conversion reclaimed WASM headroom): **`overlay` 248,482 bytes gzip** (cap 300,000; 51,518 B headroom), **`sources` 297,512 bytes gzip** (cap 300,000; 2,488 B headroom), and **`app` 1,345,399 bytes Brotli** (cap 1,350,000; 4,601 B headroom).

Replay 2D Pro Expansion build & i18n count (2027-01-02, `stable` toolchain, **54 new `replay.*` keys** across all 12 locales, **`2,105/2,105 = 100%`** across all 10 best-effort catalogs, precompress sidecars excluded): **`app` 1,339,026 bytes Brotli** (cap 1,350,000; 10,974 B headroom), **`overlay` 215,424 bytes gzip** (cap 300,000; 84,576 B headroom), and **`sources` 251,629 bytes gzip** (cap 300,000; 48,371 B headroom).

3-Hour Deep Optimization Marathon build & runtime fixes (2027-01-01, `web-rs/`):
- **Shared JSON helpers & `preserve-order` feature gate**: deduplicated JSON readers into `core/src/json.rs`; gated `serde_json/preserve_order` behind `core`'s `preserve-order` feature (enabled by `app` only, dropping `indexmap` + `hashbrown` from `overlay` and `sources`).
- **Build-time minification & WASM tuning**: enabled `minify = "on_release"` in `Trunk.toml` and added `--low-memory-unused` to `data-wasm-opt-params` in `index.html` across all three bundles (`[0, 1024)` verified unused; `WebAssembly.validate() == true`).
- **`JsonResource<T>` type erasure (`app/src/ui.rs`)**: collapses all `from_json` and standalone fetch monomorphizations (`AnyJson`, `AnyJsonFuture`, `Skipped`) onto just **2** `LocalResource::new` calls total (`fetch_boxed` and `fetch_any`).
- **Zero duplicate mount fetches (`35 → 0` across 10 routes)**: added `Operator::stats_rev` with initial-hydration and equality guards (preventing 3× mount storms), replaced `provide_talents()` `LocalResource` with lazy `fetched_rev`-gated `spawn_local`, added `Standalone::last_fetched_ms` poll pacing, guarded mount reset `Effect`s on `/hero/:name` and `/player/:toon`, and switched `/maps` `played_maps` to `Memo<Option<Vec<String>>>` so `DeathHeatmapBlock` fires strictly **1** `/api/maps/<map>/deaths` fetch.
- **Final top-level compressed bundle sizes** (`web-rs/dist/`, precompressed `.br`/`.gz` sidecars): **`app` `1,290,589 B br`** (`4,625,123 B raw` / `1,784,844 B gz`, **59,411 B** below the `1,350,000 B br` cap; wasm `4,455,474 B raw` / `1,256,841 B br`), **`overlay` `215,420 B gz`** (`528,579 B raw` / `171,911 B br`, **84,580 B** below the `300,000 B gz` cap), and **`sources` `251,566 B gz`** (`605,915 B raw` / `199,900 B br`, **48,434 B** below the `300,000 B gz` cap).

## Overlay builder shared contract (Phase A)

`storm_web_core::overlay_layout` provides the nine-entry `WidgetType` catalog, 24px/80×45 grid
constants, typed `WidgetSettings`, layout summary/detail models and the full-replacement
`SaveOverlayLayout` payload. The server compiles the same Serde-only wire contract as the future
builder and OBS renderer. Keep instance keys stable across draft edits; `PUT` regenerates saved
widget IDs, so reconcile the response when saving. Legacy fixed URLs still use query-flag presence.
This slice registers no browser pages.
See `05-api.md` for endpoints and settings. The Phase A review build measured 217,942 B
`overlay` gzip, 232,107 B `sources` gzip, and 1,049,901 B `app` Brotli.

## Standalone (desktop) mode

Contract with the server: `GET /api/standalone/status`, `GET /api/standalone/identity`, `PUT /api/standalone/folders`, `POST /api/standalone/rescan`
(`04-serveur.md`, "Standalone import"). Types and pure helpers in `web-rs/core/src/standalone.rs` (native tests: `Status`
deserialisation, `progress_percent`, `phase_message`, `redirects_to_welcome`, `poll_ms`, `human_bytes`, folder list add/remove,
`error_message`, `parse_update_status`, `BackupAction`, `backup_outcome`, `reloads_after`, `reprocess_message`,
`autostart_args`, `parse_autostart`, `autostart_error`, `parse_names`, `names_text`); app side in `web-rs/app/src/standalone.rs` and `pages/welcome.rs`.

- **Detection.** The layout reads the status **once** at startup (`provide_standalone`). A 404 (box deployment) or any failure
  leaves the status empty: no nav entry, no section, no banner, no poll — the box makes exactly one extra request per app load.
- **First-load redirect.** When the first status of the session (tab, `sessionStorage` key `standalone_welcome_decided`) has phase
  `seeding`, `importing`, `no-folders` or `disk-full`, the app navigates to `/welcome`. The decision is taken once per session
  (redirected, or already `ready`): the user can leave the page and is never sent back.
- **Nav.** An "Import" tab after the regular tabs while the phase is not `ready` (from the last status read).
- **`/welcome`.** Progress bar (`progress_percent(done, total)` — omitted on a settled `ready` run with `total == 0` so repeat launches with no new replays do not show an empty `0% · 0 of 0` bar), `phase_message` text (with the completed mark whenever `phase == ready` and `failed` is empty), tiles processed `done/total`, already known
  (duplicates), rejected, failed; completion reports that the scan finished and notes any rejected
  or failed replays. There is no derived success total: duplicates and resumed work also count as processed; collapsible lists of rejected replays (file — reason) and failed uploads. The progress panel stays
  mounted across status updates, preserving the bar animation and expanded lists. `no-folders` and
  `disk-full` are states, not errors: `no-folders` shows the folder editor ("No replays found: add a folder…"), `disk-full`
  shows free vs needed space in human units (`human_bytes`, binary multiples labelled KB/MB/GB) and a "Rescan now" button;
  `error` shows a clear message in the error colour. While the server re-processes the stored replays after an update
  (`reprocessDone < reprocessTotal`), a second line says "Updating your stats for this version: N of M replays. Pages may
  show older numbers until then." (`reprocess_message`; absent fields from older servers read as 0).
  "Continue to the app" and "Settings" links.
- **Identity.** Setup, Welcome, and Admin → Section 01 ("My identity") show every detected replay
  folder with all observed aliases (and persisted confirmed handles whose folder was later removed,
  falling back to the toon handle if nameless), or "Owner not detected". Clicking **Add to My
  Identity** confirms the stable `ToonHandle` (`POST /api/admin/identity/confirm`) **and** merges
  its detected name(s) into `operator_names` (`PUT /api/admin/settings`); clicking **Remove**
  unconfirms the handle (`DELETE /api/admin/identity/confirm/{toon}`) and removes names not owned by
  another confirmed folder. The layout fetches identity after standalone discovery and polls every
  3 s across routes, with at most one identity request in flight; in-flight confirm/remove mutations
  suspend polling and bump the poll epoch so stale polls cannot overwrite the toggled state. Box mode
  never requests it. Manual `operator_names` remain editable as comma-separated text via
  `PUT /api/admin/settings` (trailing BattleTag `#<digits>` discriminators stripped in both
  `parse_names` and the server) and synchronize immediately with the shared operator signal. On
  desktop, `Layout` also syncs the active UI locale to the shell via `set_ui_locale` so the system
  tray menu and next startup splash window match the chosen language. Product changelog
  (`whatsnew.rs`): `APP_VERSION = "2027.01.01"`. The archive,
  match detail (`perspective_toon`), session, and OBS session sources use verified/confirmed handles
  through renames; account selectors display the latest name (or toon handle) and filter by handle.
- **Archive perspective.** A selected name (case-insensitive) or verified `toon:<handle>` takes
  precedence. With no selection, verified handles take priority over manual names. Ties use
  player order (team, then stored row ID). Matches renders the nullable `perspective_toon` from
  each archive response for hero, win/loss tally and badges, so the displayed player is the same
  one used by the result and MVP filters in Matches and CSV. No resolved player means no personal result.
  The replay search filters (my hero, with/against, stat bounds) apply to that same perspective row. The archive
  list keeps the operator-statistics tracking (`fetch_operator_stats_counted`, same triggers as
  `fetch_operator_stats`, plus the `X-Total-Count` header).
- **Live statistics.** Mounted Heroes, Hero detail, Maps (including Early Leads), Synergies, Trends,
  and Records re-read their data on changes to manual names or the set of verified/confirmed handles,
  and on committed match events or live-channel reconnection. Alias-label-only changes do not reload statistics.
- **Polling** (`use_status_poll`): only while `/welcome` or the "This PC" section is mounted, every 1 s while the phase is
  `seeding`/`importing`, every 10 s otherwise; stops when the page is left (`on_cleanup` flag) and for good on a current 404.
  Replies older than a newer accepted poll, from a departed page, or from before a folder save are ignored.
  Folder saves are serialized within the tab and suspend polling until the save reply is handled.
- **Settings "This PC"** (last numbered section of `/admin`, standalone only): **Scanned folders** (`status.folders`, read-only:
  found automatically or under an extra folder) and **Your extra folders** (`status.extraFolders`) with **Remove** and **Add
  folder** (typed path; the `PUT /api/standalone/folders` body is `extraFolders` plus/minus that path only — `extras_with` /
  `extras_without` —, never the scanned list; the server's 400 message is shown inline; a status without `extraFolders` (older
  server) reads as no extras), **Rescan now** (`POST /api/standalone/rescan`, confirms queueing, shows worker failures inline),
  data location (`dataDir`), app version
  (`version`), a notice that replays and stats stay on this PC and that update checks and optional reference downloads use the internet, and the OBS browser-source URLs built from
  `location.origin` + `route::app_href` (never a fixed port). No native folder picker yet (needs the shell IPC).
- **Game reference data** (`app/src/reference.rs`, [approved download spec](../specs/2026-11-19-standalone-reference-download.md)):
  after standalone detection, the layout reads `GET /api/standalone/reference` immediately and every 3 s across routes,
  with at most one status request in flight. No reference request on the box; a 404 from the reference endpoint itself
  hides the controls and stops polling on older standalone servers. This PC shows waiting, syncing, ready or failed, with
  the cached version (if any) independent of whether downloads are enabled, plus one line per ingested dataset
  locale showing its endonym and missing-translation count (`reference.missing_translations` via `t_plural`).
  Once the first status poll arrives, the layout sends one `PUT /api/standalone/reference/locale` when the server's
  requested locale differs from the active shipped UI locale; until the next activation bumps `revision`, labels
  fall back to English. **Automatically download game reference data**
  saves `{enabled}` by `PUT /api/standalone/reference`; **Retry reference sync** sends `POST /api/standalone/reference/refresh`
  (202 means queued; disabled is 409). Writes are serialized within the tab and an older poll cannot overwrite a write.
  Cached data remains usable if checking fails or downloads are turned off. When no dataset is cached, empty Patch Notes
  explains the first online download and links to settings; replay browsing is not gated on reference sync.
- **Reference activation.** The layout tracks the active dataset's opaque string `revision`, not its version label, sync phase
  or a new-patch event. Reads key on `ReferenceSync::refresh` (`core::standalone::RevisionWatch`), which changes only when the
  revision differs between two known statuses: the first status poll after load does not re-read pages fetched before it,
  while a first download after a known empty status does. Known window: an activation that lands between a page's first
  fetch and the first status poll is not refetched (that poll is the first known revision); the next activation or reload is. A changed revision re-reads hero and already requested talent dimensions, mounted Patch Notes,
  patch detail, hero patch history, the active Hero Changes view and patch choices, active player search roles, and Draft's
  hero role choices. Because activation repairs hero attribution in place, it also re-reads mounted repair-sensitive views:
  match detail and scoreboard, the 2D replay model and match data, hero attributes, Heroes, Hero detail, Matches (list and
  hero filter), Maps, Records, Session (session list, review and form), Player summary and insights, Compare, Synergies, match insights and the
  Scouting report (its stored heroes and facts are repaired too) (every `fetch_operator_stats` read plus the explicit
  `fetch_reference` reads). The Scouting report keeps showing the last loaded report during that refetch; its roster
  editor is re-created only when the facts actually changed. A 2D replay remounts its viewer on that refetch
  (playback position resets). On the box the revision is never set, so these reads issue no reference request.
  Download status alone does not refetch these views, remount the page, or write import status, settings,
  or draft state. App portraits use the revision in their local image URL so an earlier missing or stale icon can be retried.
- **Startup** (block of "This PC", rendered only inside the desktop shell, like Backup): a **Start with Windows** checkbox.
  It reads `invoke('get_autostart')` once (no argument, a boolean; disabled until known) and a change calls
  `invoke('set_autostart', {enabled})` (`autostart_args`); disabled while the call runs; a refusal leaves the box as it was
  and shows "Could not change “Start with Windows”: <reason>" inline (`autostart_error`). Default off (shell decision,
  `09-operations.md`); the autostart entry starts the app in the tray so the watcher catches new games.
- **Backup** (block of "This PC", rendered only when `window.__TAURI__.core.invoke` exists, i.e. inside the desktop shell; in a
  browser on the same server the block is absent). **Export my data** calls `invoke('export_data')` and **Import a backup**
  `invoke('import_data')`, both with **no argument**: the shell opens the native save/open dialogs and the import
  confirmation itself (contract in `09-operations.md`, "Export / import"); the page never sends a path. One command at a
  time: both buttons are disabled while one runs and the running one reads "Exporting…" / "Importing…". Outcome inline
  (`backup_outcome`): success "✓ Backup saved." / "✓ Backup imported. Reloading…" (green); the shell's exact rejection
  `export cancelled` / `import cancelled` reads "Cancelled." (neutral); any other rejection "Export failed: <reason>" /
  "Import failed: <reason>" (error colour; reason read like the update banner's). A finished import reloads the page after
  1.5 s (`reloads_after`): the data it shows was replaced. A short note says a backup holds the database and the replays
  and that importing replaces all data on this PC.
- **Onboarding.** The first-launch modal is not opened automatically in standalone mode; when opened manually (`?`) or from `/setup` ("Show me around first"), steps 1–2 adapt to desktop standalone mode (confirming detected accounts in `Admin → My identity` and managing automatic replay folders/backups/reference data in `Admin → This PC`) instead of box-only uploader/token instructions. On `/` (`Session`), the configured empty state (`NoSession`) likewise directs desktop standalone users to Admin / Import instead of mentioning an external uploader.
- **Update banner** (`UpdateBanner`, under the top bar). Contract with the desktop shell: when `window.__TAURI__.core.invoke` exists
  (read defensively with `Reflect`, never panics), the app calls the Tauri command `update_status` at startup and every two seconds.
  States are `none`, `downloading`, `verifying`, `failed`, and `ready`. Optional progress
  contains `downloadedBytes` and a nullable `totalBytes`. An unknown size displays an
  indeterminate progress bar. Check and download failures can be retried. **Later** defers
  the offered version for the tab session and an **Update available** button reopens it.
  Release notes and progress are optional for older shells.
  While an update is not ready, `app_version` supplies the running version and **Check for updates**
  calls `check_for_update_now`. The button is disabled while the call is pending. A `none` response
  shows "You're up to date.", an invocation rejection shows an inline error and allows retry, and
  `ready` replaces the check controls with the install banner.
  On `ready` the banner shows the version and a **Restart to update** button that calls `invoke('install_update')`. With notes,
  a **What's new** toggle (collapsed by default, `aria-expanded`) shows them under the banner as a plain text node
  (`white-space: pre-line`, never parsed as HTML). With a version, a **Release page ↗** link (`target=_blank`, which the shell
  opens in the system browser) points to `https://github.com/matella/storm-codex/releases/tag/desktop-v<version>`
  (`release_page_url`: only for versions made of ASCII letters, digits, `.`, `-`, `+` and starting with a digit; otherwise no
  link).
  The button is disabled while the call runs (one call per click sequence; it stays disabled on success, the shell restarts
  the app). A rejected call (or a missing shell) shows "Update failed: <reason>" inline (`update_failed_message`; the reason
  is the rejection string, an `Error`'s `message`, or the value as JSON) and re-enables the button. A call resolving with
  `undefined` counts as success.
  Without `window.__TAURI__` (browser, box) nothing is rendered and nothing polls.

## App diagnostics and interaction checks

- The WASM app installs a panic hook before routing and mounting, including in release. It logs the
  Rust source filename (no directory path), line and column to the local browser or WebView console.
  It does not log the panic payload or send telemetry, and does not prevent the WASM trap.
- Each live notification gets six seconds from the latest event, even when the text repeats (for
  example, two replays on the same map). Earlier timeouts cannot clear the current notification.
- Against a `web-rs/app` release build, run `node web-rs/app/tests/flash-flicker.cjs web-rs/dist/app`
  and `node web-rs/app/tests/manual-update.cjs web-rs/dist/app` from the repo root with Playwright
  and Chromium installed. The former mocks `/ws` and advances the browser clock; the latter uses
  real clicks with a mocked Tauri bridge and verifies the controls are absent without it. Neither
  test talks to a live updater or validates the Windows installer.
- Work that can outlive its page (anything after an `.await`, a timer, a window listener) must not read a
  signal or run a `Callback` of that page unguarded: in Leptos 0.8 reading a disposed signal, `with_value` on a
  disposed `StoredValue` or `run` on a disposed `Callback` panics, and the release build aborts. Use `try_*`
  (`try_get_untracked`, `try_run`, `try_with_value`), an `on_cleanup` alive flag (`ui::use_interval`), or remove
  the listener in `on_cleanup`. Setting a disposed signal is a harmless no-op. A scouting upload batch keeps
  sending the dropped files after the page is left. `node web-rs/app/tests/navigate-away.cjs web-rs/dist/app` covers the CSV export
  download (both bases), a bare `/api/` link, and leaving Players (search debounce), a scouting report (upload),
  Welcome (manual-names save) and the cast draft replay panel (key shortcuts) mid-flight; each scenario then
  checks for a panic and that router navigation still works.

## Internationalisation

- **Locales.** Twelve, in picker order (`RELEASE_LOCALES`). Codes are matched exactly and case-sensitively (`es-mx` is not `es-MX`; a bare `zh` or `pt` matches nothing).

  | `Locale` | code | BCP 47 tag | tier | plural categories |
  |---|---|---|---|---|
  | `En` | `en` | `en-GB` | reference | one, other |
  | `Fr` | `fr` | `fr-FR` | maintained | one, other |
  | `De` | `de` | `de-DE` | best-effort | one, other |
  | `Es` | `es` | `es-ES` | best-effort | one, other |
  | `EsMx` | `es-MX` | `es-MX` | best-effort | one, other |
  | `It` | `it` | `it-IT` | best-effort | one, other |
  | `Pl` | `pl` | `pl-PL` | best-effort | one, few, many |
  | `PtBr` | `pt-BR` | `pt-BR` | best-effort | one, other |
  | `Ru` | `ru` | `ru-RU` | best-effort | one, few, many |
  | `Ko` | `ko` | `ko-KR` | best-effort | other |
  | `ZhHans` | `zh-Hans` | `zh-CN` | best-effort | other |
  | `ZhHant` | `zh-Hant` | `zh-TW` | best-effort | other |

  **Review state of the best-effort catalogs.** Each `web-rs/i18n/<code>.json` below has all 169 English keys (the
  lint's `coverage` lines) and was written by the AI agent from `en.json`, with `fr.json` read for meaning. None has had
  a native reader yet; a catalog changes state here only when one signs it off. No badge in the UI: the picker lists
  languages plainly (approved spec 2026-12-03, D-L6).

  | Catalog | Review state | Form of address |
  |---|---|---|
  | `de` | machine-translated (agent), unreviewed, 2026-12-03 | du |
  | `es` | machine-translated (agent), unreviewed, 2026-12-03 | tú, Peninsular usage |
  | `es-MX` | machine-translated (agent), unreviewed, 2026-12-03 | tú, Mexican usage |
  | `it` | machine-translated (agent), unreviewed, 2026-12-03 | tu |
  | `pl` | machine-translated (agent), unreviewed, 2026-12-03 | ty |
  | `pt-BR` | machine-translated (agent), unreviewed, 2026-12-03 | você |
  | `ru` | machine-translated (agent), unreviewed, 2026-12-03 | вы |
  | `ko` | machine-translated (agent), unreviewed, 2026-12-03 | 합니다 statements, -세요 requests |
  | `zh-Hans` | machine-translated (agent), unreviewed, 2026-12-03 | 你 |
  | `zh-Hant` | machine-translated (agent), unreviewed, 2026-12-03 | 你, Taiwan usage |

  German, Spanish, Italian, Polish and Portuguese are likely serviceable as they stand; **`ru`, `ko`, `zh-Hans` and
  `zh-Hant` need a native reader first** before they can be called good. `zh-Hant` is written for Taiwan (伺服器, 檔案,
  設定), not character-converted from `zh-Hans`. Game terms follow the Heroes of the Storm client where the agent knew
  them; a reviewer should check first the terms the agent was unsure of: replay, draft, ban, takedowns, rank and custom
  game in every best-effort catalog, "session" in Chinese (会话 / 工作階段) and "Maps" (kept as plain "map": Карты, 맵,
  地图 / 地圖, not the client's "battleground"). A native test
  (`every_shipped_catalog_parses_with_the_runtime_parser`) parses every catalog the manifest lists with the runtime
  parser, so a non-string value (a translator's `null`) fails CI instead of falling that language back to English.

  **Plurals.** `plural(n, locale)` returns the CLDR category (`one`, `few`, `many` or `other`) of `n.unsigned_abs()`:
  `one` iff n = 1 in en, de, es, es-MX and it; `one` iff n is 0 or 1 in fr and pt-BR; in pl `one` iff n = 1, `few` iff
  n % 10 is 2 to 4 and n % 100 is not 12 to 14, else `many`; in ru `one` iff n % 10 = 1 and n % 100 is not 11, `few` and
  `many` as in pl; ko, zh-Hans and zh-Hant are always `other`; `qps` follows English. The table's category column is
  the single source: `manifest.json`'s `plurals` per locale, which a native test checks against `plural()` over 0 to 200.
  `t_plural(base, n, args)` reads `<base>.<category>` from the active catalog and, when that key is absent, the
  **English** text for English's own category of `n` (never the active locale's category against English, which has no
  `few` or `many`), so a best-effort catalog missing a form shows the English sentence, not a bare key.
- **Language choice.** One of the twelve locales, stored per browser under the `lang` key of `localStorage`. A `?lang=` query
  parameter overrides it; it is matched by exact equality against the codes of the shipped locales (`resolve_locale`), so
  an unknown, encoded or padded value is ignored and never overrides the stored choice. The top bar carries a **language chip**
  (`LangChip` in `layout.rs`, `.ds-lang` / `.ds-lang-select` in `ds.css`, beside the help button and the online indicator): a native
  `<select class="ds-lang-select">` with one `<option value=code>` per shipped locale, driven by `shipped()` and labelled with the
  locale's endonym (`t("lang.<code>")`: English, Français, Deutsch, ..., 繁體中文), in picker order; the select is labelled by `lang.switch`
  and the option for the locale the user asked for (`resolve_locale` over `?lang=` and storage, not `active()`) is selected. On
  `change` the DOM value is mapped back to a `Locale` by exact match against the shipped codes and only then handed to the switch;
  a value that matches none is ignored. A debug build also lists `qps`, labelled with its code (no catalog key). On screens up to 480 px
  the select is capped at `16ch` with an ellipsis so "Português (Brasil)" cannot push the nav off-screen. Picking another language stores it (`store_locale`, which reads the write back)
  and reloads the page once; picking the one already asked for does nothing. A `?lang=` override is cleared by a pick (`href_without_lang`; the page navigates with `location.replace` to the URL without it, other parameters and the fragment kept), because the override would otherwise win again after the reload. When the write does not stick (private window, blocked
  site data, full storage) the page does **not** reload (`switch_outcome` returns `Blocked`): the select is set back to the
  language the user had chosen (`requested`, the select's initial state, in the change handler) and says why in a visible note (`lang.blocked`), so a pick never loops through reloads that resolve the old language.
  **Degraded state (ruling R33: a silent fallback must tell the user it happened).** The chip renders a visible `.ds-lang-note` inside an always-present `role="status"` `aria-live="polite"` region (not a `title`, which assistive technology skips and touch/keyboard users never see) when `i18n::chip_notice` says so: `StorageBlocked` (a switch could not be persisted; cleared by the next successful attempt) or `CatalogUnavailable` (the locale the user asked for, per `resolve_locale` over `?lang=` and storage, is not the one in force because its catalog failed to load, so English is shown; text `lang.unavailable`). An explicit `?lang=en` over a stored `fr` is a request, not a failure, and shows nothing. `chip_notice` is a pure function with native tests; the rendering is not testable without a browser. **The way out of `CatalogUnavailable`:** a pick is a no-op only when the target is both the locale in force *and* the one asked for (`i18n::switch_is_noop`). So with English in force after a failed `fr` catalog, picking English persists `en` and reloads, which clears the notice for good — otherwise every load would re-fetch the broken catalog, wait up to the timeout before mounting, and warn again. The select already shows the requested locale there, so re-choosing it fires no `change` event: reloading the page retries the catalog (picking English clears the fallback). On narrow screens the note drops below the header as a full-width strip.
- **Adding a language.** A new language is a catalog file **plus a small enum arm and a front-end release**, not a catalog file alone: it needs a `Locale` variant with its arms in `code()`, `bcp47()` and `plural()`, an entry in `RELEASE_LOCALES` (and `DEBUG_LOCALES`), a row in `manifest.json` (`code`, `tier`: `reference`, `maintained` or `best-effort`, and `plurals`: the CLDR categories the language uses), and a wasm rebuild. `Locale` is a closed enum on purpose: that is what makes `resolve_locale` safe by construction (a URL or storage value can only ever select one of the fixed `&'static str` codes, never caller text), and CLDR plural rules are code, not data. What stays free is the size gate: a catalog is a static file outside it.
- **Catalog layer** (`web-rs/core/src/i18n.rs`). English (`web-rs/i18n/en.json`) is compiled into the wasm with
  `include_str!` and is always present as the fallback. Other locales are fetched as JSON at startup. A key missing (or
  empty) in the active catalog falls back to English per key, then to the key itself. Placeholders are named
  (`{count}`), and plurals are sibling keys (`matches.one` / `matches.other`), not ICU syntax.
- **Game vocabulary** (`core/src/heroes.rs`, `herodetail.rs`, `maps.rs`, `castctl.rs`, `patchnotes.rs`, `dashboard.rs`, `i18n::dim_url`). Every
  `/api/dim/{heroes,talents,maps}` fetch in `app`, `sources` and `overlay` goes through `dim_url`, which appends
  `?lang=<code>` whenever the active locale is a shipped language other than English. `Dim::label`, `DimTalent::label`
  and `MapLabels::label` return `displayName` and fall back to the English key when absent or empty; `DimMap::safe_slug`
  rejects path-traversal characters. `Portrait`, `Avatar`, `HeroPortrait` and `Splash` use `Dim::label` for `title`, `alt`
  and Unicode-aware initials while keeping image URLs and rings keyed by the English name. Across the app pages, cast
  control room, 2D replay viewer and OBS `sources`/`overlay` bundles, every displayed hero, talent and battleground name
  renders through `Dim::label`, `DimTalent::label` and `MapLabels::label`, while URLs, API queries, filter keys, `<option value>`
  attributes, asset lookups and comparisons stay on the English key. `SearchSelect` (`matchui.rs`) and `records.rs` map
  `(english_key, display_label)` options through `maps::display_option_label` and `maps::resolve_option_key` so users pick
  and type localized names while URLs and API queries keep English keys; `patchnotes::filter_heroes_labeled` and the Draft
  picker match both the English key and the localized label. `CAST_MAPS` keeps the 14 curated English map keys so the cast
  rail and draft console still work with reference sync disabled. Both OBS bundles (`sources` and `overlay`) resolve `?lang=` / storage before mounting, so `dim_url` fetches localized game vocabulary there as well.
- **Navigation labels** (`core/src/route.rs`). `TABS`, `NAV`, `NAV_STATS` and `NAV_TOOLS` are `const` tables, but
  `t()` returns a `String` resolved at runtime, so a table cannot hold a translation: it holds the **catalog key**, written
  `t_key("nav.matches")` (`i18n::t_key`, a `const fn`). It returns an **opaque `i18n::Key`** (private field, no `Display`,
  `Deref` or public accessor), so a table label cannot be rendered by accident: the only route to text is
  `i18n::tk(key)` (`NavGroup` and the top bar in `layout.rs`), and forgetting it is a compile error rather than a raw
  `nav.live` on screen. A label used as an identity or DOM string (an `id`, `aria-controls`) uses `Key::dom_slug()`
  (`nav.stats` -> `stats`, ASCII, language-independent: the group menu id is `ds-navgroup-stats` in every language),
  never translated text. `NavEntry` and the tables carry `Key` (paths and structure unchanged). `page_title` returns a `Key`
  as well and `layout.rs` resolves it for `document.title`. The i18n lint treats `t_key("..")` like `t("..")` and
  `t_plural("..", ..)` as a plural base requiring both `<base>.one` and `<base>.other` in `en.json`: the literal is
  not reported as prose and the key is checked against `en.json`. Keys follow `nav.<slug>` (`nav.patches`,
  `nav.scouting_report`); English values are the former labels verbatim. A native test
  (`every_nav_and_title_key_is_in_the_english_catalog`, using the test-only `Key::as_str`) fails on a key missing from
  `en.json`, because a lookup of an unknown key renders the key itself. All remaining literals in `layout.rs` and every other UI file were extracted during Plan 4.
  The scanner also ignores the lowercase CSS edge names and the `{k}:{v}px` template of `route.rs`'s inline-style builder
  (filter class 6), and `scripts/prose-baseline-check.py` compares the committed baseline with the live inventory and
  `en.json`: it exits non-zero when a baseline string is in neither (strings the scanner no longer calls prose are listed as reclassified, not lost).
- **Server errors** (`web-rs/core/src/api_error.rs`). The server answers every error as a code
  (`{"error": "<code>", ...args}`, `05-api.md` "Error bodies"), never prose, and the SPA turns it into catalog text in the
  UI language. `ERROR_KEYS` holds one `(code, t_key("error.<code>"))` per code the server and the standalone watcher can
  send, sorted by code; `error_text(code, args)` renders a known code from the catalog with its `{name}` arguments
  (`i18n::tk_args`), a watcher reason `not_imported_<class>` as `error.not_imported` with `class` (bare `not_imported` as
  `error.not_imported_unclassified`), `http_<status>` as `error.http` with `status`, and any other code-shaped value
  (same rule as the server's `is_code`: non-empty, `[a-z0-9_]` only) as `error.generic` with the code, so a code from a
  newer server still says something. A value that is not code-shaped (a ledger reason written by an earlier version, a
  transport error) is shown **as written**. `error_text_from_body(status, body)` reads a rejected body: a string `error`
  goes through `error_text` with every other top-level string or number field as an argument, `detail` excluded:
  `detail` is untranslated diagnostic text and is **never displayed alone**; the analysis import shows it as a secondary line (`error_parts_from_body` returns the text and the optional string `detail`); a body without one is `error.http`. A success body's notices `{"code", args…}` (the import's warnings) go through `warning_text`, which renders them with the same `error.*` keys.
  Consumers: `standalone::error_message` (folders, rescan, reference sync), the scouting-report analysis import, the
  `/cast` control room (banner, replay inspection, import and game replay, and the Draft tab's actions and replay
  load, `castctl::load_error_line`; the former `castctl::friendly_error`, `replay_error_text` and `load_error_message` are
  gone, their texts are catalog entries, minus the old `<code>: ` prefix; the banner adds the raw code in parentheses only
  for a code with its own entry, `api_error::is_known_code`, so a generic or HTTP text never repeats it), the rejected replays
  of the welcome page (`rejected[].reason`), and the matches and chat pages. `net::get_json_counted` and
  `/cast`'s `api.rs` still return the **code** (`http_<status>` when the body has none), because those pages branch on
  it (`perspective_required`, `bad_filter`, `q_too_short`); they call `error_text` where the text is shown. A native
  test (`every_server_code_has_a_key`) collects every `code!("…")` literal of `crates/storm-codex-server/src` and
  `crates/storm-codex-watcher/src` and fails on a code missing from `ERROR_KEYS`, or on an unsorted or duplicated table.
  `api_error.rs` is a **permanent** allowlist entry: its literals are wire codes and body field names, not UI text.
- **Startup.** `main.rs` resolves the locale, awaits `load_active_catalog`, then mounts, so there is no English flash. The
  fetch is raced against a 2 s timeout. A network failure, a non-2xx status, a timeout, a malformed body, JSON that is not
  an object or a non-string value all keep English: the page always mounts.
- **Document language.** At startup, before mount, `main.rs` sets `<html lang>` to the BCP 47 tag of the locale in force
  (the locale's `bcp47()` tag, see the locale table; English when a catalog failed to load), so screen readers, translation offers and spellcheck follow
  the UI. Set once: a language change reloads the page.
- **Number, date and time formatting.** The `Intl` helpers in `web-rs/core/src/net.rs` (`fmt_n`, `fmt_time`, `hhmm`,
  `long_date`, `fmt_date_short`, `date_block`, the queue-panel day label) take their locale from `active().bcp47()`, so
  formatting follows the language in force: every locale formats with its `bcp47()` tag from the locale table above. No front-end file but `i18n.rs` holds a literal locale tag: `net.rs` and `export.rs` (the exported report's timestamp)
  use `active().bcp47()`, and the i18n lint's fifth check enforces it across all four crates (a fast local guard test,
  `net_rs_holds_no_hardcoded_locale`, also reads `net.rs`, which is wasm-only). **Behaviour change
  for existing English users:** numbers were previously always formatted `fr-FR` (a narrow no-break space as thousands
  separator, comma decimal, `1 234,5`) and times `fr-FR` while dates were `en-GB`, a mix inherited from the removed React
  front-end. English now gets `en-GB` throughout (`1,234.5`, comma grouping, point decimal). This is intended and
  release-note-worthy; it is the one exemption to "every page matches the baseline". The `Intl` option objects are
  unchanged.
- **Asset path.** `/v2/app/i18n/<code>.json` (plus `manifest.json`, an array of `{code, tier, plurals}` objects, one per release locale in picker order; a native test pins it to `RELEASE_LOCALES`), copied by Trunk with
  `rel="copy-dir"` from the shared `web-rs/i18n/` (`href="../i18n"` in `web-rs/app/index.html`; Trunk puts the directory under its own name, so the served path is unchanged). The OBS bundles (`sources` and `overlay`) use per-bundle generated subsets committed under `web-rs/i18n-obs/{sources,overlay}/<code>.json` (generated by `python3 scripts/prose-scan.py --mode emit-obs-catalogs --manifest web-rs/i18n/manifest.json --out web-rs/i18n-obs` and kept in sync by CI; stored outside `web-rs/i18n/` so `app`'s `copy-dir` does not duplicate them), copied by Trunk with `data-target-path="i18n"` so they are served at `/v2/sources/i18n/<code>.json` and `/v2/overlay/i18n/<code>.json`. Both OBS crates disable `storm-web-core`'s default `embed-en` feature and call `i18n::install_english` with their own `en.json` subset, then resolve `?lang=` / storage, await `i18n::load_bundle_catalog` (2 s timeout, English fallback) and set `<html lang>` before mounting. The prefixes must agree with `public_url` in each bundle's `Trunk.toml`.
  **They are subdirectories, and that is load-bearing:** `scripts/check-web-rs-size.sh` measures only top-level files of each
  dist folder, so catalogs are outside the size gate and a language costs no wasm bytes. Measured: app bundle 1,142,593 before i18n;
  1,148,156 bytes brotli with the catalog layer, the language chip (including its degraded-state note) and a complete second language;
  1,151,699 bytes brotli (+3,543) once server error codes render from the catalog (the English catalog is compiled in, so its
  126 `error.*` entries count; sources 263,397 and overlay 218,334 bytes gzip). Do not make that script recurse.
- **CI.** The `prose scanner` step runs `python3 -m unittest discover -s scripts -p 'test_prose_scan.py'`.
  The `i18n lint` step (in the `web-rs` job, before the clippy and trunk steps, so it fails fast) runs `python3 scripts/prose-scan.py --mode lint` over
  `web-rs/{app,core,sources,overlay}/src` with `--manifest web-rs/i18n/manifest.json` and `--allowlist web-rs/i18n-allowlist.txt`. Catalogs are read as `<manifest dir>/<code>.json`; the manifest's `reference` row is the English catalog and its `tier` and `plurals` drive the checks (`manifest.json` and the debug `qps.json` are not catalogs). It runs ten independent checks and reports every problem before exiting
  non-zero: (1) a prose literal in a file the allowlist does not cover (a user-visible string not wrapped in a lookup);
  (2) a `t("..")` / `t_args("..", ..)` key used in source (outside `#[cfg(test)]`) and absent from `en.json`; (3) a key of
  `en.json` absent from a `maintained` catalog (`fr`; `""` counts as present; an English plural form counts as present when the catalog has every category of its own `plurals` for that base). A `best-effort` catalog never fails here: the lint prints one `coverage de: 169/169 (100%)` line per best-effort catalog to stdout, after the problems and in manifest order, and it never changes the exit code. An English key is covered when the catalog has it non-empty, or, for an English plural form, every category of the catalog's own `plurals` for that base (so Polish `matches.one/few/many` covers both English `matches.*` keys); a `""` is not covered; (4) a stale work-queue allowlist entry, one that matches no scanned file or only files with no prose literal left (the line must be deleted, which is what makes the queue shrink); (5) a hardcoded BCP 47 tag (a string literal that is exactly `xx-XX`, such as `"en-GB"`) in any scanned file except `web-rs/core/src/i18n.rs`, which defines them: use `active().bcp47()`; comments, prose that merely mentions a tag and `#[cfg(test)]` blocks are ignored. (6) in every non-reference catalog, a key whose `{name}` placeholders, compared as a multiset, differ from `en.json`'s (a value that drops `{count}` loses its number; one that adds `{foo}` shows it literally, because `t_args` leaves an unmatched placeholder as written); a plural form `base.<cat>` is compared with English `base.other`. **An empty value (`""`) is exempt and is the way to add a string without translating it:** the runtime treats it as missing and renders the English, so a PR adding UI text needs only an `en.json` entry and a `""` in `fr.json` — the spec's anti-goal is any PR needing translation work before it can merge. Only the exact empty string; `" "` is rendered, so its placeholders still count; (7) a plural base (`base.<cat>`, where English has `base.one` and `base.other`) in a catalog that lacks a category of that catalog's `plurals` or has one outside them (Polish and Russian need `one`, `few`, `many`; Korean and Chinese only `other`): plural keys are built at runtime with `plural(n, locale)`, so check 2 cannot see them and a missing form would render the bare key. English keeps its own rule, `x.one` needs `x.other` and the reverse; (8) in a non-reference catalog, a key that is not in `en.json` (plural forms of an English plural base belong to check 7); (9) a `lang.<code>` endonym whose value differs from English's (a translator "translating" `lang.de` would list German under a foreign name; `lang.switch` and the other `lang.*` messages are ordinary text); (10) a manifest row with no `<code>.json`, a `*.json` in the folder (other than `manifest.json` and `qps.json`) with no manifest row, a manifest without exactly one `reference` row, or a `tier` outside `reference | maintained | best-effort`. A scan directory that is missing, or a scan that finds no `.rs` file, is also an error. The key check sees only literal keys: a key held in a variable is invisible to it. There
  is no browser job in CI, so this static scan is the proof that every string goes through a catalog.
  The committed prose baseline is `web-rs/tests/prose-baseline.txt` (2,451 strings, captured before the catalog layer; 2,444 since the error-code change, which replaced the lines of reworded error texts and dropped the `/cast` replay and draft-load texts that duplicated a kept catalog entry; the file stays sorted on the unescaped strings, as `prose-scan.py` sorts its inventory).
  The `prose baseline check` step (first job, network-free) runs `python3 scripts/prose-baseline-check.py` and its unit tests. It fails on a lost string **and** on a reclassified one (a baseline string the scanner no longer calls prose) unless it is listed with a reason in `web-rs/tests/prose-reclassified.txt` (`string<TAB>reason`). That closes the escape hatch where a filter that wrongly drops a real UI string is excused by the same filter. The file starts with the five CSS strings of `route.rs` (filter class 6); every new line is a reviewed decision.
- **Pseudo-locale `qps`** (debug only). `python3 scripts/gen-pseudo-locale.py` writes `web-rs/i18n/qps.json` from `en.json`:
  ASCII letters outside `{placeholders}` become accented look-alikes, the text is padded by about 30% with repeated vowels
  (French runs 15-20% longer) and wrapped in brackets. It exists for a **manual layout check before a real language ships**:
  a clipped bracket shows truncation, an unaccented glyph shows a string that bypasses the catalog, a stretched label shows a
  hardcoded width. Placeholders are kept byte for byte so runtime substitution still works. The output is git-ignored and never
  committed; the `pseudo-locale generator` CI step runs `python3 -m unittest discover -s scripts -p 'test_gen_pseudo_locale.py'`.
  The `Locale::Qps` variant exists only under `#[cfg(debug_assertions)]` (code `qps`, BCP 47 `en-GB`), so a release build cannot
  name it. **`shipped()` therefore differs by profile**: `RELEASE_LOCALES` in release, `RELEASE_LOCALES` plus `Qps` in debug
  (which adds a `qps` option to the language select). `manifest.json` and its test stay bound to `RELEASE_LOCALES`, because the
  manifest describes what a release ships. `resolve_locale` matches against the shipped slice, so `?lang=qps` falls back to English
  in release. Trunk's `copy-dir` copies the whole `i18n/` folder, so delete a generated `qps.json` before building a release by hand
  (CI builds from a clean checkout, where it does not exist); the file is inert without the variant but is not meant to ship.
- **Allowlist** (`web-rs/i18n-allowlist.txt`). One path prefix per line, each with a comment naming its area; a file matching
  no entry is linted. It has two sections. **Permanent** entries are files that hold data or developer-facing text, not UI
  copy (`core/src/sanitize.rs`, `app/src/card.rs`, `core/src/i18n.rs`, `core/src/api_error.rs`), tagged `@permanent` before the comment: they are never extracted and never reported stale. The **work queue** is every
  other file that still holds unwrapped UI strings; extracting an area deletes its lines, so the list only shrinks (check 4 enforces the deletion) and a
  change must never add a work-queue line to pass; growth is visible only as a diff of the file. The first extraction
  (the navigation labels, `core/src/route.rs`) took the queue from 86 entries to **85**; Plan 4 PR 2 extracted all OBS
  `sources`, `overlay`, and shared core modules (18 files removed, leaving **63** entries; both OBS bundles are 100%
  localized via their per-bundle subsets under `web-rs/i18n-obs/`); Plan 4 PR 3 extracted the app shell, standalone
  controls, Welcome, Admin, and shared core modules (`live.rs`, `net.rs`, `standalone.rs`, `whatsnew.rs`; 16 files
  removed, leaving **47** entries); Plan 4 PR 4 extracted the 14 stats, archive, player, and session pages plus 6
  supporting core modules (`aggregates.rs`, `dashboard.rs`, `herodetail.rs`, `heroes.rs`, `insights.rs`, `players.rs`;
  20 files removed, leaving **27** entries); Plan 4 PR 5 extracted match detail, match insights, 2D replay viewer, live
  game, patch notes, and 5 supporting core modules (`matchdetail.rs`, `livegame.rs`, `replay2d.rs`, `patchnotes.rs`,
  `card.rs`; 12 files removed, leaving **15** entries); Plan 4 PR 6 extracted the Cast control room, Scouting,
  Overlay Builder, and 4 supporting core modules (`castctl.rs`, `scouting.rs`, `reportexport.rs`, `overlay_layout/wire.rs`;
  15 files removed, emptying the work queue to **0** entries — only the 4 `@permanent` entries remain). Measured
  bundles after full UI extraction and Plan 5 first-run wizard alignment (`en.json` 1,846 keys): `app`
  **1,260,005 bytes br** (cap 1,350,000; +141,994 B vs `46bd1dc`'s 1,118,011 B), `sources` **279,095 bytes gzip**
  (cap 300,000; +16,530 B vs `46bd1dc`'s 262,565 B), `overlay` **231,668 bytes gzip** (cap 300,000; +13,911 B vs
  `46bd1dc`'s 217,757 B).
- **Fonts per script** (`web-rs/app/fonts.css`, `web-rs/app/fonts/`). Each script is more `@font-face` rules under the
  **existing** `font-family` names (`Figtree`, `Big Shoulders Display`, `JetBrains Mono`) with its own `unicode-range`, next to
  the latin and latin-ext rules. The browser downloads a face only when the page contains a character in its range, so an
  English or French reader never fetches Cyrillic, and no component or CSS that uses the families changes. French needs no
  new face. **Cyrillic** (range `U+0301,U+0400-045F,U+0490-0491,U+04B0-04B1,U+2116`) uses **Noto Sans** for Figtree
  (400/500/600), **Oswald** for Big Shoulders Display and **JetBrains Mono** itself (400/600). Oswald is the heading face
  because it is condensed like Big Shoulders, so Russian headings keep the Nexus Codex look; its top weight is 700 against
  Big Shoulders' 900, so the 800 and 900 rules both use `oswald-cyrillic-700` and Cyrillic headings read slightly lighter
  (accepted, not a defect). Seven files (46,084 bytes) from Fontsource 5.3.0 (the release Fontsource metadata calls
  noto-sans v42, oswald v57, jetbrains-mono v24), SIL OFL, served by jsDelivr only at vendoring time.
  **`fonts.css` is generated** by `sh scripts/vendor-fonts.sh` from a (family, weight, subset, file, source) table in the
  script: edit the table, never the CSS. The script fetches any missing pinned file and fails hard on a checksum mismatch
  against `fonts/SHA256SUMS`, or when a table pin differs from the one recorded in `fonts/SOURCES` (so a version bump can
  never pass silently: plain mode fails naming the file and both pins). `--update` is the bump workflow: it re-fetches
  every file whose pin changed, then rewrites both manifests. Plain mode makes no request when every file is present (CI relies on
  that), and rewrites the CSS deterministically (a second run is byte-identical). Adding a script is a data change: new
  rows, a range, a run. **Provenance gap**: the 16 latin and latin-ext files have no upstream in the script (source `-`),
  so their `SHA256SUMS` entries only detect drift (`--update` blesses whatever is on disk) and a deleted latin file is
  reported missing, not restored. **CI** (the `web-rs` job) runs the script, then fails if `git status --porcelain
  web-rs/app` reports anything — not `git diff`, which ignores untracked files — so a hand-edited `fonts.css`, a swapped
  woff2, a vendored face deleted from git (which the script would silently re-download) or a stray `.tmp` from a failed
  fetch all fail the build.
  `app/fonts/` holds 192,212 bytes of font files before and 238,296 after (+46,084). With the two manifests
  (`SHA256SUMS` 2,414 bytes, `SOURCES` 512) the directory is 241,222 bytes (`du`: 280 kB). **The bundle
  figure is unchanged**: `scripts/check-web-rs-size.sh` sums only the top-level files of `dist/app` and the fonts sit in
  the `fonts/` subdirectory copied by Trunk's `copy-dir`, so they are outside the size gate (only the CSS rules count, a few
  hundred bytes). That loop must stay top-level-only.
  **CJK uses system faces, not vendored ones** (amendment D-L5 drops the CJK vendoring of D12). `web-rs/app/theme.css`
  (not the generated `fonts.css`) overrides `--body`, `--display` and `--mono` under `:root:lang(zh-CN)`, `:lang(zh-TW)` and
  `:lang(ko-KR)`, the values `<html lang>` takes from `Locale::bcp47()` for `zh-Hans`, `zh-Hant` and `ko`. Each stack keeps the
  vendored Latin face first, so Latin glyphs look as before, then the regional system face for Han and Hangul glyphs:
  Microsoft YaHei, PingFang SC, Noto Sans CJK SC (Simplified); Microsoft JhengHei, PingFang TC, Noto Sans CJK TC
  (Traditional); Malgun Gothic, Apple SD Gothic Neo, Noto Sans CJK KR (Korean). No CJK file is downloaded, so the bundle,
  `app/fonts/` and the size gate are unchanged apart from a few hundred bytes of CSS. A device with none of those faces falls back to
  the browser's own CJK default.

## Talent Builder, icons & HotS build codes (`ASSET_LAYOUT = 2`, 2027-01-02)

- **Talent icons & fallback**: `crates/storm-codex-server/src/refdata/{load,mod,standalone}.rs` bumps
  `ASSET_LAYOUT = 2` (`refdata_asset_layout` setting) and marks talent icon entries with
  `ImageCopy::optional = true`. `GET /images/talents/{name}` serves `abilitytalents/*.png` copied
  from `HeroesOfTheStormPatchNotes` when present in `assets.json`; missing optional files never fail
  refdata staging, and the UI (`web-rs/app/src/talents_ui.rs`) validates paths via
  `talent_icon_src` (rejecting traversal/non-`.png`) and reveals an ability-type/initial fallback
  glyph from a single capture-phase `error` listener when an icon fails to load.
- **Corner slot numbers (`#1..#5`)**: `/api/dim/talents` and `/api/hero/{hero}/talents` expose
  `sort`, `abilityType`/`ability_type`, `isQuest`/`is_quest` (plus `description` on hero talents),
  and `aggregate_talents` seeds 0-pick hero talents sorted by `sort`. Each icon renders its `sort`
  slot badge in the corner (`1..=9`).
- **7-column tree & inspector (`TalentTreePanel`)**: renders `Lv 1 | 4 | 7 | 10 | 13 | 16 | 20`
  left to right (`TALENT_TIER_LEVELS`), an **`All talents` | `Selected only`** toggle, presets
  (**Default**, **Most picked**, **Highest WR**, **Clear**), quest badge (`!`), and a hover/click
  description inspector using safe `web_sys` DOM builders (`create_element` + `set_text_content`,
  zero `inner_html`). `render_build_row` and `copy_code_btn` are shared across `pages/hero.rs`,
  `pages/companion.rs`, and `pages/match_detail.rs`.
- **HotS `[T...,Hero]` clipboard codes**: `/api/dim/heroes` exposes `hyperlinkId`
  (`Dim::hyperlink_id`); `web-rs/core/src/herodetail.rs` provides `encode_hots_build`,
  `encode_picks_hots_build`, `decode_hots_build`, and `default_or_top_build` to power **Copy
  default build**, **Copy build**, **Import `[T...]`**, and share links (`/talents?hero=&code=`).
- **Dedicated `/talents` page & Saved Builds CRUD**: `pages/talents.rs` pairs a 91-hero rail (`/`
  search shortcut) and `AggFilterBar` with `TalentTreePanel` (`show_saved=true`) backed by
  `GET`/`POST /api/builds` and `PUT`/`DELETE /api/builds/{id}` (Load, Copy build, Make default,
  Delete).
- **Verified release bundles (`#214`, top-level `web-rs/dist/`)**: `app` **`1,347,225 B br`**
  (cap `1,350,000`), `overlay` **`215,454 B gz`** (cap `300,000`), `sources` **`251,670 B gz`**
  (cap `300,000`), all `wasmValid=true`. Localization adds 29 `talents.*` keys (`2,134/2,134` =
  100% across all 10 best-effort locales).

## Loading feedback

The approved [Nexus loading design](../specs/2026-12-03-nexus-loading-design.md) uses the D
mark with an accessible status and a skeleton matching the pending content. The shell stays
mounted, usable results stay visible during same-view refreshes, and appended pages reserve
row space. Imports report real progress. Scouting uploads show D beside the active replay in the queue.
Actions show activity where they started. A CSS
delay suppresses visual activity on fast reads. Reduced motion preserves the static shapes
and labels. Search, no results, errors and idle live feeds remain distinct. The prose
baseline tracks the scoped catalog labels that replace the previous generic loading messages.

OBS builder activity stays in the operator interface. The branded waiting mark is an
explicit choice for on-air use through the separate `/v2/overlay/custom?scene=waiting` browser
source. With reduced motion enabled, the draft team's turn indicator and the active pick
or ban stay static. Existing live sources keep their current output and refresh semantics.

## Loading (bundles)

One wasm bundle per page family (`overlay`, `sources`, `app`): an OBS source only loads the bundle of its family, and the app is one
bundle for all its pages (no per-page splitting). Budgets: see "Contract" above (OBS bundles <= 300 kB gzip, app <= 1.35 MB brotli).

## Conventions

- **Single API layer**: `core/net.rs` (wasm only: `get_json`, `write` / `write_raw` with the admin Bearer, `/ws` with reconnection after
  2 s and re-read of `cast` / `draft` on every reopening so that the OBS overlays catch up on missed events, polling) and `app/ui.rs`
  (`fetch`, a `LocalResource` per page; shared reference data and operator names; `LiveBus` signals bumped by the live channel).
- The parser's **mirrored constants** (modes 500xx, `MessageType`, `MessageTarget`...) are replicated where the front-end displays them — if
  `constants.json` (storm-stats) changes, sync them.
- Scouting: types and pure helpers in `core/scouting.rs`, HTML export in `core/reportexport.rs` (pure) + `app/export.rs` (browser).
- Match card: `core/card.rs` (pure: card contents `build_card`, text fitting, `layout` → display list of rects, texts,
  portraits and the MVP crown; native tests) + `app/card.rs` (browser: `document.fonts.load`, same-origin images, replays
  the list on an offscreen canvas, `toBlob` PNG → `clip::download_blob`). Hero portraits/rings come from the
  reference-aware `Dim` and revision; missing portraits draw initials, a missing minimap leaves a plain background.
- Avatars: vendored portraits `/images` + universe colour ring (`core/heroes.rs`); initials fallback.
- Match detail data: **everything comes from `GET /api/matches/{id}`** (the complete storm-stats `match` object) — no endpoint per
  sub-block; a new UI block takes what it needs from that object.
- **Admin token**: `net::write` adds `Authorization: Bearer <admin_token>` (localStorage, entered in Admin). Without a token or without
  storage (private browsing, OBS source): no header.
- Search / linked accounts: pure, tested helpers in `core/players.rs` (`seen_range`, `recent_names` = 3 most recent + count of the rest,
  likely alias = confirmed link, otherwise the 1st HIGH suggestion, **never** a LOW suggestion). A "same person" link is a note: no profile merge.
- Dev and tests: see `09-operations.md` / `10-developpement.md` (`trunk build`, `cargo test` and clippy in `web-rs/`, native for `core`, wasm
  target for the rest). Pure logic lives in `core` with native unit tests; there is no JavaScript toolchain left.
