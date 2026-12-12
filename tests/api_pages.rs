mod common;

use axum::http::StatusCode;
use common::TestApp;

#[tokio::test]
async fn deep_link_hands_the_code_to_the_scan_page() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Red").await;

    let (status, body, _) = app.get_raw(&format!("/scan/{spool}")).await;

    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains(&format!("data-prefill=\"{spool}\"")),
        "the code must reach the page for auto-submission"
    );
    assert!(body.contains("/static/scan.js"));

    app.cleanup().await;
}

#[tokio::test]
async fn deep_link_rejects_an_absurd_code() {
    let app = TestApp::new().await;

    let long = "X".repeat(80);
    let (status, _, _) = app.get_raw(&format!("/scan/{long}")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    app.cleanup().await;
}

#[tokio::test]
async fn plain_scan_page_has_no_prefill() {
    let app = TestApp::new().await;

    let (status, body, _) = app.get_raw("/scan").await;

    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("data-prefill=\"\""));

    app.cleanup().await;
}

#[tokio::test]
async fn spool_detail_shows_fields_tags_and_history() {
    let app = TestApp::new().await;
    let bin = app.location("Bin A1", "bin").await;
    let (_, created) = app
        .post(
            "/api/spools",
            serde_json::json!({
                "material": "PLA",
                "brand": "Prusament",
                "color_name": "Galaxy Black",
                "barcode": "1234567890123"
            }),
        )
        .await;
    let spool = created["short_code"].as_str().unwrap().to_string();

    app.post(
        &format!("/api/spools/{spool}/move"),
        serde_json::json!({ "to_location": bin }),
    )
    .await;

    let (status, body, _) = app.get_raw(&format!("/spools/{spool}")).await;

    assert_eq!(status, StatusCode::OK);
    assert!(body.contains(&spool), "code shown");
    assert!(body.contains("Prusament Galaxy Black PLA"), "label shown");
    assert!(body.contains("1234567890123"), "barcode shown");
    assert!(body.contains(&format!("/qr/{spool}")), "QR image wired up");
    assert!(body.contains(&format!("/scan/{spool}")), "scan path shown");
    assert!(body.contains("Bin A1"), "movement history names the bin");
    assert!(body.contains("nfc-write"), "NFC button present");

    app.cleanup().await;
}

#[tokio::test]
async fn barcode_endpoint_renders_a_code128_svg() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Red").await;

    let (status, body, headers) = app.get_raw(&format!("/barcode/{spool}")).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("image/svg+xml; charset=utf-8")
    );
    assert!(body.starts_with("<svg"), "is an SVG document");
    assert!(body.contains(&spool), "human-readable code under the bars");
    assert!(body.contains("<rect"), "draws bars");
    assert!(
        !body.contains("\u{0181}"),
        "the charset marker is not printed"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn barcode_endpoint_rejects_an_absurd_code() {
    let app = TestApp::new().await;

    let long = "X".repeat(80);
    let (status, _, _) = app.get_raw(&format!("/barcode/{long}")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    app.cleanup().await;
}

#[tokio::test]
async fn barcode_endpoint_escapes_markup() {
    let app = TestApp::new().await;

    // The label under the bars is text content, so it must not be interpreted.
    let (status, body, _) = app.get_raw("/barcode/%3Cscript%3E").await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body.contains("<script>"), "markup must be escaped");
    assert!(body.contains("&lt;script&gt;"));

    app.cleanup().await;
}

#[tokio::test]
async fn spool_detail_offers_a_1d_label() {
    let app = TestApp::new().await;
    let spool = app.spool("PETG", "Blue").await;

    let (status, body, _) = app.get_raw(&format!("/spools/{spool}")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains(&format!("/barcode/{spool}")),
        "the 1D label must be reachable from the spool page"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn a_label_sheet_lays_out_thirty_labels_per_page() {
    let app = TestApp::new().await;
    // Four so the fourth lands on the second row.
    for _ in 0..4 {
        app.spool("PLA", "Black").await;
    }

    let (status, body, _) = app.get_raw("/labels?kind=spool").await;
    assert_eq!(status, StatusCode::OK);

    assert_eq!(
        body.matches("class=\"label\"").count(),
        4,
        "one label per existing spool"
    );
    assert!(body.contains("class=\"sheet\""), "a printable sheet");
    assert!(body.contains("SP-0001"), "codes are shown");
    assert!(
        body.contains("/barcode/SP-0001"),
        "each label carries a 1D code"
    );
    assert!(body.contains("label-spool.png"), "spool artwork is used");
    assert!(body.contains("Filament Spool"), "caption");

    // Avery 5160 geometry: 0.1875in margin, 2.625in + 0.125in pitch.
    assert!(
        body.contains("left: 13.5pt; top: 36pt"),
        "first cell origin"
    );
    assert!(body.contains("left: 211.5pt; top: 36pt"), "second column");
    assert!(body.contains("left: 409.5pt; top: 36pt"), "third column");
    assert!(body.contains("left: 13.5pt; top: 108pt"), "second row");

    app.cleanup().await;
}

#[tokio::test]
async fn a_blank_label_range_needs_no_existing_records() {
    let app = TestApp::new().await;

    let (status, body, _) = app.get_raw("/labels?kind=bin&start=5&count=2").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("BIN-0005"));
    assert!(body.contains("BIN-0006"));
    assert!(body.contains("Storage Bin"));
    assert!(body.contains("label-bin.png"), "bin artwork");

    app.cleanup().await;
}

#[tokio::test]
async fn a_long_label_run_spans_multiple_sheets() {
    let app = TestApp::new().await;

    let (status, body, _) = app.get_raw("/labels?kind=spool&start=1&count=31").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body.matches("class=\"sheet\"").count(),
        2,
        "31 labels need two sheets"
    );
    assert_eq!(body.matches("class=\"label\"").count(), 31);

    app.cleanup().await;
}

#[tokio::test]
async fn the_spools_page_links_to_the_label_sheets() {
    let app = TestApp::new().await;
    app.spool("PLA", "White").await;

    let (status, body, _) = app.get_raw("/spools").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("/labels?kind=spool"));
    assert!(body.contains("/labels?kind=bin"));

    app.cleanup().await;
}

