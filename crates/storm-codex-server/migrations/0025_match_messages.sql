-- Cross-match chat search (spec docs/specs/2026-11-30-chat-visibility-design.md, tier 3; original
-- design docs/specs/2026-09-08-chat-de-match-design.md part D).
--
-- Derived READ table, not a source of truth: every row is recomputable from
-- matches.data->'messages', so there is no PARSER_VERSION bump and no replay is re-decoded. The
-- cascade from matches keeps re-projection idempotent: project_match deletes the old match row
-- first, which takes its messages with it.

-- NO CREATE EXTENSION, for the reason migration 0011 already records: these migrations run at
-- startup against the box's shared Postgres (and now the standalone app's embedded one), where
-- installing an extension needs rights the server does not have. So the pg_trgm + GIN trigram
-- index the part-D spec sketched is NOT what is built here, and neither is `unaccent`.
--
-- What replaced them, chosen on measurements taken on 3,330 games / 119,021 messages (the shape of
-- the real archive) and recorded in docs/spec/01-architecture.md: the folded text is a STORED
-- generated column and the search scans it. Counting the hits of "gg" (19,826 of them) takes
--   236 ms  calling chat_fold(text) on every row,
--    41 ms  with a plain lower(text) LIKE,
--    17 ms  reading this stored column,
-- so no text index is needed to hold the p95 < 100 ms budget, and the search keeps true substring
-- semantics ("ort" finds "report"), which a tsvector index would have traded away.

-- Search key of a message: lower case with accents folded, so "deja" finds "déjà" and
-- "zapomnialem" finds "Zapomniałem" — the same promise the match page's own chat filter makes
-- (`core::matchdetail::fold`, same mapping). `translate` is one-to-one, so the letters that spell
-- out in ASCII (ß → ss, æ → ae, œ → oe, þ → th) are replaced first. IMMUTABLE, so it can be indexed
-- the day a measurement says an index is needed.
CREATE FUNCTION chat_fold(t TEXT) RETURNS TEXT
    AS $$
        SELECT translate(
            replace(replace(replace(replace(lower(t), 'ß', 'ss'), 'æ', 'ae'), 'œ', 'oe'), 'þ', 'th'),
            'àáâãäåāăąçćčèéêëēěęìíîïīñńňòóôõöōőùúûüūůűýÿšśžźżłøđðħı',
            'aaaaaaaaaccceeeeeeeiiiiinnnooooooouuuuuuuyysszzzloddhi'
        )
    $$
    LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE;

CREATE TABLE match_messages (
    match_id    BIGINT NOT NULL REFERENCES matches(id) ON DELETE CASCADE,
    -- Index of the message in matches.data->'messages' (the whole array, pings included), so a
    -- result can link to the match page anchored on that feed row (`#msg-<loop>` uses `loop`).
    seq         INT    NOT NULL,
    toon_handle TEXT,
    team        INT,
    -- 0 all / 1 allies / 4 obs, as the front-end `target()` reads it.
    recipient   INT,
    loop        INT,
    time_s      DOUBLE PRECISION,
    text        TEXT   NOT NULL,
    -- The search key, computed once at write time. Changing `chat_fold` later does NOT recompute
    -- the existing rows: that needs a new migration rebuilding this column.
    text_fold   TEXT   GENERATED ALWAYS AS (chat_fold(text)) STORED,
    PRIMARY KEY (match_id, seq)
);

-- "every message of this account": the `player` filter of GET /api/chat. A plain B-tree, which
-- needs no extension. There is deliberately no index on `text_fold`: a B-tree cannot serve
-- `LIKE '%x%'` anyway, and the measurement above says the scan already fits the budget.
CREATE INDEX match_messages_toon_idx ON match_messages (toon_handle);

-- Backfill from the projection already in the database. Chat only (`type` = 0): a ping or a callout
-- has no text to search. `WITH ORDINALITY` is applied before the WHERE, so `seq` stays the index in
-- the full array. The CASE guards a match whose `messages` is absent or not an array, which
-- jsonb_array_elements would otherwise reject.
INSERT INTO match_messages (match_id, seq, toon_handle, team, recipient, loop, time_s, text)
SELECT m.id,
       (t.ord - 1)::int,
       t.msg ->> 'player',
       (t.msg ->> 'team')::numeric::int,
       (t.msg ->> 'recipient')::numeric::int,
       (t.msg ->> 'loop')::numeric::int,
       (t.msg ->> 'time')::double precision,
       t.msg ->> 'text'
FROM matches m
CROSS JOIN LATERAL jsonb_array_elements(
    CASE WHEN jsonb_typeof(m.data -> 'messages') = 'array'
         THEN m.data -> 'messages'
         ELSE '[]'::jsonb END
) WITH ORDINALITY AS t(msg, ord)
WHERE (t.msg ->> 'type')::numeric::int = 0
  AND t.msg ->> 'text' IS NOT NULL;
