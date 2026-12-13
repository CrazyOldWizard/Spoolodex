mod common;

use axum::http::StatusCode;
use common::TestApp;
use serde_json::{json, Value};

async fn ask(app: &TestApp, text: &str) -> Value {
    let (status, body) = app.post("/api/query", json!({ "text": text })).await;
    assert_eq!(status, StatusCode::OK, "query failed: {body}");
    body
}

/// Two red PLA-ish spools and one PETG, spread over two bins.
async fn seed(app: &TestApp) -> (String, String) {
    let bin_a = app.location("Bin A1", "bin").await;
    let bin_b = app.location("Bin B2", "bin").await;

    let (_, red) = app
        .post(
            "/api/spools",
            json!({ "material": "PLA", "brand": "Polymaker", "color_name": "Red", "location": bin_a }),
        )
        .await;
    let red_code = red["short_code"].as_str().unwrap().to_string();

    app.post(
        "/api/spools",
        json!({ "material": "PLA", "brand": "Prusament", "color_name": "Galaxy Black", "location": bin_b }),
    )
    .await;
    app.post(
        "/api/spools",
        json!({ "material": "PETG", "color_name": "Clear" }),
    )
    .await;

    (red_code, bin_b)
}

#[tokio::test]
async fn answers_what_bins_have_red_pla() {
    let app = TestApp::new().await;
    seed(&app).await;

    let body = ask(&app, "what bins have red PLA").await;

    assert_eq!(body["intent"], "what_bins_have");
    let answer = body["answer"].as_str().unwrap();
    assert!(answer.contains("Polymaker Red PLA"), "answer: {answer}");
    assert!(answer.contains("Bin A1"), "answer: {answer}");
    assert!(
        !answer.contains("Galaxy Black"),
        "must not list the black spool: {answer}"
    );

    // The matched spools travel with the answer for the UI to render.
    assert_eq!(body["spools"].as_array().unwrap().len(), 1);

    app.cleanup().await;
}

