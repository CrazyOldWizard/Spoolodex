//! Server-rendered HTML pages and the static assets bundled into the binary.

use askama::Template;
use axum::extract::{Query, State};
use axum::http::header;
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::Deserialize;
use std::collections::HashMap;

use crate::error::AppResult;
use crate::models::{Location, NewLocation, NewSpool, Spool, LOCATION_KINDS};
use crate::repo;
use crate::routes::locations::insert_location;
use crate::routes::spools::insert_spool;
use crate::routes::AppState;

const COMMON_MATERIALS: [&str; 8] = ["PLA", "PETG", "ABS", "ASA", "TPU", "PLA+", "Nylon", "PC"];

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(index))
        .route("/scan", get(scan_page))
        .route("/spools", get(spools_page))
        .route("/spools/new", post(create_spool_form))
        .route("/locations", get(locations_page))
        .route("/locations/new", post(create_location_form))
        .route("/static/app.css", get(css))
        .route("/static/app.js", get(js))
}

#[derive(Template)]
#[template(path = "scan.html")]
struct ScanPage;

#[derive(Template)]
#[template(path = "spools.html")]
struct SpoolsPage {
    spools: Vec<SpoolCard>,
    materials: Vec<String>,
    locations: Vec<Location>,
    error: String,
}

#[derive(Template)]
#[template(path = "locations.html")]
struct LocationsPage {
    nodes: Vec<LocationNode>,
    kinds: Vec<&'static str>,
    error: String,
}

/// Flattened so the template never has to deal with `Option`.
pub struct SpoolCard {
    pub short_code: String,
    pub label: String,
    pub material: String,
    pub color_hex: String,
    pub location: String,
    pub weight: String,
}

pub struct LocationNode {
    pub short_code: String,
    pub name: String,
    pub kind: String,
    pub indent: String,
    pub spool_count: i64,
}

#[derive(Debug, Default, Deserialize)]
pub struct PageParams {
    #[serde(default)]
    error: Option<String>,
}

async fn index() -> Redirect {
    Redirect::to("/scan")
}

async fn scan_page() -> AppResult<Html<String>> {
    Ok(Html(ScanPage.render()?))
}

async fn spools_page(
    State(state): State<AppState>,
    Query(params): Query<PageParams>,
) -> AppResult<Html<String>> {
    let spools = sqlx::query_as::<_, Spool>("SELECT * FROM spools ORDER BY short_code")
        .fetch_all(&state.pool)
        .await?;
    let locations = repo::location_map(&state.pool).await?;

    let mut materials: Vec<String> = COMMON_MATERIALS.iter().map(|m| m.to_string()).collect();
    for spool in &spools {
        if !materials.iter().any(|m| m == &spool.material) {
            materials.push(spool.material.clone());
        }
    }

    let cards = spools
        .iter()
        .map(|spool| {
            let location = spool.location_id.and_then(|id| locations.get(&id));
            SpoolCard {
                short_code: spool.short_code.clone(),
                label: label_without_code(spool),
                material: spool.material.clone(),
                color_hex: spool
                    .color_hex
                    .clone()
                    .unwrap_or_else(|| "#3a3f4b".to_string()),
                location: match location {
                    Some(location) => {
                        format!("{} ({})", location.name, location.short_code)
                    }
                    None => String::new(),
                },
                weight: match (spool.weight_remaining_g, spool.weight_total_g) {
                    (Some(remaining), Some(total)) => format!("{remaining} / {total} g"),
                    (Some(remaining), None) => format!("{remaining} g"),
                    (None, Some(total)) => format!("{total} g"),
                    (None, None) => "—".to_string(),
                },
            }
        })
        .collect();

    let mut sorted_locations: Vec<Location> = locations.into_values().collect();
    sorted_locations.sort_by(|a, b| a.short_code.cmp(&b.short_code));

    Ok(Html(
        SpoolsPage {
            spools: cards,
            materials,
            locations: sorted_locations,
            error: params.error.unwrap_or_default(),
        }
        .render()?,
    ))
}

async fn locations_page(
    State(state): State<AppState>,
    Query(params): Query<PageParams>,
) -> AppResult<Html<String>> {
    let locations = sqlx::query_as::<_, Location>("SELECT * FROM locations ORDER BY short_code")
        .fetch_all(&state.pool)
        .await?;

    let counts: HashMap<i64, i64> = sqlx::query_as::<_, (i64, i64)>(
        "SELECT location_id, count(*) FROM spools WHERE location_id IS NOT NULL GROUP BY location_id",
    )
    .fetch_all(&state.pool)
    .await?
    .into_iter()
    .collect();

    Ok(Html(
        LocationsPage {
            nodes: build_tree(locations, &counts),
            kinds: LOCATION_KINDS.to_vec(),
            error: params.error.unwrap_or_default(),
        }
        .render()?,
    ))
}

