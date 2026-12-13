use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use sqlx::QueryBuilder;

use crate::error::{AppError, AppResult};
use crate::events::Event;
use crate::models::{Location, LocationUpdate, NewLocation, LOCATION_KINDS};
use crate::repo;
use crate::routes::spools::{clean, non_empty};
use crate::routes::AppState;

#[derive(Debug, Default, Deserialize)]
pub struct ListParams {
    #[serde(default)]
    q: Option<String>,
    /// `1` lists retired locations instead of live ones.
    #[serde(default)]
    retired: Option<String>,
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/locations", get(list).post(create))
        .route(
            "/locations/{id_or_code}",
            get(detail).patch(update).delete(delete_location),
        )
        .route("/locations/{id_or_code}/retire", post(retire_location))
        .route("/locations/{id_or_code}/restore", post(restore_location))
}

fn validate_kind(kind: &str) -> AppResult<String> {
    let kind = kind.trim().to_ascii_lowercase();
    if LOCATION_KINDS.contains(&kind.as_str()) {
        Ok(kind)
    } else {
        Err(AppError::bad_request(format!(
            "kind must be one of: {}",
            LOCATION_KINDS.join(", ")
        )))
    }
}

async fn resolve_parent(
    state: &AppState,
    parent: &Option<String>,
    self_id: Option<i64>,
) -> AppResult<Option<Location>> {
    let Some(reference) = non_empty(parent) else {
        return Ok(None);
    };

    let resolved = repo::find_location(&state.pool, reference).await?;
    if Some(resolved.id) == self_id {
        return Err(AppError::bad_request("a location cannot be its own parent"));
    }

    // Walk the proposed parent's ancestry; meeting `self_id` means a cycle.
    if let Some(self_id) = self_id {
        let creates_cycle: i64 = sqlx::query_scalar(
            "WITH RECURSIVE ancestors(id) AS (
                 SELECT ?
                 UNION ALL
                 SELECT l.parent_id FROM locations l
                 JOIN ancestors a ON l.id = a.id
                 WHERE l.parent_id IS NOT NULL
             )
             SELECT EXISTS(SELECT 1 FROM ancestors WHERE id = ?)",
        )
        .bind(resolved.id)
        .bind(self_id)
        .fetch_one(&state.pool)
        .await?;

        if creates_cycle == 1 {
            return Err(AppError::bad_request(
                "that parent would create a cycle in the location tree",
            ));
        }
    }

    Ok(Some(resolved))
}

async fn list(
    State(state): State<AppState>,
    Query(params): Query<ListParams>,
) -> AppResult<Json<Vec<Location>>> {
    let mut query: QueryBuilder<sqlx::Sqlite> =
        QueryBuilder::new("SELECT * FROM locations WHERE 1 = 1");

    query.push(
        if crate::routes::pages::wants_retired(params.retired.as_deref()) {
            " AND retired_at IS NOT NULL"
        } else {
            " AND retired_at IS NULL"
        },
    );

    if let Some(q) = non_empty(&params.q) {
        // Locations are few, so a substring match on the three fields people
        // actually look up is enough; a second FTS index would be overkill.
        let pattern = format!("%{q}%");
        query
            .push(" AND (short_code LIKE ")
            .push_bind(pattern.clone())
            .push(" OR name LIKE ")
            .push_bind(pattern.clone())
            .push(" OR kind LIKE ")
            .push_bind(pattern)
            .push(")");
    }

    query.push(" ORDER BY coalesce(parent_id, 0), short_code");

    let locations = query
        .build_query_as::<Location>()
        .fetch_all(&state.pool)
        .await?;

    Ok(Json(locations))
}

async fn create(
    State(state): State<AppState>,
    Json(body): Json<NewLocation>,
) -> AppResult<(StatusCode, Json<Location>)> {
    let location = insert_location(&state, body).await?;
    Ok((StatusCode::CREATED, Json(location)))
}

/// Shared by the JSON endpoint and the HTML form handler.
pub async fn insert_location(state: &AppState, body: NewLocation) -> AppResult<Location> {
    let name = body.name.trim();
    if name.is_empty() {
        return Err(AppError::bad_request("name is required"));
    }

    let kind = validate_kind(&body.kind)?;
    let parent = resolve_parent(state, &body.parent, None).await?;

    let mut tx = state.pool.begin().await?;

    let short_code = match non_empty(&body.short_code) {
        Some(code) => code.to_ascii_uppercase(),
        None => repo::next_location_code(&mut tx, &kind).await?,
    };

    let id = sqlx::query(
        "INSERT INTO locations (short_code, name, kind, parent_id, nfc_uid)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&short_code)
    .bind(name)
    .bind(&kind)
    .bind(parent.as_ref().map(|p| p.id))
    .bind(clean(&body.nfc_uid))
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();

    tx.commit().await?;

    let location = repo::find_location(&state.pool, &id.to_string()).await?;
    state.bus.publish(Event::LocationCreated {
        location_id: location.id,
        short_code: location.short_code.clone(),
    });

    Ok(location)
}

async fn detail(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
) -> AppResult<Json<Location>> {
    Ok(Json(repo::find_location(&state.pool, &id_or_code).await?))
}

async fn retire_location(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
    Query(params): Query<RetireParams>,
) -> AppResult<Json<Location>> {
    let contents = match params.contents.as_deref() {
        Some(value) => RetireContents::parse(value)?,
        // A caller that says nothing gets the conservative answer: the bin is
        // retired, its stock is left exactly where it is.
        None => RetireContents::Keep,
    };

    let location = repo::find_location(&state.pool, &id_or_code).await?;
    retire(&state, &location, contents).await?;
    detail(State(state.clone()), Path(id_or_code)).await
}

#[derive(Debug, Default, Deserialize)]
pub struct RetireParams {
    /// `keep` (default), `retire`, or `unassign`.
    #[serde(default)]
    contents: Option<String>,
}

/// What retiring a location does with the spools inside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetireContents {
    /// Leave them assigned to the retired bin — they are still physically there.
    Keep,
    Retire,
    Unassign,
}

