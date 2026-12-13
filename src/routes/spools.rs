use axum::extract::{Multipart, Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use sqlx::QueryBuilder;

use crate::error::{AppError, AppResult};
use crate::events::Event;
use crate::models::{Location, MoveSpool, NewSpool, Spool, SpoolUpdate, SpoolView};
use crate::repo;
use crate::routes::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/spools", get(list).post(create))
        .route(
            "/spools/{id_or_code}",
            get(detail).patch(update).delete(delete_spool),
        )
        .route("/spools/{id_or_code}/move", post(move_spool))
        .route("/spools/{id_or_code}/retire", post(retire_spool))
        .route("/spools/{id_or_code}/restore", post(restore_spool))
        .route("/spools/{id_or_code}/history", get(history))
        .route("/spools/{id_or_code}/photo", post(upload_photo))
}

#[derive(Debug, Deserialize)]
pub struct ListParams {
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    material: Option<String>,
    #[serde(default)]
    location: Option<String>,
    /// `1` lists retired spools instead of live ones.
    #[serde(default)]
    retired: Option<String>,
}

async fn list(
    State(state): State<AppState>,
    Query(params): Query<ListParams>,
) -> AppResult<Json<Vec<SpoolView>>> {
    let mut query: QueryBuilder<sqlx::Sqlite> =
        QueryBuilder::new("SELECT * FROM spools WHERE 1 = 1");

    query.push(
        if crate::routes::pages::wants_retired(params.retired.as_deref()) {
            " AND retired_at IS NOT NULL"
        } else {
            " AND retired_at IS NULL"
        },
    );

    // Relevance order from full-text search; empty means nothing matched.
    let mut ranked_ids: Vec<i64> = Vec::new();

    if let Some(q) = non_empty(&params.q) {
        ranked_ids = repo::search_spool_ids(&state.pool, q).await?;
        if ranked_ids.is_empty() {
            return Ok(Json(Vec::new()));
        }
        query.push(" AND id IN (");
        let mut separated = query.separated(", ");
        for id in &ranked_ids {
            separated.push_bind(*id);
        }
        query.push(")");
    }

    if let Some(material) = non_empty(&params.material) {
        query
            .push(" AND material = ")
            .push_bind(material.to_ascii_uppercase());
    }

    if let Some(location) = non_empty(&params.location) {
        let resolved = repo::find_location(&state.pool, location).await?;
        query.push(" AND location_id = ").push_bind(resolved.id);
    }

    query.push(" ORDER BY short_code");

    let mut spools = query
        .build_query_as::<Spool>()
        .fetch_all(&state.pool)
        .await?;

    // Restore the search ranking that the SQL ordering discarded.
    if !ranked_ids.is_empty() {
        let position = |id: i64| {
            ranked_ids
                .iter()
                .position(|candidate| *candidate == id)
                .unwrap_or(usize::MAX)
        };
        spools.sort_by_key(|spool| position(spool.id));
    }

    let locations = repo::location_map(&state.pool).await?;
    let views = spools
        .into_iter()
        .map(|spool| {
            let location = spool.location_id.and_then(|id| locations.get(&id)).cloned();
            SpoolView::new(spool, location.as_ref())
        })
        .collect();

    Ok(Json(views))
}

async fn create(
    State(state): State<AppState>,
    Json(body): Json<NewSpool>,
) -> AppResult<(StatusCode, Json<SpoolView>)> {
    let (spool, location) = insert_spool(&state, body).await?;
    Ok((
        StatusCode::CREATED,
        Json(SpoolView::new(spool, location.as_ref())),
    ))
}

