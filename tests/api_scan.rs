mod common;

use axum::http::StatusCode;
use common::TestApp;

#[tokio::test]
async fn scan_spool_then_bin_moves_it() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Galaxy Black").await;
    let bin = app.location("Bin A1", "bin").await;

    // Scan the spool: it is now held, awaiting a bin.
    let (status, body) = app
        .post("/api/scan", serde_json::json!({ "code": spool }))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["action"], "awaiting_bin");
    let session = body["session_id"].as_str().expect("session id").to_string();
    assert_eq!(body["spool"]["short_code"], spool);

    // Scan the bin: the spool moves.
    let (status, body) = app
        .post(
            "/api/scan",
            serde_json::json!({ "code": bin, "session_id": session }),
        )
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["action"], "moved");
    assert_eq!(body["to"]["short_code"], bin);
    assert!(body["session_id"].is_null(), "session closes after a move");

    // The database agrees.
    let (status, body) = app.get(&format!("/api/spools/{spool}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["location_code"], bin);

    // And the session is gone.
    let (_, state) = app
        .get(&format!("/api/scan/state?session_id={session}"))
        .await;
    assert_eq!(state["action"], "idle");

    app.cleanup().await;
}

#[tokio::test]
async fn scanning_a_bin_first_waits_for_a_spool() {
    let app = TestApp::new().await;
    let bin = app.location("Bin B2", "bin").await;

    let (status, body) = app
        .post("/api/scan", serde_json::json!({ "code": bin }))
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["action"], "awaiting_spool");
    assert_eq!(body["to"]["short_code"], bin);

    app.cleanup().await;
}

#[tokio::test]
async fn unknown_code_reports_unknown() {
    let app = TestApp::new().await;

    let (status, body) = app
        .post("/api/scan", serde_json::json!({ "code": "NOPE-123" }))
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["action"], "unknown");

    app.cleanup().await;
}

#[tokio::test]
async fn scan_matches_manufacturer_barcode() {
    let app = TestApp::new().await;
    let (_, created) = app
        .post(
            "/api/spools",
            serde_json::json!({ "material": "PETG", "barcode": "7891234567890" }),
        )
        .await;
    let code = created["short_code"].as_str().unwrap().to_string();

    let (_, body) = app
        .post("/api/scan", serde_json::json!({ "code": "7891234567890" }))
        .await;

    assert_eq!(body["action"], "awaiting_bin");
    assert_eq!(body["spool"]["short_code"], code);

    app.cleanup().await;
}

#[tokio::test]
async fn scan_accepts_our_own_qr_deep_link() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Blue").await;
    let bin = app.location("Bin C3", "bin").await;

    // The in-app camera reports whatever the label encodes: a full deep link.
    let label = format!("https://spoolodex.test/scan/{spool}");
    let (status, body) = app
        .post("/api/scan", serde_json::json!({ "code": label }))
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["action"], "awaiting_bin",
        "label must resolve to a spool"
    );
    assert_eq!(body["spool"]["short_code"], spool);
    let session = body["session_id"].as_str().expect("session id").to_string();

    let bin_label = format!("https://spoolodex.test/scan/{bin}?from=qr");
    let (_, body) = app
        .post(
            "/api/scan",
            serde_json::json!({ "code": bin_label, "session_id": session }),
        )
        .await;

    assert_eq!(body["action"], "moved");
    assert_eq!(body["to"]["short_code"], bin);

    app.cleanup().await;
}

#[tokio::test]
async fn a_preprinted_label_sheet_still_scans() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Black").await;
    let bin = app.location("Bin A1", "bin").await;
    assert_eq!(spool, "SP-0001");
    assert_eq!(bin, "BIN-0001");

    // This is what the printed sheet actually encodes.
    let (status, body) = app
        .post("/api/scan", serde_json::json!({ "code": "SPOOL-0001" }))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["action"], "awaiting_bin",
        "SPOOL-0001 resolves to SP-0001"
    );
    let session = body["session_id"].as_str().expect("session").to_string();

    // Two-digit padding, as on the sheet.
    let (_, body) = app
        .post(
            "/api/scan",
            serde_json::json!({ "code": "BIN-01", "session_id": session }),
        )
        .await;
    assert_eq!(body["action"], "moved", "BIN-01 resolves to BIN-0001");
    assert_eq!(body["to"]["short_code"], "BIN-0001");

    app.cleanup().await;
}

