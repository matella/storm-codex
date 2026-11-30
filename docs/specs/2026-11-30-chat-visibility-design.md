# Match chat — discoverability and ideas from hotsreplay.com

Date: 2026-11-30 · Status: **tiers 0–3 approved by the operator and implemented** (2026-11-30);
tier 3 ships with **one open decision for the operator** (how to index the search — see
"Tier 3: what was built, and the one decision left"); tier 4 still open — see
"Open questions for the operator".

## Decision and delivery (2026-11-30)

The operator approved doing the whole proposal; tier 3 was then deferred to its own commit because
no Postgres was reachable on the machine, and hard rule 4 ("measure, do not estimate") plus the
migration gate of `10-developpement.md` make an unapplied, unmeasured migration an incomplete
change. Delivered here, all front-end:

- **Tier 0** — sticky section bar on `/match/:id` with a `Chat (N)` chip, `Chat` count in the match
  header, `💬 N` badge per speaking player in the scoreboard (opens the feed on them), and an empty
  state that distinguishes a silent replay (naming the discarded observer messages) from a filter
  that hides everything.
- **Tier 1** — free-text search, player chips with counts, team and recipient chips, `shown / total`
  counter, `reset filters`, and **Copy text** / **Copy Markdown** exports.
- **Tier 2, part A1** — a message's clock shows that moment in the Replay 2D tab.
- **Tier 2, part A2 (pings on the minimap) was not attempted**: the 2026-09-08 spec makes it
  conditional on first proving that `m_point` shares the frame of reference of hero positions, which
  needs a real replay in a browser. Not proven, so not built — as that spec instructs.

## Tier 3: what was built, and the one decision left (2026-11-30)

Built: migration `0025_match_messages` (derived read table + the `chat_fold` search key as a STORED
generated column), `project::index_messages` feeding it on every projection, `GET /api/chat`
(`q`, `player`, `mode`, `from`/`to`, `limit`/`offset`, `X-Total-Count`, each hit carrying its game,
its resolved author and its neighbouring messages), and a `/chat` page **in the Stats group of the
top nav** — the entry point that makes the feature exist for someone reading the top bar. A hit
links to `/match/:id#msg-<loop>`, which the match feed scrolls to on arrival; the layout's
click interceptor now carries a link's fragment, which it used to drop.

**Verified**: the migration applied at server startup on the dev Postgres, and the backfill
reconciles exactly against `matches.data` (**expected 221 = actual 221 rows, 0 mismatched matches**,
30 games). A first run disagreed by 6 rows; that was traced to two matches left behind by an earlier
*failed* run of the new test, not to the migration, and a clean re-apply reconciles.

**Two things the part-D spec got wrong, corrected here**: its migration number `0010` is taken
(scouting), so this is `0025`; and its `pg_trgm` + GIN trigram index cannot be used, because
migration 0011 already records that these migrations run at startup against the box's shared
Postgres — now also the standalone app's embedded one — where creating an extension needs rights
the server does not have. `unaccent` is out for the same reason, so `chat_fold` spells the fold out
with `translate`/`replace` and matches the front-end's `core::matchdetail::fold` character for
character (verified on `Déjà Vu`, `Zapomniałem`, `Grüße`, `Ørn`, Cyrillic).

### The decision — **A, taken by the operator on 2026-12-01**

With no text index, the search is a scan. Measured on a synthetic archive of the real shape
(3,330 games / 119,021 messages), the **p95 holds for short searches and breaks for long ones**:
`q=gg` 91.7 ms, `q=deja` 95.1 ms, `q=gg&player=…` 8.0 ms, but `q=report him` 205.8 ms and a
no-hit needle 265.0 ms. Cost grows with the **needle length**, not the hit count. Full numbers and
method in `docs/spec/01-architecture.md`. Note also an **unexplained gap**: the same statement runs
in 15–37 ms inside PostgreSQL and 18–37 ms through the axum stack in-process, so the 200–265 ms seen
over HTTP is not accounted for by the query itself and was not diagnosed.

Three ways out were put to the operator, who chose **A**: ship the substring scan and accept the
relaxed budget for this one route, with the diagnosis below still owed. The reasoning recorded with
the decision: an index only attacks the PostgreSQL share of the response (15–30 ms of a 200–265 ms
request), so until the rest of that time is explained, B or C would buy a migration — and, for B, a
real loss of substring matching — without any certainty of bringing the endpoint under budget. The
common short search is already inside it.

