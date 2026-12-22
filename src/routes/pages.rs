//! Server-rendered HTML pages and the static assets bundled into the binary.

use askama::Template;
use axum::extract::{Path, Query, RawQuery, State};
use axum::http::{header, HeaderMap};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::Deserialize;
use std::collections::HashMap;

use crate::error::{AppError, AppResult};
use crate::events::Event;
use crate::models::{spool_title, Location, NewLocation, NewSpool, Spool, LOCATION_KINDS};
use crate::repo;
use crate::routes::locations::{
    apply_location_edit, insert_location, LocationEditForm, RetireContents,
};
use crate::routes::spools::{clean, insert_spool, normalize_hex};
use crate::routes::AppState;

const COMMON_MATERIALS: [&str; 8] = ["PLA", "PETG", "ABS", "ASA", "TPU", "PLA+", "Nylon", "PC"];

/// Swatches offered before the user digs out a real colour picker.
#[derive(Clone, Copy)]
pub struct ColorChoice {
    pub name: &'static str,
    pub hex: &'static str,
}

const COMMON_COLORS: [ColorChoice; 12] = [
    ColorChoice {
        name: "Black",
        hex: "#1a1a1a",
    },
    ColorChoice {
        name: "White",
        hex: "#f5f5f5",
    },
    ColorChoice {
        name: "Grey",
        hex: "#8b8f96",
    },
    ColorChoice {
        name: "Silver",
        hex: "#c0c4c9",
    },
    ColorChoice {
        name: "Red",
        hex: "#c62828",
    },
    ColorChoice {
        name: "Orange",
        hex: "#ef6c00",
    },
    ColorChoice {
        name: "Yellow",
        hex: "#f9c22e",
    },
    ColorChoice {
        name: "Green",
        hex: "#2e7d32",
    },
    ColorChoice {
        name: "Blue",
        hex: "#1565c0",
    },
    ColorChoice {
        name: "Purple",
        hex: "#6a1b9a",
    },
    ColorChoice {
        name: "Pink",
        hex: "#ec407a",
    },
    ColorChoice {
        name: "Clear",
        hex: "#dfe8ef",
    },
];

/// Suggestions for the sub-type field. The catalogues rarely populate a
/// finish, so offer the common ones alongside whatever they do contain.
const COMMON_VARIANTS: [&str; 8] = [
    "Matte",
    "Silk",
    "Satin",
    "Glossy",
    "Translucent",
    "Marble",
    "Sparkle",
    "Wood",
];

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(index))
        .route("/scan", get(scan_page))
        .route("/scan/{code}", get(scan_page_with_code))
        .route("/spools", get(spools_page))
        .route("/spools/new", post(create_spool_form))
        .route("/spools/{id_or_code}", get(spool_detail))
        .route("/spools/{id_or_code}/edit", post(edit_spool_form))
        .route("/spools/{id_or_code}/retire", post(retire_spool_form))
        .route("/spools/{id_or_code}/restore", post(restore_spool_form))
        .route("/spools/{id_or_code}/delete", post(delete_spool_form))
        .route("/spools/{id_or_code}/photo", post(upload_photo_form))
        .route("/static/add.js", get(add_js))
        .route("/static/search.js", get(search_js))
        .route("/static/scan-capture.js", get(scan_capture_js))
        .route("/static/labels.js", get(labels_js))
        .route("/static/swatches.js", get(swatches_js))
        .route("/static/voice.js", get(voice_js))
        .route("/locations", get(locations_page))
        .route("/locations/new", post(create_location_form))
        .route("/locations/{id_or_code}", get(location_detail))
        .route("/locations/{id_or_code}/edit", post(edit_location_form))
        .route("/locations/{id_or_code}/retire", post(retire_location_form))
        .route(
            "/locations/{id_or_code}/restore",
            post(restore_location_form),
        )
        .route("/locations/{id_or_code}/delete", post(delete_location_form))
        .route("/qr/{code}", get(qr))
        .route("/barcode/{code}", get(barcode))
        .route("/labels", get(labels))
        .route("/static/label-spool.png", get(label_spool_png))
        .route("/static/label-bin.png", get(label_bin_png))
        .route("/static/label-printer.png", get(label_printer_png))
        .route("/images/{file}", get(stored_image))
        .route("/static/app.css", get(css))
        .route("/static/scan.js", get(scan_js))
        .route("/static/nfc.js", get(nfc_js))
        .route("/static/vendor/zxing-browser.min.js", get(zxing))
}

#[derive(Template)]
#[template(path = "scan.html")]
struct ScanPage {
    prefill: String,
}

#[derive(Template)]
#[template(path = "spools.html")]
struct SpoolsPage {
    spools: Vec<SpoolCard>,
    materials: Vec<String>,
    brands: Vec<String>,
    variants: Vec<String>,
    colors: Vec<ColorChoice>,
    locations: Vec<Location>,
    error: String,
    query: String,
    code: String,
    vision_enabled: bool,
    barcode_enabled: bool,
    catalog_enabled: bool,
    show_retired: bool,
    live_total: i64,
    retired_total: i64,
}

#[derive(Template)]
#[template(path = "locations.html")]
struct LocationsPage {
    nodes: Vec<LocationNode>,
    kinds: Vec<LocationKindOption>,
    error: String,
    code: String,
    show_retired: bool,
    live_total: i64,
    retired_total: i64,
}

/// A kind plus whether it should be preselected. Doing the comparison here keeps
/// the template free of type juggling.
struct LocationKindOption {
    name: &'static str,
    selected: bool,
}

#[derive(Template)]
#[template(path = "spool_detail.html")]
struct SpoolDetailPage {
    short_code: String,
    label: String,
    material: String,
    color_hex: String,
    brand: String,
    color_name: String,
    variant: String,
    weight: String,
    diameter: String,
    barcode: String,
    notes: String,
    location: String,
    location_href: String,
    created_at: String,
    updated_at: String,
    history: Vec<MovementRow>,
    scan_path: String,
    image_url: String,
    error: String,
    weight_total_g: String,
    weight_remaining_g: String,
    diameter_mm: String,
    location_options: Vec<LocationOption>,
    colors: Vec<ColorChoice>,
    vision_enabled: bool,
    barcode_enabled: bool,
    catalog_enabled: bool,
    /// Empty unless the spool is retired.
    retired_at: String,
}

/// A location plus whether it is the spool's current one.
struct LocationOption {
    code: String,
    label: String,
    selected: bool,
}

#[derive(Template)]
#[template(path = "location_detail.html")]
struct LocationDetailPage {
    short_code: String,
    name: String,
    kind: String,
    parent: String,
    nfc_uid: String,
    spools: Vec<SpoolCard>,
    scan_path: String,
    error: String,
    kinds: Vec<LocationKindOption>,
    parent_options: Vec<LocationOption>,
    /// Empty unless the location is retired.
    retired_at: String,
    /// Renders the "what about its spools?" prompt.
    choose_contents: bool,
}

/// Flattened so templates never have to deal with `Option`.
pub struct SpoolCard {
    pub short_code: String,
    pub label: String,
    pub material: String,
    pub color_hex: String,
    pub location: String,
    pub weight: String,
    pub retired: bool,
}

pub struct LocationNode {
    pub short_code: String,
    pub name: String,
    pub kind: String,
    pub indent: String,
    pub spool_count: i64,
    /// Up to six most-used colour hexes held directly in this location.
    pub colors: Vec<String>,
    /// Distinct colours beyond the six shown.
    pub extra_colors: i64,
    pub retired: bool,
}

pub struct MovementRow {
    pub occurred_at: String,
    pub source: String,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Default, Deserialize)]
pub struct PageParams {
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    q: Option<String>,
    /// Prefills the sticker-code field, so an unknown scan can offer to create
    /// a spool with the code that was scanned.
    #[serde(default)]
    code: Option<String>,
    /// Preselects the kind when creating a location from a scan.
    #[serde(default)]
    kind: Option<String>,
    /// `?retired=1` lists retired records instead of live ones.
    #[serde(default)]
    retired: Option<String>,
    /// `?choose=contents` asks what to do with a bin's spools before retiring it.
    #[serde(default)]
    choose: Option<String>,
}

/// One place decides what counts as "show me the retired ones", because the
/// pages, the JSON lists and the scan flow all ask the same question.
pub fn wants_retired(value: Option<&str>) -> bool {
    matches!(value, Some("1" | "true"))
}

async fn index() -> Redirect {
    Redirect::to("/scan")
}

async fn scan_page() -> AppResult<Html<String>> {
    render_scan(String::new())
}

