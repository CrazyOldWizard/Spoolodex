//! Shared queries used by both the JSON API and the HTML views.

use crate::error::{AppError, AppResult};
use crate::models::{Location, Movement, Spool};
use sqlx::{SqliteConnection, SqlitePool};
use std::collections::HashMap;

pub const SPOOL_PREFIX: &str = "SP";
pub const SCAN_TTL_MINUTES: i64 = 5;

pub fn location_prefix(kind: &str) -> &'static str {
    match kind {
        "room" => "ROOM",
        "shelf" => "SHF",
        "bin" => "BIN",
        "printer" => "PRN",
        _ => "LOC",
    }
}

/// Resolve by numeric id or by case-insensitive short code.
fn parse_id(raw: &str) -> Option<i64> {
    if raw.chars().all(|c| c.is_ascii_digit()) && !raw.is_empty() {
        raw.parse().ok()
    } else {
        None
    }
}

pub async fn find_spool(pool: &SqlitePool, id_or_code: &str) -> AppResult<Spool> {
    let key = id_or_code.trim();

    // Short code first: sticker labels are frequently all digits, so a numeric
    // code must not be mistaken for a primary key.
    if let Some(spool) =
        sqlx::query_as::<_, Spool>("SELECT * FROM spools WHERE short_code = ? COLLATE NOCASE")
            .bind(key)
            .fetch_optional(pool)
            .await?
    {
        return Ok(spool);
    }

    if let Some(id) = parse_id(key) {
        if let Some(spool) = sqlx::query_as::<_, Spool>("SELECT * FROM spools WHERE id = ?")
            .bind(id)
            .fetch_optional(pool)
            .await?
        {
            return Ok(spool);
        }
    }

    Err(AppError::not_found(format!("no spool matches '{key}'")))
}

/// Spool by short code, falling back to the manufacturer barcode.
///
/// Scanned text can be one of our own QR deep links, so it is normalised to a
/// bare code first. Barcodes may be alphanumeric (Amazon ASINs), so both
/// columns compare case-insensitively.
pub async fn find_spool_for_scan(pool: &SqlitePool, code: &str) -> AppResult<Option<Spool>> {
    let key = crate::scan_code::normalize(code);
    if key.is_empty() {
        return Ok(None);
    }

    let by_code =
        sqlx::query_as::<_, Spool>("SELECT * FROM spools WHERE short_code = ? COLLATE NOCASE")
            .bind(key.as_str())
            .fetch_optional(pool)
            .await?;
    if by_code.is_some() {
        return Ok(by_code);
    }

    let by_barcode =
        sqlx::query_as::<_, Spool>("SELECT * FROM spools WHERE barcode = ? COLLATE NOCASE")
            .bind(key.as_str())
            .fetch_optional(pool)
            .await?;
    if by_barcode.is_some() {
        return Ok(by_barcode);
    }

    // Last resort: a pre-printed label sheet may say SPOOL-0001 or SP-1.
    match crate::scan_code::alias(&key) {
        Some(alias) => Ok(sqlx::query_as::<_, Spool>(
            "SELECT * FROM spools WHERE short_code = ? COLLATE NOCASE",
        )
        .bind(alias)
        .fetch_optional(pool)
        .await?),
        None => Ok(None),
    }
}

pub async fn find_location(pool: &SqlitePool, id_or_code: &str) -> AppResult<Location> {
    let key = crate::scan_code::normalize(id_or_code);

    if let Some(location) =
        sqlx::query_as::<_, Location>("SELECT * FROM locations WHERE short_code = ? COLLATE NOCASE")
            .bind(key.as_str())
            .fetch_optional(pool)
            .await?
    {
        return Ok(location);
    }

    if let Some(id) = parse_id(&key) {
        if let Some(location) =
            sqlx::query_as::<_, Location>("SELECT * FROM locations WHERE id = ?")
                .bind(id)
                .fetch_optional(pool)
                .await?
        {
            return Ok(location);
        }
    }

    // Pre-printed sheets pad differently: BIN-01 rather than BIN-0001.
    if let Some(alias) = crate::scan_code::alias(&key) {
        if let Some(location) = sqlx::query_as::<_, Location>(
            "SELECT * FROM locations WHERE short_code = ? COLLATE NOCASE",
        )
        .bind(alias)
        .fetch_optional(pool)
        .await?
        {
            return Ok(location);
        }
    }

    Err(AppError::not_found(format!("no location matches '{key}'")))
}

