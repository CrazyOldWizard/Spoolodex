mod common;

use axum::http::StatusCode;
use common::TestApp;

/// The catalogue is normally filled by a network sync; tests insert rows
/// directly so they never reach the providers.
async fn seed(app: &TestApp) {
    sqlx::query(
        "INSERT INTO catalog_filaments
            (id, source, manufacturer, material, variant, name, color_hex, weight_g, diameter_mm)
         VALUES ('spoolman:a', 'spoolman', 'SUNLU', 'PLA', 'Matte', 'PLA+ Black', '#1a1a1a', 1000, 1.75)",
    )
    .execute(app.pool())
    .await
    .expect("seed spoolman row");

    sqlx::query(
        "INSERT INTO catalog_filaments
            (id, source, manufacturer, material, variant, name, color_hex, weight_g, diameter_mm)
         VALUES ('ofd:b', 'ofd', 'Prusament', 'PETG', NULL, 'Galaxy Black', '#1c1c1c', 1000, 1.75)",
    )
    .execute(app.pool())
    .await
    .expect("seed ofd row");
}

#[tokio::test]
async fn catalog_search_narrows_with_every_term() {
    let app = TestApp::new().await;
    seed(&app).await;

    let (status, body) = app.get("/api/catalog/search?q=sunlu").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 1, "one brand match: {body}");
    assert_eq!(body["results"][0]["manufacturer"], "SUNLU");
    assert_eq!(body["results"][0]["color_hex"], "#1a1a1a");
    assert_eq!(
        body["results"][0]["color_name"], "Black",
        "the material is taken out of the product name"
    );

    let (_, body) = app.get("/api/catalog/search?q=sunlu+matte").await;
    assert_eq!(body["count"], 1, "sub-type is searchable");

    let (_, body) = app.get("/api/catalog/search?q=sunlu+petg").await;
    assert_eq!(body["count"], 0, "terms are ANDed, not ORed");

    let (_, body) = app.get("/api/catalog/search?q=prusament").await;
    assert_eq!(body["count"], 1);
    assert_eq!(body["results"][0]["source"], "ofd");

    app.cleanup().await;
}

#[tokio::test]
async fn catalog_search_ignores_an_empty_query() {
    let app = TestApp::new().await;
    seed(&app).await;

    let (status, body) = app.get("/api/catalog/search?q=").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 0);

    app.cleanup().await;
}

#[tokio::test]
async fn brands_merge_catalogue_user_and_spool_entries() {
    let app = TestApp::new().await;
    seed(&app).await;
    app.post(
        "/api/spools",
        serde_json::json!({ "material": "ASA", "brand": "Polymaker" }),
    )
    .await;

    let (status, body) = app
        .post("/api/brands", serde_json::json!({ "name": "Filament PM" }))
        .await;
    assert_eq!(status, StatusCode::CREATED, "a new brand is created");
    assert_eq!(body["created"], true);

    let (_, body) = app.get("/api/catalog/brands").await;
    let brands: Vec<String> = body["brands"]
        .as_array()
        .expect("brands array")
        .iter()
        .map(|v| v.as_str().unwrap_or_default().to_string())
        .collect();

    for expected in ["SUNLU", "Prusament", "Polymaker", "Filament PM"] {
        assert!(
            brands.contains(&expected.to_string()),
            "missing {expected}: {brands:?}"
        );
    }

    // Adding it twice is not an error, it just does not duplicate.
    let (status, body) = app
        .post("/api/brands", serde_json::json!({ "name": "filament pm" }))
        .await;
    assert_eq!(status, StatusCode::OK, "case-insensitive duplicate");
    assert_eq!(body["created"], false);

    app.cleanup().await;
}

