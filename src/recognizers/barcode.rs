//! Barcode lookup against free, keyless-or-trial services.
//!
//! Both providers are best-effort: a 404, a rate limit, or a network blip for
//! one source must not stop the other from being tried.

use super::Suggestion;
use reqwest::Client;
use serde::Deserialize;
use std::time::Duration;

const PROVIDER_TIMEOUT: Duration = Duration::from_secs(8);

fn client() -> Client {
    Client::builder()
        .timeout(PROVIDER_TIMEOUT)
        .user_agent(concat!("Spoolodex/", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_default()
}

/// Ask every enabled provider, in order, and return whatever came back.
pub async fn lookup(code: &str) -> Vec<Suggestion> {
    let client = client();
    let mut found = Vec::new();

    match open_food_facts(&client, code).await {
        Ok(Some(suggestion)) => found.push(suggestion.clean()),
        Ok(None) => {}
        Err(error) => tracing::debug!(%code, %error, "open food facts lookup failed"),
    }

    match upcitemdb(&client, code).await {
        Ok(Some(suggestion)) => found.push(suggestion.clean()),
        Ok(None) => {}
        Err(error) => tracing::debug!(%code, %error, "upcitemdb lookup failed"),
    }

    found.retain(Suggestion::is_useful);
    found
}

#[derive(Debug, Deserialize)]
struct OffResponse {
    #[serde(default)]
    status: serde_json::Value,
    #[serde(default)]
    product: Option<OffProduct>,
}

#[derive(Debug, Deserialize)]
struct OffProduct {
    #[serde(default)]
    brands: Option<String>,
    #[serde(default)]
    product_name: Option<String>,
    #[serde(default)]
    generic_name: Option<String>,
    #[serde(default)]
    image_url: Option<String>,
    #[serde(default)]
    quantity: Option<String>,
}

async fn open_food_facts(client: &Client, code: &str) -> Result<Option<Suggestion>, String> {
    let url = format!("https://world.openfoodfacts.org/api/v2/product/{code}.json");
    let response = client.get(url).send().await.map_err(|e| e.to_string())?;

    if !response.status().is_success() {
        return Ok(None);
    }

    let body: OffResponse = response.json().await.map_err(|e| e.to_string())?;

    // `status` is 1 (or "success") when the product exists.
    let found = match &body.status {
        serde_json::Value::Number(n) => n.as_i64() == Some(1),
        serde_json::Value::String(s) => s == "success" || s == "1",
        _ => false,
    };
    if !found {
        return Ok(None);
    }

    let Some(product) = body.product else {
        return Ok(None);
    };

    let mut suggestion = Suggestion::new("open-food-facts");
    suggestion.brand = product.brands;
    suggestion.name = product
        .product_name
        .filter(|n| !n.trim().is_empty())
        .or(product.generic_name);
    suggestion.image_url = product.image_url;
    suggestion.weight_grams = product.quantity.as_deref().and_then(grams_from_quantity);

    Ok(Some(suggestion))
}

#[derive(Debug, Deserialize)]
struct UpcResponse {
    #[serde(default)]
    code: String,
    #[serde(default)]
    items: Vec<UpcItem>,
}

#[derive(Debug, Deserialize)]
struct UpcItem {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    brand: Option<String>,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    size: Option<String>,
    #[serde(default)]
    images: Vec<String>,
}

async fn upcitemdb(client: &Client, code: &str) -> Result<Option<Suggestion>, String> {
    // The trial endpoint needs no key but is heavily rate limited; caching and
    // the graceful give-up in `lookup` cover that.
    let url = format!("https://api.upcitemdb.com/prod/trial/lookup?upc={code}");
    let response = client.get(url).send().await.map_err(|e| e.to_string())?;

    if !response.status().is_success() {
        return Ok(None);
    }

    let body: UpcResponse = response.json().await.map_err(|e| e.to_string())?;
    if body.code != "OK" {
        return Ok(None);
    }

    let Some(item) = body.items.into_iter().next() else {
        return Ok(None);
    };

    let mut suggestion = Suggestion::new("upcitemdb");
    suggestion.brand = item.brand;
    suggestion.name = item.title;
    suggestion.color_name = item.color;
    suggestion.image_url = item.images.into_iter().next();
    suggestion.weight_grams = item.size.as_deref().and_then(grams_from_quantity);

    Ok(Some(suggestion))
}

/// "1 kg" / "750 g" / "1.75oz" -> grams, best effort.
fn grams_from_quantity(raw: &str) -> Option<i64> {
    let text = raw.trim().to_ascii_lowercase();
    let number: String = text
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let value: f64 = number.parse().ok()?;

    let grams = if text.contains("kg") {
        value * 1000.0
    } else if text.contains("lb") {
        value * 453.592
    } else if text.contains("oz") {
        value * 28.3495
    } else {
        value
    };

    (grams > 0.0 && grams < 100_000.0).then(|| grams.round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_weights_in_several_units() {
        assert_eq!(grams_from_quantity("1 kg"), Some(1000));
        assert_eq!(grams_from_quantity("750 g"), Some(750));
        assert_eq!(grams_from_quantity("1.75oz"), Some(50));
        assert_eq!(grams_from_quantity(""), None);
        assert_eq!(grams_from_quantity("spool"), None);
    }
}
