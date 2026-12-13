mod common;

use axum::http::StatusCode;
use common::TestApp;
use serde_json::json;

#[tokio::test]
async fn full_text_search_matches_prefixes() {
    let app = TestApp::new().await;
    app.post(
        "/api/spools",
        json!({ "material": "PLA", "brand": "Prusament", "color_name": "Galaxy Black" }),
    )
    .await;
    app.post(
        "/api/spools",
        json!({ "material": "PETG", "brand": "Overture", "color_name": "Clear" }),
    )
    .await;

    // "prus" is a prefix of "Prusament" — LIKE would also match, but FTS does not
    // need a leading wildcard, which is the point.
    let (status, body) = app.get("/api/spools?q=prus").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert_eq!(body[0]["brand"], "Prusament");

    let (_, body) = app.get("/api/spools?q=galax").await;
    assert_eq!(body.as_array().unwrap().len(), 1);

    app.cleanup().await;
}

#[tokio::test]
async fn search_requires_all_terms() {
    let app = TestApp::new().await;
    app.post(
        "/api/spools",
        json!({ "material": "PLA", "color_name": "Red" }),
    )
    .await;
    app.post(
        "/api/spools",
        json!({ "material": "PETG", "color_name": "Red" }),
    )
    .await;

    let (_, body) = app.get("/api/spools?q=red%20PETG").await;
    let results = body.as_array().unwrap();
    assert_eq!(results.len(), 1, "terms are ANDed");
    assert_eq!(results[0]["material"], "PETG");

    app.cleanup().await;
}

