mod common;

use axum::http::StatusCode;
use common::TestApp;
use serde_json::json;

#[tokio::test]
async fn generates_codes_per_kind() {
    let app = TestApp::new().await;

    let (status, body) = app
        .post("/api/locations", json!({ "name": "Bin A1", "kind": "bin" }))
        .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["short_code"], "BIN-0001");

    let (_, body) = app
        .post(
            "/api/locations",
            json!({ "name": "Ender 3", "kind": "printer" }),
        )
        .await;
    assert_eq!(body["short_code"], "PRN-0001", "counters are per kind");

    app.cleanup().await;
}

#[tokio::test]
async fn rejects_unknown_kind() {
    let app = TestApp::new().await;

    let (status, body) = app
        .post(
            "/api/locations",
            json!({ "name": "Mystery", "kind": "portal" }),
        )
        .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("kind"));

    app.cleanup().await;
}

#[tokio::test]
async fn nests_locations_under_a_parent() {
    let app = TestApp::new().await;
    let shelf = app.location("Shelf 1", "shelf").await;

    let (status, body) = app
        .post(
            "/api/locations",
            json!({ "name": "Bin A1", "kind": "bin", "parent": shelf }),
        )
        .await;

    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["parent_id"], 1);

    app.cleanup().await;
}

#[tokio::test]
async fn refuses_to_make_a_location_its_own_ancestor() {
    let app = TestApp::new().await;

    let (_, parent) = app
        .post("/api/locations", json!({ "name": "Room", "kind": "room" }))
        .await;
    let room_id = parent["id"].as_i64().unwrap();

    let (_, child) = app
        .post(
            "/api/locations",
            json!({ "name": "Shelf", "kind": "shelf", "parent": "ROOM-0001" }),
        )
        .await;
    let child_id = child["id"].as_i64().unwrap();

    // Pointing the room at its own child would close a loop.
    let (status, _) = app
        .patch(
            &format!("/api/locations/{room_id}"),
            json!({ "parent": child_id.to_string() }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = app
        .patch(
            &format!("/api/locations/{room_id}"),
            json!({ "parent": room_id.to_string() }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "cannot parent itself");

    app.cleanup().await;
}

#[tokio::test]
async fn deleting_a_location_unassigns_its_spools() {
    let app = TestApp::new().await;
    let bin = app.location("Bin A1", "bin").await;
    let spool = app.spool("PLA", "Red").await;

    let (status, _) = app
        .post(
            &format!("/api/spools/{spool}/move"),
            json!({ "to_location": bin }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = app.delete(&format!("/api/locations/{bin}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["spools_unassigned"], 1);

    let (status, body) = app.get(&format!("/api/spools/{spool}")).await;
    assert_eq!(status, StatusCode::OK, "the spool itself survives");
    assert!(body["location_code"].is_null());

    app.cleanup().await;
}

#[tokio::test]
async fn updates_name_and_kind() {
    let app = TestApp::new().await;
    let bin = app.location("Bin A1", "bin").await;

    let (status, body) = app
        .patch(
            &format!("/api/locations/{bin}"),
            json!({ "name": "Bin A1 (reds)" }),
        )
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["name"], "Bin A1 (reds)");
    assert_eq!(body["kind"], "bin");

    app.cleanup().await;
}

#[tokio::test]
async fn a_location_can_be_retired_and_restored_over_the_api() {
    let app = TestApp::new().await;
    let bin = app.location("Bin A1", "bin").await;

    let (status, body) = app
        .post(&format!("/api/locations/{bin}/retire"), json!({}))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["retired_at"].is_string());

    let (_, live) = app.get("/api/locations").await;
    assert!(
        live.as_array().expect("list").is_empty(),
        "hidden from the tree"
    );

    let (status, body) = app
        .post(&format!("/api/locations/{bin}/restore"), json!({}))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["retired_at"].is_null());

    let (_, live) = app.get("/api/locations").await;
    assert_eq!(live.as_array().expect("list").len(), 1);

    app.cleanup().await;
}

#[tokio::test]
async fn the_api_can_choose_what_a_retired_bin_does_with_its_spools() {
    let app = TestApp::new().await;
    let bin = app.location("Bin A1", "bin").await;
    let spool = app.spool("PLA", "Grey").await;
    app.post(
        &format!("/api/spools/{spool}/move"),
        serde_json::json!({ "to_location": bin }),
    )
    .await;

    // Saying nothing is the conservative default: stock stays put.
    let (status, body) = app
        .post(&format!("/api/locations/{bin}/retire"), json!({}))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["retired_at"].is_string());
    let (_, spool_body) = app.get(&format!("/api/spools/{spool}")).await;
    assert_eq!(spool_body["location_code"], bin);

    app.post(&format!("/api/locations/{bin}/restore"), json!({}))
        .await;

    let (status, _) = app
        .post(
            &format!("/api/locations/{bin}/retire?contents=unassign"),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, spool_body) = app.get(&format!("/api/spools/{spool}")).await;
    assert!(spool_body["location_code"].is_null(), "emptied on request");

    let (status, _) = app
        .post(
            &format!("/api/locations/{bin}/retire?contents=purge"),
            json!({}),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "an unknown choice is refused"
    );

    app.cleanup().await;
}
