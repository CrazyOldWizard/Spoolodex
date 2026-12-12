//! Serialization types shared by the API and the HTML views.

use serde::{Deserialize, Serialize};
use sqlx::FromRow;

pub const LOCATION_KINDS: [&str; 5] = ["room", "shelf", "bin", "printer", "other"];

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Location {
    pub id: i64,
    pub short_code: String,
    pub name: String,
    pub kind: String,
    pub parent_id: Option<i64>,
    pub nfc_uid: Option<String>,
    pub image_url: Option<String>,
    pub created_at: String,
    /// Set when the location was retired: hidden from lists, still resolvable.
    pub retired_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Spool {
    pub id: i64,
    pub short_code: String,
    pub brand: Option<String>,
    pub material: String,
    /// Sub-type within the material, e.g. "Matte" or "Silk".
    pub variant: Option<String>,
    pub color_name: Option<String>,
    pub color_hex: Option<String>,
    pub weight_total_g: Option<i64>,
    pub weight_remaining_g: Option<i64>,
    pub diameter_mm: Option<f64>,
    pub image_url: Option<String>,
    pub barcode: Option<String>,
    pub nfc_uid: Option<String>,
    pub location_id: Option<i64>,
    pub notes: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// Set when the spool was retired: hidden from lists, still resolvable.
    pub retired_at: Option<String>,
}

/// A spool joined with the label of the location holding it.
///
/// The location label is stitched on in Rust rather than via `#[sqlx(flatten)]`
/// so the query stays a plain `SELECT * FROM spools`.
#[derive(Debug, Clone, Serialize)]
pub struct SpoolView {
    #[serde(flatten)]
    pub spool: Spool,
    pub location_code: Option<String>,
    pub location_name: Option<String>,
}

impl SpoolView {
    pub fn new(spool: Spool, location: Option<&Location>) -> Self {
        Self {
            location_code: location.map(|l| l.short_code.clone()),
            location_name: location.map(|l| l.name.clone()),
            spool,
        }
    }
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct Movement {
    pub id: i64,
    pub spool_id: i64,
    pub from_location_id: Option<i64>,
    pub to_location_id: Option<i64>,
    pub source: String,
    pub occurred_at: String,
}

/// Minimal location reference used in scan responses.
#[derive(Debug, Clone, Serialize)]
pub struct LocationRef {
    pub id: i64,
    pub short_code: String,
    pub name: String,
    pub kind: String,
}

impl From<&Location> for LocationRef {
    fn from(location: &Location) -> Self {
        Self {
            id: location.id,
            short_code: location.short_code.clone(),
            name: location.name.clone(),
            kind: location.kind.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SpoolRef {
    pub id: i64,
    pub short_code: String,
    pub label: String,
}

impl From<&Spool> for SpoolRef {
    fn from(spool: &Spool) -> Self {
        Self {
            id: spool.id,
            short_code: spool.short_code.clone(),
            label: spool_label(spool),
        }
    }
}

/// "Prusament Galaxy Black Matte PLA", degrading gracefully as fields are missing.
pub fn spool_title(spool: &Spool) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if let Some(brand) = spool.brand.as_deref().filter(|s| !s.is_empty()) {
        parts.push(brand);
    }
    if let Some(color) = spool.color_name.as_deref().filter(|s| !s.is_empty()) {
        parts.push(color);
    }
    if let Some(variant) = spool.variant.as_deref().filter(|s| !s.is_empty()) {
        parts.push(variant);
    }
    parts.push(&spool.material);
    parts.join(" ")
}

/// `spool_title` plus the sticker code, for places where the code is not shown
/// separately.
pub fn spool_label(spool: &Spool) -> String {
    format!("{} ({})", spool_title(spool), spool.short_code)
}

#[derive(Debug, Deserialize)]
pub struct NewSpool {
    pub material: String,
    #[serde(default)]
    pub variant: Option<String>,
    #[serde(default)]
    pub short_code: Option<String>,
    #[serde(default)]
    pub brand: Option<String>,
    #[serde(default)]
    pub color_name: Option<String>,
    #[serde(default)]
    pub color_hex: Option<String>,
    #[serde(default)]
    pub weight_total_g: Option<i64>,
    #[serde(default)]
    pub weight_remaining_g: Option<i64>,
    #[serde(default)]
    pub diameter_mm: Option<f64>,
    #[serde(default)]
    pub barcode: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    /// Accepts a location short code or numeric id.
    #[serde(default)]
    pub location: Option<String>,
}

/// PATCH payload: absent or null fields are left unchanged.
#[derive(Debug, Default, Deserialize)]
pub struct SpoolUpdate {
    #[serde(default)]
    pub brand: Option<String>,
    #[serde(default)]
    pub material: Option<String>,
    #[serde(default)]
    pub variant: Option<String>,
    #[serde(default)]
    pub color_name: Option<String>,
    #[serde(default)]
    pub color_hex: Option<String>,
    #[serde(default)]
    pub weight_total_g: Option<i64>,
    #[serde(default)]
    pub weight_remaining_g: Option<i64>,
    #[serde(default)]
    pub diameter_mm: Option<f64>,
    #[serde(default)]
    pub barcode: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct MoveSpool {
    /// Location short code or numeric id.
    pub to_location: String,
    #[serde(default)]
    pub source: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct NewLocation {
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub short_code: Option<String>,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub nfc_uid: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct LocationUpdate {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub nfc_uid: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct SpoolQuery {
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub material: Option<String>,
    #[serde(default)]
    pub location: Option<String>,
}