#[tokio::test]
async fn a_literal_short_code_is_preferred_over_an_alias() {
    let app = TestApp::new().await;

    // A user is allowed to choose "SPOOL-0042" themselves; it must not be
    // hijacked by the alias rule.
    let (status, created) = app
        .post(
            "/api/spools",
            serde_json::json!({ "material": "PETG", "short_code": "SPOOL-0042" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");

    let (_, body) = app
        .post("/api/scan", serde_json::json!({ "code": "SPOOL-0042" }))
        .await;
    assert_eq!(body["spool"]["short_code"], "SPOOL-0042");

    app.cleanup().await;
}

#[tokio::test]
async fn last_scan_reports_the_latest_result_from_any_source() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Grey").await;

    let (status, body) = app.get("/api/scan/last").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["action"], "idle", "nothing scanned yet");
    assert_eq!(body["seq"], 0);

    let (_, first) = app
        .post("/api/scan", serde_json::json!({ "code": spool }))
        .await;
    let seq = first["seq"]
        .as_u64()
        .expect("a scan is stamped with a sequence");
    assert!(seq >= 1);

    // A different reader — not the one that submitted — can see it.
    let (_, last) = app.get("/api/scan/last").await;
    assert_eq!(last["action"], "awaiting_bin");
    assert_eq!(last["seq"], seq);
    assert_eq!(last["spool"]["short_code"], spool);

    let (_, second) = app
        .post("/api/scan", serde_json::json!({ "code": spool }))
        .await;
    assert!(
        second["seq"].as_u64().unwrap() > seq,
        "each scan advances the sequence"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn an_unknown_spool_code_offers_to_create_a_spool() {
    let app = TestApp::new().await;

    let (status, body) = app
        .post("/api/scan", serde_json::json!({ "code": "SPOOL-0042" }))
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["action"], "unknown");
    assert_eq!(body["suggest"]["target"], "spool");
    assert_eq!(body["suggest"]["code"], "SPOOL-0042");
    assert!(body["suggest"]["kind"].is_null(), "a spool has no kind");

    app.cleanup().await;
}

#[tokio::test]
async fn an_unknown_bin_code_offers_to_create_a_location() {
    let app = TestApp::new().await;

    let (_, body) = app
        .post("/api/scan", serde_json::json!({ "code": "BIN-07" }))
        .await;

    assert_eq!(body["action"], "unknown");
    assert_eq!(body["suggest"]["target"], "location");
    assert_eq!(body["suggest"]["kind"], "bin");
    assert_eq!(body["suggest"]["code"], "BIN-07");

    app.cleanup().await;
}

#[tokio::test]
async fn a_successful_scan_carries_no_creation_suggestion() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Grey").await;

    let (_, body) = app
        .post("/api/scan", serde_json::json!({ "code": spool }))
        .await;

    assert_eq!(body["action"], "awaiting_bin");
    assert!(body["suggest"].is_null(), "nothing to create");

    app.cleanup().await;
}

#[tokio::test]
async fn open_session_survives_a_page_refresh() {
    let app = TestApp::new().await;
    let spool = app.spool("ASA", "Grey").await;

    let (_, body) = app
        .post("/api/scan", serde_json::json!({ "code": spool }))
        .await;
    let session = body["session_id"].as_str().unwrap().to_string();

    let (status, state) = app
        .get(&format!("/api/scan/state?session_id={session}"))
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(state["action"], "awaiting_bin");
    assert_eq!(state["spool"]["short_code"], spool);
    assert_eq!(state["session_id"], session);

    app.cleanup().await;
}

#[tokio::test]
async fn reset_clears_the_session() {
    let app = TestApp::new().await;
    let spool = app.spool("TPU", "White").await;
    let bin = app.location("Bin C3", "bin").await;

    let (_, body) = app
        .post("/api/scan", serde_json::json!({ "code": spool }))
        .await;
    let session = body["session_id"].as_str().unwrap().to_string();

    let (status, _) = app
        .post(
            "/api/scan/reset",
            serde_json::json!({ "session_id": session }),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // A stale session must not move anything.
    let (_, body) = app
        .post(
            "/api/scan",
            serde_json::json!({ "code": bin, "session_id": session }),
        )
        .await;
    assert_eq!(body["action"], "awaiting_spool");

    app.cleanup().await;
}

#[tokio::test]
async fn rescanning_another_spool_replaces_the_held_one() {
    let app = TestApp::new().await;
    let first = app.spool("PLA", "Red").await;
    let second = app.spool("PLA", "Blue").await;
    let bin = app.location("Bin D4", "bin").await;

    let (_, body) = app
        .post("/api/scan", serde_json::json!({ "code": first }))
        .await;
    let first_session = body["session_id"].as_str().unwrap().to_string();
    let (_, body) = app
        .post("/api/scan", serde_json::json!({ "code": second }))
        .await;
    let second_session = body["session_id"].as_str().unwrap().to_string();
    assert_ne!(first_session, second_session);

    let (_, body) = app
        .post(
            "/api/scan",
            serde_json::json!({ "code": bin, "session_id": second_session }),
        )
        .await;
    assert_eq!(body["action"], "moved");
    assert_eq!(body["spool"]["short_code"], second);

    // The first spool stayed where it was.
    let (_, first_spool) = app.get(&format!("/api/spools/{first}")).await;
    assert!(first_spool["location_code"].is_null());

    app.cleanup().await;
}

#[tokio::test]
async fn a_retired_spool_is_not_held_for_a_move() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Grey").await;

    app.post_form(&format!("/spools/{spool}/retire"), &[]).await;

    let (status, body) = app
        .post("/api/scan", serde_json::json!({ "code": spool }))
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["action"], "retired");
    assert!(body["session_id"].is_null(), "no session is opened");

    app.cleanup().await;
}

