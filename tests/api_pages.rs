mod common;

use axum::http::{header, StatusCode};
use common::TestApp;

#[tokio::test]
async fn every_page_captures_a_scan() {
    let app = TestApp::new().await;

    for uri in ["/scan", "/spools", "/locations"] {
        let (status, body, _) = app.get_raw(uri).await;
        assert_eq!(status, StatusCode::OK);
        assert!(
            body.contains("/static/scan-capture.js"),
            "{uri} must load the capture script"
        );
    }

    let (status, body, _) = app.get_raw("/static/scan-capture.js").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("MAX_MS_PER_CHAR"),
        "the script is served from the binary"
    );

    app.cleanup().await;
}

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
async fn the_add_form_can_be_prefilled_from_a_scan() {
    let app = TestApp::new().await;
    app.spool("PLA", "Black").await;

    let (status, body, _) = app.get_raw("/spools?code=SPOOL-0042").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("value=\"SPOOL-0042\""),
        "the scanned code reaches the sticker-code field"
    );
    assert!(
        body.contains("id=\"add-spool\""),
        "the form can be linked to"
    );

    // A bin scan preselects the kind as well as the code.
    let (status, body, _) = app.get_raw("/locations?code=BIN-07&kind=bin").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("value=\"BIN-07\""));
    assert!(
        body.contains("<option value=\"bin\" selected>"),
        "the kind is preselected"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn the_scan_page_renders_a_creation_slot() {
    let app = TestApp::new().await;

    let (status, body, _) = app.get_raw("/scan").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("id=\"scan-create\""),
        "unknown scans need somewhere to offer creation"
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
async fn a_printer_label_sheet_has_its_own_artwork() {
    let app = TestApp::new().await;
    app.location("Voron", "printer").await;

    let (status, body, _) = app.get_raw("/labels?kind=printer").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("PRN-0001"), "printers are coded PRN");
    assert!(body.contains("Printer"), "caption");
    assert!(body.contains("label-printer.png"), "printer artwork");

    // The artwork is baked into the binary and served to the sheet.
    let (status, bytes) = app.get_bytes("/static/label-printer.png").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        spoolodex::images::format_of(&bytes),
        Some(image::ImageFormat::Png)
    );

    app.cleanup().await;
}

#[tokio::test]
async fn a_qr_label_sheet_uses_the_existing_thirty_up_stock() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Black").await;

    let (status, body, _) = app.get_raw("/labels?kind=spool&format=qr").await;
    assert_eq!(status, StatusCode::OK);

    assert!(
        body.contains("class=\"labels-page layout-sheet format-qr paper-letter\""),
        "QR stays on the die-cut sheet when no larger layout is asked for"
    );
    assert_eq!(body.matches("class=\"label\"").count(), 1);
    assert!(body.contains(&format!("/qr/{spool}")));
    assert!(
        !body.contains("/barcode/"),
        "no barcode image on a QR sheet"
    );
    assert!(
        body.contains("left: 13.5pt; top: 36pt"),
        "Avery 5160 geometry is unchanged"
    );
    assert!(body.contains("Black PLA"), "the record name is shown");

    app.cleanup().await;
}

#[tokio::test]
async fn large_qr_cards_put_six_three_inch_squares_on_a_letter_page() {
    let app = TestApp::new().await;
    for _ in 0..7 {
        app.spool("PLA", "Black").await;
    }

    let (status, body, _) = app.get_raw("/labels?kind=spool&layout=cards&count=7").await;
    assert_eq!(status, StatusCode::OK);

    assert!(
        body.contains("class=\"labels-page layout-cards format-qr paper-letter\""),
        "cards default to QR"
    );
    assert_eq!(
        body.matches("class=\"sheet\"").count(),
        2,
        "a seventh card starts a second page"
    );
    assert_eq!(body.matches("class=\"label\"").count(), 7);
    assert!(body.contains("/qr/SP-0001"));
    assert!(!body.contains("/barcode/"));
    assert!(body.contains("Black PLA"));

    // Centered 2 by 3 grid: 1.125in side margins, 0.75in top margin,
    // 0.25in gutters and 3in cards (216pt + 18pt = 234pt pitch).
    assert!(body.contains("left: 81pt; top: 54pt"), "first card");
    assert!(body.contains("left: 315pt; top: 54pt"), "second column");
    assert!(body.contains("left: 81pt; top: 288pt"), "second row");

    app.cleanup().await;
}

