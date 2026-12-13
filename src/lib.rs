//! Spoolodex — self-hosted 3D printer filament spool tracker.
//!
//! Library target so integration tests can exercise the router directly.

pub mod catalog;
pub mod color;
pub mod config;
pub mod db;
pub mod error;
pub mod events;
pub mod filament;
pub mod images;
pub mod models;
pub mod recognizers;
pub mod repo;
pub mod routes;
pub mod scan_code;
pub mod scanner;
pub mod search;
pub mod voice;

/// Package version reported by `/version`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