#[tokio::test]
async fn a_retired_bin_does_not_swallow_a_held_spool() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Grey").await;
    let bin = app.location("Bin A1", "bin").await;

    app.post_form(&format!("/locations/{bin}/retire"), &[])
        .await;

    let (_, held) = app
        .post("/api/scan", serde_json::json!({ "code": spool }))
        .await;
    let session = held["session_id"].as_str().expect("session id").to_string();

    let (_, refused) = app
        .post(
            "/api/scan",
            serde_json::json!({ "code": bin, "session_id": session }),
        )
        .await;
    assert_eq!(refused["action"], "retired");
    assert_eq!(refused["session_id"], session, "the spool stays held");

    let (_, still_held) = app
        .post(
            "/api/scan",
            serde_json::json!({ "code": spool, "session_id": session }),
        )
        .await;
    assert_eq!(still_held["action"], "awaiting_bin");

    let (_, spool_body) = app.get(&format!("/api/spools/{spool}")).await;
    assert!(spool_body["location_code"].is_null(), "it never moved");

    app.cleanup().await;
}
#[tokio::test]
async fn an_info_label_reports_where_a_spool_is() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Galaxy Black").await;
    let bin = app.location("Bin A1", "bin").await;

    let (status, body) = app
        .post(
            &format!("/api/spools/{spool}/move"),
            serde_json::json!({ "to_location": bin }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = app
        .post(
            "/api/scan",
            serde_json::json!({ "code": format!("INFO-{spool}") }),
        )
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["action"], "info");
    assert_eq!(body["spool"]["short_code"], spool);
    assert_eq!(body["location"]["short_code"], bin);
    assert!(
        body["session_id"].is_null(),
        "an info scan holds nothing and starts no move"
    );
    assert!(body["contents"].is_null(), "a spool has no contents");
    assert!(
        body["message"].as_str().unwrap().contains(&bin),
        "the message names the bin: {body}"
    );

    // Nothing is left behind: a bin scan now asks for a spool first.
    let (_, next) = app
        .post("/api/scan", serde_json::json!({ "code": bin }))
        .await;
    assert_eq!(next["action"], "awaiting_spool");

    app.cleanup().await;
}