/// `/scan/{code}` — the target of an NFC tag or QR label. The page hands the
/// code to the same state machine a scanner would use.
async fn scan_page_with_code(Path(code): Path<String>) -> AppResult<Html<String>> {
    let code = code.trim().to_string();
    if code.is_empty() || code.len() > 64 {
        return Err(AppError::bad_request("that scan code is not usable"));
    }
    render_scan(code)
}

fn render_scan(prefill: String) -> AppResult<Html<String>> {
    Ok(Html(ScanPage { prefill }.render()?))
}

async fn spools_page(
    State(state): State<AppState>,
    Query(params): Query<PageParams>,
) -> AppResult<Html<String>> {
    let search = params.q.as_deref().map(str::trim).filter(|q| !q.is_empty());
    let show_retired = wants_retired(params.retired.as_deref());
    let retired_filter = if show_retired {
        "retired_at IS NOT NULL"
    } else {
        "retired_at IS NULL"
    };

    let spools = match search {
        Some(query) => {
            let ids = repo::search_spool_ids(&state.pool, query).await?;
            if ids.is_empty() {
                Vec::new()
            } else {
                let mut builder: sqlx::QueryBuilder<sqlx::Sqlite> =
                    sqlx::QueryBuilder::new("SELECT * FROM spools WHERE id IN (");
                let mut separated = builder.separated(", ");
                for id in &ids {
                    separated.push_bind(*id);
                }
                builder.push(") AND ");
                builder.push(retired_filter);
                builder
                    .build_query_as::<Spool>()
                    .fetch_all(&state.pool)
                    .await?
            }
        }
        None => {
            let sql = format!("SELECT * FROM spools WHERE {retired_filter} ORDER BY short_code");
            sqlx::query_as::<_, Spool>(&sql)
                .fetch_all(&state.pool)
                .await?
        }
    };

    let live_total: i64 =
        sqlx::query_scalar("SELECT count(*) FROM spools WHERE retired_at IS NULL")
            .fetch_one(&state.pool)
            .await?;
    let retired_total: i64 =
        sqlx::query_scalar("SELECT count(*) FROM spools WHERE retired_at IS NOT NULL")
            .fetch_one(&state.pool)
            .await?;

    let locations = repo::location_map(&state.pool).await?;

    let mut materials: Vec<String> = COMMON_MATERIALS.iter().map(|m| m.to_string()).collect();
    for material in crate::catalog::materials(&state.pool).await? {
        if !materials.iter().any(|m| m.eq_ignore_ascii_case(&material)) {
            materials.push(material);
        }
    }
    for spool in &spools {
        if !materials
            .iter()
            .any(|m| m.eq_ignore_ascii_case(&spool.material))
        {
            materials.push(spool.material.clone());
        }
    }

    let brands = crate::catalog::brands(&state.pool).await?;

    let mut variants: Vec<String> = COMMON_VARIANTS.iter().map(|v| v.to_string()).collect();
    for variant in crate::catalog::variants(&state.pool).await? {
        if !variants.iter().any(|v| v.eq_ignore_ascii_case(&variant)) {
            variants.push(variant);
        }
    }

    let cards = spools
        .iter()
        .map(|spool| spool_card(spool, &locations))
        .collect();

    let mut sorted_locations: Vec<Location> = locations.into_values().collect();
    sorted_locations.sort_by(|a, b| a.short_code.cmp(&b.short_code));

    Ok(Html(
        SpoolsPage {
            spools: cards,
            materials,
            brands,
            variants,
            colors: COMMON_COLORS.to_vec(),
            locations: sorted_locations,
            error: params.error.unwrap_or_default(),
            query: search.unwrap_or_default().to_string(),
            code: params.code.unwrap_or_default().trim().to_string(),
            vision_enabled: state.config.vision_enabled(),
            barcode_enabled: state.config.barcode_lookup,
            catalog_enabled: state.config.catalog_sync,
            show_retired,
            live_total,
            retired_total,
        }
        .render()?,
    ))
}

fn spool_card(spool: &Spool, locations: &HashMap<i64, Location>) -> SpoolCard {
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
            Some(location) => format!("{} ({})", location.name, location.short_code),
            None => String::new(),
        },
        weight: weight_text(spool),
        retired: spool.retired_at.is_some(),
    }
}

fn weight_text(spool: &Spool) -> String {
    match (spool.weight_remaining_g, spool.weight_total_g) {
        (Some(remaining), Some(total)) => format!("{remaining} / {total} g"),
        (Some(remaining), None) => format!("{remaining} g"),
        (None, Some(total)) => format!("{total} g"),
        (None, None) => "—".to_string(),
    }
}

async fn locations_page(
    State(state): State<AppState>,
    Query(params): Query<PageParams>,
) -> AppResult<Html<String>> {
    let show_retired = wants_retired(params.retired.as_deref());
    let sql = if show_retired {
        "SELECT * FROM locations WHERE retired_at IS NOT NULL ORDER BY short_code"
    } else {
        "SELECT * FROM locations WHERE retired_at IS NULL ORDER BY short_code"
    };
    let locations = sqlx::query_as::<_, Location>(sql)
        .fetch_all(&state.pool)
        .await?;

    let counts = count_spools_per_location(&state).await?;
    let colors = colors_per_location(&state).await?;

    let live_total: i64 =
        sqlx::query_scalar("SELECT count(*) FROM locations WHERE retired_at IS NULL")
            .fetch_one(&state.pool)
            .await?;
    let retired_total: i64 =
        sqlx::query_scalar("SELECT count(*) FROM locations WHERE retired_at IS NOT NULL")
            .fetch_one(&state.pool)
            .await?;

    let preset_kind = params
        .kind
        .map(|k| k.trim().to_ascii_lowercase())
        .filter(|k| LOCATION_KINDS.contains(&k.as_str()))
        .unwrap_or_else(|| "bin".to_string());

    Ok(Html(
        LocationsPage {
            nodes: build_tree(locations, &counts, &colors),
            kinds: LOCATION_KINDS
                .iter()
                .map(|name| LocationKindOption {
                    name,
                    selected: *name == preset_kind,
                })
                .collect(),
            error: params.error.unwrap_or_default(),
            code: params.code.unwrap_or_default().trim().to_string(),
            show_retired,
            live_total,
            retired_total,
        }
        .render()?,
    ))
}

async fn count_spools_per_location(state: &AppState) -> AppResult<HashMap<i64, i64>> {
    Ok(sqlx::query_as::<_, (i64, i64)>(
        "SELECT location_id, count(*) FROM spools
         WHERE location_id IS NOT NULL AND retired_at IS NULL
         GROUP BY location_id",
    )
    .fetch_all(&state.pool)
    .await?
    .into_iter()
    .collect())
}

/// How many swatches a location row shows before the remainder becomes `+N`.
const SWATCH_LIMIT: usize = 6;

#[derive(Debug, Default)]
struct ColorSummary {
    shown: Vec<String>,
    extra: i64,
}

/// The most-used colours held directly in each location, capped for the row.
async fn colors_per_location(state: &AppState) -> AppResult<HashMap<i64, ColorSummary>> {
    let rows: Vec<(i64, String, i64)> = sqlx::query_as(
        "SELECT location_id, color_hex, count(*) AS n FROM spools
         WHERE location_id IS NOT NULL AND retired_at IS NULL
           AND color_hex IS NOT NULL AND TRIM(color_hex) <> ''
         GROUP BY location_id, color_hex
         ORDER BY location_id, n DESC, color_hex",
    )
    .fetch_all(&state.pool)
    .await?;

    let mut summaries: HashMap<i64, ColorSummary> = HashMap::new();
    let mut seen: HashMap<i64, std::collections::HashSet<String>> = HashMap::new();

    for (location_id, hex, _) in rows {
        let hex = hex.trim().to_ascii_lowercase();
        if !seen.entry(location_id).or_default().insert(hex.clone()) {
            continue;
        }
        let summary = summaries.entry(location_id).or_default();
        if summary.shown.len() < SWATCH_LIMIT {
            summary.shown.push(hex);
        } else {
            summary.extra += 1;
        }
    }

    Ok(summaries)
}

