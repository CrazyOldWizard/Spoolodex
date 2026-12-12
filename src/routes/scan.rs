//! The core interaction: scan a spool, then scan a bin, and the spool moves.

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::error::AppResult;
use crate::events::Event;
use crate::models::{spool_label, spool_title, Location, LocationRef, Spool, SpoolRef};
use crate::repo::{self, SCAN_TTL_MINUTES};
use crate::routes::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/scan", post(scan))
        .route("/scan/state", get(current_state))
        .route("/scan/last", get(last_scan))
        .route("/scan/reset", post(reset))
}

#[derive(Debug, Deserialize)]
pub struct ScanRequest {
    pub code: String,
    #[serde(default)]
    pub session_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SessionParams {
    #[serde(default)]
    pub session_id: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct ResetRequest {
    #[serde(default)]
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanAction {
    /// A spool is held; the next scan should be a location.
    AwaitingBin,
    /// A location was scanned but no spool is held.
    AwaitingSpool,
    /// The spool moved into the scanned location.
    Moved,
    /// An info label was scanned: the record was looked up and reported, and
    /// nothing changed. A held spool stays held.
    Info,
    /// The code belongs to a record that was retired.
    Retired,
    /// Nothing matched the code.
    Unknown,
    /// No open session.
    #[default]
    Idle,
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct ScanSuggestion {
    /// `spool` or `location`.
    pub target: String,
    /// Location kind, when the target is a location.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    pub code: String,
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct ScanResponse {
    pub action: ScanAction,
    /// Monotonic id so a reader knows whether this is a scan it has already seen.
    pub seq: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spool: Option<SpoolRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<LocationRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<LocationRef>,
    /// The place an info scan resolved, when it named a spool.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<LocationRef>,
    /// What an info scan found inside the place it named.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub contents: Vec<ContentsSpool>,
    /// Absent fields are omitted from the JSON, so a successful scan stays small.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggest: Option<ScanSuggestion>,
    pub message: String,
}

/// One spool found inside a scanned place.
///
/// Carries the filament itself rather than just the count, so a bin's info scan
/// can name what is actually in it: "Prusament Galaxy Black PLA", its colour and
/// what is left on the roll.
#[derive(Debug, Clone, Serialize)]
pub struct ContentsSpool {
    pub short_code: String,
    /// Filament description without the code, e.g. "Prusament Galaxy Black PLA".
    /// `UNKNOWN` when nobody has filled the spool in yet.
    pub label: String,
    pub material: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_hex: Option<String>,
    /// Grams left on the roll, when it has been weighed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining_g: Option<i64>,
}

impl From<&Spool> for ContentsSpool {
    fn from(spool: &Spool) -> Self {
        Self {
            short_code: spool.short_code.clone(),
            label: spool_title(spool),
            material: spool.material.clone(),
            color_hex: spool.color_hex.clone(),
            remaining_g: spool.weight_remaining_g,
        }
    }
}

#[derive(Debug, FromRow)]
struct ScanSession {
    id: String,
    spool_id: i64,
}

async fn open_session(
    state: &AppState,
    previous: Option<&str>,
    spool_id: i64,
) -> AppResult<String> {
    repo::purge_expired_scan_sessions(&state.pool).await?;

    let session_id = Uuid::new_v4().to_string();
    let ttl = format!("+{SCAN_TTL_MINUTES} minutes");

    let mut tx = state.pool.begin().await?;
    // Replace the caller's previous session so a re-scan never leaves an
    // orphaned "awaiting bin" state behind.
    if let Some(previous) = previous {
        sqlx::query("DELETE FROM scan_sessions WHERE id = ?")
            .bind(previous)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("DELETE FROM scan_sessions WHERE spool_id = ?")
        .bind(spool_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO scan_sessions (id, spool_id, expires_at)
         VALUES (?, ?, datetime('now', ?))",
    )
    .bind(&session_id)
    .bind(spool_id)
    .bind(ttl)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(session_id)
}

async fn live_session(state: &AppState, session_id: &str) -> AppResult<Option<ScanSession>> {
    Ok(sqlx::query_as::<_, ScanSession>(
        "SELECT id, spool_id FROM scan_sessions
         WHERE id = ? AND expires_at > datetime('now')",
    )
    .bind(session_id)
    .fetch_optional(&state.pool)
    .await?)
}

async fn scan(
    State(state): State<AppState>,
    Json(body): Json<ScanRequest>,
) -> AppResult<Json<ScanResponse>> {
    let mut response = apply_scan(&state, body).await?;
    state.record_scan(&mut response);
    Ok(Json(response))
}

/// The most recent scan, from any source. The scan page polls this so a scan
/// made with the on-device bridge shows up in a browser elsewhere.
async fn last_scan(State(state): State<AppState>) -> Json<serde_json::Value> {
    match state.last_scan() {
        Some(response) => Json(serde_json::to_value(response).unwrap_or_default()),
        None => Json(serde_json::json!({
            "action": ScanAction::Idle,
            "seq": 0,
            "message": "Ready to scan",
        })),
    }
}

async fn apply_scan(state: &AppState, body: ScanRequest) -> AppResult<ScanResponse> {
    let code = crate::scan_code::normalize(&body.code);

    if code.is_empty() {
        return Ok(ScanResponse {
            action: ScanAction::Unknown,
            message: "Empty scan".to_string(),
            ..Default::default()
        });
    }

    // 0. An info label asks a question instead of starting a move.
    if let Some(response) = info_scan(state, &code, body.session_id.as_deref()).await? {
        return Ok(response);
    }

    // 1. Is it a spool? Hold it and wait for a bin.
    if let Some(spool) = repo::find_spool_for_scan(&state.pool, &code).await? {
        if spool.retired_at.is_some() {
            return Ok(ScanResponse {
                action: ScanAction::Retired,
                message: format!(
                    "{} is retired — restore it from its page.",
                    spool.short_code
                ),
                spool: Some(SpoolRef::from(&spool)),
                ..Default::default()
            });
        }

        let session_id = open_session(state, body.session_id.as_deref(), spool.id).await?;
        let location = match spool.location_id {
            Some(id) => repo::location_map(&state.pool).await?.get(&id).cloned(),
            None => None,
        };

        let message = match &location {
            Some(location) => format!(
                "{} — currently in {}. Scan a bin.",
                spool_label(&spool),
                location.short_code
            ),
            None => format!("{} — scan a bin.", spool_label(&spool)),
        };

        return Ok(ScanResponse {
            action: ScanAction::AwaitingBin,
            seq: 0,
            session_id: Some(session_id),
            spool: Some(SpoolRef::from(&spool)),
            from: location.as_ref().map(LocationRef::from),
            to: None,
            location: None,
            contents: Vec::new(),
            suggest: None,
            message,
        });
    }

    // 2. Is it a location? Move the held spool into it.
    if let Some(target) = repo::find_location_opt(&state.pool, &code).await? {
        if target.retired_at.is_some() {
            // The held spool keeps its session, so the next bin still works.
            return Ok(ScanResponse {
                action: ScanAction::Retired,
                session_id: body.session_id.clone().filter(|id| !id.is_empty()),
                to: Some(LocationRef::from(&target)),
                message: format!(
                    "{} ({}) is retired — scan another bin.",
                    target.name, target.short_code
                ),
                ..Default::default()
            });
        }

        let session = match body.session_id.as_deref() {
            Some(id) => live_session(state, id).await?,
            None => None,
        };

        let Some(session) = session else {
            return Ok(ScanResponse {
                action: ScanAction::AwaitingSpool,
                to: Some(LocationRef::from(&target)),
                message: format!(
                    "{} ({}) — scan a spool first.",
                    target.name, target.short_code
                ),
                ..Default::default()
            });
        };

        let spool = repo::find_spool(&state.pool, &session.spool_id.to_string()).await?;
        let from = match spool.location_id {
            Some(id) => repo::location_map(&state.pool).await?.get(&id).cloned(),
            None => None,
        };

        let mut tx = state.pool.begin().await?;
        sqlx::query("UPDATE spools SET location_id = ?, updated_at = datetime('now') WHERE id = ?")
            .bind(target.id)
            .bind(spool.id)
            .execute(&mut *tx)
            .await?;
        repo::record_move(
            &mut tx,
            spool.id,
            spool.location_id,
            Some(target.id),
            "scan",
        )
        .await?;
        sqlx::query("DELETE FROM scan_sessions WHERE id = ?")
            .bind(&session.id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;

        state.bus.publish(Event::SpoolMoved {
            spool_id: spool.id,
            to_location_id: Some(target.id),
        });

        return Ok(ScanResponse {
            action: ScanAction::Moved,
            seq: 0,
            spool: Some(SpoolRef::from(&spool)),
            from: from.as_ref().map(LocationRef::from),
            to: Some(LocationRef::from(&target)),
            message: format!(
                "{} moved to {} ({})",
                spool_label(&spool),
                target.name,
                target.short_code
            ),
            session_id: None,
            location: None,
            contents: Vec::new(),
            suggest: None,
        });
    }

    // 3. Neither. Offer to create whatever the code names.
    let suggest = suggestion(&code);

    Ok(ScanResponse {
        action: ScanAction::Unknown,
        message: format!("Nothing matches '{code}'"),
        suggest,
        ..Default::default()
    })
}

/// What an unmatched code most likely names, so a scan can offer to create it.
fn suggestion(code: &str) -> Option<ScanSuggestion> {
    crate::scan_code::create_target(code).map(|target| match target {
        crate::scan_code::CreateTarget::Spool => ScanSuggestion {
            target: "spool".to_string(),
            kind: None,
            code: code.to_string(),
        },
        crate::scan_code::CreateTarget::Location(kind) => ScanSuggestion {
            target: "location".to_string(),
            kind: Some(kind.to_string()),
            code: code.to_string(),
        },
    })
}

/// "Bin A (BIN-0001)" — the name someone gave the place, then its code.
fn place_name(place: &Location) -> String {
    format!("{} ({})", place.name, place.short_code)
}

/// Answer an info label: say where a spool is, or what a place holds.
///
/// Nothing is written, so a spool held for a move stays held — the caller's
/// live session is echoed back rather than replaced or dropped.
async fn info_scan(
    state: &AppState,
    code: &str,
    session_id: Option<&str>,
) -> AppResult<Option<ScanResponse>> {
    let Some(subject) = crate::scan_code::info_target(code) else {
        return Ok(None);
    };

    let session = match session_id.filter(|id| !id.is_empty()) {
        Some(id) => live_session(state, id).await?.map(|session| session.id),
        None => None,
    };

    if let Some(spool) = repo::find_spool_for_scan(&state.pool, &subject).await? {
        let place = match spool.location_id {
            Some(id) => repo::location_map(&state.pool).await?.get(&id).cloned(),
            None => None,
        };

        let message = match (&place, spool.retired_at.is_some()) {
            (Some(place), false) => format!(
                "{} is in {} ({})",
                spool_label(&spool),
                place.short_code,
                place.name
            ),
            (Some(place), true) => format!(
                "{} is retired — last seen in {} ({})",
                spool_label(&spool),
                place.short_code,
                place.name
            ),
            (None, false) => format!("{} is not in a bin yet", spool_label(&spool)),
            (None, true) => format!("{} is retired and sits in no bin", spool_label(&spool)),
        };

        return Ok(Some(ScanResponse {
            action: ScanAction::Info,
            session_id: session,
            spool: Some(SpoolRef::from(&spool)),
            location: place.as_ref().map(LocationRef::from),
            message,
            ..Default::default()
        }));
    }

    if let Some(place) = repo::find_location_opt(&state.pool, &subject).await? {
        let contents = live_contents(state, place.id).await?;
        let count = contents.len();
        let mut message = match (count, place.kind.as_str()) {
            // A printer holds the spools that are loaded in it, and a bin holds
            // stock that is put away.
            (0, "printer") => format!("{} has nothing loaded", place_name(&place)),
            (0, _) => format!("{} is empty", place_name(&place)),
            (count, "printer") => format!(
                "{} has {count} spool{} loaded",
                place_name(&place),
                if count == 1 { "" } else { "s" }
            ),
            (count, _) => format!(
                "{} holds {count} spool{}",
                place_name(&place),
                if count == 1 { "" } else { "s" }
            ),
        };
        if place.retired_at.is_some() {
            message.push_str(" — retired");
        }

        return Ok(Some(ScanResponse {
            action: ScanAction::Info,
            session_id: session,
            location: Some(LocationRef::from(&place)),
            contents,
            message,
            ..Default::default()
        }));
    }

    // The label names something that does not exist here, so offer to create it
    // just as an ordinary unknown scan would.
    Ok(Some(ScanResponse {
        action: ScanAction::Unknown,
        session_id: session,
        message: format!("Nothing matches '{subject}'"),
        suggest: suggestion(&subject),
        ..Default::default()
    }))
}

/// Live spools sitting in one location, for an info scan of its label.
async fn live_contents(state: &AppState, location_id: i64) -> AppResult<Vec<ContentsSpool>> {
    let spools = sqlx::query_as::<_, Spool>(
        "SELECT * FROM spools
         WHERE location_id = ? AND retired_at IS NULL
         ORDER BY short_code",
    )
    .bind(location_id)
    .fetch_all(&state.pool)
    .await?;

    Ok(spools.iter().map(ContentsSpool::from).collect())
}

async fn current_state(
    State(state): State<AppState>,
    Query(params): Query<SessionParams>,
) -> AppResult<Json<ScanResponse>> {
    let Some(session_id) = params.session_id.as_deref().filter(|s| !s.is_empty()) else {
        return Ok(Json(ScanResponse {
            action: ScanAction::Idle,
            message: "Ready to scan".to_string(),
            ..Default::default()
        }));
    };

    let Some(session) = live_session(&state, session_id).await? else {
        return Ok(Json(ScanResponse {
            action: ScanAction::Idle,
            message: "Ready to scan".to_string(),
            ..Default::default()
        }));
    };

    let spool = repo::find_spool(&state.pool, &session.spool_id.to_string()).await?;
    let location = match spool.location_id {
        Some(id) => repo::location_map(&state.pool).await?.get(&id).cloned(),
        None => None,
    };

    Ok(Json(ScanResponse {
        action: ScanAction::AwaitingBin,
        seq: 0,
        session_id: Some(session.id),
        message: format!("{} — scan a bin.", spool_label(&spool)),
        spool: Some(SpoolRef::from(&spool)),
        from: location.as_ref().map(LocationRef::from),
        to: None,
        location: None,
        contents: Vec::new(),
        suggest: None,
    }))
}

async fn reset(
    State(state): State<AppState>,
    Json(body): Json<ResetRequest>,
) -> AppResult<StatusCode> {
    if let Some(session_id) = body.session_id.as_deref().filter(|s| !s.is_empty()) {
        sqlx::query("DELETE FROM scan_sessions WHERE id = ?")
            .bind(session_id)
            .execute(&state.pool)
            .await?;
    }

    Ok(StatusCode::NO_CONTENT)
}