#[tokio::test]
async fn a_brand_typed_on_a_spool_is_remembered() {
    let app = TestApp::new().await;

    app.post(
        "/api/spools",
        serde_json::json!({ "material": "PLA", "brand": "Filament PM" }),
    )
    .await;

    let (status, body) = app.get("/api/catalog/brands").await;
    assert_eq!(status, StatusCode::OK);
    let brands: Vec<String> = body["brands"]
        .as_array()
        .expect("brands array")
        .iter()
        .map(|v| v.as_str().unwrap_or_default().to_string())
        .collect();
    assert!(
        brands.iter().any(|brand| brand == "Filament PM"),
        "the typed brand joins the list: {brands:?}"
    );

    // Editing a spool remembers the new brand too, and a different case must
    // not add a second entry.
    let (_, created) = app
        .post(
            "/api/spools",
            serde_json::json!({ "material": "PETG", "brand": "Overture" }),
        )
        .await;
    let code = created["short_code"].as_str().expect("short_code");
    app.patch(
        &format!("/api/spools/{code}"),
        serde_json::json!({ "brand": "filament pm" }),
    )
    .await;

    let (_, body) = app.get("/api/catalog/brands").await;
    let count = body["brands"]
        .as_array()
        .expect("brands array")
        .iter()
        .filter(|brand| {
            brand
                .as_str()
                .is_some_and(|name| name.eq_ignore_ascii_case("filament pm"))
        })
        .count();
    assert_eq!(count, 1, "case variants are one brand");

    app.cleanup().await;
}

#[tokio::test]
async fn variants_come_from_the_catalogue_and_from_spools() {
    let app = TestApp::new().await;
    seed(&app).await;
    app.post(
        "/api/spools",
        serde_json::json!({ "material": "PLA", "variant": "silk" }),
    )
    .await;

    let (status, body) = app.get("/api/catalog/variants").await;
    assert_eq!(status, StatusCode::OK);

    let variants: Vec<String> = body["variants"]
        .as_array()
        .expect("variants array")
        .iter()
        .map(|v| v.as_str().unwrap_or_default().to_string())
        .collect();

    assert!(
        variants.contains(&"Matte".to_string()),
        "from the catalogue"
    );
    assert!(
        variants.contains(&"Silk".to_string()),
        "from a spool, title-cased"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn a_spool_keeps_its_subtype_and_becomes_searchable() {
    let app = TestApp::new().await;

    let (status, body) = app
        .post(
            "/api/spools",
            serde_json::json!({ "material": "PLA", "variant": "matte" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["variant"], "Matte", "normalised on the way in");

    // The sub-type is part of the full-text index, so it can be searched.
    let (_, page, _) = app.get_raw("/spools?q=matte").await;
    assert!(
        page.contains("SP-0001"),
        "search finds the spool by sub-type"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn the_manual_form_is_reachable_without_javascript() {
    let app = TestApp::new().await;
    app.spool("PLA", "Red").await;

    let (status, body, _) = app.get_raw("/spools").await;
    assert_eq!(status, StatusCode::OK);

    // Tabs are a JS nicety. The form itself must be in the raw document, or a
    // browser without JavaScript could never add a spool.
    assert!(
        !body.contains("data-panel=\"manual\" hidden"),
        "the manual panel must not be hidden before JS runs"
    );
    assert!(body.contains("action=\"/spools/new\""));

    app.cleanup().await;
}

#[tokio::test]
async fn the_add_form_offers_catalogue_and_swatches() {
    let app = TestApp::new().await;
    seed(&app).await;

    let (status, body, _) = app.get_raw("/spools").await;
    assert_eq!(status, StatusCode::OK);

    assert!(body.contains("data-panel=\"catalogue\""), "catalogue tab");
    assert!(
        body.contains("id=\"catalog-input\""),
        "catalogue search box"
    );
    assert!(body.contains("class=\"swatch-btn\""), "colour swatches");
    assert!(body.contains("name=\"variant\""), "sub-type field");
    assert!(body.contains("id=\"color-hex\""), "exact colour picker");
    assert!(body.contains("id=\"brand-options\""), "brand suggestions");
    assert!(body.contains("SUNLU"), "catalogue brands prefilled");

    app.cleanup().await;
}
