mod common;

use axum::http::StatusCode;
use common::TestApp;
use serde_json::json;

/// A solid-colour PNG of the requested size, encoded via the same `image`
/// crate the server uses.
fn png_of(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbImage::from_pixel(width, height, image::Rgb([200, 40, 40]));
    let mut buffer = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image)
        .write_to(&mut buffer, image::ImageFormat::Png)
        .expect("encode test png");
    buffer.into_inner()
}

#[tokio::test]
async fn barcode_lookup_reports_disabled_without_fetching() {
    let app = TestApp::new().await;

    let (status, body) = app.get("/api/lookup/barcode/8594174720014").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["enabled"], false);
    assert_eq!(body["candidates"].as_array().unwrap().len(), 0);
    assert!(body["message"].as_str().unwrap().contains("switched off"));

    app.cleanup().await;
}

#[tokio::test]
async fn barcode_lookup_rejects_non_numeric_codes() {
    let app = TestApp::new().await;

    for bad in ["../../etc/passwd", "PLA", "123", "1234567890123456"] {
        let (status, body) = app
            .get(&format!("/api/lookup/barcode/{}", url_escape(bad)))
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad} should be rejected");
        assert!(body["error"].is_string());
    }

    app.cleanup().await;
}

fn url_escape(raw: &str) -> String {
    raw.replace('/', "%2F")
}

#[tokio::test]
async fn barcode_lookup_serves_cached_results_without_network() {
    let app = TestApp::with_options(true).await;

    let payload = json!([{
        "source": "open-food-facts",
        "brand": "Prusament",
        "material": null,
        "color_name": null,
        "color_hex": null,
        "weight_grams": 1000,
        "name": "Filament spool",
        "image_url": null
    }]);

    sqlx::query("INSERT INTO lookup_cache (key, payload) VALUES (?, ?)")
        .bind("barcode:8594174720014")
        .bind(payload.to_string())
        .execute(app.pool())
        .await
        .expect("seed cache");

    let (status, body) = app.get("/api/lookup/barcode/8594174720014").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["cached"], true, "must come from the cache");
    assert_eq!(body["candidates"][0]["brand"], "Prusament");

    app.cleanup().await;
}

#[tokio::test]
async fn expired_cache_rows_are_ignored() {
    let app = TestApp::with_options(true).await;

    sqlx::query(
        "INSERT INTO lookup_cache (key, payload, fetched_at)
         VALUES (?, ?, datetime('now', '-400 days'))",
    )
    .bind("barcode:1234567890123")
    .bind("[]")
    .execute(app.pool())
    .await
    .expect("seed stale cache");

    let cached = spoolodex::recognizers::cached(app.pool(), "barcode:1234567890123", "-30 days")
        .await
        .expect("read cache");

    assert!(cached.is_none(), "a 400-day-old row must not be served");

    app.cleanup().await;
}

#[tokio::test]
async fn photo_lookup_reports_disabled_when_unconfigured() {
    let app = TestApp::new().await;

    let (status, body) = app
        .post_file(
            "/api/lookup/photo",
            "photo",
            "spool.png",
            "image/png",
            png_of(64, 64),
        )
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["enabled"], false);
    assert!(body["message"].as_str().unwrap().contains("not configured"));

    app.cleanup().await;
}

#[tokio::test]
async fn photo_upload_stores_a_downscaled_jpeg() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Red").await;

    let (status, body) = app
        .post_file(
            &format!("/api/spools/{spool}/photo"),
            "photo",
            "big.png",
            "image/png",
            png_of(2000, 1000),
        )
        .await;

    assert_eq!(status, StatusCode::OK, "upload failed: {body}");
    assert_eq!(body["width"], 800, "longest edge is capped at 800");
    assert_eq!(body["height"], 400, "aspect ratio is preserved");
    assert_eq!(body["image_url"], "/images/1.jpg");

    // The spool now advertises the image.
    let (_, detail) = app.get(&format!("/api/spools/{spool}")).await;
    assert_eq!(detail["image_url"], "/images/1.jpg");

    // And it is served back as JPEG.
    let (status, bytes) = app.get_bytes("/images/1.jpg").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        spoolodex::images::format_of(&bytes),
        Some(image::ImageFormat::Jpeg),
        "stored photo must be a JPEG"
    );

    app.cleanup().await;
}

#[tokio::test]
async fn small_photos_are_not_upscaled() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Red").await;

    let (status, body) = app
        .post_file(
            &format!("/api/spools/{spool}/photo"),
            "photo",
            "small.png",
            "image/png",
            png_of(120, 90),
        )
        .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["width"], 120);
    assert_eq!(body["height"], 90);

    app.cleanup().await;
}

#[tokio::test]
async fn non_image_uploads_are_refused() {
    let app = TestApp::new().await;
    let spool = app.spool("PLA", "Red").await;

    let (status, body) = app
        .post_file(
            &format!("/api/spools/{spool}/photo"),
            "photo",
            "notes.txt",
            "text/plain",
            b"this is definitely not an image".to_vec(),
        )
        .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("image"));

    app.cleanup().await;
}

#[tokio::test]
async fn image_route_only_serves_our_own_filenames() {
    let app = TestApp::new().await;

    for path in [
        "/images/999.jpg",
        "/images/abc.jpg",
        "/images/1.png",
        "/images/.jpg",
    ] {
        let (status, _) = app.get_bytes(path).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path} should 404");
    }

    // A traversal attempt is escaped by the client or rejected by the router.
    let (status, _) = app.get_bytes("/images/..%2F..%2Fspoolodex.db").await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    app.cleanup().await;
}

#[tokio::test]
async fn config_endpoint_describes_enrichment() {
    let app = TestApp::new().await;

    let (status, body) = app.get("/api/config").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["barcode_lookup"], false);
    assert_eq!(body["vision_enabled"], false);
    assert_eq!(body["image_max_px"], 800);

    app.cleanup().await;
}

#[tokio::test]
async fn add_form_accepts_a_sticker_code() {
    let app = TestApp::new().await;

    let response = app
        .post_form(
            "/spools/new",
            &[
                ("material", "PLA"),
                ("color_name", "Red"),
                ("code", "0001234567"),
            ],
        )
        .await;

    assert_eq!(response, StatusCode::SEE_OTHER);

    let (status, body) = app.get("/api/spools/0001234567").await;
    assert_eq!(status, StatusCode::OK, "sticker code became the short code");
    assert_eq!(body["short_code"], "0001234567");

    app.cleanup().await;
}

#[tokio::test]
async fn spools_page_states_which_enrichment_is_available() {
    let app = TestApp::new().await;

    let (status, body, _) = app.get_raw("/spools").await;

    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("data-vision-enabled=\"false\""));
    assert!(body.contains("data-barcode-enabled=\"false\""));
    assert!(body.contains("Photo recognition is not configured"));

    app.cleanup().await;
}
