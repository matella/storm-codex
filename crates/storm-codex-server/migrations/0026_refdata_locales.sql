-- Game vocabulary per locale (i18n plan 3, spec docs/specs/2026-12-01-i18n-and-first-run-design.md, D4).
-- The `enus` rows stay the keys every reader joins on (`match_players.hero`, talent `tree_id`, the English
-- map name). Other locales add label rows: a name only, under the same key. Every reader of `dim_heroes`
-- and `dim_talents` filters on `locale = 'enus'`; a missing label falls back to `enus` at read time.
ALTER TABLE dim_heroes ADD COLUMN locale TEXT NOT NULL DEFAULT 'enus';
ALTER TABLE dim_heroes DROP CONSTRAINT dim_heroes_pkey;
ALTER TABLE dim_heroes ADD PRIMARY KEY (id, locale);

-- `locale` leads the key: the display `name` is part of it, and a French name must not collide with an
-- English one of the same tier.
ALTER TABLE dim_talents ADD COLUMN locale TEXT NOT NULL DEFAULT 'enus';
ALTER TABLE dim_talents DROP CONSTRAINT dim_talents_pkey;
ALTER TABLE dim_talents ADD PRIMARY KEY (locale, hero_id, tier, name);
DROP INDEX IF EXISTS dim_talents_tree_id_idx;
CREATE INDEX dim_talents_tree_id_idx ON dim_talents (tree_id, locale);

-- Battlegrounds, keyed by their English name (`matches.map`, cast pools, the draft `map`). The `enus`
-- row has `name = id`, the image `slug` and `data` ({key, mapId}); a label row has `slug` NULL and `data` {}.
CREATE TABLE dim_maps (
    id     TEXT NOT NULL,
    locale TEXT NOT NULL,
    name   TEXT NOT NULL,
    slug   TEXT,
    data   JSONB NOT NULL DEFAULT '{}',
    PRIMARY KEY (id, locale)
);
