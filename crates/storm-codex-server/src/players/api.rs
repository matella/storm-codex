//! `/api/players/*` routes of the search and identity (players-search spec).

use super::{chat, identity, names, profiles, search};
use crate::AppState;
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Value as J};

use crate::api_error::Code;

type Err = (StatusCode, Json<J>);
type Resp = Result<Json<J>, Err>;

fn err(status: StatusCode, code: Code) -> Err {
    (status, crate::api_error::body(code))
}

fn db_err(e: sqlx::Error) -> Err {
    tracing::error!("players: {e}");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        crate::api_error::body(code!("db")),
    )
}

#[derive(Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    q: String,
    limit: Option<i64>,
}

/// GET /api/players/search?q=&limit= — `{ "hits": [...] }`. Fewer than 2 characters → empty list.
pub async fn search(State(s): State<AppState>, Query(p): Query<SearchQuery>) -> Resp {
    let hits = search::search(&s.db, &p.q, p.limit.unwrap_or(search::DEFAULT_LIMIT))
        .await
        .map_err(db_err)?;
    Ok(Json(json!({ "hits": hits })))
}

async fn known(db: &sqlx::PgPool, toon: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM players WHERE toon_handle = $1)
             OR EXISTS (SELECT 1 FROM match_players WHERE toon_handle = $1)",
    )
    .bind(toon)
    .fetch_one(db)
    .await
}

/// GET /api/players/{toon}/identity — dated history of the nicknames, **guessed** linked accounts
/// (estimate, never a fact) and links confirmed by the operator.
pub async fn identity(State(s): State<AppState>, Path(toon): Path<String>) -> Resp {
    if !known(&s.db, &toon).await.map_err(db_err)? {
        return Err(err(StatusCode::NOT_FOUND, code!("unknown_player")));
    }
    let history = names::name_history(&s.db, &toon).await.map_err(db_err)?;
    let name = match history.first() {
        Some(first) => Some(first.name.clone()),
        None => sqlx::query_scalar("SELECT last_name FROM players WHERE toon_handle = $1")
            .bind(&toon)
            .fetch_optional(&s.db)
            .await
            .map_err(db_err)?
            .flatten(),
    };
    let op_toons = crate::standalone::operator_toons(&s).await;
    let suggestions = identity::suggest_for(&s.db, &toon, &op_toons)
        .await
        .map_err(db_err)?;
    let hotkey_profiles = profiles::history(&s.db, &toon).await.map_err(db_err)?;
    let links: Vec<(String, chrono::DateTime<chrono::Utc>)> = sqlx::query_as(
        "SELECT CASE WHEN toon_a = $1 THEN toon_b ELSE toon_a END, decided_at FROM player_links
         WHERE (toon_a = $1 OR toon_b = $1) AND status = 'confirmed' ORDER BY decided_at DESC",
    )
    .bind(&toon)
    .fetch_all(&s.db)
    .await
    .map_err(db_err)?;
    let link_toons: Vec<String> = links.iter().map(|(other, _)| other.clone()).collect();
    let link_names = names::current_names_batch(&s.db, &link_toons)
        .await
        .map_err(db_err)?;
    let mut confirmed = Vec::with_capacity(links.len());
    for (other, decided_at) in links {
        let other_name = link_names.get(&other).cloned();
        confirmed.push(json!({ "toon": other, "name": other_name, "decided_at": decided_at }));
    }
    Ok(Json(json!({
        "toon": toon,
        "name": name,
        "names": history,
        "profiles": hotkey_profiles,
        "suggestions": suggestions,
        "confirmed": confirmed,
    })))
}

/// GET /api/players/{toon}/chat — chat habits (measurements only, never the text).
pub async fn chat(State(s): State<AppState>, Path(toon): Path<String>) -> Resp {
    if !known(&s.db, &toon).await.map_err(db_err)? {
        return Err(err(StatusCode::NOT_FOUND, code!("unknown_player")));
    }
    let (games, rows) = chat::load_rows(&s.db, &toon).await.map_err(db_err)?;
    Ok(Json(json!(chat::habits(games, &rows))))
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum LinkStatus {
    Confirmed,
    Dismissed,
}

#[derive(Deserialize)]
pub struct LinkBody {
    status: LinkStatus,
}

/// PUT /api/players/{toon}/links/{other} 🔒 — confirms ("same person", a note: no
/// profile merge) or dismisses a suggestion. Normalised pair (min, max): A→B ≡ B→A, idempotent.
pub async fn put_link(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((toon, other)): Path<(String, String)>,
    Json(body): Json<LinkBody>,
) -> Resp {
    if !crate::manage::is_admin(&headers, &s) {
        return Err(err(StatusCode::UNAUTHORIZED, code!("admin_required")));
    }
    if toon == other {
        return Err(err(StatusCode::BAD_REQUEST, code!("cannot_link_self")));
    }
    for t in [&toon, &other] {
        if !known(&s.db, t).await.map_err(db_err)? {
            return Err(err(StatusCode::NOT_FOUND, code!("unknown_player")));
        }
    }
    let (a, b) = if toon < other {
        (&toon, &other)
    } else {
        (&other, &toon)
    };
    let status = match body.status {
        LinkStatus::Confirmed => "confirmed",
        LinkStatus::Dismissed => "dismissed",
    };
    sqlx::query(
        "INSERT INTO player_links (toon_a, toon_b, status) VALUES ($1, $2, $3)
         ON CONFLICT (toon_a, toon_b) DO UPDATE SET status = EXCLUDED.status, decided_at = now()",
    )
    .bind(a)
    .bind(b)
    .bind(status)
    .execute(&s.db)
    .await
    .map_err(db_err)?;
    Ok(Json(json!({ "status": status })))
}
