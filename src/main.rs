use anyhow::{Context, Result};
use axum_server::tls_rustls::RustlsConfig;
use spoolodex::{config, db, routes};
use std::net::SocketAddr;
use std::time::Duration;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<()> {
    let config = config::Config::load().context("loading configuration")?;

    let filter =
        EnvFilter::try_new(config.log_filter.as_str()).unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    std::fs::create_dir_all(&config.data_dir)
        .with_context(|| format!("creating data directory {}", config.data_dir.display()))?;
    std::fs::create_dir_all(config.images_dir())
        .with_context(|| format!("creating image directory {}", config.images_dir().display()))?;

    let pool = db::connect(&config.database_path(), config.busy_timeout())
        .await
        .context("connecting to database")?;

    tracing::info!(
        barcode_lookup = config.barcode_lookup,
        catalog_sync = config.catalog_sync,
        vision = %if config.vision_enabled() { config.vision_provider.as_str() } else { "none" },
        "enrichment configuration"
    );

    if config.catalog_sync {
        spawn_catalog_refresh(pool.clone(), config.clone());
    }

    spoolodex::scanner::spawn(std::sync::Arc::new(config.clone()));

    let tls_enabled = config.tls().is_some();
    let app = routes::router(
        routes::AppState::new(pool)
            .with_tls(tls_enabled)
            .with_config(std::sync::Arc::new(config.clone())),
    );

    let addr = SocketAddr::from(([0, 0, 0, 0], config.port));

    match config.tls() {
        Some((cert, key)) => serve_tls(app, addr, cert, key).await,
        None => {
            tracing::warn!(
                "serving plain HTTP — phone camera and NFC need a secure context; \
                 set TLS_CERT and TLS_KEY to enable HTTPS"
            );
            serve_http(app, addr).await
        }
    }
}

/// Pull the filament catalogue in the background. Blocking startup on a
/// multi-megabyte download would leave the Pi unreachable for tens of seconds.
fn spawn_catalog_refresh(pool: sqlx::SqlitePool, config: config::Config) {
    tokio::spawn(async move {
        match spoolodex::catalog::needs_refresh(&pool, config.catalog_refresh_hours).await {
            Ok(false) => tracing::debug!("catalogue is fresh"),
            Ok(true) => {
                let client = reqwest::Client::builder()
                    .timeout(Duration::from_secs(120))
                    .user_agent(concat!("Spoolodex/", env!("CARGO_PKG_VERSION")))
                    .build()
                    .unwrap_or_default();

                for report in spoolodex::catalog::refresh_all(&pool, &client).await {
                    match report.imported {
                        Some(count) => {
                            tracing::info!(source = %report.source, count, "catalogue refreshed")
                        }
                        None => tracing::warn!(
                            source = %report.source,
                            error = %report.error.unwrap_or_default(),
                            "catalogue refresh failed"
                        ),
                    }
                }
            }
            Err(error) => tracing::warn!(error = ?error, "catalogue freshness check failed"),
        }
    });
}

async fn serve_http(app: axum::Router, addr: SocketAddr) -> Result<()> {
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("binding {addr}"))?;

    tracing::info!(%addr, scheme = "http", version = spoolodex::VERSION, "Spoolodex listening");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("serving HTTP")?;

    Ok(())
}

async fn serve_tls(
    app: axum::Router,
    addr: SocketAddr,
    cert: &std::path::Path,
    key: &std::path::Path,
) -> Result<()> {
    let tls = RustlsConfig::from_pem_file(cert, key)
        .await
        .with_context(|| format!("loading TLS material from {}", cert.display()))?;

    tracing::info!(%addr, scheme = "https", version = spoolodex::VERSION, "Spoolodex listening");

    let handle = axum_server::Handle::new();
    let shutdown_handle = handle.clone();
    tokio::spawn(async move {
        shutdown_signal().await;
        shutdown_handle.graceful_shutdown(Some(Duration::from_secs(5)));
    });

    axum_server::bind_rustls(addr, tls)
        .handle(handle)
        .serve(app.into_make_service())
        .await
        .context("serving HTTPS")?;

    Ok(())
}

/// Resolve on Ctrl-C or SIGTERM. SIGTERM is what `docker stop` and systemd
/// send, so handling only Ctrl-C would mean never shutting down gracefully
/// in production.
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => {
                tracing::warn!(%error, "cannot listen for SIGTERM");
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }

    tracing::info!("shutdown signal received");
}