pub async fn find_location_opt(pool: &SqlitePool, id_or_code: &str) -> AppResult<Option<Location>> {
    match find_location(pool, id_or_code).await {
        Ok(location) => Ok(Some(location)),
        Err(AppError::NotFound(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

/// All locations keyed by id, for cheap label lookups.
pub async fn location_map(pool: &SqlitePool) -> AppResult<HashMap<i64, Location>> {
    let rows = sqlx::query_as::<_, Location>("SELECT * FROM locations ORDER BY short_code")
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(|l| (l.id, l)).collect())
}

pub async fn next_spool_code(conn: &mut SqliteConnection) -> Result<String, sqlx::Error> {
    let pattern = format!("{SPOOL_PREFIX}-%");
    let max: Option<i64> = sqlx::query_scalar(
        "SELECT MAX(CAST(substr(short_code, ?) AS INTEGER)) FROM spools WHERE short_code LIKE ?",
    )
    .bind((SPOOL_PREFIX.len() + 2) as i64)
    .bind(pattern)
    .fetch_one(&mut *conn)
    .await?;

    let next = allocate(conn, "spool_seq", max.unwrap_or(0)).await?;
    Ok(format!("{SPOOL_PREFIX}-{next:04}"))
}

pub async fn next_location_code(
    conn: &mut SqliteConnection,
    kind: &str,
) -> Result<String, sqlx::Error> {
    let prefix = location_prefix(kind);
    let pattern = format!("{prefix}-%");
    let max: Option<i64> = sqlx::query_scalar(
        "SELECT MAX(CAST(substr(short_code, ?) AS INTEGER)) FROM locations WHERE short_code LIKE ?",
    )
    .bind((prefix.len() + 2) as i64)
    .bind(pattern)
    .fetch_one(&mut *conn)
    .await?;

    let next = allocate(conn, &format!("location_seq:{prefix}"), max.unwrap_or(0)).await?;
    Ok(format!("{prefix}-{next:04}"))
}

/// Hand out the next number for a prefix.
///
/// A sticker carries its code forever, so numbers must never be reused: a hard
/// delete frees the row but not the number. The high-water mark therefore lives
/// in `settings`, seeded from whatever is still in the table during the upgrade
/// from `MAX(short_code) + 1`.
async fn allocate(
    conn: &mut SqliteConnection,
    key: &str,
    highest_in_use: i64,
) -> Result<i64, sqlx::Error> {
    let stored: Option<i64> =
        sqlx::query_scalar("SELECT CAST(value AS INTEGER) FROM settings WHERE key = ?")
            .bind(key)
            .fetch_optional(&mut *conn)
            .await?;

    let next = highest_in_use.max(stored.unwrap_or(0)) + 1;

    sqlx::query(
        "INSERT INTO settings (key, value) VALUES (?, ?)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind(key)
    .bind(next.to_string())
    .execute(&mut *conn)
    .await?;

    Ok(next)
}

/// Retire or restore a spool. Retiring keeps the row, its photo and its
/// history; it only drops out of lists and out of the scan-to-move flow.
pub async fn set_spool_retired(pool: &SqlitePool, id: i64, retired: bool) -> AppResult<()> {
    sqlx::query(
        "UPDATE spools
         SET retired_at = CASE WHEN ? THEN datetime('now') ELSE NULL END,
             updated_at = datetime('now')
         WHERE id = ?",
    )
    .bind(retired)
    .bind(id)
    .execute(pool)
    .await?;

    Ok(())
}

pub async fn set_location_retired(pool: &SqlitePool, id: i64, retired: bool) -> AppResult<()> {
    sqlx::query("UPDATE locations SET retired_at = CASE WHEN ? THEN datetime('now') ELSE NULL END WHERE id = ?")
        .bind(retired)
        .bind(id)
        .execute(pool)
        .await?;

    Ok(())
}

/// Spools still in circulation inside a location.
pub async fn live_spool_count(pool: &SqlitePool, location_id: i64) -> AppResult<i64> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM spools WHERE location_id = ? AND retired_at IS NULL",
    )
    .bind(location_id)
    .fetch_one(pool)
    .await?)
}

/// Retire every live spool in a location, leaving it assigned so restoring the
/// bin puts them back where they were.
pub async fn retire_spools_in(pool: &SqlitePool, location_id: i64) -> AppResult<u64> {
    let retired = sqlx::query(
        "UPDATE spools
         SET retired_at = datetime('now'), updated_at = datetime('now')
         WHERE location_id = ? AND retired_at IS NULL",
    )
    .bind(location_id)
    .execute(pool)
    .await?;

    Ok(retired.rows_affected())
}

/// Empty a location, recording each spool's departure so its history explains
/// why it is no longer in that bin.
pub async fn unassign_spools_in(
    pool: &SqlitePool,
    location_id: i64,
    source: &str,
) -> AppResult<u64> {
    let mut tx = pool.begin().await?;

    let ids: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM spools WHERE location_id = ? AND retired_at IS NULL")
            .bind(location_id)
            .fetch_all(&mut *tx)
            .await?;

    for id in &ids {
        sqlx::query(
            "UPDATE spools SET location_id = NULL, updated_at = datetime('now') WHERE id = ?",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        record_move(&mut tx, *id, Some(location_id), None, source).await?;
    }

    tx.commit().await?;
    Ok(ids.len() as u64)
}

pub async fn record_move(
    conn: &mut SqliteConnection,
    spool_id: i64,
    from_location_id: Option<i64>,
    to_location_id: Option<i64>,
    source: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO movements (spool_id, from_location_id, to_location_id, source)
         VALUES (?, ?, ?, ?)",
    )
    .bind(spool_id)
    .bind(from_location_id)
    .bind(to_location_id)
    .bind(source)
    .execute(&mut *conn)
    .await?;

    Ok(())
}

/// Ids matching free text: full-text hits first (by relevance), then code and
/// barcode substring matches, then spools whose stored colour is what was asked
/// about even when nobody wrote the word down.
///
/// The FTS index covers brand, material, colour and notes but deliberately not
/// `short_code`, so a code the user types has to be matched separately.
pub async fn search_spool_ids(pool: &SqlitePool, query: &str) -> AppResult<Vec<i64>> {
    let by_text = ids_matching_text(pool, query).await?;
    let by_colour = ids_matching_colours(pool, query).await?;
    Ok(crate::search::merge_ids(&by_text, &by_colour))
}

/// Full-text and code/barcode matches, with no colour reasoning.
async fn ids_matching_text(pool: &SqlitePool, query: &str) -> AppResult<Vec<i64>> {
    let mut ranked = Vec::new();

    if let Some(expression) = crate::search::fts_query(query) {
        ranked = sqlx::query_scalar::<_, i64>(
            "SELECT rowid FROM spools_fts WHERE spools_fts MATCH ? ORDER BY rank",
        )
        .bind(expression)
        .fetch_all(pool)
        .await?;
    }

    let pattern = format!("%{}%", query.trim());
    let by_code = sqlx::query_scalar::<_, i64>(
        "SELECT id FROM spools
         WHERE short_code LIKE ? COLLATE NOCASE OR barcode LIKE ?
         ORDER BY short_code",
    )
    .bind(&pattern)
    .bind(&pattern)
    .fetch_all(pool)
    .await?;

    Ok(crate::search::merge_ids(&ranked, &by_code))
}

/// Ids whose stored colour answers a colour word in the query.
///
/// Naming happens in Rust rather than SQL because it is a nearest-reference
/// lookup over a fixed palette; the table is small enough that reading the
/// colour columns costs less than keeping a derived column in step.
///
/// The rest of the query still has to match, so "red PETG" is not widened to
/// every red spool — only the colour word is allowed to match a hex instead of
/// text. Intensity words ("dark red") are ignored for that purpose.
async fn ids_matching_colours(pool: &SqlitePool, query: &str) -> AppResult<Vec<i64>> {
    let terms = crate::color::query_terms(query);
    if terms.is_empty() {
        return Ok(Vec::new());
    }

    let rest: Vec<&str> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .filter(|token| crate::color::lookup(token).is_none())
        .filter(|token| !crate::color::is_modifier(token))
        .collect();

    let rows: Vec<(i64, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT id, color_name, color_hex FROM spools ORDER BY id")
            .fetch_all(pool)
            .await?;

    let wanted: Vec<i64> = rows
        .into_iter()
        .filter(|(_, name, hex)| {
            terms
                .iter()
                .any(|term| crate::color::matches(term, name.as_deref(), hex.as_deref()))
        })
        .map(|(id, _, _)| id)
        .collect();

    if rest.is_empty() {
        return Ok(wanted);
    }

    let keep: std::collections::HashSet<i64> = ids_matching_text(pool, &rest.join(" "))
        .await?
        .into_iter()
        .collect();

    Ok(wanted.into_iter().filter(|id| keep.contains(id)).collect())
}

pub async fn spool_history(
    pool: &SqlitePool,
    spool_id: i64,
    limit: i64,
) -> AppResult<Vec<Movement>> {
    Ok(sqlx::query_as::<_, Movement>(
        "SELECT * FROM movements WHERE spool_id = ? ORDER BY id DESC LIMIT ?",
    )
    .bind(spool_id)
    .bind(limit)
    .fetch_all(pool)
    .await?)
}

/// Drop sessions whose TTL has elapsed. Called before opening a new one.
pub async fn purge_expired_scan_sessions(pool: &SqlitePool) -> AppResult<()> {
    sqlx::query("DELETE FROM scan_sessions WHERE expires_at <= datetime('now')")
        .execute(pool)
        .await?;
    Ok(())
}