/// Shared by the JSON endpoint and the HTML form handler.
pub async fn insert_spool(
    state: &AppState,
    body: NewSpool,
) -> AppResult<(Spool, Option<Location>)> {
    let material = body.material.trim();
    if material.is_empty() {
        return Err(AppError::bad_request("material is required"));
    }

    let location = match non_empty(&body.location) {
        Some(reference) => Some(repo::find_location(&state.pool, reference).await?),
        None => None,
    };

    let mut tx = state.pool.begin().await?;

    let short_code = match non_empty(&body.short_code) {
        Some(code) => code.to_ascii_uppercase(),
        None => repo::next_spool_code(&mut tx).await?,
    };

    let id = sqlx::query(
        "INSERT INTO spools
            (short_code, brand, material, variant, color_name, color_hex, weight_total_g,
             weight_remaining_g, diameter_mm, barcode, notes, location_id)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&short_code)
    .bind(clean(&body.brand))
    .bind(material.to_ascii_uppercase())
    .bind(clean(&body.variant).map(|v| crate::catalog::title_case(&v)))
    .bind(clean(&body.color_name))
    .bind(normalize_hex(body.color_hex.as_deref())?)
    .bind(body.weight_total_g)
    .bind(body.weight_remaining_g)
    .bind(body.diameter_mm.unwrap_or(1.75))
    .bind(clean(&body.barcode))
    .bind(clean(&body.notes))
    .bind(location.as_ref().map(|l| l.id))
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();

    if let Some(location) = &location {
        repo::record_move(&mut tx, id, None, Some(location.id), "web").await?;
    }

    tx.commit().await?;

    // A brand typed here should be offered next time, on any spool.
    crate::catalog::remember_brand(&state.pool, body.brand.as_deref()).await;

    let spool = repo::find_spool(&state.pool, &id.to_string()).await?;
    state.bus.publish(Event::SpoolCreated {
        spool_id: spool.id,
        short_code: spool.short_code.clone(),
    });

    Ok((spool, location))
}

async fn detail(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
) -> AppResult<Json<SpoolView>> {
    let spool = repo::find_spool(&state.pool, &id_or_code).await?;
    let location = match spool.location_id {
        Some(_) => repo::location_map(&state.pool).await?,
        None => Default::default(),
    };
    let location = spool.location_id.and_then(|id| location.get(&id).cloned());

    Ok(Json(SpoolView::new(spool, location.as_ref())))
}

async fn update(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
    Json(body): Json<SpoolUpdate>,
) -> AppResult<Json<SpoolView>> {
    let spool = repo::find_spool(&state.pool, &id_or_code).await?;

    let mut query: QueryBuilder<sqlx::Sqlite> =
        QueryBuilder::new("UPDATE spools SET updated_at = datetime('now')");

    if let Some(brand) = clean(&body.brand) {
        query.push(", brand = ").push_bind(brand);
    }
    if let Some(material) = non_empty(&body.material) {
        query
            .push(", material = ")
            .push_bind(material.to_ascii_uppercase());
    }
    if let Some(color_name) = clean(&body.color_name) {
        query.push(", color_name = ").push_bind(color_name);
    }
    if let Some(color_hex) = normalize_hex(body.color_hex.as_deref())? {
        query.push(", color_hex = ").push_bind(color_hex);
    }
    if let Some(weight) = body.weight_total_g {
        query.push(", weight_total_g = ").push_bind(weight);
    }
    if let Some(weight) = body.weight_remaining_g {
        query.push(", weight_remaining_g = ").push_bind(weight);
    }
    if let Some(diameter) = body.diameter_mm {
        query.push(", diameter_mm = ").push_bind(diameter);
    }
    if let Some(barcode) = clean(&body.barcode) {
        query.push(", barcode = ").push_bind(barcode);
    }
    if let Some(variant) = clean(&body.variant) {
        query
            .push(", variant = ")
            .push_bind(crate::catalog::title_case(&variant));
    }
    if let Some(notes) = clean(&body.notes) {
        query.push(", notes = ").push_bind(notes);
    }

    query.push(" WHERE id = ").push_bind(spool.id);
    query.build().execute(&state.pool).await?;

    let brand = clean(&body.brand);
    crate::catalog::remember_brand(&state.pool, brand.as_deref()).await;

    detail(State(state), Path(id_or_code)).await
}

/// Shared by the JSON endpoint and the HTML form handler.
pub async fn delete_spool_row(state: &AppState, spool: &Spool) -> AppResult<()> {
    sqlx::query("DELETE FROM spools WHERE id = ?")
        .bind(spool.id)
        .execute(&state.pool)
        .await?;

    // The photo is named after the row id, so drop it with the row rather than
    // leaving a JPEG nobody can reach.
    let photo = state.config.images_dir().join(format!("{}.jpg", spool.id));
    let _ = std::fs::remove_file(photo);

    Ok(())
}

