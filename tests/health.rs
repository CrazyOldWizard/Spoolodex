mod common;

use axum::http::StatusCode;
use common::TestApp;

#[tokio::test]
async fn healthz_reports_ok_and_migrations_ran() {
    let app = TestApp::new().await;

    let (status, body) = app.get("/healthz").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");

    let tables: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sqlite_master WHERE type = 'table'
         AND name IN ('spools','locations','movements','settings','scan_sessions')",
    )
    .fetch_one(app.pool())
    .await
    .expect("query sqlite_master");

    assert_eq!(tables, 5, "all core tables should exist after migration");

    app.cleanup().await;
}

#[tokio::test]
async fn version_reports_the_package() {
    let app = TestApp::new().await;

    let (status, body) = app.get("/version").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["name"], "spoolodex");
    assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));

    app.cleanup().await;
}
