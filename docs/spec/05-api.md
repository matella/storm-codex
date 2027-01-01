# API — REST + WebSocket reference

Routes defined in `crates/storm-codex-server/src/main.rs` (source of truth). Auth: only
routes marked 🔒 require `Authorization: Bearer` (personal upload token for uploads;
`ADMIN_TOKEN` for admin — **if set**, otherwise open mode).

## Error bodies

`error` is always a `^[a-z0-9_]+$` code; other top-level fields are arguments for the client's
message; `detail`, when present, is untranslated diagnostic text. Server code builds every body
through `api_error::body*`, whose `code!` is checked at compile time, so prose cannot reach the
wire. A database failure is always `db` (the error is logged, never sent). The SPA translates
each code; the codes below replace the former French and English sentences (`api_error.rs`,
spec `docs/specs/` i18n plan 2).

| Area | Codes |
|---|---|
| Admin guard (all 🔒 admin routes) | `admin_required` (401) |
| Raw and 2D replay dumps | `unknown_stream` (+ `stream`), `archive_not_found`, `decode_failed` (+ `detail`), `decode_panicked`, `model_serialize_failed` (+ `detail`), `players_serialize_failed` (+ `detail`) |
| Reads, builds, players | `unknown_match`, `unknown_build`, `player_not_in_match`, `hero_not_recorded`, `no_talents_recorded`, `unknown_player`, `cannot_link_self` |
| Management | `bad_brief_voice`, `object_expected`, `unknown_token`, `bad_goal_kind`, `bad_goal_target` |
| Overlay layouts | `bad_layout_id`, `bad_layout_json`, `layout_not_found`, `bad_stored_layout`, `bad_layout_name`, `too_many_widgets` (+ `max`), `bad_widget_rect` |
| Scouting | `unknown_report`, `title_required`, `bad_target_team`, `unknown_match`, `facts_pending`, `analysis_no_json`, `analysis_invalid` (+ `detail`), `analysis_format_version` (+ `got`), `analysis_wrong_report` (+ `expected`, `got`) |
| Cast control room (`cast/`) | `409`: `unknown_map`, `not_in_pool`, `duplicate_decider`, `map_not_chosen`, `unknown_game`, `winner_already_set`, `not_last_game`, `game_has_result`, `map_already_played`, `series_inactive`, `side_mismatch`, `series_changed`, `map_mismatch`; `400`: `bad_bo`, `bad_pool`, `bad_team`, `bad_index`, `bad_toon`, `too_many_players`, `empty_body`; logo: `bad_side`, `unsupported_mime`, `mime_mismatch`, `logo_too_large`, `no_logo`; replay `422`: `not_custom`, `parse_failed`, `incomplete` (all + `detail`); `500`: `persist_failed`, `db`, `pool`, `io` |
| Draft (`draft/`) | `409`: `hero_unavailable`, `draft_complete`, `nothing_to_undo`, `no_game` (`DraftError::code()`), `series_active`; `400`: `bad_interval`, `empty_body`; replay `422`: `not_custom`, `no_draft`, `parse_failed` (+ `detail`); `500`: `persist_failed`, `pool`, `io` |
| Lobby, live | `no_current_lobby`; live also `bad_session_header`, `bad_stream_header`, `bad_offset_header`, `bad_build_header` (body keeps `status: "bad_request"`) |
| Standalone | `bad_host`, `cross_origin`, `identity_read_failed`, `identity_confirm_failed`, `identity_unconfirm_failed`, `too_many_folders` (+ `max`), `not_a_folder` (+ `folder`), `folders_read_failed`, `folders_save_failed`, `folders_saved_worker_stopped`, `worker_stopped`, `reference_save_failed`, `reference_sync_disabled`, `unknown_locale` |

## Upload

| Route | Role |
|---|---|
| `POST /api/upload` 🔒 | body = raw bytes of the `.StormReplay`, header `X-Filename` (percent-encoded accepted). Response within ≤ 2 s: `parsed` / `409 duplicate` / `parse_failed`; `202 accepted` if the pool is saturated (result over WS) |
| `POST /api/upload-raw` 🔒 | **strict alias** of the previous one — client-rs compatibility (Hots-Overlay) |

## Reads (`read.rs`)