impl RetireContents {
    pub fn parse(value: &str) -> AppResult<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "keep" | "" => Ok(Self::Keep),
            "retire" => Ok(Self::Retire),
            "unassign" => Ok(Self::Unassign),
            other => Err(AppError::bad_request(format!(
                "contents must be keep, retire, or unassign, not '{other}'"
            ))),
        }
    }
}

/// Retire a location, dealing with its contents first.
pub async fn retire(
    state: &AppState,
    location: &Location,
    contents: RetireContents,
) -> AppResult<()> {
    match contents {
        RetireContents::Keep => {}
        RetireContents::Retire => {
            repo::retire_spools_in(&state.pool, location.id).await?;
        }
        RetireContents::Unassign => {
            repo::unassign_spools_in(&state.pool, location.id, "retire").await?;
        }
    }

    repo::set_location_retired(&state.pool, location.id, true).await
}

async fn restore_location(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
) -> AppResult<Json<Location>> {
    set_retirement(&state, &id_or_code, false).await
}

async fn set_retirement(
    state: &AppState,
    id_or_code: &str,
    retired: bool,
) -> AppResult<Json<Location>> {
    let location = repo::find_location(&state.pool, id_or_code).await?;
    repo::set_location_retired(&state.pool, location.id, retired).await?;
    detail(State(state.clone()), Path(id_or_code.to_string())).await
}

/// Everything the HTML edit form can change. The form always submits every
/// field, so a blank optional value means "clear it" rather than "leave alone".
#[derive(Debug, Deserialize)]
pub struct LocationEditForm {
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub nfc_uid: Option<String>,
    /// `return` sends the user back to the list instead of the record page.
    #[serde(default)]
    pub after: Option<String>,
}

/// Shared by the JSON endpoint and the HTML form handler.
///
/// The sticker code is fixed: printed labels and NFC tags already point at it.
pub async fn apply_location_edit(
    state: &AppState,
    id_or_code: &str,
    form: LocationEditForm,
) -> AppResult<String> {
    let location = repo::find_location(&state.pool, id_or_code).await?;

    let name = form.name.trim();
    if name.is_empty() {
        return Err(AppError::bad_request("name is required"));
    }

    let kind = validate_kind(&form.kind)?;
    let parent = resolve_parent(state, &form.parent, Some(location.id)).await?;

    sqlx::query("UPDATE locations SET name = ?, kind = ?, parent_id = ?, nfc_uid = ? WHERE id = ?")
        .bind(name)
        .bind(&kind)
        .bind(parent.as_ref().map(|p| p.id))
        .bind(clean(&form.nfc_uid))
        .bind(location.id)
        .execute(&state.pool)
        .await?;

    Ok(location.short_code)
}

async fn update(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
    Json(body): Json<LocationUpdate>,
) -> AppResult<Json<Location>> {
    let location = repo::find_location(&state.pool, &id_or_code).await?;

    let kind = match non_empty(&body.kind) {
        Some(kind) => Some(validate_kind(kind)?),
        None => None,
    };
    let parent = resolve_parent(&state, &body.parent, Some(location.id)).await?;

    if let Some(name) = non_empty(&body.name) {
        sqlx::query("UPDATE locations SET name = ? WHERE id = ?")
            .bind(name)
            .bind(location.id)
            .execute(&state.pool)
            .await?;
    }
    if let Some(kind) = kind {
        sqlx::query("UPDATE locations SET kind = ? WHERE id = ?")
            .bind(kind)
            .bind(location.id)
            .execute(&state.pool)
            .await?;
    }
    if non_empty(&body.parent).is_some() {
        sqlx::query("UPDATE locations SET parent_id = ? WHERE id = ?")
            .bind(parent.as_ref().map(|p| p.id))
            .bind(location.id)
            .execute(&state.pool)
            .await?;
    }
    if let Some(nfc_uid) = clean(&body.nfc_uid) {
        sqlx::query("UPDATE locations SET nfc_uid = ? WHERE id = ?")
            .bind(nfc_uid)
            .bind(location.id)
            .execute(&state.pool)
            .await?;
    }

    detail(State(state), Path(id_or_code)).await
}

async fn delete_location(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let location = repo::find_location(&state.pool, &id_or_code).await?;

    // Spools are intentionally kept: ON DELETE SET NULL unassigns them.
    let released: i64 = sqlx::query_scalar("SELECT count(*) FROM spools WHERE location_id = ?")
        .bind(location.id)
        .fetch_one(&state.pool)
        .await?;

    sqlx::query("DELETE FROM locations WHERE id = ?")
        .bind(location.id)
        .execute(&state.pool)
        .await?;

    Ok(Json(json!({
        "deleted": location.short_code,
        "spools_unassigned": released,
    })))
}