async fn spool_detail(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
    Query(params): Query<PageParams>,
) -> AppResult<Html<String>> {
    let spool = repo::find_spool(&state.pool, &id_or_code).await?;
    let locations = repo::location_map(&state.pool).await?;
    let location = spool.location_id.and_then(|id| locations.get(&id));
    let movements = repo::spool_history(&state.pool, spool.id, 10).await?;

    let history = movements
        .iter()
        .map(|movement| MovementRow {
            occurred_at: movement.occurred_at.clone(),
            source: movement.source.clone(),
            from: describe_location(movement.from_location_id, &locations),
            to: describe_location(movement.to_location_id, &locations),
        })
        .collect();

    // A retired location cannot be moved into, but the one the spool is already
    // in stays on the list so saving the form does not silently unassign it.
    let mut location_options: Vec<LocationOption> = locations
        .values()
        .filter(|candidate| {
            candidate.retired_at.is_none() || spool.location_id == Some(candidate.id)
        })
        .map(|candidate| LocationOption {
            code: candidate.short_code.clone(),
            label: match candidate.retired_at {
                Some(_) => format!("{} — {} (retired)", candidate.short_code, candidate.name),
                None => format!("{} — {}", candidate.short_code, candidate.name),
            },
            selected: spool.location_id == Some(candidate.id),
        })
        .collect();
    location_options.sort_by(|a, b| a.code.cmp(&b.code));

    Ok(Html(
        SpoolDetailPage {
            short_code: spool.short_code.clone(),
            label: label_without_code(&spool),
            material: spool.material.clone(),
            color_hex: spool
                .color_hex
                .clone()
                .unwrap_or_else(|| "#3a3f4b".to_string()),
            brand: spool.brand.clone().unwrap_or_default(),
            color_name: spool.color_name.clone().unwrap_or_default(),
            variant: spool.variant.clone().unwrap_or_default(),
            weight: weight_text(&spool),
            diameter: spool
                .diameter_mm
                .map(|d| format!("{d} mm"))
                .unwrap_or_default(),
            barcode: spool.barcode.clone().unwrap_or_default(),
            notes: spool.notes.clone().unwrap_or_default(),
            location: match location {
                Some(location) => format!("{} ({})", location.name, location.short_code),
                None => String::new(),
            },
            location_href: location
                .map(|l| format!("/locations/{}", l.short_code))
                .unwrap_or_default(),
            created_at: spool.created_at.clone(),
            updated_at: spool.updated_at.clone(),
            history,
            scan_path: format!("/scan/{}", spool.short_code),
            image_url: spool.image_url.clone().unwrap_or_default(),
            error: params.error.unwrap_or_default(),
            weight_total_g: spool
                .weight_total_g
                .map(|v| v.to_string())
                .unwrap_or_default(),
            weight_remaining_g: spool
                .weight_remaining_g
                .map(|v| v.to_string())
                .unwrap_or_default(),
            diameter_mm: spool.diameter_mm.map(|v| v.to_string()).unwrap_or_default(),
            location_options,
            colors: COMMON_COLORS.to_vec(),
            vision_enabled: state.config.vision_enabled(),
            barcode_enabled: state.config.barcode_lookup,
            catalog_enabled: state.config.catalog_sync,
            retired_at: spool.retired_at.clone().unwrap_or_default(),
        }
        .render()?,
    ))
}

fn describe_location(id: Option<i64>, locations: &HashMap<i64, Location>) -> String {
    match id.and_then(|id| locations.get(&id)) {
        Some(location) => format!("{} ({})", location.name, location.short_code),
        None => "unassigned".to_string(),
    }
}

async fn location_detail(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
    Query(params): Query<PageParams>,
) -> AppResult<Html<String>> {
    let location = repo::find_location(&state.pool, &id_or_code).await?;
    let locations = repo::location_map(&state.pool).await?;
    let contents = sqlx::query_as::<_, Spool>(
        "SELECT * FROM spools WHERE location_id = ? AND retired_at IS NULL ORDER BY short_code",
    )
    .bind(location.id)
    .fetch_all(&state.pool)
    .await?;

    let parent_location = location.parent_id.and_then(|id| locations.get(&id));
    let parent = parent_location
        .map(|parent| format!("{} ({})", parent.name, parent.short_code))
        .unwrap_or_default();

    // Offering these as parents would build a cycle, so they are left out.
    let blocked = self_and_descendants(&locations, location.id);
    let mut parent_options: Vec<LocationOption> = locations
        .values()
        .filter(|candidate| {
            !blocked.contains(&candidate.id)
                && (candidate.retired_at.is_none() || Some(candidate.id) == location.parent_id)
        })
        .map(|candidate| LocationOption {
            code: candidate.short_code.clone(),
            label: format!("{} — {}", candidate.short_code, candidate.name),
            selected: Some(candidate.id) == location.parent_id,
        })
        .collect();
    parent_options.sort_by(|a, b| a.code.cmp(&b.code));

    Ok(Html(
        LocationDetailPage {
            short_code: location.short_code.clone(),
            name: location.name.clone(),
            kind: location.kind.clone(),
            parent,
            nfc_uid: location.nfc_uid.clone().unwrap_or_default(),
            spools: contents
                .iter()
                .map(|spool| spool_card(spool, &locations))
                .collect(),
            scan_path: format!("/scan/{}", location.short_code),
            error: params.error.unwrap_or_default(),
            kinds: LOCATION_KINDS
                .iter()
                .map(|name| LocationKindOption {
                    name,
                    selected: *name == location.kind,
                })
                .collect(),
            parent_options,
            retired_at: location.retired_at.clone().unwrap_or_default(),
            choose_contents: matches!(params.choose.as_deref(), Some("contents")),
        }
        .render()?,
    ))
}

/// The location and everything beneath it, which is exactly the set that cannot
/// be its own parent.
fn self_and_descendants(
    locations: &HashMap<i64, Location>,
    root: i64,
) -> std::collections::HashSet<i64> {
    let mut children: HashMap<i64, Vec<i64>> = HashMap::new();
    for location in locations.values() {
        if let Some(parent) = location.parent_id {
            children.entry(parent).or_default().push(location.id);
        }
    }

    let mut found = std::collections::HashSet::from([root]);
    let mut pending = vec![root];
    while let Some(id) = pending.pop() {
        for child in children.get(&id).into_iter().flatten() {
            if found.insert(*child) {
                pending.push(*child);
            }
        }
    }
    found
}

/// A 30-up address-label sheet: 3 across, 10 down, Letter paper.
///
/// The geometry is the standard Avery 5160 measurement (and its clones such as
/// the LLIKED 900): 2.625" x 1" labels, 0.125" horizontal gutter, butt-cut
/// vertically. Printing to scale on that stock lines up with the die cuts.
const LABEL_COLUMNS: usize = 3;
const LABEL_ROWS: usize = 10;
const LABEL_WIDTH_PT: f64 = 189.0; // 2.625in
const LABEL_HEIGHT_PT: f64 = 72.0; // 1in
const LABEL_GAP_X_PT: f64 = 9.0; // 0.125in
const LABEL_MARGIN_X_PT: f64 = 13.5; // 0.1875in
const LABEL_MARGIN_Y_PT: f64 = 36.0; // 0.5in
const LABELS_PER_SHEET: usize = LABEL_COLUMNS * LABEL_ROWS;
const MAX_LABELS: usize = 300;

/// Large cut-out cards print on ordinary paper instead of die-cut sticker stock:
/// two columns by three rows of 3in squares, with a quarter-inch gutter.
const CARD_COLUMNS: usize = 2;
const CARD_ROWS: usize = 3;
const CARD_WIDTH_PT: f64 = 216.0; // 3in
const CARD_HEIGHT_PT: f64 = 216.0; // 3in
const CARD_GAP_PT: f64 = 18.0; // 0.25in
const CARDS_PER_SHEET: usize = CARD_COLUMNS * CARD_ROWS;
const LETTER_WIDTH_PT: f64 = 612.0; // 8.5in
const LETTER_HEIGHT_PT: f64 = 792.0; // 11in
const A4_WIDTH_PT: f64 = 595.276; // 210mm
const A4_HEIGHT_PT: f64 = 841.89; // 297mm

#[derive(Debug, Deserialize)]
pub struct LabelParams {
    /// `spool`, a location kind (`bin`, `shelf`, …), or `all`.
    #[serde(default)]
    kind: Option<String>,
    /// Codes to print, comma separated and in sheet order. The picker instead
    /// repeats one `code` parameter per ticked box.
    #[serde(default)]
    codes: Option<String>,
    /// Print a blank range starting at this number instead of existing records.
    #[serde(default)]
    start: Option<u32>,
    #[serde(default)]
    count: Option<usize>,
    /// `pick=1` shows the picker with `codes` already ticked, rather than
    /// printing them — what "Change selection" comes back to.
    #[serde(default)]
    pick: Option<String>,
    /// Labels already used off the sheet, left blank at the front of the next run.
    #[serde(default)]
    skip: Option<usize>,
    /// `barcode` (the default) or `qr`.
    #[serde(default)]
    format: Option<String>,
    /// `sheet` for the 30-up sticker stock, `cards` for large cut-out cards.
    #[serde(default)]
    layout: Option<String>,
    /// Paper size for large cards: `letter` (the default) or `a4`.
    #[serde(default)]
    paper: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LabelFormat {
    Barcode,
    Qr,
}

impl LabelFormat {
    fn parse(raw: Option<&str>) -> Option<Self> {
        match raw?.trim().to_ascii_lowercase().as_str() {
            "barcode" | "bar" | "code128" => Some(Self::Barcode),
            "qr" | "qrcode" | "qr-code" => Some(Self::Qr),
            _ => None,
        }
    }