| | What it costs | Search behaviour | Measured |
|---|---|---|---|
| **A. Ship as is** | nothing | substring everywhere (`ort` finds `report`) | p95 92 ms short, 265 ms long — needs you to accept a relaxed budget for this one route |
| **B. Built-in tsvector GIN index** | a new migration; no extension | word and prefix only — `ort` would stop finding `report` | 3.2 ms counting the same hits |
| **C. `pg_trgm` GIN index** | lifting the "no CREATE EXTENSION" rule of migration 0011, on the box **and** in the standalone app's embedded Postgres | substring, unchanged | not measured (extension not installable here) |

**Still owed, and the next step on this route**: diagnose the gap before reconsidering an index.
The cheapest decisive experiment is to time the `fetch_one` call inside the handler and compare it
with the total request time — if the query call is ~200 ms the cost is the round trip (and the
`EXPLAIN ANALYZE` figures above were taken in different session state); if it is ~20 ms the cost is
in the axum or response path, where no index would ever help. Only then is B or C worth buying, and
if it is, **B before C**: C needs `pg_trgm` present in the box's Postgres *and* in the standalone
app's embedded one, and a migration that fails at first start is the same class of fault as the
accented-profile bug fixed on 2026-11-30.

Not done: the tier 4 policy calls, and the `💬` count on the match-list rows — now cheap to add
(`count(*)` per page row against the `(match_id, seq)` primary key), but it is another contract on
`GET /api/matches` and was left out of this change rather than slipped in.

> Two axes asked for by the operator: (1) what is worth taking from `hotsreplay.com`, (2) the chat
> feature is not visible enough. This document is the written proposal; per rule no. 0 no code and
> no contract changes before approval.
>
> Related, **still unapproved** spec: `docs/specs/2026-09-08-chat-de-match-design.md` (parts A–D).
> This document does not replace it — it reuses its parts, corrects its now-stale references and
> adds what it was missing (the discoverability work). See "Relationship to the 2026-09-08 spec".

## 1. What exists today (verified in the code, 2026-11-30)

The "chat" of Storm Codex is the **in-game chat recorded in the replay**, decoded by
`storm-stats` and carried in the match projection. There is no live chat, no WS channel, no user
accounts: `migrations/` has no users table, the only credential is the admin Bearer. The app is
**single-operator** (box or standalone desktop). That fact decides several judgements below.

| Surface | Where | What it does |
|---|---|---|
| Extraction | `crates/storm-stats/src/process/messages.rs` | `type` (Chat 0 / Ping 1 / LoadingProgress 2 / PlayerAnnounce 5), `player`, `team`, `recipient`, `loop`, `time`, `text`, `point{x,y}`, `announcement` |
| Transport | `GET /api/matches/{id}` → `match.messages` | nothing chat-specific; everything rides on the match object |
| Feed | `ChatLog`, `web-rs/app/src/pages/match_detail.rs:221` | section **"Match chat"**, numbered **#9 of 11** in the Score tab: clock, portrait, team-coloured name, `all`/`allies` badge, text; two toggles `pings (N)` / `callouts (N)`; a static `N messages` pill |
| Ping count | `BmTable`, `match_detail.rs:287` + `core/matchdetail.rs:589` | "Pings" column of the Taunts & pings table |
| Chat habits | `GET /api/players/{toon}/chat`, `crates/storm-codex-server/src/players/chat.rs` | **measures only, the text is never returned**: per-game volume, all/team share, early/mid/late, top words (≥ 3 distinct messages), `enough` ≥ 5 games |
| Habits UI | `PlayerChat`, `web-rs/app/src/pages/player.rs:29` | section #3 "Chat" of the player Stats tab; compact line in the scouting "Their players" card |

What the data already carries and nothing shows: the pings' `point{x,y}`, and the per-player
message counts (trivially derivable from `match.messages`, already loaded in the page).

### Diagnosis of the visibility problem

The chat section is **not badly placed** — it sits right after the Timeline, which is the correct
neighbour. The problem is that **nothing anywhere advertises that it exists**:

- `/match/:id` has **no section navigation**. `/player/:toon` (`player.rs:220`) and
  `/scouting/:id` (`scouting_report.rs:1332`) both have a sticky `.ds-nav` chip bar; the match page
  has only `Score | Replay 2D | Save as image | raw dump`. The chat is reachable only by scrolling
  past the draft, the scoreboard, the level curve, team XP, three insights sections and the timeline.
- The match header shows Takedowns / Team level / First objective / First fort / First keep —
  **no message count**, although `match.messages` is already in hand.
