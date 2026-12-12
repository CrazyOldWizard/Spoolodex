mod common;

use axum::http::StatusCode;
use common::TestApp;
use serde_json::json;

#[tokio::test]
async fn creates_spool_with_generated_code_and_normalised_fields() {
    let app = TestApp::new().await;

    let (status, body) = app
        .post(
            "/api/spools",
            json!({
                "material": "pla",
                "brand": "Prusament",
                "color_name": "Galaxy Black",
                "color_hex": "f0a"
            }),
        )
        .await;

    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["short_code"], "SP-0001");
    assert_eq!(body["material"], "PLA");
    assert_eq!(body["color_hex"], "#ff00aa", "3-digit hex is expanded");

    let (status, body) = app.post("/api/spools", json!({ "material": "PETG" })).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["short_code"], "SP-0002", "codes increment");

    app.cleanup().await;
}

#[tokio::test]
async fn rejects_spool_without_material_and_bad_hex() {
    let app = TestApp::new().await;

    let (status, body) = app.post("/api/spools", json!({ "material": "  " })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("material"));

    let (status, _) = app
        .post(
            "/api/spools",
            json!({ "material": "PLA", "color_hex": "zzzzzz" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    app.cleanup().await;
}

#[tokio::test]
async fn duplicate_short_code_conflicts() {
    let app = TestApp::new().await;

    let (status, _) = app
        .post(
            "/api/spools",
            json!({ "material": "PLA", "short_code": "SP-0500" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, _) = app
        .post(
            "/api/spools",
            json!({ "material": "PLA", "short_code": "SP-0500" }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    app.cleanup().await;
}

#[tokio::test]
async fn fetches_by_code_case_insensitively() {
    let app = TestApp::new().await;
    let code = app.spool("PLA", "Red").await;

    let (status, body) = app
        .get(&format!("/api/spools/{}", code.to_lowercase()))
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["short_code"], code);

    let (status, _) = app.get("/api/spools/SP-9999").await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    app.cleanup().await;
}

#[tokio::test]
async fn lists_and_filters_spools() {
    let app = TestApp::new().await;
    app.spool("PLA", "Red").await;
    app.spool("PETG", "Clear").await;

    let (status, body) = app.get("/api/spools").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 2);

    let (_, body) = app.get("/api/spools?material=petg").await;
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert_eq!(body[0]["material"], "PETG");

    let (_, body) = app.get("/api/spools?q=clear").await;
    assert_eq!(body.as_array().unwrap().len(), 1);

    app.cleanup().await;
}

#[tokio::test]
async fn patches_only_the_fields_provided() {
    let app = TestApp::new().await;
    let code = app.spool("PLA", "Red").await;

    let (status, body) = app
        .patch(
            &format!("/api/spools/{code}"),
            json!({ "brand": "Overture" }),
        )
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["brand"], "Overture");
    assert_eq!(body["color_name"], "Red", "untouched fields survive");

    app.cleanup().await;
}

#[tokio::test]
async fn moves_spool_and_records_history() {
    let app = TestApp::new().await;
    let code = app.spool("PLA", "Red").await;
    let bin = app.location("Bin A1", "bin").await;

    let (status, body) = app
        .post(
            &format!("/api/spools/{code}/move"),
            json!({ "to_location": bin }),
        )
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["location_code"], bin);

    let (status, body) = app.get(&format!("/api/spools/{code}/history")).await;
    assert_eq!(status, StatusCode::OK);
    let movements = body["movements"].as_array().unwrap();
    assert_eq!(movements.len(), 1, "one move recorded");
    assert_eq!(movements[0]["source"], "web");

    app.cleanup().await;
}

#[tokio::test]
async fn deletes_spool() {
    let app = TestApp::new().await;
    let code = app.spool("PLA", "Red").await;

    let (status, _) = app.delete(&format!("/api/spools/{code}")).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, _) = app.get(&format!("/api/spools/{code}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    app.cleanup().await;
}

#[tokio::test]
async fn a_spool_can_be_retired_and_restored_over_the_api() {
    let app = TestApp::new().await;
    let code = app.spool("PLA", "Grey").await;

    let (status, body) = app
        .post(&format!("/api/spools/{code}/retire"), json!({}))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body["retired_at"].is_string(),
        "a retired timestamp comes back"
    );

    let (_, live) = app.get("/api/spools").await;
    assert!(
        live.as_array().expect("list").is_empty(),
        "hidden from the live list"
    );

    let (status, body) = app
        .post(&format!("/api/spools/{code}/restore"), json!({}))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["retired_at"].is_null());

    let (_, live) = app.get("/api/spools").await;
    assert_eq!(live.as_array().expect("list").len(), 1, "back in the list");

    app.cleanup().await;
}