#[tokio::test]
async fn an_info_label_lists_what_a_bin_holds() {
    let app = TestApp::new().await;
    let bin = app.location("Bin A1", "bin").await;
    let first = app.spool("PLA", "Black").await;
    let second = app.spool("PETG", "Blue").await;

    for spool in [&first, &second] {
        let (status, _) = app
            .post(
                &format!("/api/spools/{spool}/move"),
                serde_json::json!({ "to_location": bin }),
            )
            .await;
        assert_eq!(status, StatusCode::OK);
    }

    let (status, body) = app
        .post(
            "/api/scan",
            serde_json::json!({ "code": format!("INFO-{bin}") }),
        )
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["action"], "info");
    assert_eq!(body["location"]["short_code"], bin);

    let contents = body["contents"].as_array().expect("contents list");
    let codes: Vec<&str> = contents
        .iter()
        .filter_map(|spool| spool["short_code"].as_str())
        .collect();
    assert_eq!(codes, vec![first.as_str(), second.as_str()]);
    // The list names the filaments, not just how many there are.
    assert_eq!(contents[0]["label"], "Black PLA");
    assert_eq!(contents[0]["material"], "PLA");
    assert_eq!(contents[1]["label"], "Blue PETG");
    assert!(
        body["message"].as_str().unwrap().contains("2 spools"),
        "the message still summarises the count: {body}"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn an_info_label_lists_what_a_printer_has_loaded() {
    let app = TestApp::new().await;
    let printer = app.location("Voron", "printer").await;
    let spool = app.spool("PETG", "Blue").await;

    let (status, _) = app
        .post(
            &format!("/api/spools/{spool}/move"),
            serde_json::json!({ "to_location": printer }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let (status, loaded) = app
        .post(
            "/api/scan",
            serde_json::json!({ "code": format!("INFO-{printer}") }),
        )
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(loaded["action"], "info");
    assert!(
        loaded["message"].as_str().unwrap().contains("loaded"),
        "a printer is described in its own words: {loaded}"
    );
    let contents = loaded["contents"].as_array().expect("contents list");
    assert_eq!(contents[0]["label"], "Blue PETG");

    app.cleanup().await;
}

#[tokio::test]
async fn an_info_scan_leaves_a_held_spool_held() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Black").await;
    let bin = app.location("Bin B2", "bin").await;

    let (_, held) = app
        .post("/api/scan", serde_json::json!({ "code": spool }))
        .await;
    assert_eq!(held["action"], "awaiting_bin");
    let session = held["session_id"].as_str().expect("session id").to_string();

    let (_, looked_up) = app
        .post(
            "/api/scan",
            serde_json::json!({ "code": format!("INFO-{bin}"), "session_id": session }),
        )
        .await;
    assert_eq!(looked_up["action"], "info");
    assert_eq!(
        looked_up["session_id"], session,
        "the held spool keeps its session"
    );

    let (_, spool_body) = app.get(&format!("/api/spools/{spool}")).await;
    assert!(
        spool_body["location_code"].is_null(),
        "the spool did not move"
    );

    // The held spool is still ready for the bin it was waiting for.
    let (_, moved) = app
        .post(
            "/api/scan",
            serde_json::json!({ "code": bin, "session_id": session }),
        )
        .await;
    assert_eq!(moved["action"], "moved");
    assert_eq!(moved["to"]["short_code"], bin);

    app.cleanup().await;
}

#[tokio::test]
async fn an_info_label_works_from_its_own_qr_deep_link() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Blue").await;
    let bin = app.location("Bin C3", "bin").await;
    app.post(
        &format!("/api/spools/{spool}/move"),
        serde_json::json!({ "to_location": bin }),
    )
    .await;

    let (status, body) = app
        .post(
            "/api/scan",
            serde_json::json!({ "code": format!("https://spoolodex.test/scan/INFO-{spool}") }),
        )
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["action"], "info");
    assert_eq!(body["location"]["short_code"], bin);

    app.cleanup().await;
}

#[tokio::test]
async fn an_info_label_for_a_missing_record_offers_to_create_it() {
    let app = TestApp::new().await;

    let (status, body) = app
        .post(
            "/api/scan",
            serde_json::json!({ "code": "INFO-SPOOL-0042" }),
        )
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["action"], "unknown");
    assert_eq!(body["suggest"]["target"], "spool");
    assert_eq!(body["suggest"]["code"], "SPOOL-0042");

    app.cleanup().await;
}