- The scoreboard shows APM but no per-player message count; the only hint is the "Pings" column of a
  table that comes *after* the chat.
- `/matches` shows no `💬` badge: `list_matches` (`read.rs:58`) returns no message count, so there
  is nothing to badge without new data (see Tier 3).
- The nav has 14 tabs (`core/route.rs:256`) grouped as Session / Live / Stats(9) / Tools(2) / Admin.
  **Chat appears in none of them.** A reader of the top bar has no way to know the feature exists.
- Empty state: a bare `no message` row (`match_detail.rs:248`), which says nothing about *why* —
  notably that **observer messages are discarded by the parser** (hots-parser parity,
  `process/messages.rs`), which is exactly what bites in custom games.

## 2. What hotsreplay.com does (observed 2026-11-30, demo replay)

`hotsreplay.com` is **a chat viewer first**: the whole product is "drop a .StormReplay, read the
chat". Nav = `Chat | Match | Career | Forensics | Library`, with Chat as the home page.

Chat view, observed:

- **Match header card**: map, file name, duration, date, and **`💬 98 messages`**.
- **Both rosters side by side**, each player showing **`💬 21`** when they spoke. Clicking a player
  filters the feed to them; clicking a team header filters to that team ("click: blue team only").
- A **player dropdown listing only the players who spoke**, each with their count
  (`🔵 Player (Samuro) [21]`).
- Transcript lines as `[00:18] 🔵Player(Samuro): lets do 4-1 ?`; a ping renders as `"ping"`.
- **No free-text search** in the feed (checked: player and team filters only).
- Export row: **Copy Output**, **Copy Markdown** ("ready to paste into Reddit / Discord / GitHub /
  Notion"), **Download TXT**, **Download Image**, **Copy Image**, **Share Link** (private, 180 days,
  with a link-preview card), **Generate Report**.
- Cross-links out of the chat: `📊 Match Scoreboard`, `🔬 Forensics`.
- **Translate** the feed into 12 languages, via a pluggable AI provider (Gemini / Groq / DeepL /
  any OpenAI-compatible endpoint), key stored in the browser only.
- **Generate Report** = a *Toxic Behavior Report Generator*: pick the offending player, tick the
  evidence quotes, get a prefilled "Heroes of the Storm Report Ticket" letter (match time, map,
  duration, offender, violation category, then the quoted lines) and copy it. The header also
  carries a joke CTA, "Snitch to Blizzard Daddy".
- Settings: chat colours per team; **timestamp format** (game time / total seconds / hidden);
  AI & translation; **Privacy & Safety** = *mask player names with asterisks*, *hide the BattleTag
  numeric code* — explicitly so a chat image is safe to share; config export/import.
- Elsewhere: local folder lock + "Latest 10 Replays" (click a row → its chat), Career (local
  IndexedDB index), Library with a **Hotkey Smurf Scan**, Forensics (input/trajectory anti-cheat).

**On "social interaction around replays": there is none in-app.** No comments, no profiles, no
public match pages, no feed. Their social layer is (a) export formats aimed at Discord/Reddit,
(b) a private share link, (c) external Telegram/WhatsApp group links in the About section. So the
honest answer to that part of the question is: the thing to copy is *shareable artefacts*, not a
community layer — and a community layer would make no sense in a single-operator app anyway.

## 3. Axis 1 — ideas worth taking, each judged

Already ours, nothing to take: pings and announcements toggles (we have them, plus taunts, dances,
sprays and voice lines in the BM table), scoreboard cross-link (our Score / Replay 2D tabs),
hotkey-based smurf detection (Identity tab, migration 0015), APM (migration 0016).

