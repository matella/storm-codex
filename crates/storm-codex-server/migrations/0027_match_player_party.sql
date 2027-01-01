-- Party / stack size tracking: decoded from `replay.server.battlelobby` during
-- projection (PARSER_VERSION 6). Both columns stay NULL for matches projected by
-- earlier parser versions or when the lobby header is absent/unreadable.
-- `party_id` is the 64-bit Battle.net party identifier (NULL for solo players);
-- `party_size` is the teammate stack size (1 = solo, 2 = duo, 3 = trio, 4 = 4-stack, 5 = 5-stack).
ALTER TABLE match_players ADD COLUMN IF NOT EXISTS party_id BIGINT;
ALTER TABLE match_players ADD COLUMN IF NOT EXISTS party_size SMALLINT;
CREATE INDEX IF NOT EXISTS idx_match_players_party_size
    ON match_players (party_size)
    WHERE party_size IS NOT NULL;
