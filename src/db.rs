use anyhow::{Context, Result};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::SqlitePool;
use std::path::Path;
use std::time::Duration;

/// Open the SQLite pool and apply migrations.
///
/// The connection pragmas are set here rather than in a migration: SQLite
/// refuses to change `journal_mode` inside a transaction, and sqlx runs each
/// migration inside one, so a `PRAGMA journal_mode = WAL;` in a migration file
/// silently does nothing. `SqliteConnectOptions` applies them to every pooled
/// connection instead.
pub async fn connect(path: &Path, busy_timeout: Duration) -> Result<SqlitePool> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(busy_timeout);

    let pool = SqlitePoolOptions::new()
        .max_connections(4)
        .acquire_timeout(busy_timeout)
        .connect_with(options)
        .await
        .with_context(|| format!("opening sqlite database at {}", path.display()))?;

    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .context("running database migrations")?;

    Ok(pool)
}