/// Depth-first ordering with an indent string per node, so the template stays
/// a flat `{% for %}` loop.
fn build_tree(locations: Vec<Location>, counts: &HashMap<i64, i64>) -> Vec<LocationNode> {
    let mut children: HashMap<Option<i64>, Vec<Location>> = HashMap::new();
    for location in locations {
        children
            .entry(location.parent_id)
            .or_default()
            .push(location);
    }
    for siblings in children.values_mut() {
        siblings.sort_by(|a, b| a.short_code.cmp(&b.short_code));
    }

    let mut nodes = Vec::new();
    // `visited` guards against a malformed tree causing infinite recursion.
    let mut visited = std::collections::HashSet::new();
    walk(&children, None, 0, &mut nodes, &mut visited, counts);
    nodes
}

fn walk(
    children: &HashMap<Option<i64>, Vec<Location>>,
    parent: Option<i64>,
    depth: usize,
    out: &mut Vec<LocationNode>,
    visited: &mut std::collections::HashSet<i64>,
    counts: &HashMap<i64, i64>,
) {
    let Some(level) = children.get(&parent) else {
        return;
    };

    for location in level {
        if !visited.insert(location.id) {
            continue;
        }
        out.push(LocationNode {
            short_code: location.short_code.clone(),
            name: location.name.clone(),
            kind: location.kind.clone(),
            indent: "\u{00a0}\u{00a0}".repeat(depth),
            spool_count: counts.get(&location.id).copied().unwrap_or(0),
        });
        walk(children, Some(location.id), depth + 1, out, visited, counts);
    }
}

/// "Prusament Galaxy Black" — the spool label minus the trailing short code.
fn label_without_code(spool: &Spool) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if let Some(brand) = spool.brand.as_deref().filter(|s| !s.is_empty()) {
        parts.push(brand);
    }
    if let Some(color) = spool.color_name.as_deref().filter(|s| !s.is_empty()) {
        parts.push(color);
    }
    parts.push(&spool.material);
    parts.join(" ")
}

// ---------- form handlers ----------

#[derive(Debug, Deserialize)]
pub struct SpoolForm {
    material: String,
    #[serde(default)]
    brand: Option<String>,
    #[serde(default)]
    color_name: Option<String>,
    #[serde(default)]
    color_hex: Option<String>,
    #[serde(default)]
    weight_total_g: Option<String>,
    #[serde(default)]
    location: Option<String>,
    #[serde(default)]
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LocationForm {
    name: String,
    kind: String,
    #[serde(default)]
    short_code: Option<String>,
    #[serde(default)]
    parent: Option<String>,
}

fn form_error(target: &str, error: &crate::error::AppError) -> Redirect {
    let message = match error {
        crate::error::AppError::NotFound(m)
        | crate::error::AppError::BadRequest(m)
        | crate::error::AppError::Conflict(m) => m.clone(),
        crate::error::AppError::Internal(_) => "internal server error".to_string(),
    };
    Redirect::to(&format!("{target}?error={}", urlencode(&message)))
}

fn urlencode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn parse_grams(value: &Option<String>) -> Option<i64> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse().ok())
}

async fn create_spool_form(State(state): State<AppState>, Form(form): Form<SpoolForm>) -> Redirect {
    let body = NewSpool {
        material: form.material,
        short_code: None,
        brand: form.brand,
        color_name: form.color_name,
        color_hex: form.color_hex,
        weight_total_g: parse_grams(&form.weight_total_g),
        weight_remaining_g: parse_grams(&form.weight_total_g),
        diameter_mm: None,
        barcode: None,
        notes: form.notes,
        location: form.location,
    };

    match insert_spool(&state, body).await {
        Ok(_) => Redirect::to("/spools"),
        Err(error) => form_error("/spools", &error),
    }
}

async fn create_location_form(
    State(state): State<AppState>,
    Form(form): Form<LocationForm>,
) -> Redirect {
    let body = NewLocation {
        name: form.name,
        kind: form.kind,
        short_code: form.short_code,
        parent: form.parent,
        nfc_uid: None,
    };

    match insert_location(&state, body).await {
        Ok(_) => Redirect::to("/locations"),
        Err(error) => form_error("/locations", &error),
    }
}

// ---------- bundled assets ----------

fn asset(content_type: &'static str, body: &'static str) -> Response {
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        body,
    )
        .into_response()
}

async fn css() -> Response {
    asset(
        "text/css; charset=utf-8",
        include_str!("../../static/app.css"),
    )
}

async fn js() -> Response {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("../../static/app.js"),
    )
}
