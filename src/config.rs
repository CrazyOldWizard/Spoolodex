use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const DEFAULT_PORT: u16 = 8080;
pub const DEFAULT_LOG_FILTER: &str = "info";
pub const DEFAULT_BUSY_TIMEOUT_SECS: u64 = 5;
pub const DEFAULT_IMAGE_MAX_PX: u32 = 800;
pub const DEFAULT_CACHE_DAYS: u64 = 30;
pub const DEFAULT_VISION_MODEL: &str = "gpt-4o-mini";
pub const DEFAULT_CATALOG_REFRESH_HOURS: i64 = 24;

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
    /// Longest edge, in pixels, that an uploaded photo is scaled down to.
    pub image_max_px: u32,
    /// How long a barcode lookup result is reused before being refreshed.
    pub lookup_cache_days: u64,
    /// Enable the UPCitemdb / Open Food Facts barcode lookup pipeline.
    pub barcode_lookup: bool,
    /// Import SpoolmanDB and the Open Filament Database for the add form.
    pub catalog_sync: bool,
    /// How stale the cached catalogue may get before it is refreshed.
    pub catalog_refresh_hours: i64,
    /// Pin the on-device barcode scanner bridge to one device. Accepts a device
    /// path or a fragment of a `/dev/input/by-id` name, and overrides auto mode.
    pub scanner_device: Option<String>,
    /// Read every USB HID keyboard device, including ones plugged in later.
    /// Only used when `scanner_device` is unset.
    pub scanner_auto: bool,
    /// Vision provider: `none` or `openai`. Without a key this is forced off.
    pub vision_provider: String,
    pub vision_model: String,
    /// Secret, environment-only — `serde(skip)` makes that structural.
    #[serde(skip)]
    pub openai_api_key: Option<String>,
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
            image_max_px: DEFAULT_IMAGE_MAX_PX,
            lookup_cache_days: DEFAULT_CACHE_DAYS,
            barcode_lookup: true,
            catalog_sync: true,
            catalog_refresh_hours: DEFAULT_CATALOG_REFRESH_HOURS,
            scanner_device: None,
            scanner_auto: false,
            vision_provider: "none".to_string(),
            vision_model: DEFAULT_VISION_MODEL.to_string(),
            openai_api_key: None,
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

        if let Ok(value) = std::env::var("BARCODE_LOOKUP") {
            config.barcode_lookup = parse_bool(&value);
        }
        if let Ok(value) = std::env::var("CATALOG_SYNC") {
            config.catalog_sync = parse_bool(&value);
        }
        if let Ok(value) = std::env::var("CATALOG_REFRESH_HOURS") {
            if let Ok(hours) = value.trim().parse::<i64>() {
                config.catalog_refresh_hours = hours.max(1);
            }
        }
        if let Ok(value) = std::env::var("SCANNER_DEVICE") {
            let value = value.trim().to_string();
            if !value.is_empty() {
                config.scanner_device = Some(value);
            }
        }
        if let Ok(value) = std::env::var("SCANNER_AUTO") {
            config.scanner_auto = parse_bool(&value);
        }
        if let Ok(provider) = std::env::var("VISION_PROVIDER") {
            let provider = provider.trim().to_ascii_lowercase();
            if !provider.is_empty() {
                config.vision_provider = provider;
            }
        }
        if let Ok(model) = std::env::var("VISION_MODEL") {
            if !model.trim().is_empty() {
                config.vision_model = model.trim().to_string();
            }
        }
        if let Ok(key) = std::env::var("OPENAI_API_KEY") {
            if !key.trim().is_empty() {
                config.openai_api_key = Some(key);
            }
        }

        if config.vision_provider != "none" && config.openai_api_key.is_none() {
            anyhow::bail!(
                "VISION_PROVIDER={} needs OPENAI_API_KEY; set the key or use VISION_PROVIDER=none",
                config.vision_provider
            );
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

    /// True when photo recognition is configured and usable.
    pub fn vision_enabled(&self) -> bool {
        self.vision_provider != "none" && self.openai_api_key.is_some()
    }

    pub fn images_dir(&self) -> PathBuf {
        self.data_dir.join("images")
    }

    pub fn database_path(&self) -> PathBuf {
        self.data_dir.join("spoolodex.db")
    }

    pub fn busy_timeout(&self) -> Duration {
        Duration::from_secs(self.busy_timeout_secs)
    }

    /// Cache lifetime as a SQLite modifier, e.g. `-30 days`.
    pub fn cache_window(&self) -> String {
        format!("-{} days", self.lookup_cache_days)
    }
}

fn parse_bool(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}
