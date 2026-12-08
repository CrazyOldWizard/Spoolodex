//! Catalogue search, brand management, and manual refresh.

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::catalog;
use crate::error::AppResult;
use crate::routes::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/catalog/search", get(search))
        .route("/catalog/brands", get(brands))
        .route("/catalog/materials", get(materials))
        .route("/catalog/variants", get(variants))
        .route("/catalog/status", get(status))
        .route("/catalog/refresh", post(refresh))
        .route("/brands", post(create_brand))
}

#[derive(Debug, Default, Deserialize)]
pub struct SearchParams {
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct NewBrand {
    #[serde(default)]
    name: String,
}

async fn search(
    State(state): State<AppState>,
    Query(params): Query<SearchParams>,
) -> AppResult<Json<Value>> {
    let query = params.q.unwrap_or_default();
    let limit = params.limit.unwrap_or(20);
    let results = catalog::search(&state.pool, &query, limit).await?;

    Ok(Json(json!({
        "query": query.trim(),
        "count": results.len(),
        "results": results,
    })))
}

async fn brands(State(state): State<AppState>) -> AppResult<Json<Value>> {
    Ok(Json(
        json!({ "brands": catalog::brands(&state.pool).await? }),
    ))
}

async fn materials(State(state): State<AppState>) -> AppResult<Json<Value>> {
    Ok(Json(
        json!({ "materials": catalog::materials(&state.pool).await? }),
    ))
}

async fn variants(State(state): State<AppState>) -> AppResult<Json<Value>> {
    Ok(Json(
        json!({ "variants": catalog::variants(&state.pool).await? }),
    ))
}

async fn status(State(state): State<AppState>) -> AppResult<Json<Value>> {
    Ok(Json(
        json!({ "sources": catalog::sync_state(&state.pool).await? }),
    ))
}

async fn refresh(State(state): State<AppState>) -> AppResult<Json<Value>> {
    if !state.config.catalog_sync {
        return Ok(Json(json!({
            "enabled": false,
            "message": "catalogue sync is switched off (CATALOG_SYNC=off)",
        })));
    }

    let reports = catalog::refresh_all(&state.pool, &state.http).await;
    Ok(Json(json!({ "enabled": true, "reports": reports })))
}

async fn create_brand(
    State(state): State<AppState>,
    Json(body): Json<NewBrand>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let created = catalog::add_brand(&state.pool, &body.name).await?;

    Ok((
        if created {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        Json(json!({
            "created": created,
            "brands": catalog::brands(&state.pool).await?,
        })),
    ))
}
