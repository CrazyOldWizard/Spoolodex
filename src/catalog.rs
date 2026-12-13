//! Filament catalogue imported from SpoolmanDB and the Open Filament Database.
//!
//! Both publish the same Spoolman-compatible JSON — one record per purchasable
//! spool — so a single importer serves both. Records are cached in SQLite so the
//! add form searches locally: instant, and no per-keystroke network calls.

use crate::error::AppResult;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};
use std::collections::HashSet;

/// Where the catalogue comes from. `label` is shown in the UI for attribution.
pub const SOURCES: [(&str, &str, &str); 2] = [
    (
        "spoolman",
        "https://donkie.github.io/SpoolmanDB/filaments.json",
        "SpoolmanDB",
    ),
    (
        "ofd",
        "https://api.openfilamentdatabase.org/spoolman/filaments.json",
        "Open Filament Database",
    ),
];

const MAX_SEARCH_RESULTS: i64 = 50;

/// One record from a provider, in SpoolmanDB's shape. Every field is optional
/// because the two providers disagree about which ones they populate.
#[derive(Debug, Clone, Deserialize)]
pub struct RemoteFilament {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub manufacturer: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub material: String,
    #[serde(default)]
    pub density: Option<f64>,
    #[serde(default)]
    pub weight: Option<f64>,
    #[serde(default)]
    pub diameter: Option<f64>,
    #[serde(default)]
    pub color_hex: Option<String>,
    #[serde(default)]
    pub finish: Option<String>,
    #[serde(default)]
    pub extruder_temp: Option<f64>,
    #[serde(default)]
    pub bed_temp: Option<f64>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct CatalogHit {
    pub id: String,
    pub source: String,
    pub manufacturer: String,
    pub material: String,
    pub variant: Option<String>,
    pub name: Option<String>,
    pub color_hex: Option<String>,
    pub weight_g: Option<i64>,
    pub diameter_mm: Option<f64>,
    pub density: Option<f64>,
    pub extruder_temp: Option<i64>,
    pub bed_temp: Option<i64>,
    /// The product name with the material and brand taken out. Derived, not
    /// stored: the row keeps the provider's own wording.
    #[sqlx(default)]
    pub color_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncReport {
    pub source: String,
    pub label: String,
    pub imported: Option<usize>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct SyncState {
    pub source: String,
    pub synced_at: Option<i64>,
    pub count: Option<i64>,
}

/// Providers write finishes as "matte", "MATTE" or "Matte". Normalise so the
/// dropdown groups them into one option.
pub fn title_case(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    let mut chars = lower.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => lower,
    }
}

fn tidy(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Providers write hex with or without `#`, in either case, sometimes with an
/// alpha channel. Normalise to `#rrggbb`, which is what `<input type=color>`
/// and the swatches both want.
pub fn normalize_color(raw: &str) -> Option<String> {
    let digits: String = raw
        .trim()
        .trim_start_matches('#')
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect();

    if digits.len() < 6 {
        return None;
    }
    let rgb = &digits[..6];
    // Reject "000000"-style placeholders that mean "unknown" rather than black.
    if rgb == "000000" {
        return None;
    }
    Some(format!("#{}", rgb.to_ascii_lowercase()))
}

fn grams(value: Option<f64>) -> Option<i64> {
    value
        .filter(|v| *v > 0.0 && *v < 100_000.0)
        .map(|v| v.round() as i64)
}

fn whole(value: Option<f64>) -> Option<i64> {
    value
        .filter(|v| *v > 0.0 && *v < 1000.0)
        .map(|v| v.round() as i64)
}

impl RemoteFilament {
    /// Flatten one provider record into the columns we cache. Returns `None`
    /// when the record cannot be identified, which keeps junk out of the table.
    pub fn to_hit(&self, source: &str) -> Option<CatalogHit> {
        let remote_id = tidy(&self.id)?;
        let manufacturer = tidy(&self.manufacturer)?;

        // A provider that left the material blank or wrote "UNKNOWN" usually
        // still names it in the product name ("PLA+ Black") or the finish.
        let haystack = [self.name.as_deref(), self.finish.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        let material = tidy(&self.material)
            .filter(|material| !crate::filament::is_unknown(material))
            .or_else(|| crate::filament::infer_material(&haystack).map(str::to_string))?;

        Some(CatalogHit {
            // Prefixed so two providers can never collide on their own ids.
            id: format!("{source}:{remote_id}"),
            source: source.to_string(),
            manufacturer,
            material: material.to_ascii_uppercase(),
            variant: self
                .finish
                .as_deref()
                .and_then(tidy)
                .map(|v| title_case(&v)),
            name: self.name.as_deref().and_then(tidy),
            color_hex: self.color_hex.as_deref().and_then(normalize_color),
            weight_g: grams(self.weight),
            diameter_mm: self.diameter.filter(|d| *d > 0.0),
            density: self.density.filter(|d| *d > 0.0),
            extruder_temp: whole(self.extruder_temp),
            bed_temp: whole(self.bed_temp),
            color_name: None,
        })
    }
}

/// Pull one provider and replace its rows. Best effort: a provider that is down
/// leaves the previous rows in place rather than emptying the catalogue.
pub async fn sync_source(
    pool: &SqlitePool,
    client: &reqwest::Client,
    source: &str,
    url: &str,
) -> Result<usize, String> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("GET {url}: {e}"))?;

    if !response.status().is_success() {
        return Err(format!("GET {url}: HTTP {}", response.status()));
    }

    let body = response
        .text()
        .await
        .map_err(|e| format!("reading {url}: {e}"))?;

    let remote: Vec<RemoteFilament> =
        serde_json::from_str(&body).map_err(|e| format!("parsing {url}: {e}"))?;

    let hits: Vec<CatalogHit> = remote.iter().filter_map(|r| r.to_hit(source)).collect();
    if hits.is_empty() {
        return Err(format!("{url} produced no usable records"));
    }

    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;

    sqlx::query("DELETE FROM catalog_filaments WHERE source = ?")
        .bind(source)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;

    for hit in &hits {
        sqlx::query(
            "INSERT OR REPLACE INTO catalog_filaments
                (id, source, manufacturer, material, variant, name, color_hex,
                 weight_g, diameter_mm, density, extruder_temp, bed_temp, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, datetime('now'))",
        )
        .bind(&hit.id)
        .bind(&hit.source)
        .bind(&hit.manufacturer)
        .bind(&hit.material)
        .bind(&hit.variant)
        .bind(&hit.name)
        .bind(&hit.color_hex)
        .bind(hit.weight_g)
        .bind(hit.diameter_mm)
        .bind(hit.density)
        .bind(hit.extruder_temp)
        .bind(hit.bed_temp)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    }

    sqlx::query(
        "INSERT INTO catalog_meta (key, value) VALUES (?, ?)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind(format!("at:{source}"))
    .bind(format!("{}", now_epoch(&mut tx).await?))
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    sqlx::query(
        "INSERT INTO catalog_meta (key, value) VALUES (?, ?)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind(format!("count:{source}"))
    .bind(hits.len().to_string())
    .execute(&mut *tx)
    .await
    .map_err(|e| e.to_string())?;

    tx.commit().await.map_err(|e| e.to_string())?;

    Ok(hits.len())
}

async fn now_epoch(tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>) -> Result<i64, String> {
    sqlx::query_scalar::<_, i64>("SELECT CAST(strftime('%s','now') AS INTEGER)")
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| e.to_string())
}

/// Refresh every provider, reporting per-source outcomes.
pub async fn refresh_all(pool: &SqlitePool, client: &reqwest::Client) -> Vec<SyncReport> {
    let mut reports = Vec::new();

    for (source, url, label) in SOURCES {
        let outcome = sync_source(pool, client, source, url).await;
        match outcome {
            Ok(count) => {
                tracing::info!(source, count, "catalogue synced");
                reports.push(SyncReport {
                    source: source.to_string(),
                    label: label.to_string(),
                    imported: Some(count),
                    error: None,
                });
            }
            Err(error) => {
                tracing::warn!(source, %error, "catalogue sync failed");
                reports.push(SyncReport {
                    source: source.to_string(),
                    label: label.to_string(),
                    imported: None,
                    error: Some(error),
                });
            }
        }
    }

    reports
}

/// True when a source has never been pulled, or was last pulled longer ago than
/// `hours`. Keeps the startup refresh from hammering the providers.
pub async fn needs_refresh(pool: &SqlitePool, hours: i64) -> AppResult<bool> {
    let rows: Vec<String> =
        sqlx::query_scalar("SELECT key FROM catalog_meta WHERE key LIKE 'at:%'")
            .fetch_all(pool)
            .await?;

    if rows.len() < SOURCES.len() {
        return Ok(true);
    }

    let cutoff = (hours.max(1)) * 3600;
    let stale: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM catalog_meta
         WHERE key LIKE 'at:%'
           AND CAST(value AS INTEGER) < CAST(strftime('%s','now') AS INTEGER) - ?",
    )
    .bind(cutoff)
    .fetch_one(pool)
    .await?;

    Ok(stale > 0)
}

pub async fn sync_state(pool: &SqlitePool) -> AppResult<Vec<SyncState>> {
    let mut out = Vec::new();

    for (source, _, _) in SOURCES {
        let synced_at: Option<i64> =
            sqlx::query_scalar("SELECT CAST(value AS INTEGER) FROM catalog_meta WHERE key = ?")
                .bind(format!("at:{source}"))
                .fetch_optional(pool)
                .await?;
        let count: Option<i64> =
            sqlx::query_scalar("SELECT CAST(value AS INTEGER) FROM catalog_meta WHERE key = ?")
                .bind(format!("count:{source}"))
                .fetch_optional(pool)
                .await?;

        out.push(SyncState {
            source: source.to_string(),
            synced_at,
            count,
        });
    }

    Ok(out)
}

fn like_term(term: &str) -> String {
    let escaped = term
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

/// Search the cached catalogue. Every whitespace-separated term must appear
/// somewhere in the brand, name, material or variant, so "sunlu pla black"
/// narrows rather than widens.
pub async fn search(pool: &SqlitePool, query: &str, limit: i64) -> AppResult<Vec<CatalogHit>> {
    let terms: Vec<String> = query.split_whitespace().map(like_term).collect();
    if terms.is_empty() {
        return Ok(Vec::new());
    }

    let mut builder: sqlx::QueryBuilder<sqlx::Sqlite> = sqlx::QueryBuilder::new(
        "SELECT id, source, manufacturer, material, variant, name, color_hex,
                weight_g, diameter_mm, density, extruder_temp, bed_temp
         FROM catalog_filaments WHERE 1 = 1",
    );

    for term in &terms {
        builder
            .push(" AND (manufacturer LIKE ")
            .push_bind(term.clone())
            .push(" ESCAPE '\\' OR name LIKE ")
            .push_bind(term.clone())
            .push(" ESCAPE '\\' OR material LIKE ")
            .push_bind(term.clone())
            .push(" ESCAPE '\\' OR COALESCE(variant,'') LIKE ")
            .push_bind(term.clone())
            .push(" ESCAPE '\\')");
    }

    builder
        .push(" ORDER BY manufacturer COLLATE NOCASE, name COLLATE NOCASE LIMIT ")
        .push_bind(limit.clamp(1, MAX_SEARCH_RESULTS));

    let mut hits = builder
        .build_query_as::<CatalogHit>()
        .fetch_all(pool)
        .await?;

    // The colour a form should fill is the name without the material and brand,
    // which is what makes "PLA+ Black" land in the colour field as "Black".
    for hit in &mut hits {
        hit.color_name = hit.name.as_deref().and_then(|name| {
            crate::filament::derive_color_name(name, &hit.manufacturer, &hit.material)
        });
    }

    Ok(hits)
}

/// Brands from the catalogue, the user's own list, and spools already created.
/// Merged case-insensitively so "SUNLU" and "Sunlu" appear once.
pub async fn brands(pool: &SqlitePool) -> AppResult<Vec<String>> {
    let mut names: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM brands
         UNION SELECT DISTINCT manufacturer FROM catalog_filaments
         UNION SELECT DISTINCT brand FROM spools WHERE brand IS NOT NULL AND TRIM(brand) <> ''",
    )
    .fetch_all(pool)
    .await?;

    dedupe_sorted(&mut names);
    Ok(names)
}

pub async fn materials(pool: &SqlitePool) -> AppResult<Vec<String>> {
    let mut names: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT material FROM catalog_filaments
         UNION SELECT DISTINCT material FROM spools WHERE TRIM(material) <> ''",
    )
    .fetch_all(pool)
    .await?;

    dedupe_sorted(&mut names);
    Ok(names)
}

pub async fn variants(pool: &SqlitePool) -> AppResult<Vec<String>> {
    let mut names: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT variant FROM catalog_filaments WHERE variant IS NOT NULL AND TRIM(variant) <> ''
         UNION SELECT DISTINCT variant FROM spools WHERE variant IS NOT NULL AND TRIM(variant) <> ''",
    )
    .fetch_all(pool)
    .await?;