#[tokio::test]
async fn answers_where_is_a_material() {
    let app = TestApp::new().await;
    seed(&app).await;

    let body = ask(&app, "where is the PETG").await;

    assert_eq!(body["intent"], "where_is");
    let answer = body["answer"].as_str().unwrap();
    assert!(answer.contains("PETG"), "answer: {answer}");
    assert!(
        answer.contains("not in any bin"),
        "unassigned spools are stated plainly: {answer}"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn answers_what_is_in_a_bin() {
    let app = TestApp::new().await;
    let (_, bin_b) = seed(&app).await;

    let body = ask(&app, &format!("what is in {bin_b}")).await;

    assert_eq!(body["intent"], "what_is_in");
    let answer = body["answer"].as_str().unwrap();
    assert!(answer.contains("Galaxy Black"), "answer: {answer}");
    assert!(answer.contains("Bin B2"), "answer: {answer}");

    app.cleanup().await;
}

#[tokio::test]
async fn answers_how_many_of_a_material() {
    let app = TestApp::new().await;
    seed(&app).await;

    let body = ask(&app, "how many PLA spools").await;

    assert_eq!(body["intent"], "how_many");
    assert!(
        body["answer"].as_str().unwrap().contains("2 PLA spools"),
        "answer: {}",
        body["answer"]
    );

    app.cleanup().await;
}

#[tokio::test]
async fn counts_everything() {
    let app = TestApp::new().await;
    seed(&app).await;

    let body = ask(&app, "how many spools").await;

    assert_eq!(body["intent"], "count_all");
    let answer = body["answer"].as_str().unwrap();
    assert!(answer.contains("3 spools"), "answer: {answer}");
    assert!(answer.contains("1"), "mentions the unassigned count");

    app.cleanup().await;
}

#[tokio::test]
async fn lists_unassigned_spools() {
    let app = TestApp::new().await;
    seed(&app).await;

    let body = ask(&app, "which spools are unassigned").await;

    assert_eq!(body["intent"], "unassigned");
    let answer = body["answer"].as_str().unwrap();
    assert!(answer.contains("Clear PETG"), "answer: {answer}");
    assert!(!answer.contains("Polymaker"), "answer: {answer}");

    app.cleanup().await;
}

#[tokio::test]
async fn free_text_falls_back_to_a_search() {
    let app = TestApp::new().await;
    seed(&app).await;

    let body = ask(&app, "red PLA").await;

    assert_eq!(body["intent"], "list");
    assert_eq!(body["spools"].as_array().unwrap().len(), 1);

    app.cleanup().await;
}

#[tokio::test]
async fn where_is_understands_a_colour_that_is_only_a_hex() {
    let app = TestApp::new().await;
    let bin = app.location("Bin A1", "bin").await;
    app.post(
        "/api/spools",
        json!({ "material": "PLA", "color_hex": "#c62828", "location": bin }),
    )
    .await;

    let body = ask(&app, "where is the red pla").await;
    assert_eq!(body["intent"], "where_is");
    assert_eq!(
        body["spools"].as_array().unwrap().len(),
        1,
        "the colour word matches the stored hex"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn an_unparsed_question_leaves_something_to_search() {
    let app = TestApp::new().await;
    seed(&app).await;

    // A brand and a colour name, but no material, colour word or code: the
    // parser cannot turn it into a question...
    let body = ask(&app, "prusament galaxy").await;
    assert_eq!(body["intent"], "unknown");
    assert!(body["spools"].as_array().unwrap().is_empty());

    // ...but the same words work as a plain search, which is the fallback the
    // box makes on that intent.
    let (status, found) = app.get("/api/spools?q=prusament%20galaxy").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(found.as_array().unwrap().len(), 1);

    app.cleanup().await;
}

#[tokio::test]
async fn unknown_phrasing_gets_guidance_not_an_error() {
    let app = TestApp::new().await;

    let body = ask(&app, "hmm").await;

    assert_eq!(body["intent"], "unknown");
    assert!(body["answer"].as_str().unwrap().contains("Try"));

    app.cleanup().await;
}

#[tokio::test]
async fn move_by_voice_relocates_the_spool() {
    let app = TestApp::new().await;
    let (red_code, bin_b) = seed(&app).await;

    let body = ask(&app, &format!("move {red_code} to {bin_b}")).await;

    assert_eq!(body["intent"], "move");
    assert!(
        body["answer"].as_str().unwrap().contains("Moved"),
        "answer: {}",
        body["answer"]
    );

    // The database agrees.
    let (status, spool) = app.get(&format!("/api/spools/{red_code}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(spool["location_code"], bin_b);

    // And it is recorded as a voice-sourced movement.
    let (_, history) = app.get(&format!("/api/spools/{red_code}/history")).await;
    assert_eq!(history["movements"][0]["source"], "voice");

    app.cleanup().await;
}

#[tokio::test]
async fn move_without_a_target_explains_itself() {
    let app = TestApp::new().await;
    let (red_code, _) = seed(&app).await;

    let body = ask(&app, &format!("move {red_code}")).await;

    assert_eq!(body["intent"], "move");
    assert!(body["answer"].as_str().unwrap().contains("Say it as"));

    app.cleanup().await;
}

#[tokio::test]
async fn empty_question_is_handled() {
    let app = TestApp::new().await;

    let body = ask(&app, "").await;

    assert_eq!(body["intent"], "unknown");
    assert!(!body["answer"].as_str().unwrap().is_empty());

    app.cleanup().await;
}

#[tokio::test]
async fn scan_page_offers_the_mic() {
    let app = TestApp::new().await;

    let (status, body, _) = app.get_raw("/scan").await;

    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("id=\"mic-btn\""));
    assert!(body.contains("/static/voice.js"));

    app.cleanup().await;
}