#[tokio::test]
async fn large_cards_fit_a4_and_keep_qr_as_their_default() {
    let app = TestApp::new().await;
    app.spool("PLA", "White").await;

    let (status, body, _) = app
        .get_raw("/labels?kind=spool&layout=cards&paper=a4")
        .await;
    assert_eq!(status, StatusCode::OK);

    assert!(body.contains("class=\"labels-page layout-cards format-qr paper-a4\""));
    assert!(body.contains("size: 210mm 297mm;"), "A4 page box");
    assert!(
        body.contains("left: 72.64pt; top: 78.94pt"),
        "centered A4 grid"
    );
    assert!(body.contains("/qr/SP-0001"));
    assert!(!body.contains("/barcode/"));

    app.cleanup().await;
}

#[tokio::test]
async fn a_card_sheet_can_still_use_a_barcode_when_asked() {
    let app = TestApp::new().await;
    app.spool("PLA", "Black").await;

    let (status, body, _) = app
        .get_raw("/labels?kind=spool&layout=cards&format=barcode")
        .await;
    assert_eq!(status, StatusCode::OK);

    assert!(body.contains("class=\"labels-page layout-cards format-barcode paper-letter\""));
    assert!(body.contains("/barcode/SP-0001?height=72"));
    assert!(!body.contains("/qr/"));
    assert!(body.contains("Black PLA"));

    app.cleanup().await;
}

#[tokio::test]
async fn a_card_info_label_names_the_record_it_reports_on() {
    let app = TestApp::new().await;
    let spool = app.spool("PETG", "Blue").await;

    let (status, body, _) = app
        .get_raw(&format!("/labels?codes=INFO-{spool}&layout=cards"))
        .await;
    assert_eq!(status, StatusCode::OK);

    assert!(body.contains("Where is this spool?"), "the info caption");
    assert!(body.contains("Blue PETG"), "the record's name");
    assert!(body.contains(&format!("/qr/INFO-{spool}")));

    app.cleanup().await;
}

#[tokio::test]
async fn bundled_assets_are_revalidated_rather_than_kept_for_an_hour() {
    let app = TestApp::new().await;

    let (status, _, headers) = app.get_raw("/static/scan.js").await;
    assert_eq!(status, StatusCode::OK);
    let cache = headers
        .get(axum::http::header::CACHE_CONTROL)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    assert!(
        cache.contains("max-age=0"),
        "an upgrade must not leave last install's JS cached: {cache}"
    );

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
async fn the_add_form_is_open_and_page_actions_are_buttons() {
    let app = TestApp::new().await;
    app.spool("PLA", "White").await;

    let (status, body, _) = app.get_raw("/spools").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("id=\"add-spool\" open"),
        "the add form is expanded by default"
    );
    for href in [
        "/labels",
        "/labels?kind=spool",
        "/labels?kind=bin",
        "/labels?kind=printer",
    ] {
        assert!(
            body.contains(&format!("class=\"button secondary\" href=\"{href}\"")),
            "missing a button-styled link to {href}"
        );
    }

    let (status, body, _) = app.get_raw("/locations").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("class=\"button secondary\" href=\"/labels\""),
        "print labels is a button"
    );
    assert!(
        body.contains("class=\"button secondary\" href=\"/locations?retired=1\""),
        "the retired toggle is a button"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn save_and_return_leaves_the_spool_page_for_the_list() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "White").await;

    let (status, headers) = app
        .post_form_headers(
            &format!("/spools/{spool}/edit"),
            &[("material", "PLA"), ("after", "return")],
        )
        .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(headers[header::LOCATION], "/spools");

    // Without the extra button the record page is still where a save lands.
    let (status, headers) = app
        .post_form_headers(&format!("/spools/{spool}/edit"), &[("material", "PLA")])
        .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(headers[header::LOCATION], format!("/spools/{spool}"));

    app.cleanup().await;
}

#[tokio::test]
async fn save_and_return_leaves_the_location_page_for_the_list() {
    let app = TestApp::new().await;
    let bin = app.location("Bin A1", "bin").await;

    let (status, headers) = app
        .post_form_headers(
            &format!("/locations/{bin}/edit"),
            &[("name", "Bin A1"), ("kind", "bin"), ("after", "return")],
        )
        .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(headers[header::LOCATION], "/locations");

    app.cleanup().await;
}

#[tokio::test]
async fn the_locations_page_shows_the_colours_held_in_each_place() {
    let app = TestApp::new().await;
    let bin = app.location("Bin A1", "bin").await;

    for hex in ["#c62828", "#1565c0"] {
        let (status, body) = app
            .post(
                "/api/spools",
                serde_json::json!({
                    "material": "PLA",
                    "color_hex": hex,
                    "location": bin,
                }),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "create spool: {body}");
    }

    let (status, body, _) = app.get_raw("/locations").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains(">Colours<"), "the column is labelled");
    assert!(body.contains("background: #c62828"), "red swatch");
    assert!(body.contains("background: #1565c0"), "blue swatch");

    app.cleanup().await;
}

