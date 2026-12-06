#![allow(dead_code)]

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use serde_json::Value;
use spoolodex::routes::{router, AppState};
use sqlx::SqlitePool;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tower::ServiceExt;

static COUNTER: AtomicU64 = AtomicU64::new(0);

pub struct TestApp {
    dir: PathBuf,
    pool: SqlitePool,
}

impl TestApp {
    pub async fn new() -> Self {
        let unique = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock before unix epoch")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("spoolodex-test-{nanos}-{unique}"));
        std::fs::create_dir_all(&dir).expect("create temp dir");

        let pool = spoolodex::db::connect(&dir.join("test.db"), Duration::from_secs(5))
            .await
            .expect("connect to database");

        Self { dir, pool }
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Close the pool, then remove the temporary directory.
    ///
    /// Windows can keep SQLite's file handles open for a moment after the pool
    /// closes, so retry rather than silently leaking the directory.
    pub async fn cleanup(self) {
        self.pool.close().await;
        for _ in 0..20 {
            match std::fs::remove_dir_all(&self.dir) {
                Ok(()) => return,
                Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        }
    }

    fn router(&self) -> Router {
        router(AppState::new(self.pool.clone()))
    }

    pub async fn call(
        &self,
        method: Method,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut builder = Request::builder().method(method).uri(uri);

        let body = match body {
            Some(value) => {
                builder = builder.header(header::CONTENT_TYPE, "application/json");
                Body::from(serde_json::to_vec(&value).expect("serialize body"))
            }
            None => Body::empty(),
        };

        let response = self
            .router()
            .oneshot(builder.body(body).expect("build request"))
            .await
            .expect("send request");

        let status = response.status();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("read body")
            .to_bytes();

        let value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };

        (status, value)
    }

    pub async fn get(&self, uri: &str) -> (StatusCode, Value) {
        self.call(Method::GET, uri, None).await
    }

    /// GET returning the raw body text and headers, for HTML and SVG routes.
    pub async fn get_raw(&self, uri: &str) -> (StatusCode, String, axum::http::HeaderMap) {
        let response = self
            .router()
            .oneshot(
                Request::builder()
                    .uri(uri)
                    .body(Body::empty())
                    .expect("build request"),
            )
            .await
            .expect("send request");

        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("read body")
            .to_bytes();

        (
            status,
            String::from_utf8_lossy(&bytes).into_owned(),
            headers,
        )
    }

    pub async fn post(&self, uri: &str, body: Value) -> (StatusCode, Value) {
        self.call(Method::POST, uri, Some(body)).await
    }

    pub async fn patch(&self, uri: &str, body: Value) -> (StatusCode, Value) {
        self.call(Method::PATCH, uri, Some(body)).await
    }

    pub async fn delete(&self, uri: &str) -> (StatusCode, Value) {
        self.call(Method::DELETE, uri, None).await
    }

    /// Create a spool and return its short code.
    pub async fn spool(&self, material: &str, color: &str) -> String {
        let (status, body) = self
            .post(
                "/api/spools",
                serde_json::json!({ "material": material, "color_name": color }),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "create spool: {body}");
        body["short_code"].as_str().expect("short_code").to_string()
    }

    /// Create a location and return its short code.
    pub async fn location(&self, name: &str, kind: &str) -> String {
        let (status, body) = self
            .post(
                "/api/locations",
                serde_json::json!({ "name": name, "kind": kind }),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "create location: {body}");
        body["short_code"].as_str().expect("short_code").to_string()
    }
}
