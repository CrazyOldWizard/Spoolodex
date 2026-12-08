use axum::{extract::State, http::StatusCode, routing::get, Json, Router};
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::sync::Arc;
use tower_http::compression::CompressionLayer;
use tower_http::trace::TraceLayer;

pub mod catalog;
pub mod locations;
pub mod lookup;
pub mod pages;
pub mod query;
pub mod scan;
pub mod spools;

use crate::config::Config;
use crate::events::Bus;

#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub bus: Bus,
    pub http: reqwest::Client,
    pub config: Arc<Config>,
    /// True when the server itself terminates TLS; used to build absolute URLs
    /// for QR codes and NFC tags.
    pub tls_enabled: bool,
}

impl AppState {
    pub fn new(pool: SqlitePool) -> Self {
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .user_agent(concat!("Spoolodex/", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_default();

        Self {
            pool,
            bus: Bus::new(),
            http,
            config: Arc::new(Config::default()),
            tls_enabled: false,
        }
    }

    pub fn with_tls(mut self, enabled: bool) -> Self {
        self.tls_enabled = enabled;
        self
    }

    pub fn with_config(mut self, config: Arc<Config>) -> Self {
        self.config = config;
        self
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .merge(pages::router())
        .nest("/api", api_router())
        .route("/healthz", get(healthz))
        .route("/version", get(version))
        .layer(CompressionLayer::new())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

fn api_router() -> Router<AppState> {
    Router::new()
        .merge(spools::router())
        .merge(locations::router())
        .merge(catalog::router())
        .merge(scan::router())
        .merge(lookup::router())
        .merge(query::router())
}

async fn version() -> Json<Value> {
    Json(json!({
        "name": env!("CARGO_PKG_NAME"),
        "version": crate::VERSION,
    }))
}

async fn healthz(State(state): State<AppState>) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    match sqlx::query_scalar::<_, i64>("SELECT 1")
        .fetch_one(&state.pool)
        .await
    {
        Ok(_) => Ok(Json(json!({ "status": "ok" }))),
        Err(error) => {
            tracing::error!(%error, "database health check failed");
            Err((
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "status": "degraded", "database": error.to_string() })),
            ))
        }
    }
}