| Route | Role |
|---|---|
| `GET /api/health` | `{status, parser_version, db}` — 200 or 503 |
| `GET /api/matches` | paginated list, most recent first (same `played_at`: higher match ID first); filters `map`, `mode`, `hero` (any player), `player` (toon in the game), `account`, `result` (`win`/`loss`), `mvp`, `from`/`to` (ISO, `to` excluded), `limit` (default 50, clamped to 1–5,000) / `offset` (≥ 0). Each match carries `perspective_toon` (nullable): result and MVP filters use the same perspective as the UI. An explicit account (`toon:` for a verified handle, otherwise case-insensitive name) restricts eligible rows; without it, verified handles precede manual names. Ties are ordered by team and player row ID. **Replay search** (spec `2026-11-19-replay-search`, `read/filter.rs`), all optional and AND-ed, on the perspective row: `my_hero` (hero it played), `with` / `against` (toon on its team, itself excluded / on the other team; the same toon in both = 400), `min_<stat>` / `max_<stat>` (inclusive, numbers clamped to ≥ 0; `stat` ∈ `kills`, `deaths`, `takedowns`, `assists` = takedowns − kills, `hero_damage`, `healing`, `xp`, `apm`; typed columns only), and `min_len` / `max_len` (game length in minutes, inclusive, on `matches.length`; no perspective needed). A blank value for a recognized bound counts as absent, but each bound key may appear only once. Errors: **400** `{error:"bad_filter", param}` for a non-numeric or non-finite value, an unknown `min_*`/`max_*` key (even if blank), a repeated bound (even if blank), or `with` = `against`; **400** `{error:"perspective_required"}` when a perspective filter is used without `account`, `operator_names` or a verified toon. The body stays a bare array; the **`X-Total-Count`** header carries the number of games matching the filters (ignoring `limit`/`offset`), from the same database snapshot as the page, including on an empty page |
| `GET /api/matches.csv` | CSV export: same filters (including `player` and the replay search filters), errors, perspective selection, order and `offset` as `/api/matches`; `limit` default 5,000, max 50,000 (the UI's "JSON export" = `/api/matches` with a high `limit`) |
| `GET /api/chat` | **cross-match chat search** over the `match_messages` read table (migration 0025). `q` **required**, ≥ 2 characters after trimming (else **400** `{error:"q_too_short", param:"q"}`); optional `player` (author's toon), `mode`, `from`/`to` (ISO `YYYY-MM-DD` or RFC 3339, `from` included / `to` excluded, validated — a malformed value is **400** `{error:"bad_filter", param}` rather than a 500), `limit` (default 50, clamped 1–200) / `offset` (≥ 0). Matching ignores case **and accents** (`chat_fold`, same mapping as the front-end `core::matchdetail::fold`), and is a literal substring match via `strpos(text_fold, chat_fold($1)) > 0` (`%` and `_` are literal), so `ort` finds `report`. The body is a bare array, newest game first, each row `{match_id, seq, loop, time_s, team, recipient, text, played_at, map, mode, toon, name, prev, next}` where `name` is the author resolved from `match_players` and `prev`/`next` are the neighbouring messages of the same game (`{toon, time_s, text}` or `null`) — the context that makes a one-line hit readable. **`X-Total-Count`** carries the number of matching messages ignoring `limit`/`offset`, from the same snapshot as the page. Chat only (`type` = 0): pings and callouts have no text. **Budget: p95 < 100 ms is met for a short search and not for a long needle; the relaxed budget was accepted for this route (operator, 2026-12-01)** — numbers and condition in `01-architecture.md` |
| `GET /api/matches/{id}` | full detail `{id, fingerprint, parser_version, perspective_toon, match, rank, players, xp_breakdown, vitals, party_sizes, performance_scores}` (`perspective_toon` is nullable, using the same verified/confirmed-handle-first then `operator_names` perspective as `/api/matches`; `rank` is nullable `{rank_name, total_points, promotion_required, points_delta, read_at}` matched from `ranked_results` where `status = 'valide'` and `match_id = m.id` or `match_fingerprint = m.fingerprint`, preferring `match_id` then most recent `read_at`; each player carries **`apm`**, `null` before re-process; `xp_breakdown` = `{team0, team1}` with `{minion, creep, structure, hero, trickle, total}`; `vitals` = `{[toon]: {time_spent_dead, dead_pct, regen_globes}}`; `party_sizes` = `{[toon]: i16}` omitting `NULL` entries; `performance_scores` = `{[toon]: u8}` 0–100 role/hero-adjusted local score) — `match` = full storm-stats object (timeline, objectives, `messages`…) |
| `GET /api/matches/{id}/raw?stream=…` | dump decoded on the fly (7 heroprotocol streams) + LRU cache. Errors: `400 {error:"unknown_stream", stream}`; `404 archive_not_found`; `500 decode_failed` (+ `detail`) or `decode_panicked`; `/replay2d` also `500 model_serialize_failed` / `players_serialize_failed` (+ `detail`); the same 404/500 codes apply to `/replay2d` |
| `GET /api/matches/{id}/replay2d` | 2D viewer model decoded on the fly, plus `players[] {playerId, name, hero, team, win}`. The LRU disk cache (`RAW_CACHE_DIR`) holds only the replay-derived model and toon mapping; player metadata is read from Postgres on every request, so in-place hero repairs are visible on the next read |
| `GET /api/players/search?q=&limit=` | player search: `{hits:[{toon, name, matched_name, matched_old, games, wins, roles[2], last_seen}]}`. Searches the current name **and all former ones** (substring, case-insensitive, literal `_`/`%`); < 2 characters → `hits: []`; `limit` default 20, max 50; order exact > prefix > substring then games. Static route: takes priority over `{toon}` (axum). Measured on the dev corpus (2,723 games, 7,618 players): p95 26 ms (budget < 100 ms) |
| `GET /api/players/{toon}` | player summary + hero pool; **`avg_apm`** = mean of measured APMs (NULLs ignored, `null` if no game measured), `apm_games` = measured games, `recent[].apm` = the game's APM (rounded); `name` = current name (dated history), `names` = all names seen, **most recent first**. 404 `unknown_player` if the player is unknown |
| `GET /api/players/{toon}/identity` | Identity tab: `{toon, name, names:[{name, first_seen, last_seen, games}], profiles:[{name, first_seen, last_seen, games}], suggestions:[{toon, name, level:"high"\|"low", score, reasons:[{kind, text}]}], confirmed:[{toon, name, decided_at}]}`. `suggestions` = **estimate** of accounts belonging to the same person (pure scoring `players/similarity.rs`, preselection bounded to 30 candidates `players/identity.rs`); `profiles` = non-ignored hotkey profile names (`players/profiles.rs`); a **non-generic** name shared by two accounts (reason `profile`, strong signal) is enough on its own for the HIGH level and makes the account a candidate even if it is otherwise excluded; excludes the operator (including persisted `confirmed_identity` and standalone verified handles), upload-token owners (except token/profile signal), accounts already met in a game, decided pairs. 404 `unknown_player` if the player is unknown. ~400 ms on the dev corpus |
| `GET /api/players/{toon}/chat` | chat habits of an account, **measurements only**: `{games, messages, per_game, all_share, team_share, timing:{early,mid,late}, top_words:[{word,count}], enough}`. Source `matches.data.messages` (type 0, `player` = toon), the account's **500 most recent games** (`games` and `messages` cover that same window; ~65 ms measured on the largest account on the box, 2,128 games); `all_share + team_share` may be < 1 (recipient other than all/team); `top_words` = at most 8 words present in ≥ 3 **distinct messages** (stop words, < 3 and > 20 characters excluded); **never the text**, no toxicity score; `enough` = ≥ 5 games. 404 `unknown_player` if the player is unknown |
| `PUT /api/players/{toon}/links/{other}` 🔒 | body `{status:"confirmed"\|"dismissed"}`: "same person" note or dismissed suggestion (**no profile merge**). Normalised pair (A→B ≡ B→A), idempotent; 400 `cannot_link_self` if `toon == other`, 404 `unknown_player` if unknown, 422 if the status is invalid |
| `GET /api/heroes` · `GET /api/hero/{hero}` · `GET /api/hero/{hero}/patches` | hero aggregates (`GET /api/heroes` filters by `mode`, `from`, `to`, `mine`, `account`, and `map`; `GET /api/hero/{hero}` adds nullable `avg_hero_dmg`, `avg_siege_dmg`, `avg_healing`, `avg_xp` rounded to 0 decimals — `null` on 0 games or all NULL; `siege_damage` from typed `match_players.siege_damage` promoted by migration `0029`; malformed or year-`0000` `from`/`to` dates and NUL bytes return `400 bad_filter`, empty `?from=&to=` are treated as unset); cross-reference with live patch notes (PTR sections excluded) |
| `GET /api/hero-changes` · `GET /api/hero-changes/heroes` | hero sections of the patch notes (buff/nerf); PTR candidates (`channel = ptr`) excluded |
| `GET /api/synergies` | hero & player pairs with optional filters (`mode`, `map`, `from`, `to`, `account`): `{teammates, enemies, ally_heroes: [{hero, games, wins, win_rate}], foes: [{toon, name, games, wins, top_hero}]}` |
| `GET /api/patches` · `GET /api/patches/{id}` | `dim_patches` list (`{items:[…]}`, old shape + `channel`, `communityOnly`); detail stored offline in the old API shape (`internalId`, `patchName`, `patchType`, `liveDate`, `officialLink`, `content`, `tableOfContents[]` — each hero entry also carries canonical `heroName`, `sections[]`, + `aliases`, `channel`, `availability`, `hasContent`, `communityOnly`, `reason`; the old numeric `id`/`heroId` are gone). `{id}` = the dataset id (`live:<build>`, `source:…`) **or an alias** (old HotsPatchNotes `internalId`): an alias answers with the canonical patch. Unknown → `null` |
| `GET /api/maps` | aggregate per map (malformed `from`/`to` dates return `400 bad_filter`) |
| `GET /api/dim/heroes` · `GET /api/dim/talents` · `GET /api/dim/maps` | replicated reference data; optional `?lang=<ui code>` (exact match via `refdata::locale::dataset_code`; absent, `en` or unknown → `enus`, never an error). Shapes: `/api/dim/heroes` → `{ "<parser name>": {universe, role, icon, displayName} }`; `/api/dim/talents` → `{ "<tree_id>": {name, tier, hero, icon, displayName} }` (`name` stays English); `/api/dim/maps` → `{ "<English name>": {slug, displayName} }`. Every `displayName` falls back to `enus`, never another locale |
| `GET /api/dim/hero-attributes` | 4-letter hero attribute code → canonical parser name (`heroAttribute` from `attr.json`, storm-stats); static, no DB. Resolves draft bans, stored raw (`match.bans[t][i].hero` = `Crus`, `DEAT`…) — `dim_heroes` does not carry the `attributeId` |
| `GET /api/trends` | winrate/duration per build/patch |
| `GET /api/settings` | public application settings allowlist (`operator_names`, `brief_voice`: `on` (default) / `off` — legacy `fr`/`en` rows also mean `on` — and `minimap_anchors`); internal keys (such as `standalone_extra_folders`) are not exposed here |
| `GET /api/goal/progress` | daily goal tracker (`docs/specs/2026-11-20-streamer-widgets.md`, widget 7), recomputed on every read, nothing stored: `{kind, target, done, reset_at}`; all four `null`/`0` when no goal is set. `kind` ∈ `wins_today`/`games_today`, counted from the operator's perspective rows (same `app_settings.operator_names` / standalone `operator_toons` as `/api/trends`) within the box's local-midnight-to-local-midnight window; `reset_at` = that window's end, UTC ISO |

## Local analytics (`analytics.rs`)

Read-only analytics over the local archive (zero-staleness 128-entry `ResponseCache` on aggregate
routes plus `player_deep`, `player_talents`, `rank_history`, `/api/records`, `get_player`,
`get_match`, `list_matches`, `matches_csv`, `chat::search`, and isolated `perf_baselines` for match
detail; `MAX_CACHE_KEY_LEN = 2048`; raw pre-serialized bodies capped at
`MAX_RAW_CACHE_BODY_LEN = 512 KiB`; `404` and `400` responses are never cached; see `04-serveur.md`).
Filter params `from`/`to` return
`400 bad_filter` when malformed or year-`0000` (`year() >= 1`), treat empty `?from=&to=` as unset,
and NUL bytes (`%00`) in SQL-bound string params return `400 bad_filter` (shared with `read.rs`).

| Route | Role |
|---|---|
| `GET /api/hero/{hero}/talents` | optional `map`, `mode`, `from`, `to`, `mine`, `account`, `lang`, and conditional tier filters `t1`/`t4`/`t7`/`t10`/`t13`/`t16`/`t20` → `{hero, games, wins, tiers: [{tier (1\|4\|7\|10\|13\|16\|20), total_picks, talents: [{tree_id, name, icon, picks, wins, pick_rate, win_rate}]}], selected: {t1?, t4?, t7?, t10?, t13?, t16?, t20?}}` |
| `GET /api/hero/{hero}/matchups` | optional `map`, `mode`, `from`, `to`, `mine`, `account` → `{hero, games, wins, strong_against, weak_against, best_with, worst_with, all_enemies, all_allies}` where each row is `{hero, games, wins, win_rate}` (highlights ≥ 3 games with 2-game small-archive fallback, cap 8; `all_*` cap 60) |
| `GET /api/players/{toon}/talents` | optional `hero`, `map`, `mode`, `from`, `to`, `lang`, `t1`..`t20` → `{toon, hero, games, wins, tiers, selected}` (same `tiers`/`selected` shape as `/api/hero/{hero}/talents`; `404 unknown_player`) |
| `GET /api/players/{toon}/deep` | optional `mode`, `map`, `from`, `to`, `hero` → `{summary: {games, wins, kills, deaths, assists, avg_hero_dmg, avg_siege_dmg, avg_healing, avg_xp, avg_apm, mvp_count, mvp_rate}, roles: [{role, games, wins, kills, deaths, assists, avg_hero_dmg, avg_healing, avg_xp}], maps: [{map, games, wins, kills, deaths, assists, avg_length}], friends: [{toon, name, games, wins, last_seen}], foes: [{toon, name, games, wins, last_seen}], awards: [{award, count, rate}], party_sizes: [{party_size, games, wins}], heroes: [{hero, games, wins, kills, deaths, assists, avg_hero_dmg, avg_xp}]}` (`404 unknown_player`) |
| `GET /api/maps/{map}/deaths` | optional `hero`, `player`, `mine`, `mode`, `from`, `to`, `account` → `{map, matches, total_deaths, bounds: {min_x, max_x, min_y, max_y}, points: [{x, y, team, hero, time_s, weight?}]}` (map tile coords `raw / 4096.0`, capped at 250 matches / 4,000 raw points; `≤ 400` points are exact without `weight`, `> 400` are adaptively bucketed on a 0.5–16 tile grid with `weight` keeping `≤ 800` SVG points while conserving exact total weight) |
| `GET /api/draft-meta` | optional `mode`, `map`, `from`, `to`, `mine`, `account` → `{total_draft_games, heroes: [{hero, games, wins, win_rate, bans, ban_rate, pick_rate, popularity, early_picks, early_wins, late_picks, late_wins, influence}]}` (`influence = round1(popularity * (win_rate - 50.0) / 100.0)`) |
| `GET /api/compositions` | optional `map`, `mode`, `from`, `to`, `mine`, `account` → `{compositions: [{roles: string[5], games, wins, win_rate, avg_length}]}` (sorted 5-role signatures via `dim_heroes.role`, top 30) |
| `GET /api/rank/history` | chronological `valide` readings from `ranked_results` joined to matches → `{entries: [{id, rank_name, total_points, points_delta, promotion_required, read_at, match_id, map, hero, win, played_at}]}` |
| `GET /api/party-stats` | optional `mode`, `map`, `from`, `to`, `mine`, `account` → `{party_sizes: [{party_size, games, wins, win_rate}]}` |

## Overlay layouts (`overlay_layout.rs`)

| Route | Result |
|---|---|
| `GET /api/overlay-layouts/{id}` | Public OBS read by UUID; returns the full layout. No public listing |
| `GET /api/admin/overlay-layouts` | Array of layout summaries, newest updated first (UUID breaks ties) |
| `POST /api/admin/overlay-layouts` | Creates a layout; **201** with the full layout |
| `GET /api/admin/overlay-layouts/{id}` | Returns the full layout |
| `PUT /api/admin/overlay-layouts/{id}` | Atomically replaces name and widgets; **200** with the full layout |
| `DELETE /api/admin/overlay-layouts/{id}` | Deletes the layout and its widgets; **204** |

All admin routes, including reads, require the admin Bearer when `ADMIN_TOKEN` is configured
(**401** otherwise); unset token keeps local open mode. Treat the public layout UUID as a sharing
link: anyone with it can read the layout name, placement and settings. Do not put secrets in these fields.

A summary is `{id, name, created_at, updated_at}` (UUID and UTC timestamp strings). The full layout
adds `widgets: [{id, widget_type, grid_x, grid_y, grid_w, grid_h, z_order, settings}]`, ordered by
ascending `z_order`, then UUID. `POST` and `PUT` both take `{name, widgets}` with those placement
fields except `id`. The layout UUID and creation time survive `PUT`; widget IDs are regenerated on
replacement. Overlaps and repeated widget types are allowed; use distinct z values when ordering matters.

Names trim to 1–120 characters and cannot contain control characters after trimming. Each layout may
contain 0–100 widgets, with rectangles contained in the 80×45 grid and signed 32-bit integer z-order.
`settings` is an object: `widget` accepts optional `me` (string ≤120 characters, no controls),
and the other eight types take `{}`.
Null and unknown settings are rejected. Read responses project only the listed fields. If stored widget data violates
the wire contract, the read fails with a generic **500** rather than returning the invalid data.
Valid types: `ticker`, `widget`, `queue`, `recap`, `stream-pool`, `patch-banner`,
`record-flash`, `nemesis`, `goal`. Invalid UUIDs or invalid JSON/placements return **400** (`bad_layout_id`, `bad_layout_json`, `bad_layout_name`, `too_many_widgets` + `max`, `bad_widget_rect`); unknown
valid UUIDs **404** `layout_not_found`; corrupt stored widget data **500** `bad_stored_layout`; wrong content type **415**; save bodies over 64 KiB **413**.

## Local insights (`insights/`) — spec `docs/specs/2026-11-17-local-insights-design.md`

Read-only, computed from the stored storm-stats JSON; no migration. Pure logic in `insights/logic.rs` (unit tests).
Team indices are 0 = blue, 1 = red; times are game seconds.

| Route | Role |
|---|---|
| `GET /api/matches/{id}/insights?from=&to=` | `{fights, camps, isolated_deaths, window, teamfight_totals}`. **fights**: deaths clustered by time and place (a death joins the fight if ≤ 15 s after its previous death and ≤ 30 map units from its centre; ≥ 2 deaths): `{start, end, lost:[b,r], winner (fewer heroes lost; null = even), deaths:[{time, team, victim, victim_hero, killers}], structures_after / camps_after / objectives_after:[b,r]}` (within 30 s after the fight; a structure counts for the team that destroyed it). **camps**: `{time, team, type, reason}`, `reason` ∈ `traded_for_objective` (enemy objective within ±20 s) / `before_objective` (an objective event within 60 s after) / `after_won_fight` (the team won a fight that ended ≤ 30 s before) / `quiet`. **isolated_deaths**: deaths outside any fight. **window** (only with both `from` and `to`, else `null`; one bound alone = 400 `from_and_to`): `{from, to, xp_from, xp_to, players:[{toon, takedowns, deaths}], teams:[{level_from, level_to, xp, structures, camps, objectives}] ×2}` — events in `(from, to]`; XP from the 60 s samples at or before `from` and at or after `to` (`xp_from`/`xp_to` = the samples used). **No damage per window**: the replay stores damage only as end-of-game totals; `teamfight_totals` gives the whole-game `TeamfightHeroDamage` / `TeamfightDamageTaken` / `TeamfightHealingDone` per player. 404 `not_found` |
| `GET /api/records?mode=&map=&hero=&mine=&limit=` | `{stats:[{key, label, rows:[{value, toon, name, hero, map, mode, played_at, match_id, mine}]}]}`: top `limit` (5, max 20) single games per stat — kills, takedowns, assists, deaths, hero damage, siege damage, healing, self-healing, damage taken, XP, camps, time CC'ing heroes; zero values never count; ties → most recent first. `mine` = only operator rows (each row's `mine` flags them either way) |
| `GET /api/maps/early-leads?mode=&mine=&account=&from=&to=` | same filters as `/api/maps` (accepts RFC 3339 or `YYYY-MM-DD` dates; 400 `date` on an unreadable date; verified toons prioritized over manual names). `{games, leads:[…], maps:[{map, games, leads:[…]}]}`, lead = `{key, label, games, wins, my_games, my_wins}` for `first_blood`, `first_to_10`, `first_fort`, `first_to_20`: in how many games a team got there first and how many of those it won; `my_*` = games where the operator's team got there first. Leads nobody reached are left out |
| `GET /api/compare?a=<toon>&b=<toon>` | `{a, b, together:{games, wins}, against:{games, a_wins}, shared:[{match_id, map, mode, played_at, together, a_hero, b_hero, a_win, b_win}] (50 most recent)}`; `a`/`b` = `{toon, name, games, wins, kills, deaths, assists (averages), heroes:[{hero, games, wins}] (top 5)}` (`name` uses current dated display names). 400 `a_and_b` / `same_player` |
| `GET /api/players/{toon}/insights` | `{games, small_sample (< 20 games), nemesis:[{toon, name, kills, games}] (top 3 accounts by takedown participation on this player's deaths), thrown:{losses, count} (losses after leading by ≥ 2 levels at some point, from `levelAdvTimeline`), comebacks:{wins, count} (wins after trailing by ≥ 2), deaths:{total, isolated}, maps / heroes:[{name, games, wins, pct}] (≥ 10 games, best win rate first)}` |
| `GET /api/sessions?account=&limit=` | `{sessions:[{id, start, end, games, wins}]}`, newest first; `limit` 20 (1–100). A **session** = the operator's dated games (perspective row as in `/api/matches`: a verified toon first, then a name in `operator_names`, ties by team then row id; `account` = a name of `operator_names` or `toon:<handle>` of a verified folder) split where two consecutive game **starts** are more than 3 h apart (exactly 3 h stays one session). `id` = first match id; `end` = last start + last game length. Games without `played_at` are ignored. 400 `account` on an unknown account. Spec `docs/specs/2026-11-19-session-review.md` |
| `GET /api/sessions/{id}?account=` | `{id, start, end, span_s, played_s, games:[{match_id, played_at, hero, map, mode, win, length, kills, deaths, assists, award, deltas:{stat: value}, baseline: "hero"\|"overall"}], record:{wins, losses}, streaks:{best_win, worst_loss, current (> 0 wins, < 0 losses)}, best, worst (match ids, both null with fewer than two games with nonempty `deltas`), heroes / maps:[{name, games, wins, base_games, base_wins, small_sample (< 5 baseline games)}] (most played first), baseline:{from, to, modes, games, wins, averages:{stat: value}, small_sample (< 20 games)}, prev, next}` (`prev` older / `next` newer session id or null). **Baseline** = the operator's games in the 90 days before the session start **in the game modes played in the session** (`modes`). Stats: kills, deaths, assists (takedowns − kills), hero_damage, siege_damage, healing, experience; `deltas` = value − baseline average of the same hero when it has ≥ 5 baseline games, else of the whole baseline (1 decimal; absent without a baseline value). **Best / worst** = most / fewest rounded deltas better than that average (positive; negative for deaths), ranking only games with deltas, ties by KDA ratio ((K + A) / max(D, 1)). 404 `not_found` unless `id` starts a session for that perspective; 400 `account` |

**Manual play sessions** (`docs/specs/2026-03-14-manual-play-sessions.md`). Both GET responses add
`manual: bool`, `open: bool`, `name: string|null`, `opened_at: timestamp|null`, `closed_at: timestamp|null`.
Automatic IDs remain positive anchors; manual IDs are negative and stable. Manual membership is resolved
first: explicit override, else the window `[opened_at, closed_at)` (unbounded until closed), else the
existing automatic grouping on the remaining games. History is ordered by window opening / automatic
anchor start; `prefer_open=true` on the list puts the visible open window first without changing `prev`/`next`.
`automatic_only=true` on both GETs ignores all manual metadata and overrides (legacy OBS stream pool).
For nonempty sessions, `start`, `end` and duration still describe games, not the window. For an empty
manual session, `start=opened_at`, `end=closed_at ?? opened_at`, zero play/span/counts and no averages
or picks. Both session types use the same baseline: `to` is the first game's start (exclusive),
`from` is 90 days earlier (inclusive), and members are excluded. With no games, `to` falls back to
`opened_at` and there are no modes or baseline games. Account filters restrict every game and omit
manual sessions with no games for the selected account (detail then returns 404).

| Manual session route | Contract |
|---|---|
| `GET /api/sessions/manual` | `{sessions:[{id, manual, open, name, opened_at, closed_at}]}`, latest window first, including empty windows; used for assignment targets |
| `POST /api/sessions` 🔒 | No body → `201 {id}`; `409 session_already_open` when a window is open |
| `POST /api/sessions/{id}/end` 🔒 | No body → `200 {id}`; idempotent for a previously closed manual window |
| `PATCH /api/sessions/{id}` 🔒 | `{name: string|null}` → `200 {id}`; trim Unicode whitespace; blank or null restores the default label; >80 characters or NUL → `400 session_name` |
| `PUT /api/sessions/assignments/{match_id}` 🔒 | `{kind:"manual",session_id:<negative id>}`, `{kind:"automatic"}`, or `{kind:"window"}` (clear override); → `200 {match_id}`; `404 eligible_match_not_found` for non-operator, undated or absent matches; `404 manual_session_not_found` for an absent target |

A `window` clear takes the same match-row lock as replay projection before touching the override.
An eligible match that already has no override can still return `200`. If reprocessing replaces
the requested match first, the old ID returns `404 eligible_match_not_found`; refresh the match ID
and retry the clear.

Mutations use the existing admin Bearer guard in hosted mode. Manual-only paths reject an `account`
query with `400 account_read_only`; writes requiring a window ID reject nonnegative IDs and the
unrepresentable `i64` minimum with `400 manual_session_id`. End and rename return `404 not_found` for
an absent window. Error codes are returned in `{error}` unless rejected by standard request extraction.

**Corpus** (`insights/cache.rs`): records, early leads, personal insights and the session review read an in-memory extract of every game (game length, per-player stats and first award,
compact deaths with interned toons, early leads, level lead), not the JSON per request (one pass over `match_players.data` detoasts
~8 kB a row: 12 s for records on the box's 3,480 games). Each request first reads a version of `matches` (count, max id, sum of `parser_version`; no JSON): unchanged → the same corpus; otherwise the corpus is diffed against `matches` by `(id, parser_version)`: deleted or re-processed games are dropped, missing ones loaded (out-of-order ids included); games are shared (`Arc`) between refreshes. Loaded 20 games per round trip and warmed up in the background at startup
(`cache::warm_up`). Measured on the box's data (copy, release build): load 3.3 s, server RSS 55 MB after it (11 MB without);
then records 35 ms, early leads 6 ms, player insights 75–100 ms, compare 12 ms, match insights 4 ms. Compare's player cards also come from the corpus (shared games stay one SQL join, no JSON).

## Management (`manage.rs`, `admin.rs`) — 🔒 if `ADMIN_TOKEN` is set

| Route | Role |
|---|---|
| `PUT /api/admin/settings` | writes `app_settings`: `operator_names` (always sent) and, when present, `brief_voice` (`on`/`off`, plus legacy `fr`/`en` normalized to `on` for one-release compatibility, case-insensitive; omitted leaves the stored value unchanged; unknown value → `400 bad_brief_voice`; a non-object body → `400 object_expected`) |
| `GET/PUT /api/admin/goal` | daily goal tracker: `GET` reads the current goal (`{kind, target}`, both `null` if none); `PUT {"kind","target"}` sets it (`kind` ∈ `wins_today`/`games_today`, `target` a positive integer, otherwise `400 bad_goal_kind` / `400 bad_goal_target`); `PUT` with `kind` omitted/`null` clears it (idempotent). Single row (`app_goal`, `id=1`), upserted — never a second row |
| `GET/POST /api/teams` · `PUT/DELETE /api/teams/{id}` | teams (+ `league` field) |
| `GET/POST /api/collections` · `DELETE /api/collections/{id}` | match collections |
| `POST /api/admin/tokens` · `DELETE /api/admin/tokens/{id}` | personal upload tokens (the plaintext is only shown at creation); idempotent revocation (date of the 1st revocation kept), `404 unknown_token` if the id does not exist |
| `GET /api/admin/uploads` | upload health (statuses, failure classes) |
| `POST /api/admin/reprocess` | idempotent single-flight re-parse (driven by `parser_version`; concurrent triggers return without spawning overlapping runs); also covers `scouting_games`, then recomputes the affected reports |

Every write in this section answers `500 {"error":"db"}` if the database fails (before: `200`
even on failure). Deleting a missing team or collection stays `200` (idempotent).
The admin Bearer is compared by SHA-256 digest, with no early exit.

## Scouting (`scouting/api.rs`) — writes 🔒 if `ADMIN_TOKEN` is set

Spec: `docs/specs/2026-09-26-rapports-scouting-design.md`. Dedicated tables: these routes never
write into `uploads`/`matches`/`match_players`. Every mutation re-triggers the facts computation
(`facts_version + 1`).

| Route | Role |
|---|---|
| `GET /api/scouting` | list (most recent first): title, team, dates, number of games, record, status `empty`/`ready`/`analyzed`/`stale` |
| `POST /api/scouting` 🔒 | create `{title, target_name?}` → `201 {id}` |
| `GET /api/scouting/{id}` | full report: `snapshot` = `{facts, detection{candidates, ambiguous}, roster, roster_auto}`, `games` (teams, target side + `target_source` roster/anchor/manual), `analysis` with evidence resolved against the current facts + `analysis_tally`, `status` |
| `PATCH /api/scouting/{id}` 🔒 | `title`, `target_name`, `roster`, `anchors` (the last two → recompute); returns the report |
| `DELETE /api/scouting/{id}` 🔒 | deletes (games cascaded, archived raw files kept) |
| `POST /api/scouting/{id}/replays` 🔒 | raw bytes + `X-Filename` → `added` (+ `gid`, detected side) / `duplicate` / `parse_failed` (+ `error_class`) |
| `PATCH /api/scouting/{id}/replays/{gid}` 🔒 | `{target_team: 0\|1\|null}` — manual side, `null` = back to automatic |
| `DELETE /api/scouting/{id}/replays/{gid}` 🔒 | removes a game |
| `GET /api/scouting/{id}/pack.md` | Markdown LLM pack (prompt, players `pN`, facts with ids, games, answer format) |
| `GET /api/scouting/{id}/pack.xlsx` | same facts as a workbook (README, Facts, Players, Heroes, Maps, Draft, Games) |
| `PUT /api/scouting/{id}/analysis` 🔒 | body = raw text of the LLM answer; extracts/validates/overwrites → `{imported, warnings, tally}`, where each warning is a code object `{"code", args…}` (`report_id_assumed`; `facts_version_mismatch` with `got` and `expected`; `facts_version_missing`) rendered by the SPA like an error code; `422` if the JSON is missing (`analysis_no_json`) or invalid (`analysis_invalid`), `format_version` ≠ 2 (`analysis_format_version`; map-by-map draft plan, v1 is refused) or `report_id` of another report (`analysis_wrong_report`) (nothing is overwritten) |
| `DELETE /api/scouting/{id}/analysis` 🔒 | removes the analysis |

## Pre-body auth guards — 🔒 if `ADMIN_TOKEN` is set

Middleware `auth::guard_writes` runs before request-body extraction and requires
`Authorization: Bearer <ADMIN_TOKEN>` (otherwise `401 {"error":"admin_required"}`) on:
- every method on `/api/admin/*`;
- any non-`GET`/`HEAD`/`OPTIONS` request on `/api/cast`, `/api/draft`, `/api/lobby` (except
  `POST /api/lobby`, authenticated by upload token), `/api/sessions`, `/api/teams`,
  `/api/collections`, `/api/builds`, `/api/scouting`, and `/api/players/*/links/*` (plus
  `DELETE /api/live`).

Middleware `auth::guard_upload_token` similarly validates the personal upload Bearer token before
buffering bodies on `POST /api/upload`, `/api/upload-raw`, `/api/lobby`, `/api/live/chunk`, and
`/api/live/end`. Reads stay open (OBS overlays send no token). In open mode (no `ADMIN_TOKEN`),
admin writes remain open. The front-end sends the token entered in Admin (`authHeaders()`).

## Draft simulator (`draft/api.rs`)

`GET /api/draft` (state) · `POST /api/draft/config` · `/action` (pick/ban; `409 hero_unavailable` or `draft_complete`) · `/undo` (`409 nothing_to_undo`) · `/reset` ·
`/unavailable` (fearless) · `/score` · `/teams` (names) · `/series/next` · `/series/new`.
Each mutation → WS `draft.updated`; the overlay and the console re-fetch.
**R24** (same contract as cast): if writing the draft to the database fails, the mutation (including the
`/api/draft/replay/*` mutations) answers `500 {"error":"persist_failed"}`; the state stays applied in memory and
`draft.updated` is broadcast. The replay timer follows that in-memory state even on `persist_failed`:
`/play` starts or stops it, and `/next` and `/back` restart a full interval if still playing.
Writes are versioned: an older snapshot never overwrites a newer one (`04-serveur.md`).
**Active cast series** (`cast.active`): `/teams` and `/score` answer `409 {"error":"series_active"}` (the series
is the source of truth); `/config` is still accepted but ignores `blue`/`red`/`bo` and forces `format = series.format`
(map and first_pick stay free). Inactive series: behaviour unchanged.
`GET /api/draft` is the **public view**: in replay mode, without the script or player names of unrevealed picks.

**Draft from a replay** (`draft/replay_api.rs`, open mode) — Custom only, nothing written to the database:
`POST /api/draft/replay/load` (body = `.StormReplay` bytes, optional `X-Filename`; decoded under `parse_sem`, temporary file write, decoding and deletion **inside** the `spawn_blocking` with a drop guard — file deleted even on failure, panic or disconnected client, like the cast replay; `201` public queue; `500 {"error":"io"}` if the temporary file cannot be written;
`400` empty body; `422` `{error: not_custom|no_draft|parse_failed, detail}` (`detail` = untranslated English diagnostic, absent for a decoder panic); `500` `{error: pool|io}`: parsing semaphore closed / temporary file not written) · `GET /api/draft/replay` (queue
**with scripts**, for the remote-control page) · `POST …/replay/next` · `/back` · `/reset` (one **phase** at a time;
`409 {"error": <DraftError code>}`: `no_game` with no game / an index outside the queue, `draft_complete` at the end, `nothing_to_undo` at the start of `/back`) · `/select {index}` · `/fearless {value}` (active cast series: `/select`,
`/fearless` and the automatic selection of `/load` follow the **series format**, not `replay.fearless` — M5) ·
`/play {playing, interval_ms?}` (default 30,000 ms per phase; `400` outside 10 ms–1 h; the timer is server-side,
stops at the end of the draft) · `POST …/replay/queue/move {from,to}` · `DELETE …/replay/queue/{i}`.
Spec: `docs/specs/2026-10-25-draft-replay-design.md`.

## Cast control room (`cast/api.rs`) — writes 🔒 if `ADMIN_TOKEN` is set (see above)

`GET /api/cast` (→ `Series`) · `POST /api/cast/series {blue:Team, red:Team, bo, format, pool:[name]}`
(`blue`/`red` = full team — name, record, players, captain, logo — all fields optional, `{name}` alone accepted; a missing `logo` keeps the current logo; creates/restarts in a single call: new `series_id` identity (uuid), `active=true`, games/score/slideshow reset, scene kept; **draft aligned (R20)**: the draft engine takes the series' `format` and `steps`, fresh game (cursor 0) and new series (history and series bans cleared), keeping map, first_pick, manual pre-bans, replay queue (kept, but current game deselected and auto-play stopped, like `/api/draft/config`) and synced teams (`DraftState::align_to_series`); `bo` ∈ {1,3,5,7}
otherwise `400 {"error":"bad_bo"}`, state unchanged; **input bounds**: pool ≤ 32 maps of ≤ 64 characters (`400 bad_pool`), team name/record/player name/toon ≤ 64 characters, free line ≤ 120, logo URL ≤ 512 (`400 bad_team`, on `POST /api/cast/series` and `PUT /api/cast/teams`); **JSON body of `/api/cast/*` routes limited to 64 KiB** (`413` beyond; the logo and the replay have their own limits); pool deduplication is linear) ·
`PUT /api/cast/teams {blue, red}` · `POST /api/cast/pool/map {name, status: available|banned|picked|decider, by?}` ·
`POST /api/cast/games/start {map}` → `{number}` · `POST /api/cast/games/{n}/winner {side, takedowns?: [blue, red], duration_secs?}` (**R21**: a hand-entered winner is **corrected** by a new call — score, lineup mode and draft sync follow; refused with `winner_already_set` only if the game has a replay summary, which carries its own winner/orientation) · `DELETE /api/cast/games/{n}` (**R21**, game started by mistake: only the **last** one — otherwise `409 not_last_game` — and with no winner or summary — otherwise `409 game_has_result`; the map keeps its picked/decider status and becomes startable again, a game pinned in the slideshow is unpinned; draft sync) ·
`POST /api/cast/score {blue, red}` or `null` (back to the computed score) · `POST /api/cast/scene {scene: lineups|series|draft|ingame|hide}` ·
`POST /api/cast/lineup-mode {mode: auto|a|b}` · `POST /api/cast/slide {game?, index?, auto?, interval_ms?}`
(partial; `game: 0` unpins the displayed game → `slide.game` = null, "latest game"; numbers start at 1; **R25**: any other `game` must be the number of an existing game, otherwise `409 unknown_game`; `index` ≤ 99 otherwise `400 {"error":"bad_index"}` (checked **after** the `409 series_inactive` guard: an inactive series answers 409 even with an invalid `index`; the overlay takes it modulo the number of slides); state unchanged on refusal; `interval_ms` bounded to 500 ms–1 h, the control room enters 1–3600 s). Mutations answer with the full `Series` (`games/start`: `{number}`). **Rotation anchor** (2026-10-31): `slide` carries `since_ms` (ms, server clock), set on **every** successful `POST /api/cast/slide`; auto-rotation is computed client-side as `floor((now − since_ms) / interval_ms)` steps from the index, so that the OBS overlay and the control room preview show the same slide (clock skew between machines ≈ a few ms on a LAN).
`CastError` errors → `409 {"error": "<code>"}` — stable snake_case codes (`CastError::code()`, independent of the Rust name; they were CamelCase before the i18n error-code change):
`unknown_map`, `not_in_pool`, `duplicate_decider`, `map_not_chosen`, `unknown_game`, `winner_already_set`, `not_last_game`,
`game_has_result`, `map_already_played`, `series_inactive`, `side_mismatch`, `series_changed` — state unchanged.
**R24**: if writing the series to the database fails, the mutation answers `500 {"error":"persist_failed"}`; the state
stays applied in memory and `cast.updated` is broadcast (the operator sees the error in the control room banner). Edge case: if the v2 write fails and then a concurrent v1 save succeeds, the database keeps v1 while memory keeps v2; the v2 caller received `500 persist_failed` (consistent with R24; a restart would reload v1).
Writes are versioned: an older snapshot never overwrites a newer one (see 04-serveur).
Every mutation except `/series` and `/scene` returns `409 series_inactive` while `active=false`.
`POST /api/cast/logo/{side}` (`blue`|`red`; body = bytes, `Content-Type` png/jpeg/webp; 1 byte–512 KB;
`415 unsupported_mime` type not accepted, `400` empty body, `413` too large, `415 mime_mismatch` if the first bytes are
not the signature of the declared type — PNG `89 50 4E 47`, JPEG `FF D8 FF`, WebP `RIFF....WEBP` — nothing is stored;
`404` unknown side; allowed on an inactive series) → `Series` with
`Team.logo = "/api/cast/logo/{side}?v={updated_at_ms}"` · `GET /api/cast/logo/{side}` → bytes (`404` if none; `X-Content-Type-Options: nosniff`,
`Content-Security-Policy: sandbox; default-src 'none'`). The stored row is re-checked like an upload (accepted type + magic
bytes) and answered `404` otherwise: a row restored from an imported backup is never served as another type (e.g. HTML on
the app's origin, which the desktop shell grants IPC).
**Series → draft sync** (one way) after `/series`, `/teams`, `/games/{n}/winner`, `DELETE /games/{n}`, `/score`: names, player names
(`Player.name`), score (`Series::score()`) and `bo` copied into `DraftState` without touching cursor/assignments/replay
queue/fearless; both saves are attempted, WS `draft.updated` + `cast.updated`. Either save failing returns
`500 {"error":"persist_failed"}`; the series save is attempted even if the draft write fails.
**Recent heroes** (`cast/lineup.rs`, read-only, no mutation or WS): `GET /api/cast/lineup?blue=toon,toon,…&red=…`
→ `{ blue: [[HeroCount]], red: [[HeroCount]] }`, `HeroCount = {hero, games}`; one list per player **in the order received**
(empty toon = unlinked player → `[]`). Per toon: window of the **last 20 games, all modes** (`match_players` ⋈ `matches`,
order `played_at DESC NULLS LAST, id DESC`), the **3 heroes** played most (games, then recency); **`[]` if < 5 games
in the window** (hidden, never partial); a game with a NULL hero counts towards that threshold of 5 (game played) but not in the hero count. A single SQL query (`unnest … LATERAL`, index `match_players_toon_idx`,
checked by `EXPLAIN` in the test: the plan must name that index, sequential scan disabled on the connection; test rows cleaned up even on failure); budget **< 100 ms for 10 players** (test `lineup_route_under_100ms_for_10_players`).
`> 10` toons per team → `400 {"error":"too_many_players"}`; a toon longer than 64 bytes → `400 {"error":"bad_toon"}`; SQL error → `500 {"error":"db"}`.
**Replay of a game** (`cast/replay.rs`): `POST /api/cast/games/{n}/replay` — body = raw bytes of a
`.StormReplay` (like `draft/replay/load`), decoded on the fly under `parse_sem` (temporary file write, decoding and deletion **inside** the
`spawn_blocking`; deletion guaranteed by a drop guard — success, failure, panic, or client disconnected
during decoding; a decoder panic becomes a 422). **Custom only, nothing is written to the database** (neither `matches` nor `uploads`:
only the `cast_live` row). → `201 GameSummary` (see [06-modele-donnees.md](06-modele-donnees.md)); fills
`winner`, `takedowns`, `duration_secs` and `summary` of game `n`, **oriented to the series** (R16, under the
write lock): the replay's players matched to the series' players (linked toon, then exact name) decide whether team 0
of the replay is Blue or Red (`GameSummary::swapped()`); with that evidence the replay is authoritative (replaces an
entered winner, or a previous summary); **without evidence**, team 0 = Blue, but an already-entered winner that
contradicts the replay → `409 {"error":"side_mismatch"}`, nothing changes. **`?swap=1`**: the operator forces the swap.
Evidence = simple majority of the matches (tie = no evidence); a player listed in both teams of the
series is ignored. Persistence + draft sync (score) + WS `cast.updated` like the other mutations; the response is
the oriented summary **plus** `orientation` ∈ `evidence` (evidence from the players) | `assumed` (no evidence: team 0
= Blue) | `forced` (`?swap=1`), and `forced_against_evidence: true` when the forced swap contradicts direct
orientation evidence (accepted, the control room displays it). Errors: `400 {"error":"empty_body"}`; `409 series_inactive` / `409 unknown_game` (game `n` missing) /
`409 side_mismatch` / `409 series_changed` (the `series_id` identity **or the map of game `n`** read before decoding no longer match: a new series was started, or game `n` was removed (R21) and then restarted on another map during decoding — nothing changes);
`422 {"error", "detail"}` (`detail` = untranslated English diagnostic, never shown on its own) with `error` ∈ `not_custom` (non-Custom replay), `parse_failed` (unreadable,
truncated bytes, storm-stats status ≠ 1), `incomplete` (winner, duration or takedowns missing from the output) — never 500
on invalid input; `500 {"error":"pool"}` (parsing semaphore closed) or `500 {"error":"io"}` (temporary file not written) are server failures. Decoding budget < 500 ms (measured: full route 178–203 ms in release, local upload
included, conditions undocumented — a later run under load gave 417–444 ms, see `docs/STATUS.md`; `storm-stats-dump --bench` on 6 Custom replays: median 177 ms, max 319 ms).

**Batch import of a series' replays** (`cast/replay.rs`, spec `docs/specs/2026-10-31-cast-batch-replay-import-design.md`):
`POST /api/cast/replays/inspect` — body = raw bytes of a `.StormReplay`; decodes **without writing anything** → `200 GameSummary`
(with `map` = storm-stats map and `played_at` = ISO UTC date, `null` if missing). `400 empty_body`; `422` like the game route.
`POST /api/cast/replays/import?map=<map>&series_id=<id>[&swap=1]` — body = raw bytes; `series_id` = identity of the series read at inspection (required: without it, `400` plain text from the extractor). Creates the game for map `map` (pool `picked`/`decider`,
not played, next number) and fills it from the replay, in **a single mutation** (replay refused → no game created).
`201` = the game (`GameRecord`) + `orientation`, `forced_against_evidence`, `summary`. `409 map_mismatch` (replay map ≠ `map`);
`409 series_changed` (the series was replaced since inspection: nothing is created); `409` `map_not_chosen` / `unknown_map` / `series_inactive` (`CastError` errors); `400 empty_body`; `422` like the game route.
**End-of-game rank (OCR, Aegis)** (`rank.rs`, spec `docs/specs/2026-10-31-ocr-rang-fin-de-partie-design.md`):
`POST /api/rank/result` 🔒 (upload token). Header `X-Session` = hex SHA-256 of the battlelobby (64 characters, lowercase accepted). JSON body: `{status: valide|indisponible, rank_name?, total_points?, promotion_required?, points_delta?, reason?}` (the `status` values are French literals of the contract: `valide` = valid, `indisponible` = unavailable). `valide`: non-empty `rank_name` and `total_points` ∈ [0, 1000]; if `promotion_required` is provided, `total_points + promotion_required = 1000`. `indisponible`: non-empty `reason`, no numbers, no `rank_name`. `|points_delta| ≤ 1000`. A single reading per session (UNIQUE constraint, atomic write): the latest **valid** one wins, and an `indisponible` never overwrites a `valide`. Responses: `201 {id}` (recorded); `200 {id, kept: true}` (`indisponible` ignored, a `valide` exists); `401` without a valid token (checked before any processing of the body); `413` if the body exceeds 64 KB; `422 {error}`: `missing_session`, `bad_session`, `bad_json`, `bad_text`, `rank_required`, `total_required`, `bad_points`, `scale_mismatch`, `reason_required`, `numbers_on_unavailable`, `rank_on_unavailable`; `500 {error: db}`. Table `ranked_results` (migration 0014). Attachment to the match: `match_id` if the current lobby is linked to an existing game (`content_hash` = session); otherwise the reading stays pending and is attached at the game's upload (`lier_match`, `upload.rs::link_lobby`: matched on a copy outside the lobby lock, applied only if the lobby still has the same `content_hash` and is still unlinked — a replacement with a different `content_hash` is not stamped). Each game projection (`project_match`) then attaches by fingerprint (`match_fingerprint`), which survives a re-process. Known gaps: (1) a reading whose lobby was never linked (lobby replaced, more than 6 h, different BattleTags) stays without a match; attachment by replay fingerprint, planned by the spec, requires Aegis to provide the fingerprint (not done yet); (2) attachment by fingerprint is best-effort, outside the projection transaction. Exposed for reading on `GET /api/matches/{id}` as the nullable `rank` field.

Import is done file by file, in date order (the client sorts): one failure does not cancel the others (partial import).
Each mutation → WS `cast.updated`. Design: `docs/specs/2026-10-25-cast-control-room-design.md`.

## Minimalist companion & live lobby (`lobby/api.rs`, `lobby/enrich.rs`)

Spec: `docs/specs/2026-12-31-minimalist-companion-design.md`. Extends the existing loading-screen lobby
routes (`GET /api/lobby`, `POST /api/lobby` 🔑, `DELETE /api/lobby` 🔒, `POST /api/lobby/hero` 🔒,
`POST /api/lobby/map` 🔒, `POST /api/lobby/teams` 🔒). `POST /api/lobby` returns `"session": content_hash`
in both `200` (`{"status": "unchanged", "session": "<sha256>"}`) and `202` (`{"status": "ok", "players": N, "session": "<sha256>"}`)
JSON responses so live-stream tailers can bind `X-Session` to the ingested lobby:

| Route | Role |
|---|---|
| `GET /api/lobby/scout?q=<query>` | open read. Reuses player search (`limit = 6`, `< 2` chars, `> 128` chars, or containing `\0` → `200 {"players": []}`) and attaches operator-perspective `history` (`games_with`, `wins_with`, `games_against`, `wins_against`, `last_seen`, `top_heroes`) via batched `player_histories` |
| `GET /api/lobby/hero-build/{hero}` | open read. Returns `{default, alternates, history_build}` (`history_build` = most played 7-tier talent picks for `{hero}`, preferring operator games: `{picks, games, wins, mine}`; returns empty build payload when `hero` contains `\0`) |

Additive enrichments on `GET /api/lobby`:
- `me_stats.map_heroes`: top 8 comfort heroes for the operator on the lobby's map.
- `build.history_build`: archive fallback when no default build is pinned.
- `players[].history.top_heroes`: populated for known players even when operator identity is unset (`games_with`/`games_against` remain `0`).
- `players[].party_id`, `party_size`, `party_group`: decoded battlelobby party identifier, whole-lobby count per non-`None` `party_id` (preserved across manual `POST /api/lobby/teams` swaps), and stable stack label (`"A"`, `"B"`, `"C"`, …; `"P27"`+ fallback) assigned in order of first appearance for `party_size >= 2` (`null` for solo/unknown).

## Live feed of a game in progress (`live/api.rs`)

Spec: `docs/specs/2026-10-24-feed-live-en-partie-design.md`. State **in memory**, one game at a
time, no table.

| Route | Role |
|---|---|
| `POST /api/live/chunk` 🔑 | bytes appended to a stream, upload `Bearer`. Headers: `X-Session` (≤ 128 chars; **hex SHA-256 of the game's battlelobby** — the only way for the server to match the session to the current lobby and derive the map and operator from it; a new id **replaces** the session), `X-Stream` (`tracker` \| `game`), `X-Offset` (position of the chunk in the stream), `X-Build` (optional; missing = latest embedded protocol). → `200 {status: "applied", consumed, last_loop, events}`; `200 {status: "duplicate"}` (already received); `200 {status: "unreadable"}` (unreadable session); `409 {status: "gap", expected_offset}` (resend from there); `413 {status: "too_large"}` (stream > 64 MB); `400 {status: "bad_request", error}` with `error` ∈ `bad_session_header`, `bad_stream_header`, `bad_offset_header`, `bad_build_header`; `401` |
| `POST /api/live/end` 🔑 | `{session}` → status `ended`; `404` if it is not the current session |
| `GET /api/live?scope=self\|allies\|all&me=<playerId>` | filtered view (default `scope=self`); `204` if no game. Fields: `status` (`live`/`ended`/`unreadable` + `reason`), `session`, `map` and operator taken from the lobby **only if its hash = session id**, `me` + `me_source` (`explicit`/`lobby`/`single_human`/`null` — undetermined = no ability in `self`), `gates_loop`, `tracker_loop`, `game_loop`, `last_chunk_at`, `protocol {build, fallback, assumed_latest}`, `team_levels`, `players[]` (`player_id`, `team`, `hero`, `hero_unit`, `level`, `talents[{tree_id, loop}]`, `deaths`, `takedowns`, `abilities` = `null` if outside the level, otherwise `[{link, cmd, count, recent[loops of the last 3 minutes]}]`), `feed[]` (200 most recent: `death`/`talent`/`level`/`camp`/`objective`) |
| `DELETE /api/live` 🔒 | closes the session (`ADMIN_TOKEN` guard, open mode if it is not configured) |

🔑 = upload token (like `/api/upload-raw`). Each chunk that adds events, and each
status change → WS `live.updated` (signal only).

## Standalone desktop app (`standalone/api.rs`) — only when `STANDALONE=1`

`GET /api/standalone/status`, `GET /api/standalone/identity`, `PUT /api/standalone/folders`, `POST /api/standalone/rescan`,
`POST /api/standalone/shutdown`: 404 when the server is not in standalone mode.
`GET /api/standalone/status` `rejected[].reason` is always a code (`^[a-z0-9_]+$`), never prose: the server's `error`
code for a refused upload (`{"error": code}` body), `not_imported_<class>` for a `parse_failed` answer (`<class>` = its
`error_class`; `not_imported` alone if the class is not code-shaped), or `http_<status>` when the body carries no code.
Ledger entries written by earlier versions may still hold text; clients show a non-code value as is.
Previously rejected entries from `uploaded.json` stay in `rejected` across restarts while the file still
exists on disk in an effective replay folder (deduplicated by file name).
Rescan returns 202 only when queued; rescan (`worker_stopped`) and folder save (`folders_saved_worker_stopped`) return 503 if the import worker
cannot accept the command. A folder list already persisted before that failure is used on restart.
Overlapping folder saves queue their updates in persistence order.
In standalone mode **every** route of this page (and the pages, images and `/ws`) accepts only
a loopback `Host` (other hosts 403) and refuses any request, `GET` and the `/ws` upgrade
included, whose `Origin` is present and is not the app's own exact `http://` + loopback name +
bound port (403, rejecting port-less `http://localhost` when bound to a non-80 port); see
[04-serveur.md](04-serveur.md) "Standalone import". `PUT /api/standalone/folders` updates the
published scanned folder list and phase immediately before queueing the worker update. Bodies and
answers: the route table in [04-serveur.md](04-serveur.md) ("Standalone import").

### Standalone reference status and controls

| Request | Response |
|---|---|
| `GET /api/standalone/reference` | `200` with `{enabled, phase, version, revision, artwork, locale, locales: [{code, missing}]}` |
| `PUT /api/standalone/reference` with `{enabled: bool}` | Persists the preference, queues a check when enabled, and returns `200` with the same shape. |
| `PUT /api/standalone/reference/locale` with `{locale: string}` | Persists the wanted UI locale (`app_settings.standalone_reference_locale`), bumps the round epoch and queues a check when changed, and returns `200` with the same shape. Rejects unknown codes with `400 {error: "unknown_locale"}` and extra fields with `422`. |
| `POST /api/standalone/reference/refresh` | Requests one check: `202` when enabled, `409` when disabled. |

These routes are standalone-only (`404` otherwise) and use the same Host/Origin checks. There is
no request-supplied feed URL. `phase` is `waiting`, `syncing`, `ready` or `error` and is independent
of import progress. `enabled` is independent of cached dataset usability. `version` is the active
dataset version (a string), or `null`. `locale` is the UI locale code requested (`"en"` by default);
`locales` lists each UI locale ingested in the active generation with its dataset `missingTranslations`
count. `artwork` is `true` only when the active dataset's managed
image generation is complete on this PC; it is checked locally (never over the network) at startup,
so it is `false` after restoring a database without its asset folder, for a legacy unmanaged image
folder, or with no active dataset, even while downloads are disabled. `revision` is an opaque **string**: compare for equality, not
ordering. It changes when an activation becomes visible, including an update with no new patch ID
and same-version asset recovery. It does not change on a refused check or a preference toggle.
Every preference change cancels the check in progress: a download started before sync was turned off
never activates, even if sync is turned back on before it finishes; the check queued by re-enabling
runs instead.
Clients poll this local status (not GitHub) and refetch reference-dependent data when it changes.

In standalone mode, `GET /api/standalone/identity` lists each scanned folder's detected handle
(even before the folder's first replay is projected, with `name: null` and `aliases: []`; flat
folders keep `toon: null`), aliases, and confirmation status, and appends any persisted
`confirmed_identity` handles whose folder is no longer scanned (`folder: ""`, `confirmed: true`,
aliases resolved from name history).
Operator perspective in Matches/CSV, Match detail (`perspective_toon`), Heroes, Maps (including
early leads), Trends, Synergies, Records, Player Identity exclusions, and resolved lobby stats
includes exact verified and confirmed ToonHandles in addition to manual names. Existing plain
`account` values still match names; selectors may send `account=toon:<handle>` for verified or
confirmed handles to keep the same filter through a rename. The manual `operator_names` setting and
its write payload are unchanged. Independent OBS session sources prefer an explicit `?me=` override,
then `perspective_toon` from `/api/matches`, then manual `operator_names`.

## Static

`/` = SPA (`index.html` fallback as `no-cache` — a redeploy changes the bundle hash; `/hero/*` paths
with dots such as `/hero/E.T.C.` or `/hero/D.Va` are served as SPA routes rather than missing files);
`/images` = hero portraits + vendored map backgrounds; standalone artwork has immutable caching
only for a successful managed image requested with its matching `?ref=<revision>` (see `04-serveur.md`).
`/v2/<bundle>/` = Trunk assets. Fingerprinted CSS, JS and WASM get
`Cache-Control: public, max-age=31536000, immutable`; missing assets get 404 with `no-store`.
The server negotiates Brotli/gzip on `Accept-Encoding` via `StaticCompressedCache` (`16 MiB` bound)
and prefers a matching precompressed `.br`/`.gz` sidecar before falling back to cached on-demand gzip.
`GET /favicon.ico` returns `204 No Content` with `Cache-Control: public, max-age=86400`.

## WebSocket `/ws`

`GET /ws` only. Broadcast to all clients; see [07-evenements.md](07-evenements.md) for the
types. No useful incoming messages (ping/close only; incoming frames and messages are capped at
4 KiB, and concurrent connections are capped at 256, answering `503` when full). A lagging client
is "lagged" without disconnection (non-critical events, client re-fetches).