    fn default_for(layout: LabelLayout) -> Self {
        match layout {
            LabelLayout::Sheet => Self::Barcode,
            LabelLayout::Cards => Self::Qr,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Barcode => "barcode",
            Self::Qr => "qr",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LabelLayout {
    Sheet,
    Cards,
}

impl LabelLayout {
    fn parse(raw: Option<&str>) -> Option<Self> {
        match raw?.trim().to_ascii_lowercase().as_str() {
            "sheet" | "sheets" | "stickers" | "labels" => Some(Self::Sheet),
            "cards" | "card" | "plain" => Some(Self::Cards),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Sheet => "sheet",
            Self::Cards => "cards",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PaperSize {
    Letter,
    A4,
}

impl PaperSize {
    fn parse(raw: Option<&str>) -> Option<Self> {
        match raw?.trim().to_ascii_lowercase().as_str() {
            "letter" => Some(Self::Letter),
            "a4" => Some(Self::A4),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Letter => "letter",
            Self::A4 => "a4",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Letter => "Letter",
            Self::A4 => "A4",
        }
    }

    fn dimensions(self) -> (f64, f64) {
        match self {
            Self::Letter => (LETTER_WIDTH_PT, LETTER_HEIGHT_PT),
            Self::A4 => (A4_WIDTH_PT, A4_HEIGHT_PT),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LabelOptions {
    format: LabelFormat,
    layout: LabelLayout,
    paper: PaperSize,
}

impl LabelOptions {
    fn from_params(params: &LabelParams) -> Self {
        let layout = LabelLayout::parse(params.layout.as_deref()).unwrap_or(LabelLayout::Sheet);
        let format = LabelFormat::parse(params.format.as_deref())
            .unwrap_or_else(|| LabelFormat::default_for(layout));
        let paper = PaperSize::parse(params.paper.as_deref()).unwrap_or(PaperSize::Letter);

        Self {
            format,
            layout,
            paper,
        }
    }

    fn per_sheet(self) -> usize {
        match self.layout {
            LabelLayout::Sheet => LABELS_PER_SHEET,
            LabelLayout::Cards => CARDS_PER_SHEET,
        }
    }

    fn uses_names(self) -> bool {
        self.layout == LabelLayout::Cards || self.format == LabelFormat::Qr
    }

    /// Only choices that differ from the defaults belong in a link. That keeps
    /// existing barcode-sheet URLs unchanged.
    fn query_pairs(self) -> Vec<(&'static str, &'static str)> {
        let mut pairs = Vec::new();
        match self.layout {
            LabelLayout::Sheet => {
                if self.format == LabelFormat::Qr {
                    pairs.push(("format", "qr"));
                }
            }
            LabelLayout::Cards => {
                pairs.push(("layout", "cards"));
                if self.format == LabelFormat::Barcode {
                    pairs.push(("format", "barcode"));
                }
                if self.paper == PaperSize::A4 {
                    pairs.push(("paper", "a4"));
                }
            }
        }
        pairs
    }

    fn query_suffix(self) -> String {
        self.query_pairs()
            .into_iter()
            .map(|(name, value)| format!("&{name}={value}"))
            .collect()
    }
}

pub struct LabelCell {
    pub code: String,
    pub caption: String,
    pub title: String,
    pub art: String,
    pub left: f64,
    pub top: f64,
}

/// A query parameter the reprint form must carry, e.g. one picked code.
pub struct SheetField {
    pub name: &'static str,
    pub value: String,
}

#[derive(Template)]
#[template(path = "labels.html")]
struct LabelsPage {
    sheets: Vec<Vec<LabelCell>>,
    total: usize,
    kind: String,
    caption: String,
    /// True when more codes were picked than one run can print.
    capped: bool,
    /// How many already-used labels were left blank at the front of the sheet.
    skipped: usize,
    /// Where "Change selection" goes, with this run's picks still ticked.
    change_href: String,
    /// Enough of the request to rebuild the same sheet with a different `skip`.
    reprint_fields: Vec<SheetField>,
    /// `sheet` or `cards`, `barcode` or `qr`, and `letter` or `a4`.
    layout: &'static str,
    format: &'static str,
    paper: &'static str,
    is_cards: bool,
    is_qr: bool,
    is_a4_cards: bool,
    paper_name: &'static str,
    /// "labels" on sticker stock, "cards" on plain paper.
    units: &'static str,
    max_skip: usize,
    blank_href: String,
}

/// One code to print, with the words and artwork that go on it.
struct LabelSpec {
    code: String,
    caption: &'static str,
    art: &'static str,
    title: String,
}

async fn labels(
    State(state): State<AppState>,
    Query(params): Query<LabelParams>,
    RawQuery(raw): RawQuery,
) -> AppResult<Html<String>> {
    let options = LabelOptions::from_params(&params);

    if wants_retired(params.pick.as_deref()) {
        return Ok(Html(
            label_picker(&state, params.codes.as_deref(), options)
                .await?
                .render()?,
        ));
    }

    let picked = picked_codes(&params, raw.as_deref());
    if !picked.is_empty() {
        let titles = if options.uses_names() {
            label_titles(&state.pool).await?
        } else {
            HashMap::new()
        };
        let specs: Vec<LabelSpec> = picked
            .into_iter()
            .map(|code| label_spec(code, &titles))
            .collect();
        let caption = common_caption(&specs);
        // The blank-sheet shortcut follows the first code's series.
        let kind = specs
            .first()
            .map(|spec| code_kind(&spec.code))
            .unwrap_or("spool")
            .to_string();
        return render_sheet(specs, caption, kind, params.skip, None, None, options);
    }

    let kind = match params
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        Some(kind) => kind.to_ascii_lowercase(),
        // `start` on its own has always meant a blank spool sheet.
        None if params.start.is_some() => "spool".to_string(),
        // Nothing to print and nothing named: show what there is to pick.
        None => {
            return Ok(Html(
                label_picker(&state, params.codes.as_deref(), options)
                    .await?
                    .render()?,
            ))
        }
    };
    let count = params
        .count
        .unwrap_or(options.per_sheet())
        .clamp(1, MAX_LABELS);

    let (prefix, caption) = label_series(&kind);
    let art = label_art(&kind);

    let codes: Vec<String> = match params.start {
        Some(start) => (0..count as u32)
            .map(|offset| format!("{prefix}-{:04}", start.saturating_add(offset)))
            .collect(),
        None if kind == "spool" => {
            sqlx::query_scalar(
                "SELECT short_code FROM spools WHERE retired_at IS NULL
                 ORDER BY short_code LIMIT ?",
            )
            .bind(count as i64)
            .fetch_all(&state.pool)
            .await?
        }
        None => {
            sqlx::query_scalar(
                "SELECT short_code FROM locations WHERE kind = ? AND retired_at IS NULL
                 ORDER BY short_code LIMIT ?",
            )
            .bind(&kind)
            .bind(count as i64)
            .fetch_all(&state.pool)
            .await?
        }
    };

    let titles = if options.uses_names() && !codes.is_empty() {
        label_titles(&state.pool).await?
    } else {
        HashMap::new()
    };
    let specs = codes
        .into_iter()
        .map(|code| LabelSpec {
            title: label_title(&titles, &code),
            code,
            caption,
            art,
        })
        .collect();

    render_sheet(
        specs,
        caption.to_string(),
        kind,
        params.skip,
        params.start,
        params.count,
        options,
    )
}

/// Lay the codes out on as many sheets (or plain-paper card pages) as they need.
///
/// `skip` leaves that many slots empty at the front, so a part-used sheet can
/// be fed through again and printing resumes where the paper left off.
fn render_sheet(
    mut specs: Vec<LabelSpec>,
    caption: String,
    kind: String,
    skip: Option<usize>,
    start: Option<u32>,
    count: Option<usize>,
    options: LabelOptions,
) -> AppResult<Html<String>> {
    let wanted = specs.len();
    specs.truncate(MAX_LABELS);
    let total = specs.len();
    let per_sheet = options.per_sheet();
    let columns = match options.layout {
        LabelLayout::Sheet => LABEL_COLUMNS,
        LabelLayout::Cards => CARD_COLUMNS,
    };
    let skipped = skip.unwrap_or(0).min(per_sheet.saturating_sub(1));
    let mut sheets: Vec<Vec<LabelCell>> = Vec::new();

    let slots = (0..skipped)
        .map(|_| None)
        .chain(specs.into_iter().map(Some));

    for (index, spec) in slots.enumerate() {
        let slot = index % per_sheet;
        if slot == 0 {
            sheets.push(Vec::with_capacity(per_sheet));
        }
        let column = slot % columns;
        let row = slot / columns;

        let (code, caption, art, title) = match spec {
            Some(spec) => (
                spec.code,
                spec.caption.to_string(),
                spec.art.to_string(),
                spec.title,
            ),
            None => (String::new(), String::new(), String::new(), String::new()),
        };
        let (left, top) = label_position(options, column, row);

        sheets
            .last_mut()
            .expect("a sheet was just pushed")
            .push(LabelCell {
                code,
                caption,
                title,
                art,
                left,
                top,
            });
    }

    let codes: Vec<String> = sheets
        .iter()
        .flatten()
        .map(|cell| cell.code.clone())
        .filter(|code| !code.is_empty())
        .collect();

    let query_suffix = options.query_suffix();
    let change_href = if codes.is_empty() {
        format!("/labels?pick=1&kind={}{}", urlencode(&kind), query_suffix)
    } else {
        format!(
            "/labels?pick=1&codes={}{}",
            urlencode(&codes.join(",")),
            query_suffix
        )
    };

    // The reprint form repeats the same request with a different `skip`.
    let mut reprint_fields = if codes.is_empty() {
        let mut fields = vec![SheetField {
            name: "kind",
            value: kind.clone(),
        }];
        if let Some(start) = start {
            fields.push(SheetField {
                name: "start",
                value: start.to_string(),
            });
        }
        if let Some(count) = count {
            fields.push(SheetField {
                name: "count",
                value: count.to_string(),
            });
        }
        fields
    } else {
        codes
            .iter()
            .map(|code| SheetField {
                name: "code",
                value: code.clone(),
            })
            .collect()
    };
    reprint_fields.extend(
        options
            .query_pairs()
            .into_iter()
            .map(|(name, value)| SheetField {
                name,
                value: value.to_string(),
            }),
    );

    let blank_href = format!(
        "/labels?kind={}&start=1&count={}{}",
        urlencode(&kind),
        per_sheet,
        query_suffix
    );

    let effective_paper = if options.layout == LabelLayout::Cards {
        options.paper
    } else {
        PaperSize::Letter
    };

    Ok(Html(
        LabelsPage {
            sheets,
            total,
            kind,
            caption,
            capped: total < wanted,
            skipped,
            change_href,
            reprint_fields,
            layout: options.layout.as_str(),
            format: options.format.as_str(),
            paper: effective_paper.as_str(),
            is_cards: options.layout == LabelLayout::Cards,
            is_qr: options.format == LabelFormat::Qr,
            is_a4_cards: options.layout == LabelLayout::Cards && effective_paper == PaperSize::A4,
            paper_name: effective_paper.name(),
            units: if options.layout == LabelLayout::Cards {
                "cards"
            } else {
                "labels"
            },
            max_skip: per_sheet.saturating_sub(1),
            blank_href,
        }
        .render()?,
    ))
}

fn label_position(options: LabelOptions, column: usize, row: usize) -> (f64, f64) {
    let (left, top) = match options.layout {
        LabelLayout::Sheet => (
            LABEL_MARGIN_X_PT + column as f64 * (LABEL_WIDTH_PT + LABEL_GAP_X_PT),
            LABEL_MARGIN_Y_PT + row as f64 * LABEL_HEIGHT_PT,
        ),
        LabelLayout::Cards => {
            let (paper_width, paper_height) = options.paper.dimensions();
            let grid_width = CARD_COLUMNS as f64 * CARD_WIDTH_PT
                + (CARD_COLUMNS.saturating_sub(1)) as f64 * CARD_GAP_PT;
            let grid_height = CARD_ROWS as f64 * CARD_HEIGHT_PT
                + (CARD_ROWS.saturating_sub(1)) as f64 * CARD_GAP_PT;
            let margin_x = (paper_width - grid_width) / 2.0;
            let margin_y = (paper_height - grid_height) / 2.0;
            (
                margin_x + column as f64 * (CARD_WIDTH_PT + CARD_GAP_PT),
                margin_y + row as f64 * (CARD_HEIGHT_PT + CARD_GAP_PT),
            )
        }
    };

    (round_pt(left), round_pt(top))
}

fn round_pt(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// Codes named by the request, in the order they were asked for.
///
/// The picker submits one `code` per ticked box; `codes=` is the same thing in a
/// single value, so a sheet can be linked to or bookmarked.
fn picked_codes(params: &LabelParams, raw: Option<&str>) -> Vec<String> {
    let listed: Vec<String> = params
        .codes
        .as_deref()
        .map(|list| {
            list.split(',')
                .map(str::trim)
                .filter(|code| !code.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    if !listed.is_empty() {
        return tidy_codes(listed);
    }

    tidy_codes(raw.map(|raw| query_values(raw, "code")).unwrap_or_default())
}

/// Drop blanks, absurd codes and duplicates. A sticker printed twice is a
/// wasted label, so only the first spelling of a code survives.
fn tidy_codes(codes: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    codes
        .into_iter()
        .map(|code| code.trim().to_string())
        .filter(|code| !code.is_empty() && code.len() <= 64)
        .filter(|code| seen.insert(code.to_ascii_uppercase()))
        .collect()
}

/// Caption for a hand-picked sheet: the shared one when every label matches.
fn common_caption(specs: &[LabelSpec]) -> String {
    match specs.first() {
        Some(first) if specs.iter().all(|spec| spec.caption == first.caption) => {
            first.caption.to_string()
        }
        _ => "Selected".to_string(),
    }
}

/// The series a printed code belongs to: `spool`, `bin`, `shelf`, …
fn code_kind(code: &str) -> &'static str {
    let bare = crate::scan_code::info_target(code).unwrap_or_else(|| code.to_string());
    let prefix = bare
        .rsplit_once('-')
        .map(|(head, _)| head.trim().to_ascii_uppercase())
        .unwrap_or_default();

    match prefix.as_str() {
        "SP" | "SPOOL" => "spool",
        "BIN" => "bin",
        "ROOM" => "room",
        "SHF" | "SHELF" => "shelf",
        "PRN" | "PRINTER" => "printer",
        _ => "location",
    }
}

/// Artwork for a series.
fn label_art(kind: &str) -> &'static str {
    match kind {
        "spool" => "/static/label-spool.png",
        "bin" => "/static/label-bin.png",
        "printer" => "/static/label-printer.png",
        _ => "",
    }
}

/// Caption and artwork for one printed code.
///
/// A record's own code prints its series caption; an info payload prints the
/// question it answers instead, since that is what scanning it does.
fn label_spec(code: String, titles: &HashMap<String, String>) -> LabelSpec {
    let kind = code_kind(&code);
    let caption = if crate::scan_code::info_target(&code).is_some() {
        info_caption(kind)
    } else {
        label_series(kind).1
    };

    LabelSpec {
        title: label_title(titles, &code),
        code,
        caption,
        art: label_art(kind),
    }
}

/// Names for the larger QR/card labels. Loaded once per sheet rather than per
/// code; a spool wins a custom-code collision because scanning checks it first.
async fn label_titles(pool: &sqlx::SqlitePool) -> AppResult<HashMap<String, String>> {
    let spools = sqlx::query_as::<_, Spool>("SELECT * FROM spools")
        .fetch_all(pool)
        .await?;
    let locations = sqlx::query_as::<_, Location>("SELECT * FROM locations")
        .fetch_all(pool)
        .await?;

    let mut titles: HashMap<String, String> = locations
        .into_iter()
        .map(|place| (place.short_code.to_ascii_uppercase(), place.name))
        .collect();
    titles.extend(
        spools
            .into_iter()
            .map(|spool| (spool.short_code.to_ascii_uppercase(), spool_title(&spool))),
    );
    Ok(titles)
}

fn label_title(titles: &HashMap<String, String>, code: &str) -> String {
    let bare =
        crate::scan_code::info_target(code).unwrap_or_else(|| crate::scan_code::normalize(code));
    titles
        .get(&bare.trim().to_ascii_uppercase())
        .cloned()
        .unwrap_or_default()
}

fn info_caption(kind: &str) -> &'static str {
    match kind {
        "spool" => "Where is this spool?",
        "bin" => "What's in this bin?",
        "printer" => "What's loaded here?",
        _ => "Where is this?",
    }
}

/// Prefix and human caption for the series a sheet is drawn from.
fn label_series(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "spool" => (repo::SPOOL_PREFIX, "Filament Spool"),
        other => (
            repo::location_prefix(other),
            match other {
                "bin" => "Storage Bin",
                "shelf" => "Shelf",
                "room" => "Room",
                "printer" => "Printer",
                _ => "Location",
            },
        ),
    }
}

#[derive(Template)]
#[template(path = "labels_picker.html")]
struct LabelPickerPage {
    spools: Vec<PickerRow>,
    locations: Vec<PickerRow>,
    format_qr: bool,
    layout_cards: bool,
    paper_a4: bool,
    /// Non-default print choices, carried by the "all labels" shortcuts.
    query_suffix: String,
}

/// One tickable row: the record's own code and the info payload beside it.
struct PickerRow {
    code: String,
    info_code: String,
    title: String,
    detail: String,
    /// Ticked on arrival, when the print page sent its picks back.
    code_checked: bool,
    info_checked: bool,
    /// No location holds this spool, so "select unassigned" offers its label.
    unassigned: bool,
}

/// Everything that could be labelled, so a sheet holds only what is left to
/// print rather than every record each time.
///
/// `preselect` is the comma-separated list the print page came back with, so
/// "Change selection" does not throw the previous ticks away.
async fn label_picker(
    state: &AppState,
    preselect: Option<&str>,
    options: LabelOptions,
) -> AppResult<LabelPickerPage> {
    let ticked: std::collections::HashSet<String> = preselect
        .map(|list| {
            list.split(',')
                .map(|code| code.trim().to_ascii_uppercase())
                .filter(|code| !code.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let spools = sqlx::query_as::<_, Spool>(
        "SELECT * FROM spools WHERE retired_at IS NULL ORDER BY short_code",
    )
    .fetch_all(&state.pool)
    .await?;
    let locations = sqlx::query_as::<_, Location>(
        "SELECT * FROM locations WHERE retired_at IS NULL ORDER BY short_code",
    )
    .fetch_all(&state.pool)
    .await?;

    let counts: HashMap<i64, i64> = sqlx::query_as::<_, (i64, i64)>(
        "SELECT location_id, count(*) FROM spools
         WHERE location_id IS NOT NULL AND retired_at IS NULL
         GROUP BY location_id",
    )
    .fetch_all(&state.pool)
    .await?
    .into_iter()
    .collect();

    let places = repo::location_map(&state.pool).await?;

    let spools = spools
        .into_iter()
        .map(|spool| {
            let info_code = crate::scan_code::info_payload(&spool.short_code);
            let code_checked = ticked.contains(&spool.short_code.to_ascii_uppercase());
            let info_checked = ticked.contains(&info_code.to_ascii_uppercase());

            PickerRow {
                detail: spool
                    .location_id
                    .and_then(|id| places.get(&id))
                    .map(|place| place.short_code.clone())
                    .unwrap_or_else(|| "unassigned".to_string()),
                unassigned: spool.location_id.is_none(),
                info_code,
                code: spool.short_code.clone(),
                title: spool_title(&spool),
                code_checked,
                info_checked,
            }
        })
        .collect();

    let locations = locations
        .into_iter()
        .map(|place| {
            let held = counts.get(&place.id).copied().unwrap_or(0);
            let info_code = crate::scan_code::info_payload(&place.short_code);
            PickerRow {
                code_checked: ticked.contains(&place.short_code.to_ascii_uppercase()),
                info_checked: ticked.contains(&info_code.to_ascii_uppercase()),
                unassigned: false,
                info_code,
                title: place.name.clone(),
                detail: format!(
                    "{} · {held} spool{}",
                    place.kind,
                    if held == 1 { "" } else { "s" }
                ),
                code: place.short_code,
            }
        })
        .collect();

    Ok(LabelPickerPage {
        spools,
        locations,
        format_qr: options.format == LabelFormat::Qr,
        layout_cards: options.layout == LabelLayout::Cards,
        paper_a4: options.paper == PaperSize::A4,
        query_suffix: options.query_suffix(),
    })
}

/// Values of a repeated query parameter, e.g. the picker's one `code` per
/// ticked box. Codes are text the user may have chosen, so escapes are decoded.
fn query_values(raw: &str, key: &str) -> Vec<String> {
    raw.split('&')
        .filter_map(|pair| pair.split_once('='))
        .filter(|(name, _)| *name == key)
        .map(|(_, value)| percent_decode(value))
        .collect()
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;

    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let digit = |byte: u8| (byte as char).to_digit(16);
                match (digit(bytes[index + 1]), digit(bytes[index + 2])) {
                    (Some(high), Some(low)) => {
                        out.push((high * 16 + low) as u8);
                        index += 3;
                    }
                    _ => {
                        out.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }

    String::from_utf8_lossy(&out).into_owned()
}

/// SVG Code 128 barcode of the bare code, for 1D laser scanners.
///
/// A USB laser scanner is a keyboard wedge and cannot read the QR code above,
/// so a label printed for one must be 1D. Code 128 set B covers all printable
/// ASCII, which is everything a short code can contain.
#[derive(Debug, Default, Deserialize)]
pub struct BarcodeParams {
    /// Bar height in SVG units. Labels ask for a shorter one so the code stays
    /// wide relative to its height.
    #[serde(default)]
    height: Option<u32>,
    /// Set to `0` to omit the human-readable line under the bars, which labels
    /// draw themselves.
    #[serde(default)]
    text: Option<String>,
}

async fn barcode(
    Path(code): Path<String>,
    Query(params): Query<BarcodeParams>,
) -> AppResult<Response> {
    let code = code.trim();
    if code.is_empty() || code.len() > 64 {
        return Err(AppError::bad_request("that barcode payload is not usable"));
    }

    let bar_height = params.height.unwrap_or(70).clamp(10, 200) as f64;
    let show_text = !matches!(
        params.text.as_deref().map(|v| v.trim().to_ascii_lowercase()),
        Some(ref v) if v == "0" || v == "false" || v == "no" || v == "off"
    );
    let svg = code128_svg(code, bar_height, show_text)?;

    Ok((
        [
            (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=300"),
        ],
        svg,
    )
        .into_response())
}

/// Render `code` as a Code 128 barcode. Bars are drawn from the encoded module
/// stream so the SVG has no dependency on a raster image stack.
fn code128_svg(code: &str, bar_height: f64, show_text: bool) -> AppResult<String> {
    // barcoders needs the character set chosen explicitly: U+0181 selects B.
    let payload = format!("\u{0181}{code}");
    let barcode = barcoders::sym::code128::Code128::new(payload.as_str())
        .map_err(|error| AppError::bad_request(format!("cannot encode barcode: {error}")))?;
    let modules = barcode.encode();

    const MODULE: f64 = 2.0;
    const QUIET_MODULES: f64 = 10.0;
    let bar_height = bar_height.max(10.0);
    let label_height = if show_text { 18.0 } else { 0.0 };

    let mut x = QUIET_MODULES * MODULE;
    let mut bars = String::new();
    let mut index = 0;

    while index < modules.len() {
        if modules[index] == 1 {
            let start = index;
            while index < modules.len() && modules[index] == 1 {
                index += 1;
            }
            let width = (index - start) as f64 * MODULE;
            bars.push_str(&format!(
                "<rect x=\"{x:.2}\" y=\"0\" width=\"{width:.2}\" height=\"{bar_height}\" fill=\"#000\"/>"
            ));
            x += width;
        } else {
            index += 1;
            x += MODULE;
        }
    }

    let total_width = x + QUIET_MODULES * MODULE;
    let total_height = bar_height + label_height;

    let text = if show_text {
        format!(
            "<text x=\"{centre:.2}\" y=\"{text_y:.2}\" text-anchor=\"middle\" \
             font-family=\"monospace\" font-size=\"13\" fill=\"#000\">{label}</text>",
            centre = total_width / 2.0,
            text_y = bar_height + 14.0,
            label = xml_escape(code),
        )
    } else {
        String::new()
    };

    Ok(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{total_width:.0}\" \
         height=\"{total_height:.0}\" viewBox=\"0 0 {total_width:.2} {total_height:.2}\">\
         <rect width=\"100%\" height=\"100%\" fill=\"#fff\"/>{bars}{text}</svg>"
    ))
}

fn xml_escape(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// SVG QR encoding the absolute `/scan/{code}` URL, for phones without Web NFC
/// and for printed bin labels.
async fn qr(
    State(state): State<AppState>,
    Path(code): Path<String>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let code = code.trim();
    if code.is_empty() || code.len() > 64 {
        return Err(AppError::bad_request("that QR payload is not usable"));
    }

    let url = format!("{}/scan/{}", base_url(&state, &headers), code);
    let qr = qrcode::QrCode::new(url.as_bytes())
        .map_err(|error| AppError::bad_request(format!("cannot encode QR: {error}")))?;

    let svg = qr
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(200, 200)
        .quiet_zone(true)
        .build();

    Ok((
        [
            (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=300"),
        ],
        svg,
    )
        .into_response())
}

/// Serve a stored spool photo. Filenames are ours (`{id}.jpg`), so anything
/// else is rejected rather than resolved, which also rules out traversal.
async fn stored_image(
    State(state): State<AppState>,
    Path(file): Path<String>,
) -> AppResult<Response> {
    let Some(path) = crate::images::resolve_stored_image(&state.config.images_dir(), &file) else {
        return Err(AppError::not_found("no such image"));
    };

    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|error| AppError::Internal(error.into()))?;

    Ok((
        [
            (header::CONTENT_TYPE, "image/jpeg"),
            (header::CACHE_CONTROL, "public, max-age=604800"),
        ],
        bytes,
    )
        .into_response())
}

/// Absolute origin for links encoded into QR codes and NFC tags.
fn base_url(state: &AppState, headers: &HeaderMap) -> String {
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
        .unwrap_or("localhost");

    let scheme = headers
        .get("x-forwarded-proto")
        .and_then(|value| value.to_str().ok())
        .unwrap_or(if state.tls_enabled { "https" } else { "http" });

    format!("{scheme}://{host}")
}

/// Depth-first ordering with an indent string per node, so the template stays
/// a flat `{% for %}` loop.
fn build_tree(
    locations: Vec<Location>,
    counts: &HashMap<i64, i64>,
    colors: &HashMap<i64, ColorSummary>,
) -> Vec<LocationNode> {
    let present: std::collections::HashSet<i64> = locations.iter().map(|l| l.id).collect();
    let mut children: HashMap<Option<i64>, Vec<Location>> = HashMap::new();
    for location in locations {
        // A parent outside this view — retired, say — makes the child a root
        // here, otherwise it would never be reached by the walk below.
        let parent = location.parent_id.filter(|id| present.contains(id));
        children.entry(parent).or_default().push(location);
    }
    for siblings in children.values_mut() {
        siblings.sort_by(|a, b| a.short_code.cmp(&b.short_code));
    }

    let mut nodes = Vec::new();
    // `visited` guards against a malformed tree causing infinite recursion.
    let mut visited = std::collections::HashSet::new();
    walk(&children, None, 0, &mut nodes, &mut visited, counts, colors);
    nodes
}

fn walk(
    children: &HashMap<Option<i64>, Vec<Location>>,
    parent: Option<i64>,
    depth: usize,
    out: &mut Vec<LocationNode>,
    visited: &mut std::collections::HashSet<i64>,
    counts: &HashMap<i64, i64>,
    colors: &HashMap<i64, ColorSummary>,
) {
    let Some(level) = children.get(&parent) else {
        return;
    };

    for location in level {
        if !visited.insert(location.id) {
            continue;
        }
        let held = colors.get(&location.id);
        out.push(LocationNode {
            short_code: location.short_code.clone(),
            name: location.name.clone(),
            kind: location.kind.clone(),
            indent: "\u{00a0}\u{00a0}".repeat(depth),
            spool_count: counts.get(&location.id).copied().unwrap_or(0),
            colors: held.map(|h| h.shown.clone()).unwrap_or_default(),
            extra_colors: held.map(|h| h.extra).unwrap_or(0),
            retired: location.retired_at.is_some(),
        });
        walk(
            children,
            Some(location.id),
            depth + 1,
            out,
            visited,
            counts,
            colors,
        );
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
    variant: Option<String>,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    barcode: Option<String>,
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

fn form_error(target: &str, error: &AppError) -> Redirect {
    let message = match error {
        AppError::NotFound(m) | AppError::BadRequest(m) | AppError::Conflict(m) => m.clone(),
        AppError::Internal(_) => "internal server error".to_string(),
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

/// Everything the edit form can change. The form always submits every field, so
/// a blank value means "clear it" rather than "leave it alone".
#[derive(Debug, Deserialize)]
pub struct SpoolEditForm {
    material: String,
    #[serde(default)]
    variant: Option<String>,
    #[serde(default)]
    brand: Option<String>,
    #[serde(default)]
    color_name: Option<String>,
    #[serde(default)]
    color_hex: Option<String>,
    #[serde(default)]
    weight_total_g: Option<String>,
    #[serde(default)]
    weight_remaining_g: Option<String>,
    #[serde(default)]
    diameter_mm: Option<String>,
    #[serde(default)]
    barcode: Option<String>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    location: Option<String>,
    /// `return` sends the user back to the list instead of the record page.
    #[serde(default)]
    after: Option<String>,
}

async fn edit_spool_form(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
    Form(form): Form<SpoolEditForm>,
) -> Redirect {
    let back_to_list = form.after.as_deref() == Some("return");
    match apply_spool_edit(&state, &id_or_code, form).await {
        Ok(_) if back_to_list => Redirect::to("/spools"),
        Ok(short_code) => Redirect::to(&format!("/spools/{short_code}")),
        Err(error) => form_error(&format!("/spools/{id_or_code}"), &error),
    }
}

async fn apply_spool_edit(
    state: &AppState,
    id_or_code: &str,
    form: SpoolEditForm,
) -> AppResult<String> {
    let spool = repo::find_spool(&state.pool, id_or_code).await?;

    let material = form.material.trim().to_ascii_uppercase();
    if material.is_empty() {
        return Err(AppError::bad_request("material is required"));
    }

    let color_hex = normalize_hex(form.color_hex.as_deref())?;
    let total = parse_grams(&form.weight_total_g);
    let remaining = parse_grams(&form.weight_remaining_g);
    let diameter = form
        .diameter_mm
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|d| *d > 0.0);

    let target_location = match form
        .location
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(code) => Some(repo::find_location(&state.pool, code).await?.id),
        None => None,
    };

    let mut tx = state.pool.begin().await?;

    sqlx::query(
        "UPDATE spools SET brand = ?, material = ?, variant = ?, color_name = ?,
            color_hex = ?, weight_total_g = ?, weight_remaining_g = ?, diameter_mm = ?,
            barcode = ?, notes = ?, updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(clean(&form.brand))
    .bind(&material)
    .bind(clean(&form.variant).map(|v| crate::catalog::title_case(&v)))
    .bind(clean(&form.color_name))
    .bind(&color_hex)
    .bind(total)
    .bind(remaining)
    .bind(diameter)
    .bind(clean(&form.barcode))
    .bind(clean(&form.notes))
    .bind(spool.id)
    .execute(&mut *tx)
    .await?;

    // A location change is a real move, so it is recorded like one.
    if target_location != spool.location_id {
        sqlx::query("UPDATE spools SET location_id = ? WHERE id = ?")
            .bind(target_location)
            .bind(spool.id)
            .execute(&mut *tx)
            .await?;
        repo::record_move(
            &mut tx,
            spool.id,
            spool.location_id,
            target_location,
            "edit",
        )
        .await?;
    }

    tx.commit().await?;

    // A brand typed here should be offered next time, on any spool.
    crate::catalog::remember_brand(&state.pool, form.brand.as_deref()).await;

    if target_location != spool.location_id {
        state.bus.publish(Event::SpoolMoved {
            spool_id: spool.id,
            to_location_id: target_location,
        });
    }

    Ok(spool.short_code)
}

async fn create_spool_form(State(state): State<AppState>, Form(form): Form<SpoolForm>) -> Redirect {
    let body = NewSpool {
        material: form.material,
        variant: form.variant,
        short_code: form.code,
        brand: form.brand,
        color_name: form.color_name,
        color_hex: form.color_hex,
        weight_total_g: parse_grams(&form.weight_total_g),
        weight_remaining_g: parse_grams(&form.weight_total_g),
        diameter_mm: None,
        barcode: form.barcode,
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

async fn edit_location_form(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
    Form(form): Form<LocationEditForm>,
) -> Redirect {
    let back_to_list = form.after.as_deref() == Some("return");
    match apply_location_edit(&state, &id_or_code, form).await {
        Ok(_) if back_to_list => Redirect::to("/locations"),
        Ok(short_code) => Redirect::to(&format!("/locations/{short_code}")),
        Err(error) => form_error(&format!("/locations/{id_or_code}"), &error),
    }
}

/// A typed-out code is the confirmation. A browser `confirm()` box is a single
/// stray tap on a phone, and deleting a bin or a spool cannot be undone.
#[derive(Debug, Default, Deserialize)]
pub struct ConfirmForm {
    #[serde(default)]
    confirm: Option<String>,
}

async fn retire_spool_form(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
) -> Redirect {
    match set_spool_retired(&state, &id_or_code, true).await {
        Ok(short_code) => Redirect::to(&format!("/spools/{short_code}")),
        Err(error) => form_error(&format!("/spools/{id_or_code}"), &error),
    }
}

async fn restore_spool_form(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
) -> Redirect {
    match set_spool_retired(&state, &id_or_code, false).await {
        Ok(short_code) => Redirect::to(&format!("/spools/{short_code}")),
        Err(error) => form_error(&format!("/spools/{id_or_code}"), &error),
    }
}

async fn delete_spool_form(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
    Form(form): Form<ConfirmForm>,
) -> Redirect {
    match delete_spool_permanently(&state, &id_or_code, form).await {
        Ok(_) => Redirect::to("/spools"),
        Err(error) => form_error(&format!("/spools/{id_or_code}"), &error),
    }
}

async fn retire_location_form(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
    Form(form): Form<RetireLocationForm>,
) -> Redirect {
    match apply_location_retire(&state, &id_or_code, form.contents.as_deref()).await {
        Ok(RetireOutcome::Ask(short_code)) => {
            Redirect::to(&format!("/locations/{short_code}?choose=contents"))
        }
        Ok(RetireOutcome::Done(short_code)) => Redirect::to(&format!("/locations/{short_code}")),
        Err(error) => form_error(&format!("/locations/{id_or_code}"), &error),
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct RetireLocationForm {
    /// Picked on the prompt that appears when the bin still holds spools.
    #[serde(default)]
    contents: Option<String>,
}

enum RetireOutcome {
    /// The bin still holds spools and nobody said what should happen to them.
    Ask(String),
    Done(String),
}

async fn apply_location_retire(
    state: &AppState,
    id_or_code: &str,
    contents: Option<&str>,
) -> AppResult<RetireOutcome> {
    let location = repo::find_location(&state.pool, id_or_code).await?;

    let chosen = match contents.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => Some(RetireContents::parse(value)?),
        None => None,
    };

    let contents = match chosen {
        Some(contents) => contents,
        None => {
            // A bin that still holds stock is a decision, not a click.
            if repo::live_spool_count(&state.pool, location.id).await? > 0 {
                return Ok(RetireOutcome::Ask(location.short_code));
            }
            RetireContents::Keep
        }
    };

    crate::routes::locations::retire(state, &location, contents).await?;
    Ok(RetireOutcome::Done(location.short_code))
}

async fn restore_location_form(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
) -> Redirect {
    match set_location_retired(&state, &id_or_code, false).await {
        Ok(short_code) => Redirect::to(&format!("/locations/{short_code}")),
        Err(error) => form_error(&format!("/locations/{id_or_code}"), &error),
    }
}

async fn delete_location_form(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
    Form(form): Form<ConfirmForm>,
) -> Redirect {
    match delete_location_permanently(&state, &id_or_code, form).await {
        Ok(_) => Redirect::to("/locations"),
        Err(error) => form_error(&format!("/locations/{id_or_code}"), &error),
    }
}

async fn set_spool_retired(state: &AppState, id_or_code: &str, retired: bool) -> AppResult<String> {
    let spool = repo::find_spool(&state.pool, id_or_code).await?;
    repo::set_spool_retired(&state.pool, spool.id, retired).await?;
    Ok(spool.short_code)
}

async fn set_location_retired(
    state: &AppState,
    id_or_code: &str,
    retired: bool,
) -> AppResult<String> {
    let location = repo::find_location(&state.pool, id_or_code).await?;
    repo::set_location_retired(&state.pool, location.id, retired).await?;
    Ok(location.short_code)
}

async fn delete_spool_permanently(
    state: &AppState,
    id_or_code: &str,
    form: ConfirmForm,
) -> AppResult<String> {
    let spool = repo::find_spool(&state.pool, id_or_code).await?;
    confirm_code(&spool.short_code, form.confirm.as_deref())?;
    crate::routes::spools::delete_spool_row(state, &spool).await?;
    Ok(spool.short_code)
}

/// A bin that still holds something is not a mistake to undo — it is stock to
/// take care of first, so this refuses rather than silently unassigning it.
async fn delete_location_permanently(
    state: &AppState,
    id_or_code: &str,
    form: ConfirmForm,
) -> AppResult<String> {
    let location = repo::find_location(&state.pool, id_or_code).await?;
    confirm_code(&location.short_code, form.confirm.as_deref())?;

    let contents: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM spools WHERE location_id = ? AND retired_at IS NULL",
    )
    .bind(location.id)
    .fetch_one(&state.pool)
    .await?;
    let children: i64 = sqlx::query_scalar("SELECT count(*) FROM locations WHERE parent_id = ?")
        .bind(location.id)
        .fetch_one(&state.pool)
        .await?;

    if contents > 0 || children > 0 {
        return Err(AppError::bad_request(format!(
            "{} still holds {contents} spool(s) and {children} location(s) below it — \
             move them out, or retire it instead",
            location.short_code
        )));
    }

    sqlx::query("DELETE FROM locations WHERE id = ?")
        .bind(location.id)
        .execute(&state.pool)
        .await?;

    Ok(location.short_code)
}

fn confirm_code(short_code: &str, typed: Option<&str>) -> AppResult<()> {
    let typed = typed.unwrap_or_default().trim();
    if typed.eq_ignore_ascii_case(short_code) {
        Ok(())
    } else {
        Err(AppError::bad_request(format!(
            "type {short_code} in the confirmation box to delete it"
        )))
    }
}

/// Progressively-enhanced photo upload from the spool detail page.
async fn upload_photo_form(
    State(state): State<AppState>,
    Path(id_or_code): Path<String>,
    multipart: axum::extract::Multipart,
) -> Redirect {
    let target = format!("/spools/{id_or_code}");

    let spool = match repo::find_spool(&state.pool, &id_or_code).await {
        Ok(spool) => spool,
        Err(error) => return form_error(&target, &error),
    };

    let upload = match crate::routes::lookup::read_image_part(multipart).await {
        Ok(upload) => upload,
        Err(error) => return form_error(&target, &error),
    };

    let images_dir = state.config.images_dir();
    let max_px = state.config.image_max_px;
    let spool_id = spool.id;

    let stored = tokio::task::spawn_blocking(move || {
        crate::images::store_spool_photo(&images_dir, spool_id, &upload.bytes, max_px)
    })
    .await;

    match stored {
        Ok(Ok(stored)) => {
            let image_url = format!("/images/{}", stored.filename);
            if let Err(error) = sqlx::query(
                "UPDATE spools SET image_url = ?, updated_at = datetime('now') WHERE id = ?",
            )
            .bind(&image_url)
            .bind(spool.id)
            .execute(&state.pool)
            .await
            {
                return form_error(&target, &AppError::Internal(error.into()));
            }
            Redirect::to(&target)
        }
        Ok(Err(error)) => form_error(
            &target,
            &AppError::bad_request(format!("could not process that image: {error}")),
        ),
        Err(error) => form_error(&target, &AppError::Internal(error.into())),
    }
}

// ---------- bundled assets ----------

/// Cached, but checked with the server before each use so an upgrade takes
/// effect on the next page load rather than an hour later.
const ASSET_CACHE: &str = "public, max-age=0, must-revalidate";

fn asset(content_type: &'static str, body: &'static str) -> Response {
    (
        [
            (header::CONTENT_TYPE, content_type),
            // Assets are baked into the binary with no version in their URL, so
            // a browser that keeps one for an hour can run last install's JS
            // against this install's HTML. Revalidate instead.
            (header::CACHE_CONTROL, ASSET_CACHE),
        ],
        body,
    )
        .into_response()
}

fn asset_bytes(content_type: &'static str, body: &'static [u8]) -> Response {
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, ASSET_CACHE),
        ],
        body,
    )
        .into_response()
}

async fn label_spool_png() -> Response {
    asset_bytes("image/png", include_bytes!("../../static/label-spool.png"))
}

async fn label_bin_png() -> Response {
    asset_bytes("image/png", include_bytes!("../../static/label-bin.png"))
}

async fn label_printer_png() -> Response {
    asset_bytes(
        "image/png",
        include_bytes!("../../static/label-printer.png"),
    )
}

async fn css() -> Response {
    asset(
        "text/css; charset=utf-8",
        include_str!("../../static/app.css"),
    )
}

async fn scan_js() -> Response {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("../../static/scan.js"),
    )
}

async fn nfc_js() -> Response {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("../../static/nfc.js"),
    )
}

async fn add_js() -> Response {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("../../static/add.js"),
    )
}

async fn swatches_js() -> Response {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("../../static/swatches.js"),
    )
}

async fn search_js() -> Response {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("../../static/search.js"),
    )
}

async fn scan_capture_js() -> Response {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("../../static/scan-capture.js"),
    )
}

async fn labels_js() -> Response {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("../../static/labels.js"),
    )
}

async fn voice_js() -> Response {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("../../static/voice.js"),
    )
}

async fn zxing() -> Response {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("../../static/vendor/zxing-browser.min.js"),
    )
}