#[tokio::test]
async fn a_busy_location_caps_the_swatches_and_counts_the_rest() {
    let app = TestApp::new().await;
    let bin = app.location("Bin A1", "bin").await;

    for hex in [
        "#101010", "#202020", "#303030", "#404040", "#505050", "#606060", "#707070",
    ] {
        let (status, body) = app
            .post(
                "/api/spools",
                serde_json::json!({
                    "material": "PLA",
                    "color_hex": hex,
                    "location": bin,
                }),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "create spool: {body}");
    }

    let (status, body, _) = app.get_raw("/locations").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body.matches("class=\"swatch swatch-sm\"").count(),
        6,
        "six swatches per row"
    );
    assert!(
        body.contains("class=\"muted small\">+1<"),
        "the seventh colour is counted"
    );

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
async fn editing_a_spool_updates_its_fields() {
    let app = TestApp::new().await;
    // Exactly the placeholder the bulk sheet import produces.
    let (_, created) = app
        .post(
            "/api/spools",
            serde_json::json!({ "material": "UNKNOWN", "notes": "placeholder" }),
        )
        .await;
    let code = created["short_code"].as_str().unwrap().to_string();

    let status = app
        .post_form(
            &format!("/spools/{code}/edit"),
            &[
                ("material", "petg"),
                ("variant", "matte"),
                ("brand", "Polymaker"),
                ("color_name", "Red"),
                ("color_hex", "#c62828"),
                ("weight_total_g", "1000"),
                ("weight_remaining_g", "820"),
                ("diameter_mm", "1.75"),
                ("barcode", "600603327544"),
                ("notes", "dried"),
                ("location", ""),
            ],
        )
        .await;
    assert!(status.is_redirection(), "form posts redirect: {status}");

    let (_, body) = app.get(&format!("/api/spools/{code}")).await;
    assert_eq!(body["material"], "PETG", "material is normalised");
    assert_eq!(body["variant"], "Matte", "sub-type is title-cased");
    assert_eq!(body["brand"], "Polymaker");
    assert_eq!(body["color_name"], "Red");
    assert_eq!(body["color_hex"], "#c62828");
    assert_eq!(body["weight_total_g"], 1000);
    assert_eq!(body["weight_remaining_g"], 820);
    assert_eq!(body["diameter_mm"], 1.75);
    assert_eq!(body["barcode"], "600603327544");
    assert_eq!(body["notes"], "dried");

    app.cleanup().await;
}

#[tokio::test]
async fn editing_a_spool_can_clear_optional_fields() {
    let app = TestApp::new().await;
    let (_, created) = app
        .post(
            "/api/spools",
            serde_json::json!({
                "material": "PLA",
                "brand": "Sunlu",
                "color_name": "Black",
                "barcode": "1234567890123"
            }),
        )
        .await;
    let code = created["short_code"].as_str().unwrap().to_string();

    // The form submits every field, so blanks mean "clear".
    let status = app
        .post_form(
            &format!("/spools/{code}/edit"),
            &[
                ("material", "PLA"),
                ("variant", ""),
                ("brand", ""),
                ("color_name", ""),
                ("color_hex", ""),
                ("weight_total_g", ""),
                ("weight_remaining_g", ""),
                ("diameter_mm", ""),
                ("barcode", ""),
                ("notes", ""),
                ("location", ""),
            ],
        )
        .await;
    assert!(status.is_redirection());

    let (_, body) = app.get(&format!("/api/spools/{code}")).await;
    assert!(body["brand"].is_null(), "brand cleared");
    assert!(body["color_name"].is_null(), "colour name cleared");
    assert!(body["barcode"].is_null(), "barcode cleared");
    assert_eq!(body["material"], "PLA", "material is required, so kept");

    app.cleanup().await;
}

#[tokio::test]
async fn editing_a_spool_rejects_an_empty_material() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Grey").await;

    let status = app
        .post_form(
            &format!("/spools/{spool}/edit"),
            &[("material", "   "), ("location", "")],
        )
        .await;
    assert!(status.is_redirection(), "errors redirect back");

    let (_, body) = app.get(&format!("/api/spools/{spool}")).await;
    assert_eq!(body["material"], "PLA", "the spool is untouched");

    app.cleanup().await;
}

#[tokio::test]
async fn editing_a_spool_location_records_a_movement() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Grey").await;
    let bin = app.location("Bin A1", "bin").await;

    app.post_form(
        &format!("/spools/{spool}/edit"),
        &[("material", "PLA"), ("location", &bin)],
    )
    .await;

    let (_, body) = app.get(&format!("/api/spools/{spool}/history")).await;
    let movements = body["movements"].as_array().expect("movements");
    assert_eq!(movements.len(), 1, "one move recorded");
    assert_eq!(
        movements[0]["source"], "edit",
        "attributed to the edit form"
    );

    let (_, spool_body) = app.get(&format!("/api/spools/{spool}")).await;
    assert_eq!(spool_body["location_code"], bin);

    app.cleanup().await;
}

