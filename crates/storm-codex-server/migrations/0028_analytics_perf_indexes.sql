-- Additive composite & partial B-tree indexes for analytics and low-RAM read paths.
-- Keeps heap fetches and in-memory sorts small on low-end PCs and 1–2 GB VPSes without
-- adding heavy GIN indexes over JSONB blobs.

-- Composite hero/player lookup indexes avoiding heap scans when joining to `matches`.
CREATE INDEX IF NOT EXISTS match_players_hero_match_idx
    ON match_players (hero, match_id);

CREATE INDEX IF NOT EXISTS match_players_toon_match_idx
    ON match_players (toon_handle, match_id);

-- Covering join index for matchup self-joins, 5-role compositions, and teammate/foe synergies
-- (avoids touching wide `match_players` heap pages holding multi-KB JSONB `data`).
CREATE INDEX IF NOT EXISTS match_players_match_team_hero_idx
    ON match_players (match_id, team, hero);

-- Composite map/mode recency indexes matching `ORDER BY played_at DESC NULLS LAST, id DESC`
-- in death heatmaps (`GET /api/maps/{map}/deaths`) and filtered match/analytics queries.
CREATE INDEX IF NOT EXISTS matches_map_played_at_idx
    ON matches (map, played_at DESC NULLS LAST, id DESC);

CREATE INDEX IF NOT EXISTS matches_mode_played_at_idx
    ON matches (mode, played_at DESC NULLS LAST, id DESC);

-- Partial index for valid Storm League rank readings (`GET /api/rank/history` & match detail).
CREATE INDEX IF NOT EXISTS ranked_results_valid_match_idx
    ON ranked_results (match_id)
    WHERE status = 'valide';

-- Fast `DISTINCT ON (name)` lookup in `dim_heroes` for role-based compositions, deep profiles,
-- and performance score baselines.
CREATE INDEX IF NOT EXISTS dim_heroes_locale_name_idx
    ON dim_heroes (locale, name, id);
