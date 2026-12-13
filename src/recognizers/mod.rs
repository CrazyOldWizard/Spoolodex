//! Turning a photo or a barcode into suggested spool fields.
//!
//! `PhotoRecognizer` is the seam for swapping vision providers; barcode lookup
//! is a separate pipeline because it does not involve an image at all.

pub mod barcode;
pub mod vision;

use crate::error::AppResult;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::future::Future;
use std::pin::Pin;

/// One candidate the user can accept or edit. Every field is optional because
/// recognition is best-effort.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Suggestion {
    /// Where this came from, e.g. `open-food-facts`, `upcitemdb`, `openai`.
    pub source: String,
    pub brand: Option<String>,
    pub material: Option<String>,
    pub color_name: Option<String>,
    pub color_hex: Option<String>,
    pub weight_grams: Option<i64>,
    /// Human-readable product name.
    pub name: Option<String>,
    pub image_url: Option<String>,
}

impl Suggestion {
    pub fn new(source: impl Into<String>) -> Self {
        Self {
            source: source.into(),
            ..Default::default()
        }
    }

    /// Drop candidates that carry no useful field.
    pub fn is_useful(&self) -> bool {
        self.brand.is_some()
            || self.material.is_some()
            || self.color_name.is_some()
            || self.name.is_some()
            || self.image_url.is_some()
    }

    pub fn clean(mut self) -> Self {
        fn tidy(value: Option<String>) -> Option<String> {
            value
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty() && !is_placeholder(v))
        }
        self.brand = tidy(self.brand);
        self.material = tidy(self.material).map(|m| m.to_ascii_uppercase());
        self.color_name = tidy(self.color_name);
        self.color_hex = tidy(self.color_hex);
        self.name = tidy(self.name);
        self.image_url = tidy(self.image_url);

        // A provider that did not name the material often names it in the
        // product ("PLA+ Black"), which is better than leaving it blank.
        if self.material.is_none() {
            let haystack = [self.name.as_deref(), self.color_name.as_deref()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ");
            self.material = crate::filament::infer_material(&haystack).map(str::to_string);
        }

        self
    }
}

/// Providers fill gaps with words rather than omitting the field. Leaving those
/// in would let a candidate look useful when it carries nothing real.
fn is_placeholder(value: &str) -> bool {
    matches!(
        value.to_ascii_lowercase().as_str(),
        "n/a" | "na" | "none" | "null" | "unknown" | "not available" | "-" | "--"
    )
}

pub struct PhotoInput {
    pub bytes: Vec<u8>,
    pub mime: String,
}

pub type RecognizerFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Implemented by each vision provider. Boxed futures keep the trait
/// object-safe so the provider can be chosen at runtime from config.
pub trait PhotoRecognizer: Send + Sync {
    fn source(&self) -> &'static str;

    fn recognize<'a>(
        &'a self,
        input: PhotoInput,
    ) -> RecognizerFuture<'a, Result<Vec<Suggestion>, String>>;
}

// ---------- cache ----------

pub async fn cached(
    pool: &SqlitePool,
    key: &str,
    window: &str,
) -> AppResult<Option<Vec<Suggestion>>> {
    let payload: Option<String> = sqlx::query_scalar(
        "SELECT payload FROM lookup_cache
         WHERE key = ? AND fetched_at > datetime('now', ?)",
    )
    .bind(key)
    .bind(window)
    .fetch_optional(pool)
    .await?;

    Ok(payload.and_then(|text| serde_json::from_str(&text).ok()))
}

pub async fn store_cache(pool: &SqlitePool, key: &str, items: &[Suggestion]) -> AppResult<()> {
    let payload = serde_json::to_string(items)?;
    sqlx::query(
        "INSERT INTO lookup_cache (key, payload, fetched_at)
         VALUES (?, ?, datetime('now'))
         ON CONFLICT(key) DO UPDATE SET
             payload = excluded.payload,
             fetched_at = excluded.fetched_at",
    )
    .bind(key)
    .bind(payload)
    .execute(pool)
    .await?;

    Ok(())
}

pub fn barcode_cache_key(code: &str) -> String {
    format!("barcode:{code}")
}

/// Normalise a scanned barcode: retail codes are 8-14 digits. Anything with
/// other characters, or an implausible length, is not worth a lookup.
pub fn normalize_barcode(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let all_digits = !trimmed.is_empty() && trimmed.chars().all(|c| c.is_ascii_digit());
    (all_digits && (8..=14).contains(&trimmed.len())).then(|| trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::Suggestion;

    #[test]
    fn placeholder_values_are_dropped() {
        let cleaned = Suggestion {
            source: "upcitemdb".to_string(),
            brand: Some("N/A".to_string()),
            color_name: Some("   ".to_string()),
            name: Some("unknown".to_string()),
            ..Default::default()
        }
        .clean();

        assert!(
            cleaned.brand.is_none(),
            "placeholder brand must not survive"
        );
        assert!(cleaned.color_name.is_none(), "blank values are dropped");
        assert!(cleaned.name.is_none(), "placeholder name must not survive");
        assert!(
            !cleaned.is_useful(),
            "a candidate holding only placeholders is not worth showing"
        );
    }

    #[test]
    fn real_values_survive_cleaning() {
        let cleaned = Suggestion {
            source: "open-food-facts".to_string(),
            brand: Some(" Sunlu ".to_string()),
            material: Some("pla".to_string()),
            ..Default::default()
        }
        .clean();

        assert_eq!(cleaned.brand.as_deref(), Some("Sunlu"));
        assert_eq!(cleaned.material.as_deref(), Some("PLA"));
        assert!(cleaned.is_useful());
    }
}