| # | Idea | Value for us | Cost | Verdict |
|---|---|---|---|---|
| A | **Per-player and per-team message counts, click to filter** | High. It is the one thing they do well that we do not have at all, and it is what makes a 98-message feed readable | Low — pure front-end, `match.messages` already loaded | **Take.** This is 2026-09-08 part B (player chips + recipient filter), plus the counts they display and the spec forgot |
| B | **Free-text search in the feed** | High (find "gg", a call-out, a name) | Low — pure front-end helper + tests | **Take.** They do *not* have it; part B as written already covers it |
| C | **Copy as text / Markdown** (`[mm:ss] Name (Hero): text`) | High. This is how a chat actually leaves the app today — Discord, a forum, a report | Very low — string build + clipboard; `web-rs/app/src/clip.rs` already exists | **Take.** Cheapest real win after the counts |
| D | **Chat as an image (PNG)** | Medium. Nice for sharing, redundant with C for most uses | Medium — a canvas renderer; we already have one (`app/src/card.rs`, 1200×675 match card) | **Operator call.** It contradicts a written rule: the match-card spec says the PNG never contains chat, toons or `#tag` (`core/card.rs:5`). If yes, copy their mitigation (name masking, hide `#tag`) and amend `2026-11-19-match-card.md` |
| E | **Private share link (180 days)** | Low here. We are local/self-hosted with no sharing service, and a link means publishing chat text off-box | High — needs a hosted service + a privacy decision | **Do not take.** Static match sharing is already a part of `2026-09-08-github-pages-design.md`, with its own open privacy question; keep it there |
| F | **Translate the feed** | Real (EU chat is multilingual) but narrow for one operator | High *in kind*: an external API, a key, a settings surface — against the project's "fully local, no external service" line | **Defer.** Mention, do not plan. If ever wanted, it needs its own spec and an ADR, not a sub-task |
| G | **Evidence pack / report letter** (pick a player, tick lines, prefilled ticket) | Medium-high, concrete: it is what you do after a toxic game | Low — selection + template, same engine as C | **Operator call.** Mechanically it judges nothing (you choose the lines), but it sits against "the feed shows, it does not judge" (2026-09-08) and "no toxicity score" (chat habits). Yours to allow or refuse |
| H | **Timestamp format + name masking for exports** | Only matters once C or D exist | Very low; `matchCard.showNames` in `localStorage` is the precedent | **Take as a sub-item of C/D**, not on its own |
| I | **Chat as a top-level destination** ("Latest replays → click a row → its chat") | High — this is the whole answer to axis 2 | High — needs cross-match data (Tier 3) | **Take**, as part D + a nav entry the spec forgot |
| J | **`💬 N` in the match header and per player in the roster** | High for discoverability: it advertises the feed before you reach it | Free on the match page (data in hand); **not** free on `/matches` (no count in the API) | **Take the free half now**, defer the list badge to Tier 3 |

Deliberately not proposed, with the reason: in-app comments or a community feed (no multi-user
model, and their site has none either); toxicity scoring or sentiment (ruled out twice in our own
specs); a separate "Chat" tab on the match page (a tab would hide the feed from anyone scrolling
the dossier — the opposite of the goal).

## 4. Axis 2 — visibility, concrete proposals

Ranked by value / cost. V1–V4 are front-end only and touch no contract other than
`docs/spec/08-frontend.md`.

**V1 — Give `/match/:id` the sticky section bar the other dossiers already have.**
Reuse `.ds-nav` (`ds.css:73`, already sticky, already used by `/player/:toon` and `/scouting/:id`):
one chip per section, including **`Chat (98)`**. Zero new CSS, zero new data. This alone turns the
chat from invisible into one click away, and incidentally fixes navigation for the other eight
sections of an 11-section page.

**V2 — Put the message count in the match header.** Next to Takedowns / Team level, a
`💬 98 messages` stat whose click scrolls to the section. Free: `match.messages` is already in the
page. This is their header card, applied to our dossier.

**V3 — A `💬` count per player in the scoreboard, each one a filter entry.** The scoreboard is the
one thing the operator always reads. A count there (next to APM, or as a small badge on the name)
that scrolls to the chat *pre-filtered on that player* makes the feed something you arrive at on
purpose. Free data; depends on idea A for the filter.

**V4 — An honest empty state.** Replace the bare `no message` with a line that says what happened:
a genuinely silent game, versus **observer messages being discarded by the parser** (relevant to
your custom games). Keep the pills visible so the section does not look broken.

