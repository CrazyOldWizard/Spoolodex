use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const DEFAULT_PORT: u16 = 8080;
pub const DEFAULT_LOG_FILTER: &str = "info";
pub const DEFAULT_BUSY_TIMEOUT_SECS: u64 = 5;

/// Runtime configuration.
///
/// Precedence: environment variables override `$DATA_DIR/config.toml`, which
/// overrides the defaults below. Secrets are environment-only by policy.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub port: u16,
    pub data_dir: PathBuf,
    pub log_filter: String,
    pub busy_timeout_secs: u64,
    /// PEM certificate chain. Set together with `tls_key` to serve HTTPS.
    pub tls_cert: Option<PathBuf>,
    /// PEM private key, paired with `tls_cert`.
    pub tls_key: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            port: DEFAULT_PORT,
            data_dir: PathBuf::from("data"),
            log_filter: DEFAULT_LOG_FILTER.to_string(),
            busy_timeout_secs: DEFAULT_BUSY_TIMEOUT_SECS,
            tls_cert: None,
            tls_key: None,
        }
    }
}

impl Config {
    pub fn load() -> Result<Self> {
        let data_dir = std::env::var_os("DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("data"));

        let mut config = Config::default();
        let config_path = data_dir.join("config.toml");
        if config_path.exists() {
            let text = std::fs::read_to_string(&config_path)
                .with_context(|| format!("reading {}", config_path.display()))?;
            config = toml::from_str(&text)
                .with_context(|| format!("parsing {}", config_path.display()))?;
        }

        config.data_dir = data_dir;

        if let Ok(port) = std::env::var("PORT") {
            config.port = port.parse().context("PORT must be a valid u16")?;
        }
        if let Ok(filter) = std::env::var("RUST_LOG") {
            if !filter.trim().is_empty() {
                config.log_filter = filter;
            }
        }
        if let Ok(cert) = std::env::var("TLS_CERT") {
            if !cert.trim().is_empty() {
                config.tls_cert = Some(PathBuf::from(cert));
            }
        }
        if let Ok(key) = std::env::var("TLS_KEY") {
            if !key.trim().is_empty() {
                config.tls_key = Some(PathBuf::from(key));
            }
        }

        match (&config.tls_cert, &config.tls_key) {
            (Some(_), Some(_)) | (None, None) => {}
            _ => {
                anyhow::bail!("TLS_CERT and TLS_KEY must be set together");
            }
        }

        Ok(config)
    }

    /// Cert and key paths when HTTPS is configured.
    pub fn tls(&self) -> Option<(&Path, &Path)> {
        match (&self.tls_cert, &self.tls_key) {
            (Some(cert), Some(key)) => Some((cert.as_path(), key.as_path())),
            _ => None,
        }
    }

    pub fn database_path(&self) -> PathBuf {
        self.data_dir.join("spoolodex.db")
    }

    pub fn busy_timeout(&self) -> Duration {
        Duration::from_secs(self.busy_timeout_secs)
    }
}