async fn delete_spool(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
) -> AppResult<StatusCode> {
    let spool = repo::find_spool(&state.pool, &id_or_code).await?;
    delete_spool_row(&state, &spool).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn move_spool(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
    Json(body): Json<MoveSpool>,
) -> AppResult<Json<SpoolView>> {
    let spool = repo::find_spool(&state.pool, &id_or_code).await?;
    let target = repo::find_location(&state.pool, &body.to_location).await?;
    let source = body.source.as_deref().unwrap_or("web");

    let mut tx = state.pool.begin().await?;
    sqlx::query("UPDATE spools SET location_id = ?, updated_at = datetime('now') WHERE id = ?")
        .bind(target.id)
        .bind(spool.id)
        .execute(&mut *tx)
        .await?;
    repo::record_move(
        &mut tx,
        spool.id,
        spool.location_id,
        Some(target.id),
        source,
    )
    .await?;
    tx.commit().await?;

    state.bus.publish(Event::SpoolMoved {
        spool_id: spool.id,
        to_location_id: Some(target.id),
    });

    let moved = repo::find_spool(&state.pool, &spool.id.to_string()).await?;
    Ok(Json(SpoolView::new(moved, Some(&target))))
}

async fn retire_spool(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
) -> AppResult<Json<SpoolView>> {
    set_retirement(&state, &id_or_code, true).await
}

async fn restore_spool(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
) -> AppResult<Json<SpoolView>> {
    set_retirement(&state, &id_or_code, false).await
}

async fn set_retirement(
    state: &AppState,
    id_or_code: &str,
    retired: bool,
) -> AppResult<Json<SpoolView>> {
    let spool = repo::find_spool(&state.pool, id_or_code).await?;
    repo::set_spool_retired(&state.pool, spool.id, retired).await?;
    detail(State(state.clone()), Path(id_or_code.to_string())).await
}

async fn history(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
) -> AppResult<Json<serde_json::Value>> {
    let spool = repo::find_spool(&state.pool, &id_or_code).await?;
    let movements = repo::spool_history(&state.pool, spool.id, 10).await?;

    Ok(Json(json!({
        "spool": spool.short_code,
        "movements": movements,
    })))
}

async fn upload_photo(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
    multipart: Multipart,
) -> AppResult<Json<serde_json::Value>> {
    let spool = repo::find_spool(&state.pool, &id_or_code).await?;
    let upload = crate::routes::lookup::read_image_part(multipart).await?;

    let images_dir = state.config.images_dir();
    let max_px = state.config.image_max_px;
    let spool_id = spool.id;

    // Decoding and re-encoding are CPU-bound; keep them off the async runtime.
    let stored = tokio::task::spawn_blocking(move || {
        crate::images::store_spool_photo(&images_dir, spool_id, &upload.bytes, max_px)
    })
    .await
    .map_err(|error| AppError::Internal(error.into()))?
    .map_err(|error| AppError::bad_request(format!("could not process that image: {error}")))?;

    let image_url = format!("/images/{}", stored.filename);

    sqlx::query("UPDATE spools SET image_url = ?, updated_at = datetime('now') WHERE id = ?")
        .bind(&image_url)
        .bind(spool.id)
        .execute(&state.pool)
        .await?;

    Ok(Json(json!({
        "spool": spool.short_code,
        "image_url": image_url,
        "width": stored.width,
        "height": stored.height,
        "bytes": stored.bytes,
    })))
}

pub fn non_empty(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

/// Treat blank strings as NULL so the database stays tidy.
pub fn clean(value: &Option<String>) -> Option<String> {
    non_empty(value).map(str::to_string)
}

/// Normalise `#rgb` / `#rrggbb` to lowercase `#rrggbb`.
pub fn normalize_hex(value: Option<&str>) -> AppResult<Option<String>> {
    let Some(raw) = value.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };

    let hex = raw.trim_start_matches('#').to_ascii_lowercase();
    let expanded = match hex.len() {
        3 => hex.chars().flat_map(|c| [c, c]).collect::<String>(),
        6 => hex,
        _ => return Err(AppError::bad_request("color_hex must be 3 or 6 hex digits")),
    };

    if !expanded.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(AppError::bad_request("color_hex must be 3 or 6 hex digits"));
    }

    Ok(Some(format!("#{expanded}")))
}