**V5 — A `/chat` route in the Stats nav group.** The only change that makes the feature *exist* for
someone reading the top bar: cross-match search ("who said 'report' and when", "every game where X
talked"), grouped by match, click → the match anchored on the message. This is part D, and it also
gives the `💬 N` badge for `/matches` and the session list for free (one `count(*) GROUP BY
match_id` on the new table). Highest cost: a migration, an endpoint with the p95 < 100 ms budget, a
page, and four `docs/spec/` sections.

**Not recommended: an unread indicator.** Asked about, but I do not think it means anything here.
The replay chat is a historical artefact of a finished game; nobody is writing to the operator, so
there is no "unread". The genuine underlying need — "there is something in here worth a look" — is
what V2/V3's counts serve. If the operator wants a *new since last visit* notion, that belongs to
the Session page's list of games, not to the chat, and should be specced as such.

## 5. Recommendation

| Tier | Content | Risk | Contract impact |
|---|---|---|---|
| **0** | V1 + V2 + V3 (counts) + V4 | None — front-end, data in hand | `08-frontend.md` only |
| **1** | Idea A (player/team filters with counts) + B (search, `N / M` counter) + C (copy text / Markdown) = **part B of the 2026-09-08 spec, extended** | Low — pure front-end, helpers unit-tested in `core` | `08-frontend.md` |
| **2** | Part A1 (click a message → seek the 2D viewer at `msg.time`); A2 (pings on the minimap) **only if** the `m_point` frame-of-reference check passes | Medium — touches `replay.rs` state ownership | `08-frontend.md` |
| **3** | Part D: `match_messages` read table + `pg_trgm`, `GET /api/chat`, **`/chat` in the Stats nav** (V5), `💬` badges in the lists | Highest — migration, API budget | `05-api.md`, `06-modele-donnees.md`, `08-frontend.md`, `01-architecture.md` |
| **4** | Operator policy calls: D (chat image), G (evidence letter), F (translation) | n/a until decided | per item |

Suggested order: **Tier 0 first** (it is a few hours, it has no contract surface beyond
documentation, and it is the actual answer to "the chat is not visible enough"), then Tier 1, then
decide Tier 3 on appetite. Part C of the 2026-09-08 spec (dead-player marks, interleaved deaths and
objectives, density band) is good but is the most front-end work for the least discoverability —
keep it after Tier 3.

## 6. Relationship to the 2026-09-08 spec

That spec is still listed in `docs/STATUS.md` under "⚠ AWAITING OPERATOR APPROVAL"; nothing was
built. It needs three corrections before any part of it is implemented, because the front end was
replaced after it was written:

1. **Stale references.** It points at `web/src/pages/MatchDetail.tsx:269`, `web/src/api.ts`,
   `web/src/replay2d.ts`, vitest and the TanStack cache. The React front is gone (`web/` now holds
   only untracked build leftovers). The real targets are `web-rs/app/src/pages/match_detail.rs:221`
   (`ChatLog`), `web-rs/core/src/matchdetail.rs` for the pure helpers (`cargo test`, not vitest),
   `web-rs/app/src/replay.rs` for the 2D viewer, and Leptos resources instead of the TanStack cache.
2. **Migration number collision.** It proposes `0010_match_messages.sql`; `0010` is
   `0010_scouting.sql`. The next free number is **0025**.
3. **It has no discoverability section** — the gap the operator is pointing at. Tiers 0 and V5 above
   fill it.

If the operator approves anything here, the clean move is to re-issue the 2026-09-08 spec as a
dated amendment (or supersede it with this document extended) rather than implement from stale
file references.

## 7. Open questions for the operator

1. **Observer messages** stay discarded by the parser (hots-parser parity). The 2026-09-08 spec
   already asked this and it is still unanswered: do you want a separate spec to investigate
   lifting the filter for custom games, or is it of no interest?
2. **Chat in exported images** (idea D): keep the blanket rule "the PNG never contains chat", or
   carve out a dedicated chat image with name masking and `#tag` hidden?
3. **Evidence letter** (idea G): acceptable as a pure selection-and-template tool, or does it cross
   the "the feed shows, it does not judge" line you set in September?
4. **Translation** (idea F): worth an external API dependency in an app whose selling point is being
   fully local? My read is no, but it is your call.
5. **Scope to approve now.** My recommendation: Tier 0 immediately (front-end only, documentation in
   the same commit), then Tier 1. Tier 3 is the one that costs real money in time.

## 8. Documentation impact if approved (rule no. 0)

| Tier | File | What changes |
|---|---|---|
| 0, 1, 2 | `docs/spec/08-frontend.md` | `/match/:id` row: section bar, header message count, per-player counts, chat filters and search, copy/Markdown export, message anchor, viewer link |
| 3 | `docs/spec/05-api.md` | `GET /api/chat` (and any `chat` filter added to `/api/matches`) |
| 3 | `docs/spec/06-modele-donnees.md` | `match_messages`, `pg_trgm`, migration `0025` |
| 3 | `docs/spec/01-architecture.md` | measured p95 of `/api/chat` |
| 4 (if D) | `docs/specs/2026-11-19-match-card.md` | the "never any chat in the PNG" rule, amended |
| all | `docs/STATUS.md` | state and next step |
