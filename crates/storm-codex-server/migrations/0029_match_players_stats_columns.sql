-- Promote hot `match_players.data->'gameStats'` stats onto typed columns to eliminate
-- multi-KB TOAST detoasts across `insights::cache::load`, `player_deep`, `hero_detail`,
-- `list_matches`, `get_player`, and `performance_scores_for_match`.
-- All columns are nullable and match the existing float8 / text read semantics bit-for-bit.
-- Migration 0018's partial index (`match_players_mvp_idx`) stays untouched.

ALTER TABLE match_players ADD COLUMN IF NOT EXISTS assists DOUBLE PRECISION;
ALTER TABLE match_players ADD COLUMN IF NOT EXISTS siege_damage DOUBLE PRECISION;
ALTER TABLE match_players ADD COLUMN IF NOT EXISTS self_healing DOUBLE PRECISION;
ALTER TABLE match_players ADD COLUMN IF NOT EXISTS damage_taken DOUBLE PRECISION;
ALTER TABLE match_players ADD COLUMN IF NOT EXISTS merc_captures DOUBLE PRECISION;
ALTER TABLE match_players ADD COLUMN IF NOT EXISTS cc_time DOUBLE PRECISION;
ALTER TABLE match_players ADD COLUMN IF NOT EXISTS protection_given DOUBLE PRECISION;
ALTER TABLE match_players ADD COLUMN IF NOT EXISTS first_award TEXT;
ALTER TABLE match_players ADD COLUMN IF NOT EXISTS awards TEXT[];

-- Idempotent single-pass backfill: detoasts `data->'gameStats'` once per row via
-- `LATERAL jsonb_to_record`, guards every numeric/string cast with `jsonb_typeof` so
-- legacy or malformed rows never fail migration, never overwrites non-NULL columns,
-- and skips rows where nothing would change.
UPDATE match_players mp
SET
    assists          = COALESCE(mp.assists,          s.assists),
    siege_damage     = COALESCE(mp.siege_damage,     s.siege_damage),
    self_healing     = COALESCE(mp.self_healing,     s.self_healing),
    damage_taken     = COALESCE(mp.damage_taken,     s.damage_taken),
    merc_captures    = COALESCE(mp.merc_captures,    s.merc_captures),
    cc_time          = COALESCE(mp.cc_time,          s.cc_time),
    protection_given = COALESCE(mp.protection_given, s.protection_given),
    first_award      = COALESCE(mp.first_award,      s.first_award),
    awards           = COALESCE(mp.awards,           s.awards)
FROM (
    SELECT
        mp2.id,
        CASE WHEN jsonb_typeof(gs."Assists") = 'number'
             THEN (gs."Assists" #>> '{}')::float8 END AS assists,
        CASE WHEN jsonb_typeof(gs."SiegeDamage") = 'number'
             THEN (gs."SiegeDamage" #>> '{}')::float8 END AS siege_damage,
        CASE WHEN jsonb_typeof(gs."SelfHealing") = 'number'
             THEN (gs."SelfHealing" #>> '{}')::float8 END AS self_healing,
        CASE WHEN jsonb_typeof(gs."DamageTaken") = 'number'
             THEN (gs."DamageTaken" #>> '{}')::float8 END AS damage_taken,
        CASE WHEN jsonb_typeof(gs."MercCampCaptures") = 'number'
             THEN (gs."MercCampCaptures" #>> '{}')::float8 END AS merc_captures,
        CASE WHEN jsonb_typeof(gs."TimeCCdEnemyHeroes") = 'number'
             THEN (gs."TimeCCdEnemyHeroes" #>> '{}')::float8 END AS cc_time,
        CASE WHEN jsonb_typeof(gs."ProtectionGivenToAllies") = 'number'
             THEN (gs."ProtectionGivenToAllies" #>> '{}')::float8 END AS protection_given,
        CASE WHEN jsonb_typeof(gs.awards) = 'array'
                  AND jsonb_typeof(gs.awards->0) = 'string'
             THEN gs.awards #>> '{0}' END AS first_award,
        CASE WHEN jsonb_typeof(gs.awards) = 'array'
                  AND jsonb_array_length(gs.awards) > 0
             THEN NULLIF(
                 ARRAY(
                     SELECT el #>> '{}'
                     FROM jsonb_array_elements(gs.awards) AS el
                     WHERE jsonb_typeof(el) = 'string'
                 ),
                 '{}'::text[]
             ) END AS awards
    FROM match_players mp2
    CROSS JOIN LATERAL jsonb_to_record(
        CASE WHEN jsonb_typeof(mp2.data) = 'object'
                  AND jsonb_typeof(mp2.data->'gameStats') = 'object'
             THEN mp2.data->'gameStats' END
    ) AS gs(
        "Assists" jsonb,
        "SiegeDamage" jsonb,
        "SelfHealing" jsonb,
        "DamageTaken" jsonb,
        "MercCampCaptures" jsonb,
        "TimeCCdEnemyHeroes" jsonb,
        "ProtectionGivenToAllies" jsonb,
        awards jsonb
    )
    WHERE jsonb_typeof(mp2.data) = 'object'
      AND jsonb_typeof(mp2.data->'gameStats') = 'object'
) s
WHERE mp.id = s.id
  AND (
      (mp.assists IS NULL AND s.assists IS NOT NULL)
      OR (mp.siege_damage IS NULL AND s.siege_damage IS NOT NULL)
      OR (mp.self_healing IS NULL AND s.self_healing IS NOT NULL)
      OR (mp.damage_taken IS NULL AND s.damage_taken IS NOT NULL)
      OR (mp.merc_captures IS NULL AND s.merc_captures IS NOT NULL)
      OR (mp.cc_time IS NULL AND s.cc_time IS NOT NULL)
      OR (mp.protection_given IS NULL AND s.protection_given IS NOT NULL)
      OR (mp.first_award IS NULL AND s.first_award IS NOT NULL)
      OR (mp.awards IS NULL AND s.awards IS NOT NULL)
  );