#[tokio::test]
async fn barcode_height_can_be_shrunk_for_labels() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Black").await;

    let (tall_status, tall, _) = app.get_raw(&format!("/barcode/{spool}")).await;
    let (short_status, short, _) = app.get_raw(&format!("/barcode/{spool}?height=32")).await;

    assert_eq!(tall_status, StatusCode::OK);
    assert_eq!(short_status, StatusCode::OK);
    assert!(
        tall.contains("height=\"88\""),
        "default bar height is 70 + 18"
    );
    assert!(
        short.contains("height=\"50\""),
        "requested bar height is 32 + 18"
    );
    assert!(short.contains("<svg"));

    // Labels draw their own caption and code, so the SVG's line is suppressed.
    let (_, plain, _) = app
        .get_raw(&format!("/barcode/{spool}?height=44&text=0"))
        .await;
    assert!(
        plain.contains("height=\"44\""),
        "no space reserved for text"
    );
    assert!(!plain.contains("<text"), "no duplicated readable line");

    app.cleanup().await;
}

#[tokio::test]
async fn add_form_stores_the_product_barcode() {
    let app = TestApp::new().await;

    let status = app
        .post_form(
            "/spools/new",
            &[
                ("material", "PLA"),
                ("brand", "Insignia"),
                ("barcode", "600603327544"),
            ],
        )
        .await;
    assert!(
        status.is_redirection(),
        "form posts redirect back: {status}"
    );

    let (status, detail, _) = app.get_raw("/spools/SP-0001").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        detail.contains("600603327544"),
        "the barcode submitted by the form must be stored and shown"
    );

    // Stored barcodes are an alias, so scanning the box now finds the spool.
    let (status, body) = app
        .post("/api/scan", serde_json::json!({ "code": "600603327544" }))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["action"], "awaiting_bin");
    assert_eq!(body["spool"]["short_code"], "SP-0001");

    app.cleanup().await;
}

#[tokio::test]
async fn spool_detail_404s_for_unknown_code() {
    let app = TestApp::new().await;

    let (status, _, _) = app.get_raw("/spools/SP-9999").await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    app.cleanup().await;
}

#[tokio::test]
async fn location_detail_lists_its_contents() {
    let app = TestApp::new().await;
    let bin = app.location("Bin A1", "bin").await;
    let spool = app.spool("PETG", "Clear").await;

    app.post(
        &format!("/api/spools/{spool}/move"),
        serde_json::json!({ "to_location": bin }),
    )
    .await;

    let (status, body, _) = app.get_raw(&format!("/locations/{bin}")).await;

    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Bin A1"));
    assert!(body.contains(&spool), "the spool inside is listed");
    assert!(body.contains(&format!("/qr/{bin}")));

    app.cleanup().await;
}

#[tokio::test]
async fn qr_endpoint_returns_svg() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Red").await;

    let (status, body, headers) = app.get_raw(&format!("/qr/{spool}")).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers["content-type"], "image/svg+xml; charset=utf-8",
        "QR must be served as SVG"
    );
    assert!(
        body.contains("<svg xmlns=\"http://www.w3.org/2000/svg\""),
        "body is an SVG image"
    );
    assert!(body.contains("</svg>"));

    app.cleanup().await;
}

#[tokio::test]
async fn qr_endpoint_rejects_an_absurd_code() {
    let app = TestApp::new().await;

    let long = "Y".repeat(80);
    let (status, _, _) = app.get_raw(&format!("/qr/{long}")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    app.cleanup().await;
}

#[tokio::test]
async fn static_assets_are_served_from_the_binary() {
    let app = TestApp::new().await;

    for (path, expected_type) in [
        ("/static/app.css", "text/css; charset=utf-8"),
        ("/static/scan.js", "text/javascript; charset=utf-8"),
        ("/static/nfc.js", "text/javascript; charset=utf-8"),
        (
            "/static/vendor/zxing-browser.min.js",
            "text/javascript; charset=utf-8",
        ),
    ] {
        let (status, body, headers) = app.get_raw(path).await;
        assert_eq!(status, StatusCode::OK, "{path} should be served");
        assert_eq!(headers["content-type"], expected_type, "{path}");
        assert!(!body.is_empty(), "{path} should not be empty");
    }

    app.cleanup().await;
}

#[tokio::test]
async fn zxing_bundle_defines_its_umd_global() {
    let app = TestApp::new().await;

    let (_, body, _) = app.get_raw("/static/vendor/zxing-browser.min.js").await;
    assert!(
        body.contains("ZXingBrowser"),
        "the vendored bundle must expose the global the client code expects"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn root_redirects_to_the_scan_page() {
    let app = TestApp::new().await;

    let response = app.call(axum::http::Method::GET, "/", None).await;
    // The harness follows nothing, so a redirect surfaces as 303.
    assert_eq!(response.0, StatusCode::SEE_OTHER);

    app.cleanup().await;
}
