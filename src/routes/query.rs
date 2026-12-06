//! `/api/query` — the endpoint behind both the mic button and free-text search.

use axum::extract::State;
use axum::routing::post;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::error::AppResult;
use crate::events::Event;
use crate::models::{Location, SpoolView};
use crate::routes::AppState;
use crate::voice;

pub fn router() -> Router<AppState> {
    Router::new().route("/query", post(query))
}

#[derive(Debug, Deserialize)]
pub struct QueryRequest {
    pub text: String,
}

#[derive(Debug, Serialize)]
pub struct QueryResponse {
    pub intent: &'static str,
    pub answer: String,
    pub spools: Vec<SpoolView>,
    pub locations: Vec<Location>,
}

async fn query(
    State(state): State<AppState>,
    Json(body): Json<QueryRequest>,
) -> AppResult<Json<QueryResponse>> {
    let outcome = voice::answer(&state.pool, &body.text).await?;

    if let Some((spool_id, to_location_id)) = outcome.moved {
        state.bus.publish(Event::SpoolMoved {
            spool_id,
            to_location_id,
        });
    }

    let locations: Vec<Location> = outcome.locations;
    let views = outcome
        .spools
        .iter()
        .map(|spool| {
            let location = spool
                .location_id
                .and_then(|id| locations.iter().find(|candidate| candidate.id == id));
            SpoolView::new(spool.clone(), location)
        })
        .collect();

    Ok(Json(QueryResponse {
        intent: outcome.intent.label(),
        answer: outcome.answer,
        spools: views,
        locations,
    }))
}
