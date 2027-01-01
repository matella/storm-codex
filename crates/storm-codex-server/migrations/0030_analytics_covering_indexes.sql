-- Additive stored generated columns on `matches` and lean covering B-tree indexes on
-- `match_players` to eliminate full TOAST detoasts in `/api/draft-meta` and turn
-- `/api/synergies`, `/api/compositions`, `/api/heroes`, `/api/hero/{hero}/matchups`,
-- `/api/party-stats`, and `/api/players/{toon}/deep` peers scans into Index Only Scans.
-- Measured at 2,000 matches / 20,000 players: ~245 ms migration, +3.35 MiB total DB size
-- (2.75 MiB indexes + 0.60 MiB generated columns).

-- Promote draft metadata (`bans` and `picks`) out of the multi-KB compressed `matches.data`
-- TOAST blob. `NULLIF(..., 'null'::jsonb)` matches `jsonb_to_record` semantics identically,
-- and PostgreSQL maintains these columns automatically on INSERT/UPDATE/reprocess.
ALTER TABLE matches
    ADD COLUMN IF NOT EXISTS bans_json  JSONB GENERATED ALWAYS AS (NULLIF(data->'bans',  'null'::jsonb)) STORED,
    ADD COLUMN IF NOT EXISTS picks_json JSONB GENERATED ALWAYS AS (NULLIF(data->'picks', 'null'::jsonb)) STORED;

-- Covering analytics index for Index Only Scans across synergies, compositions, hero matchups,
-- draft meta player aggregation, and player deep peer lookups (~1.65 MiB at 20,000 rows).
CREATE INDEX IF NOT EXISTS match_players_cover_analytics_idx
    ON match_players (match_id, team, hero)
    INCLUDE (win, toon_handle, name, id);

-- Covering partial index for `/api/heroes` (~0.68 MiB at 20,000 rows).
CREATE INDEX IF NOT EXISTS match_players_hero_win_idx
    ON match_players (hero, win, match_id)
    WHERE hero IS NOT NULL;

-- Covering partial index for `/api/party-stats` (~0.42 MiB at 20,000 rows).
CREATE INDEX IF NOT EXISTS match_players_party_win_idx
    ON match_players (party_size, match_id, win)
    WHERE party_size IS NOT NULL;
