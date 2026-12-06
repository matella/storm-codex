//! Dated history of the nicknames. The current nickname of an account is the last one seen **in time**
//! (`matches.played_at`), not `players.last_name` (overwritten in the backfill's processing order).

use chrono::{DateTime, Utc};
use sqlx::PgPool;

#[derive(Debug, Clone, PartialEq, serde::Serialize, sqlx::FromRow)]
pub struct NameSpan {
    pub name: String,
    pub first_seen: Option<DateTime<Utc>>,
    pub last_seen: Option<DateTime<Utc>>,
    pub games: i64,
}

/// Sorted from the most recent to the oldest (`last_seen` DESC, NULL last, then name ASC: stable order).
pub async fn name_history(db: &PgPool, toon: &str) -> Result<Vec<NameSpan>, sqlx::Error> {
    sqlx::query_as(
        "SELECT mp.name AS name, min(m.played_at) AS first_seen, max(m.played_at) AS last_seen, count(*) AS games
         FROM match_players mp JOIN matches m ON m.id = mp.match_id
         WHERE mp.toon_handle = $1 AND mp.name IS NOT NULL
         GROUP BY mp.name
         ORDER BY max(m.played_at) DESC NULLS LAST, mp.name ASC",
    )
    .bind(toon)
    .fetch_all(db)
    .await
}

/// Current nickname = first of `name_history`, otherwise `players.last_name`, otherwise `None`.
#[cfg(test)]
pub async fn current_name(db: &PgPool, toon: &str) -> Result<Option<String>, sqlx::Error> {
    if let Some(first) = name_history(db, toon).await?.into_iter().next() {
        return Ok(Some(first.name));
    }
    sqlx::query_scalar("SELECT last_name FROM players WHERE toon_handle = $1")
        .bind(toon)
        .fetch_optional(db)
        .await
        .map(Option::flatten)
}

/// Batched equivalent of [`current_name`] for a set of accounts (2 queries total instead of N).
pub async fn current_names_batch(
    db: &PgPool,
    toons: &[String],
) -> Result<std::collections::HashMap<String, String>, sqlx::Error> {
    let mut out = std::collections::HashMap::new();
    if toons.is_empty() {
        return Ok(out);
    }
    let from_matches: Vec<(String, String)> = sqlx::query_as(
        "SELECT DISTINCT ON (toon_handle) toon_handle, name
         FROM (
            SELECT mp.toon_handle, mp.name, max(m.played_at) AS last_seen
            FROM match_players mp JOIN matches m ON m.id = mp.match_id
            WHERE mp.toon_handle = ANY($1) AND mp.name IS NOT NULL
            GROUP BY mp.toon_handle, mp.name
         ) t
         ORDER BY toon_handle, last_seen DESC NULLS LAST, name ASC",
    )
    .bind(toons)
    .fetch_all(db)
    .await?;
    for (toon, name) in from_matches {
        out.insert(toon, name);
    }
    let missing: Vec<&str> = toons
        .iter()
        .map(String::as_str)
        .filter(|t| !out.contains_key(*t))
        .collect();
    if !missing.is_empty() {
        let fallback: Vec<(String, String)> = sqlx::query_as(
            "SELECT toon_handle, last_name FROM players
             WHERE toon_handle = ANY($1) AND last_name IS NOT NULL",
        )
        .bind(&missing)
        .fetch_all(db)
        .await?;
        for (toon, name) in fallback {
            out.entry(toon).or_insert(name);
        }
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::players::testutil::*;
    use chrono::TimeZone;

    #[tokio::test]
    async fn historique_ordonne_et_current_name() {
        let Some(db) = test_pool().await else { return };
        let (toon, u) = (format!("t-{}", uid()), uid());
        let (old, new, undated) = (format!("Old{u}"), format!("New{u}"), format!("Undated{u}"));
        let t = |d| Utc.with_ymd_and_hms(2025, d, 1, 20, 0, 0).unwrap();
        // Deliberately wrong insertion order: the recent one first (backfill out of order).
        insert_match(&db, Some(t(9)), &[row(&toon, &new, 0, "Muradin")]).await;
        insert_match(&db, Some(t(2)), &[row(&toon, &old, 0, "Muradin")]).await;
        insert_match(&db, Some(t(3)), &[row(&toon, &old, 0, "Muradin")]).await;
        insert_match(&db, None, &[row(&toon, &undated, 0, "Muradin")]).await;
        let h = name_history(&db, &toon).await.unwrap();
        let names: Vec<_> = h.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, [new.as_str(), old.as_str(), undated.as_str()]);
        assert_eq!(h[1].games, 2);
        assert_eq!(h[1].first_seen, Some(t(2)));
        assert_eq!(h[1].last_seen, Some(t(3)));
        assert_eq!(h[2].first_seen, None);
        assert_eq!(current_name(&db, &toon).await.unwrap(), Some(new));
    }

    #[tokio::test]
    async fn un_seul_pseudo_un_seul_span_et_inconnu_vide() {
        let Some(db) = test_pool().await else { return };
        let (toon, u) = (format!("t-{}", uid()), uid());
        insert_match(&db, None, &[row(&toon, &format!("Solo{u}"), 0, "Muradin")]).await;
        assert_eq!(name_history(&db, &toon).await.unwrap().len(), 1);
        assert!(name_history(&db, "toon-inexistant")
            .await
            .unwrap()
            .is_empty());
        assert_eq!(current_name(&db, "toon-inexistant").await.unwrap(), None);
    }
}
