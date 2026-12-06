use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use std::time::Duration;
use tower::ServiceExt;

#[tokio::test]
async fn healthz_reports_ok_and_migrations_ran() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before unix epoch")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("spoolodex-test-{nanos}"));
    std::fs::create_dir_all(&dir).expect("create temp dir");

    let pool = spoolodex::db::connect(&dir.join("test.db"), Duration::from_secs(5))
        .await
        .expect("connect to database");

    let app = spoolodex::routes::router(spoolodex::routes::AppState { pool: pool.clone() });

    let response = app
        .oneshot(
            Request::builder()
                .uri("/healthz")
                .body(Body::empty())
                .expect("build request"),
        )
        .await
        .expect("send request");

    assert_eq!(response.status(), StatusCode::OK);

    let body = response
        .into_body()
        .collect()
        .await
        .expect("read body")
        .to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).expect("parse json");
    assert_eq!(json["status"], "ok");

    let tables: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name IN ('spools','locations','movements','settings')",
    )
    .fetch_one(&pool)
    .await
    .expect("query sqlite_master");
    assert_eq!(tables, 4, "all core tables should exist after migration");

    pool.close().await;
    std::fs::remove_dir_all(&dir).ok();
}