#[tokio::test]
async fn search_still_finds_short_codes_and_barcodes() {
    let app = TestApp::new().await;
    let code = app.spool("PLA", "Red").await;

    // short_code is not in the FTS index, so this exercises the fallback path.
    let (status, body) = app.get(&format!("/api/spools?q={code}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert_eq!(body[0]["short_code"], code);

    app.cleanup().await;
}

#[tokio::test]
async fn the_spools_page_exposes_the_hooks_live_search_needs() {
    let app = TestApp::new().await;
    app.spool("PLA", "Red").await;

    let (status, body, _) = app.get_raw("/spools").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("data-retired=\"false\""),
        "the script knows which list it is filtering"
    );
    assert!(body.contains("id=\"spool-table\""));
    assert!(body.contains("id=\"spool-rows\""));
    assert!(body.contains("id=\"spool-count\""));
    assert!(body.contains("/static/search.js"));

    app.cleanup().await;
}

#[tokio::test]
async fn a_search_with_no_matches_still_renders_a_table_for_live_search() {
    let app = TestApp::new().await;
    app.spool("PLA", "Red").await;

    let (status, body, _) = app.get_raw("/spools?q=zzzznotathing").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("No spools match that search."));
    assert!(
        body.contains("id=\"spool-table\" hidden"),
        "an empty table would leave nothing for the next keystroke to fill"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn colour_names_find_spools_that_only_have_a_hex() {
    let app = TestApp::new().await;
    app.post(
        "/api/spools",
        json!({ "material": "PLA", "color_hex": "#b3202a" }),
    )
    .await;
    app.post(
        "/api/spools",
        json!({ "material": "PLA", "color_hex": "#1565c0" }),
    )
    .await;

    // Neither spool has a colour name, so the text index cannot answer this.
    let (status, body) = app.get("/api/spools?q=red").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert_eq!(body[0]["color_hex"], "#b3202a");

    let (_, body) = app.get("/api/spools?q=blue").await;
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert_eq!(body[0]["color_hex"], "#1565c0");

    app.cleanup().await;
}

#[tokio::test]
async fn shades_answer_their_family_word() {
    let app = TestApp::new().await;
    app.post(
        "/api/spools",
        json!({ "material": "PLA", "color_name": "Maroon", "color_hex": "#800000" }),
    )
    .await;
    app.post(
        "/api/spools",
        json!({ "material": "PLA", "color_hex": "#c62828" }),
    )
    .await;

    let (_, body) = app.get("/api/spools?q=red").await;
    assert_eq!(body.as_array().unwrap().len(), 2, "both shades are red");

    // A specific shade keeps its meaning: maroon is not every red.
    let (_, body) = app.get("/api/spools?q=maroon").await;
    assert_eq!(body.as_array().unwrap().len(), 1);

    app.cleanup().await;
}

#[tokio::test]
async fn a_colour_word_respects_the_rest_of_the_query() {
    let app = TestApp::new().await;
    app.post(
        "/api/spools",
        json!({ "material": "PLA", "color_hex": "#c62828" }),
    )
    .await;
    app.post(
        "/api/spools",
        json!({ "material": "PETG", "color_hex": "#c62828" }),
    )
    .await;

    let (_, body) = app.get("/api/spools?q=red%20PETG").await;
    let results = body.as_array().unwrap();
    assert_eq!(
        results.len(),
        1,
        "colour matching must not drop the material"
    );
    assert_eq!(results[0]["material"], "PETG");

    app.cleanup().await;
}

#[tokio::test]
async fn an_intensity_word_does_not_hide_a_shade() {
    let app = TestApp::new().await;
    app.post(
        "/api/spools",
        json!({ "material": "PLA", "color_hex": "#800000" }),
    )
    .await;

    let (_, body) = app.get("/api/spools?q=dark%20red").await;
    assert_eq!(
        body.as_array().unwrap().len(),
        1,
        "\"dark\" sharpens the colour rather than filtering on the word"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn search_returns_nothing_for_junk() {
    let app = TestApp::new().await;
    app.spool("PLA", "Red").await;

    let (status, body) = app.get("/api/spools?q=zzzznotathing").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 0);

    app.cleanup().await;
}

#[tokio::test]
async fn search_survives_quotes_and_operators() {
    let app = TestApp::new().await;
    app.spool("PLA", "Red").await;

    // A raw quote or FTS operator must not become a syntax error.
    for q in ["%22red%22", "red*", "AND", "NEAR(", "%3B%20DROP"] {
        let (status, _) = app.get(&format!("/api/spools?q={q}")).await;
        assert_eq!(status, StatusCode::OK, "query {q} should not error");
    }

    app.cleanup().await;
}

#[tokio::test]
async fn index_follows_updates() {
    let app = TestApp::new().await;
    let code = app.spool("PLA", "Red").await;

    let (_, body) = app.get("/api/spools?q=overture").await;
    assert_eq!(body.as_array().unwrap().len(), 0);

    app.patch(
        &format!("/api/spools/{code}"),
        json!({ "brand": "Overture" }),
    )
    .await;

    let (_, body) = app.get("/api/spools?q=overture").await;
    assert_eq!(body.as_array().unwrap().len(), 1, "new terms are indexed");

    app.cleanup().await;
}

#[tokio::test]
async fn index_follows_deletes() {
    let app = TestApp::new().await;
    let code = app.spool("PLA", "Red").await;
    app.patch(
        &format!("/api/spools/{code}"),
        json!({ "brand": "Prusament" }),
    )
    .await;

    let (_, body) = app.get("/api/spools?q=prusament").await;
    assert_eq!(body.as_array().unwrap().len(), 1);

    app.delete(&format!("/api/spools/{code}")).await;

    let (_, body) = app.get("/api/spools?q=prusament").await;
    assert_eq!(
        body.as_array().unwrap().len(),
        0,
        "deleted rows leave the index"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn search_combines_with_material_filter() {
    let app = TestApp::new().await;
    app.post(
        "/api/spools",
        json!({ "material": "PLA", "brand": "Prusament" }),
    )
    .await;
    app.post(
        "/api/spools",
        json!({ "material": "PETG", "brand": "Prusament" }),
    )
    .await;

    let (_, body) = app.get("/api/spools?q=prusament&material=PETG").await;
    let results = body.as_array().unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["material"], "PETG");

    app.cleanup().await;
}

#[tokio::test]
async fn locations_can_be_searched() {
    let app = TestApp::new().await;
    app.location("Shelf 2", "shelf").await;
    app.location("Ender 3", "printer").await;

    let (status, body) = app.get("/api/locations?q=ender").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert_eq!(body[0]["name"], "Ender 3");

    let (_, body) = app.get("/api/locations?q=bin").await;
    assert_eq!(body.as_array().unwrap().len(), 0, "no bins were created");

    app.cleanup().await;
}

#[tokio::test]
async fn spools_page_shows_search_results() {
    let app = TestApp::new().await;
    app.post(
        "/api/spools",
        json!({ "material": "PLA", "brand": "Prusament", "color_name": "Galaxy Black" }),
    )
    .await;
    app.post(
        "/api/spools",
        json!({ "material": "PETG", "brand": "Overture" }),
    )
    .await;

    let (status, body, _) = app.get_raw("/spools?q=prusament").await;

    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Showing matches for"));

    // The brand datalist legitimately lists every known brand, so the filtering
    // assertion has to look at the results table rather than the whole page.
    let table = body
        .split("<table")
        .nth(1)
        .and_then(|rest| rest.split("</table>").next())
        .expect("search results are rendered as a table");
    assert!(
        table.contains("Prusament Galaxy Black PLA"),
        "match is shown"
    );
    assert!(
        !table.contains("Overture"),
        "non-matching spool is filtered out"
    );

    app.cleanup().await;
}
