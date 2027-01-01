-- Fix chat_fold() under --locale=C (used by standalone embedded PostgreSQL 17, see
-- storm-codex-supervisor/src/postgres.rs).
--
-- In migration 0025, chat_fold() calls lower(t) and then replaces/translates only lowercase
-- non-ASCII letters. Under --locale=C, PostgreSQL's lower() folds ASCII A-Z only and leaves
-- non-ASCII uppercase letters (such as É, À, Œ, Æ, Þ, ẞ, Ł, İ) unchanged, so searching for
-- "DÉJÀ" or "ZAPOMNIAŁEM" misses rows folded from lowercase.
--
-- Handle both lowercase and uppercase forms explicitly while keeping the exact same mapping as
-- migration 0025 and web-rs/core/src/matchdetail.rs::fold (plus Turkish dotted capital İ -> i),
-- then rebuild match_messages.text_fold so existing rows are recomputed.

CREATE OR REPLACE FUNCTION chat_fold(t TEXT) RETURNS TEXT
    AS $$
        SELECT translate(
            replace(
                replace(
                    replace(
                        replace(
                            replace(
                                replace(
                                    replace(
                                        replace(lower(t), 'ß', 'ss'),
                                        'ẞ', 'ss'
                                    ),
                                    'æ', 'ae'
                                ),
                                'Æ', 'ae'
                            ),
                            'œ', 'oe'
                        ),
                        'Œ', 'oe'
                    ),
                    'þ', 'th'
                ),
                'Þ', 'th'
            ),
            'àáâãäåāăąçćčèéêëēěęìíîïīñńňòóôõöōőùúûüūůűýÿšśžźżłøđðħıÀÁÂÃÄÅĀĂĄÇĆČÈÉÊËĒĚĘÌÍÎÏĪÑŃŇÒÓÔÕÖŌŐÙÚÛÜŪŮŰÝŸŠŚŽŹŻŁØĐÐĦİ',
            'aaaaaaaaaccceeeeeeeiiiiinnnooooooouuuuuuuyysszzzloddhiaaaaaaaaaccceeeeeeeiiiiinnnooooooouuuuuuuyysszzzloddhi'
        )
    $$
    LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE;

ALTER TABLE match_messages
    DROP COLUMN text_fold,
    ADD COLUMN text_fold TEXT GENERATED ALWAYS AS (chat_fold(text)) STORED;