#[tokio::test]
async fn the_detail_page_offers_an_edit_form() {
    // Barcode lookup is off by default in tests; enable it so the panel renders.
    let app = TestApp::with_options(true).await;
    let bin = app.location("Bin A1", "bin").await;
    let spool = app.spool("PLA", "Grey").await;

    let (status, body, _) = app.get_raw(&format!("/spools/{spool}")).await;
    assert_eq!(status, StatusCode::OK);

    assert!(
        body.contains(&format!("action=\"/spools/{spool}/edit\"")),
        "edit form"
    );
    assert!(body.contains("name=\"variant\""), "sub-type editable");
    assert!(
        body.contains("name=\"weight_remaining_g\""),
        "remaining weight editable"
    );
    assert!(body.contains("name=\"location\""), "location editable");
    assert!(
        body.contains(&format!("value=\"{bin}\"")),
        "locations offered"
    );
    assert!(body.contains("swatch-btn"), "colour swatches available");
    assert!(
        body.contains("/static/swatches.js"),
        "swatch behaviour loaded"
    );

    // The edit form offers the same ways to fill the fields as adding one does.
    assert!(body.contains("class=\"spool-editor\""), "tabbed editor");
    for panel in ["catalogue", "barcode", "photo", "manual"] {
        assert!(
            body.contains(&format!("data-panel=\"{panel}\"")),
            "missing the {panel} panel"
        );
    }
    assert!(
        body.contains("id=\"catalog-input\""),
        "catalogue search available"
    );
    assert!(
        body.contains("id=\"barcode-input\""),
        "barcode lookup available"
    );
    assert!(body.contains("/static/add.js"), "lookup helpers loaded");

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
async fn the_location_page_offers_an_edit_form() {
    let app = TestApp::new().await;
    let bin = app.location("Bin A1", "bin").await;

    let (status, body, _) = app.get_raw(&format!("/locations/{bin}")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains(&format!("action=\"/locations/{bin}/edit\"")),
        "edit form posts to the location"
    );
    assert!(body.contains("value=\"Bin A1\""), "name is prefilled");
    assert!(body.contains("name=\"nfc_uid\""), "tag id editable");
    assert!(
        body.contains("is fixed"),
        "the printed code is called out as immutable"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn editing_a_location_renames_it_without_touching_the_code() {
    let app = TestApp::new().await;
    let bin = app.location("Bin A1", "bin").await;

    let status = app
        .post_form(
            &format!("/locations/{bin}/edit"),
            &[
                ("name", "  Shelf 2 / Bin A1  "),
                ("kind", "shelf"),
                ("parent", ""),
                ("nfc_uid", ""),
            ],
        )
        .await;
    assert!(status.is_redirection(), "form posts redirect: {status}");

    let (_, body) = app.get(&format!("/api/locations/{bin}")).await;
    assert_eq!(body["name"], "Shelf 2 / Bin A1", "name is trimmed and kept");
    assert_eq!(body["kind"], "shelf");
    assert_eq!(body["short_code"], bin, "the printed code cannot change");
    assert!(body["nfc_uid"].is_null(), "a blank tag clears it");

    app.cleanup().await;
}

#[tokio::test]
async fn editing_a_location_rejects_an_empty_name() {
    let app = TestApp::new().await;
    let bin = app.location("Bin A1", "bin").await;

    let status = app
        .post_form(
            &format!("/locations/{bin}/edit"),
            &[("name", "   "), ("kind", "bin")],
        )
        .await;
    assert!(status.is_redirection(), "errors redirect back");

    let (_, body) = app.get(&format!("/api/locations/{bin}")).await;
    assert_eq!(body["name"], "Bin A1", "the location is untouched");

    let (status, page, _) = app
        .get_raw(&format!("/locations/{bin}?error=name%20is%20required"))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("name is required"), "the error is shown");

    app.cleanup().await;
}

#[tokio::test]
async fn a_location_cannot_be_its_own_or_its_childs_child() {
    let app = TestApp::new().await;
    let shelf = app.location("Shelf 2", "shelf").await;
    let (status, created) = app
        .post(
            "/api/locations",
            serde_json::json!({ "name": "Bin A1", "kind": "bin", "parent": shelf }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "create child: {created}");
    let bin = created["short_code"]
        .as_str()
        .expect("short_code")
        .to_string();

    // The child is preselected as the current parent, and the shelf cannot
    // offer itself or its own child without building a cycle.
    let (_, child_page, _) = app.get_raw(&format!("/locations/{bin}")).await;
    assert!(
        child_page.contains(&format!("<option value=\"{shelf}\" selected>")),
        "current parent is selected"
    );
    let (_, shelf_page, _) = app.get_raw(&format!("/locations/{shelf}")).await;
    assert!(
        !shelf_page.contains(&format!("<option value=\"{shelf}\"")),
        "self is not offered as a parent"
    );
    assert!(
        !shelf_page.contains(&format!("<option value=\"{bin}\"")),
        "a child is not offered as a parent"
    );

    for (target, parent) in [(&shelf, &shelf), (&shelf, &bin)] {
        app.post_form(
            &format!("/locations/{target}/edit"),
            &[("name", "Shelf 2"), ("kind", "shelf"), ("parent", parent)],
        )
        .await;

        let (_, body) = app.get(&format!("/api/locations/{shelf}")).await;
        assert!(
            body["parent_id"].is_null(),
            "rejected: {target} cannot sit under {parent}"
        );
    }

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

#[tokio::test]
async fn retiring_a_spool_hides_it_without_losing_it() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Grey").await;

    let status = app.post_form(&format!("/spools/{spool}/retire"), &[]).await;
    assert!(status.is_redirection(), "retiring redirects back: {status}");

    let (_, live) = app.get("/api/spools").await;
    assert!(
        live.as_array().expect("list").is_empty(),
        "gone from the live list"
    );

    let (_, retired) = app.get("/api/spools?retired=1").await;
    assert_eq!(
        retired.as_array().expect("list").len(),
        1,
        "but listed here"
    );

    // The page still works, and scanning says so rather than offering a move.
    let (status, page, _) = app.get_raw(&format!("/spools/{spool}")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("Retired on"), "the page says it is retired");
    assert!(page.contains(&format!("action=\"/spools/{spool}/restore\"")));

    let status = app
        .post_form(&format!("/spools/{spool}/restore"), &[])
        .await;
    assert!(status.is_redirection());

    let (_, live) = app.get("/api/spools").await;
    assert_eq!(live.as_array().expect("list").len(), 1, "back in the list");

    app.cleanup().await;
}

#[tokio::test]
async fn deleting_a_spool_needs_the_code_typed() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Grey").await;

    let status = app
        .post_form(&format!("/spools/{spool}/delete"), &[("confirm", "nope")])
        .await;
    assert!(status.is_redirection(), "a wrong code redirects back");

    let (status, _) = app.get(&format!("/api/spools/{spool}")).await;
    assert_eq!(status, StatusCode::OK, "nothing was deleted");

    let status = app
        .post_form(&format!("/spools/{spool}/delete"), &[("confirm", &spool)])
        .await;
    assert!(status.is_redirection());

    let (status, _) = app.get(&format!("/api/spools/{spool}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "now it is gone");

    app.cleanup().await;
}

#[tokio::test]
async fn a_deleted_code_is_never_handed_out_again() {
    let app = TestApp::new().await;
    let first = app.spool("PLA", "Grey").await;
    assert_eq!(first, "SP-0001");

    app.post_form(&format!("/spools/{first}/delete"), &[("confirm", &first)])
        .await;

    let second = app.spool("PLA", "Grey").await;
    assert_eq!(
        second, "SP-0002",
        "the deleted sticker's number must not come back"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn a_bin_holding_spools_cannot_be_deleted() {
    let app = TestApp::new().await;
    let bin = app.location("Bin A1", "bin").await;
    let elsewhere = app.location("Bin B1", "bin").await;
    let spool = app.spool("PLA", "Grey").await;

    app.post(
        &format!("/api/spools/{spool}/move"),
        serde_json::json!({ "to_location": bin }),
    )
    .await;

    let status = app
        .post_form(&format!("/locations/{bin}/delete"), &[("confirm", &bin)])
        .await;
    assert!(status.is_redirection(), "errors redirect back");
    let (status, _) = app.get(&format!("/api/locations/{bin}")).await;
    assert_eq!(status, StatusCode::OK, "the bin is still there");

    // Empty it, and the same request goes through.
    app.post(
        &format!("/api/spools/{spool}/move"),
        serde_json::json!({ "to_location": elsewhere }),
    )
    .await;
    app.post_form(&format!("/locations/{bin}/delete"), &[("confirm", &bin)])
        .await;

    let (status, _) = app.get(&format!("/api/locations/{bin}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // And its number is not reused either.
    let replacement = app.location("Bin C1", "bin").await;
    assert_eq!(replacement, "BIN-0003");

    app.cleanup().await;
}

#[tokio::test]
async fn a_shelf_with_a_bin_under_it_cannot_be_deleted() {
    let app = TestApp::new().await;
    let (status, shelf) = app
        .post(
            "/api/locations",
            serde_json::json!({ "name": "Shelf 1", "kind": "shelf" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let shelf = shelf["short_code"].as_str().expect("code").to_string();

    app.post(
        "/api/locations",
        serde_json::json!({ "name": "Bin A1", "kind": "bin", "parent": shelf }),
    )
    .await;

    let status = app
        .post_form(
            &format!("/locations/{shelf}/delete"),
            &[("confirm", &shelf)],
        )
        .await;
    assert!(status.is_redirection());

    let (status, _) = app.get(&format!("/api/locations/{shelf}")).await;
    assert_eq!(status, StatusCode::OK, "the shelf survives");

    app.cleanup().await;
}
#[tokio::test]
async fn a_bin_under_a_retired_shelf_is_still_listed() {
    let app = TestApp::new().await;
    let (_, shelf) = app
        .post(
            "/api/locations",
            serde_json::json!({ "name": "Shelf 1", "kind": "shelf" }),
        )
        .await;
    let shelf = shelf["short_code"].as_str().expect("code").to_string();
    let (_, bin) = app
        .post(
            "/api/locations",
            serde_json::json!({ "name": "Bin A1", "kind": "bin", "parent": shelf }),
        )
        .await;
    let bin = bin["short_code"].as_str().expect("code").to_string();

    app.post_form(&format!("/locations/{shelf}/retire"), &[])
        .await;

    let (status, page, _) = app.get_raw("/locations").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        page.contains(&format!("/locations/{bin}")),
        "the bin did not vanish with its shelf"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn retiring_a_full_bin_asks_before_touching_its_spools() {
    let app = TestApp::new().await;
    let bin = app.location("Bin A1", "bin").await;
    let spool = app.spool("PLA", "Grey").await;
    app.post(
        &format!("/api/spools/{spool}/move"),
        serde_json::json!({ "to_location": bin }),
    )
    .await;

    app.post_form(&format!("/locations/{bin}/retire"), &[])
        .await;

    // Nothing happened yet: the bin is live and the spool is still in it.
    let (status, bin_body) = app.get(&format!("/api/locations/{bin}")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        bin_body["retired_at"].is_null(),
        "the bin waits for an answer"
    );

    let (_, page, _) = app
        .get_raw(&format!("/locations/{bin}?choose=contents"))
        .await;
    assert!(
        page.contains("Retire the spools too"),
        "offers retiring them"
    );
    assert!(
        page.contains("value=\"unassign\""),
        "offers taking them out"
    );
    assert!(page.contains("value=\"keep\""), "offers leaving them");

    app.cleanup().await;
}

#[tokio::test]
async fn retiring_a_full_bin_can_retire_its_spools() {
    let app = TestApp::new().await;
    let bin = app.location("Bin A1", "bin").await;
    let spool = app.spool("PLA", "Grey").await;
    app.post(
        &format!("/api/spools/{spool}/move"),
        serde_json::json!({ "to_location": bin }),
    )
    .await;

    app.post_form(
        &format!("/locations/{bin}/retire"),
        &[("contents", "retire")],
    )
    .await;

    let (_, spool_body) = app.get(&format!("/api/spools/{spool}")).await;
    assert!(
        spool_body["retired_at"].is_string(),
        "the spool went with the bin"
    );
    assert_eq!(
        spool_body["location_code"], bin,
        "but it stays recorded in the bin it was in"
    );

    let (_, live) = app.get("/api/spools").await;
    assert!(live.as_array().expect("list").is_empty());

    app.cleanup().await;
}

#[tokio::test]
async fn retiring_a_full_bin_can_unassign_its_spools() {
    let app = TestApp::new().await;
    let bin = app.location("Bin A1", "bin").await;
    let spool = app.spool("PLA", "Grey").await;
    app.post(
        &format!("/api/spools/{spool}/move"),
        serde_json::json!({ "to_location": bin }),
    )
    .await;

    app.post_form(
        &format!("/locations/{bin}/retire"),
        &[("contents", "unassign")],
    )
    .await;

    let (_, spool_body) = app.get(&format!("/api/spools/{spool}")).await;
    assert!(
        spool_body["location_code"].is_null(),
        "taken out of the bin"
    );
    assert!(
        spool_body["retired_at"].is_null(),
        "the spool itself stays in circulation"
    );

    // The spool's history explains why it left.
    let (_, history) = app.get(&format!("/api/spools/{spool}/history")).await;
    let movements = history["movements"].as_array().expect("movements");
    assert_eq!(movements[0]["source"], "retire");

    app.cleanup().await;
}

#[tokio::test]
async fn retiring_a_full_bin_can_leave_its_spools_alone() {
    let app = TestApp::new().await;
    let bin = app.location("Bin A1", "bin").await;
    let spool = app.spool("PLA", "Grey").await;
    app.post(
        &format!("/api/spools/{spool}/move"),
        serde_json::json!({ "to_location": bin }),
    )
    .await;

    app.post_form(&format!("/locations/{bin}/retire"), &[("contents", "keep")])
        .await;

    let (_, spool_body) = app.get(&format!("/api/spools/{spool}")).await;
    assert_eq!(spool_body["location_code"], bin, "still where it was");
    assert!(spool_body["retired_at"].is_null());

    app.cleanup().await;
}

#[tokio::test]
async fn retiring_an_empty_bin_needs_no_choice() {
    let app = TestApp::new().await;
    let bin = app.location("Bin A1", "bin").await;

    app.post_form(&format!("/locations/{bin}/retire"), &[])
        .await;

    let (status, body) = app.get(&format!("/api/locations/{bin}")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["retired_at"].is_string(), "retired straight away");

    app.cleanup().await;
}

#[tokio::test]
async fn the_label_picker_lists_what_can_be_printed() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Black").await;
    let bin = app.location("Bin A1", "bin").await;

    let (status, body, _) = app.get_raw("/labels").await;
    assert_eq!(status, StatusCode::OK);

    assert!(
        body.contains("name=\"code\""),
        "each row is ticked into the sheet"
    );
    assert!(body.contains(&format!("value=\"{spool}\"")));
    assert!(body.contains(&format!("value=\"{bin}\"")));
    assert!(
        body.contains(&format!("value=\"INFO-{spool}\"")),
        "every record can be printed as an info label instead"
    );
    assert!(body.contains(&format!("value=\"INFO-{bin}\"")));
    for option in [
        "name=\"format\" value=\"qr\"",
        "name=\"layout\" value=\"cards\"",
        "name=\"paper\" value=\"a4\"",
    ] {
        assert!(body.contains(option), "missing print option {option}");
    }
    assert!(
        body.contains("name=\"layout\" value=\"sheet\" checked"),
        "the existing barcode sticker sheet stays the default"
    );

    // Nothing is laid out until something is picked.
    assert!(!body.contains("class=\"sheet\""));

    let (status, cards, _) = app.get_raw("/labels?pick=1&layout=cards&paper=a4").await;
    assert_eq!(status, StatusCode::OK);
    assert!(cards.contains("name=\"layout\" value=\"cards\" checked"));
    assert!(
        cards.contains("name=\"format\" value=\"qr\" checked"),
        "large cards default the picker to QR"
    );
    assert!(cards.contains("name=\"paper\" value=\"a4\" checked"));
    let cards = cards.replace("&#38;", "&").replace("&amp;", "&");
    assert!(
        cards.contains("href=\"/labels?kind=spool&layout=cards&paper=a4\""),
        "the all-spools shortcut keeps the chosen print options"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn a_hand_picked_set_prints_only_those_labels() {
    let app = TestApp::new().await;
    app.spool("PLA", "Black").await;
    app.spool("PETG", "Blue").await;
    app.spool("ASA", "Red").await;

    let (status, body, _) = app.get_raw("/labels?codes=SP-0002,INFO-SP-0003").await;
    assert_eq!(status, StatusCode::OK);

    assert_eq!(body.matches("class=\"label\"").count(), 2);
    assert!(body.contains("/barcode/SP-0002"));
    assert!(body.contains("/barcode/INFO-SP-0003"));
    assert!(
        !body.contains("SP-0001"),
        "a label that was already printed is not printed again"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn the_picker_submits_one_code_per_ticked_box() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Black").await;
    let bin = app.location("Bin A1", "bin").await;

    // Exactly what the browser sends: spools, bins and info labels can share a
    // sheet, in the order they were ticked.
    let (status, body, _) = app
        .get_raw(&format!(
            "/labels?code={spool}&code=INFO-{bin}&code=INFO-{spool}"
        ))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.matches("class=\"label\"").count(), 3);
    assert!(body.contains("Filament Spool"), "the spool's own label");
    assert!(body.contains("in this bin?"), "the bin's info label");
    assert!(
        body.contains("Where is this spool?"),
        "the spool's info label"
    );
    assert!(
        body.contains("Selected labels"),
        "a mixed sheet has no single caption"
    );

    // The same code twice is one label, not two.
    let (_, once, _) = app
        .get_raw(&format!("/labels?code={spool}&code={spool}"))
        .await;
    assert_eq!(once.matches("class=\"label\"").count(), 1);

    app.cleanup().await;
}

#[tokio::test]
async fn change_selection_comes_back_with_the_same_ticks() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Black").await;
    let bin = app.location("Bin A1", "bin").await;

    let (status, body, _) = app
        .get_raw(&format!("/labels?pick=1&codes={spool},INFO-{bin}"))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body.matches("checked data-role=").count(),
        2,
        "the two picked boxes come back ticked, and only those"
    );
    assert!(
        !body.contains("class=\"sheet\""),
        "coming back shows the picker, not the sheet"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn the_sheet_remembers_its_picks_for_change_selection() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Black").await;

    let (status, body, _) = app.get_raw(&format!("/labels?codes={spool}")).await;
    assert_eq!(status, StatusCode::OK);
    // Askama escapes the ampersand; normalise whatever entity it chose.
    let body = body.replace("&#38;", "&").replace("&amp;", "&");
    assert!(
        body.contains(&format!("href=\"/labels?pick=1&codes={spool}\"")),
        "change selection carries the same codes back"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn large_qr_card_choices_survive_reprint_and_change_selection() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Black").await;

    let (status, body, _) = app
        .get_raw(&format!("/labels?codes={spool}&layout=cards&paper=a4"))
        .await;
    assert_eq!(status, StatusCode::OK);
    // Askama escapes the ampersand; normalise whatever entity it chose.
    let body = body.replace("&#38;", "&").replace("&amp;", "&");

    assert!(
        body.contains(&format!(
            "href=\"/labels?pick=1&codes={spool}&layout=cards&paper=a4\""
        )),
        "change selection keeps the card layout, paper and ticks"
    );
    assert!(body.contains("name=\"layout\" value=\"cards\""));
    assert!(body.contains("name=\"paper\" value=\"a4\""));
    assert!(
        body.contains("max=\"5\""),
        "large cards use six slots rather than thirty"
    );
    assert!(
        body.contains("count=6&layout=cards&paper=a4"),
        "the blank-card shortcut keeps the layout and paper"
    );
    assert!(
        body.contains("Cut along the dashed lines"),
        "the print instructions match the plain-paper layout"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn a_part_used_card_sheet_leaves_six_slot_positions_blank() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Black").await;

    let (status, body, _) = app
        .get_raw(&format!("/labels?codes={spool}&layout=cards&skip=4"))
        .await;
    assert_eq!(status, StatusCode::OK);

    assert_eq!(
        body.matches("class=\"label\"").count(),
        5,
        "four blank cards plus the real one"
    );
    assert_eq!(
        body.matches("/qr/").count(),
        1,
        "only one real code is printed"
    );
    assert!(
        body.contains("left: 81pt; top: 522pt"),
        "the fifth slot is on the last row"
    );
    assert!(body.contains("4 already-used cards"));

    app.cleanup().await;
}

#[tokio::test]
async fn the_picker_marks_which_spools_have_no_bin() {
    let app = TestApp::new().await;
    let bin = app.location("Bin A1", "bin").await;
    let (_, loose) = app
        .post("/api/spools", serde_json::json!({ "material": "PLA" }))
        .await;
    let (_, placed) = app
        .post(
            "/api/spools",
            serde_json::json!({ "material": "PLA", "location": bin }),
        )
        .await;
    let loose = loose["short_code"].as_str().unwrap().to_string();
    let placed = placed["short_code"].as_str().unwrap().to_string();

    let (status, body, _) = app.get_raw("/labels").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("data-select=\"unassigned\""),
        "the picker offers the shortcut"
    );

    let rows: Vec<&str> = body.split("<tr").collect();
    let loose_row = rows
        .iter()
        .find(|row| row.contains(&loose))
        .expect("the unassigned spool's row");
    assert!(
        loose_row.contains("data-unassigned=\"true\""),
        "an unassigned spool is marked"
    );
    let placed_row = rows
        .iter()
        .find(|row| row.contains(&placed))
        .expect("the assigned spool's row");
    assert!(
        !placed_row.contains("data-unassigned=\"true\""),
        "a spool with a bin is not marked"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn a_part_used_sheet_leaves_the_first_die_cuts_blank() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Black").await;

    let (status, body, _) = app.get_raw(&format!("/labels?codes={spool}&skip=4")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body.matches("class=\"label\"").count(),
        5,
        "four blank slots plus the real label"
    );
    assert_eq!(
        body.matches("/barcode/").count(),
        1,
        "only the real label is printed on"
    );
    assert!(
        body.contains("top: 108pt"),
        "the label starts on the second row, past the used die cuts"
    );
    assert!(
        body.contains("4 already-used labels"),
        "the sheet explains the gap"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn a_skip_larger_than_a_sheet_still_prints_something() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Black").await;

    let (status, body, _) = app.get_raw(&format!("/labels?codes={spool}&skip=40")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body.matches("class=\"label\"").count(),
        30,
        "the skip is clamped to one short of a full sheet"
    );
    assert_eq!(body.matches("/barcode/").count(), 1);

    app.cleanup().await;
}