    dedupe_sorted(&mut names);
    Ok(names)
}

fn dedupe_sorted(values: &mut Vec<String>) {
    let mut seen = HashSet::new();
    values.retain(|v| seen.insert(v.to_ascii_lowercase()));
    values.sort_by_key(|v| v.to_ascii_lowercase());
}

/// Record a brand the user typed in, so it survives independently of any spool.
pub async fn add_brand(pool: &SqlitePool, name: &str) -> AppResult<bool> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Ok(false);
    }

    let affected = sqlx::query("INSERT INTO brands (name) VALUES (?) ON CONFLICT(name) DO NOTHING")
        .bind(trimmed)
        .execute(pool)
        .await?
        .rows_affected();

    Ok(affected > 0)
}

/// Remember a brand mentioned while saving a spool. Best effort: recording the
/// name must never fail the save that mentioned it.
pub async fn remember_brand(pool: &SqlitePool, name: Option<&str>) {
    let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) else {
        return;
    };

    if let Err(error) = add_brand(pool, name).await {
        tracing::warn!(?error, brand = name, "could not remember the brand");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote(json: &str) -> RemoteFilament {
        serde_json::from_str(json).expect("valid fixture")
    }

    #[test]
    fn normalises_colour_encodings() {
        assert_eq!(normalize_color("FFFFFF").as_deref(), Some("#ffffff"));
        assert_eq!(normalize_color("#AbCdEf").as_deref(), Some("#abcdef"));
        assert_eq!(
            normalize_color("e72f1dff").as_deref(),
            Some("#e72f1d"),
            "alpha channel is dropped"
        );
        assert_eq!(
            normalize_color("000000"),
            None,
            "black placeholder is not a colour"
        );
        assert_eq!(normalize_color("abc"), None);
        assert_eq!(normalize_color(""), None);
    }

    #[test]
    fn flattens_a_provider_record() {
        let hit = remote(
            r#"{"id":"abc","manufacturer":" SUNLU ","name":"PLA+ Black","material":"pla",
                "weight":1000.0,"diameter":1.75,"color_hex":"1A1A1A","finish":"matte",
                "extruder_temp":210,"bed_temp":60}"#,
        )
        .to_hit("ofd")
        .expect("identifiable record");

        assert_eq!(hit.id, "ofd:abc", "ids are namespaced by source");
        assert_eq!(hit.manufacturer, "SUNLU");
        assert_eq!(hit.material, "PLA");
        assert_eq!(hit.variant.as_deref(), Some("Matte"));
        assert_eq!(hit.color_hex.as_deref(), Some("#1a1a1a"));
        assert_eq!(hit.weight_g, Some(1000));
        assert_eq!(hit.diameter_mm, Some(1.75));
        assert_eq!(hit.extruder_temp, Some(210));
        assert_eq!(hit.bed_temp, Some(60));
    }

    #[test]
    fn infers_a_missing_material_from_the_product_name() {
        let hit =
            remote(r#"{"id":"x","manufacturer":"SUNLU","name":"PLA+ Black","material":"UNKNOWN"}"#)
                .to_hit("ofd")
                .expect("the name identifies the material");

        assert_eq!(hit.material, "PLA+");
        assert!(
            hit.color_name.is_none(),
            "the colour is derived when searching, not stored"
        );
    }

    #[test]
    fn rejects_records_that_cannot_be_identified() {
        assert!(remote(r#"{"id":"x","manufacturer":"","material":"PLA"}"#)
            .to_hit("ofd")
            .is_none());
        assert!(
            remote(r#"{"id":"","manufacturer":"ACME","material":"PLA"}"#)
                .to_hit("ofd")
                .is_none()
        );
        assert!(
            remote(r#"{"id":"x","manufacturer":"ACME","material":"  "}"#)
                .to_hit("ofd")
                .is_none()
        );
    }

    #[test]
    fn escapes_like_wildcards() {
        assert_eq!(like_term("50%"), "%50\\%%");
        assert_eq!(like_term("a_b"), "%a\\_b%");
        assert_eq!(like_term("pla"), "%pla%");
    }
}
