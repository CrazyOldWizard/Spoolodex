//! Enrichment endpoints: barcode lookup and photo recognition.

use axum::extract::{Multipart, Path, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Serialize;

use crate::error::{AppError, AppResult};
use crate::recognizers::vision::OpenAiVision;
use crate::recognizers::{
    self, barcode, barcode_cache_key, normalize_barcode, PhotoInput, PhotoRecognizer, Suggestion,
};
use crate::routes::AppState;

/// Uploads above this size are refused before any decoding happens.
const MAX_UPLOAD_BYTES: usize = 8 * 1024 * 1024;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/lookup/barcode/{code}", get(lookup_barcode))
        .route("/lookup/photo", post(lookup_photo))
        .route("/config", get(public_config))
}

#[derive(Debug, Serialize)]
pub struct LookupResponse {
    pub kind: &'static str,
    /// False when the feature is switched off or lacks credentials.
    pub enabled: bool,
    pub cached: bool,
    pub candidates: Vec<Suggestion>,
    pub message: String,
}

async fn lookup_barcode(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> AppResult<Json<LookupResponse>> {
    let Some(code) = normalize_barcode(&code) else {
        return Err(AppError::bad_request("a barcode must be 8 to 14 digits"));
    };

    if !state.config.barcode_lookup {
        return Ok(Json(LookupResponse {
            kind: "barcode",
            enabled: false,
            cached: false,
            candidates: Vec::new(),
            message: "Barcode lookup is switched off (BARCODE_LOOKUP=off)".to_string(),
        }));
    }

    let key = barcode_cache_key(&code);
    if let Some(candidates) =
        recognizers::cached(&state.pool, &key, &state.config.cache_window()).await?
    {
        return Ok(Json(LookupResponse {
            kind: "barcode",
            enabled: true,
            cached: true,
            message: describe(&candidates, "cached"),
            candidates,
        }));
    }

    let candidates = barcode::lookup(&code).await;

    // Cache misses too: the free tiers are rate limited, and re-asking for a
    // code nobody knows about every time would burn the daily quota.
    recognizers::store_cache(&state.pool, &key, &candidates).await?;

    Ok(Json(LookupResponse {
        kind: "barcode",
        enabled: true,
        cached: false,
        message: describe(&candidates, "looked up"),
        candidates,
    }))
}

fn describe(candidates: &[Suggestion], verb: &str) -> String {
    if candidates.is_empty() {
        format!("No product data found ({verb})")
    } else {
        format!("{} candidate(s) {verb}", candidates.len())
    }
}

async fn lookup_photo(
    State(state): State<AppState>,
    multipart: Multipart,
) -> AppResult<Json<LookupResponse>> {
    if !state.config.vision_enabled() {
        return Ok(Json(LookupResponse {
            kind: "photo",
            enabled: false,
            cached: false,
            candidates: Vec::new(),
            message: "Photo recognition is not configured. Set VISION_PROVIDER=openai and \
                      OPENAI_API_KEY, or add the spool manually."
                .to_string(),
        }));
    }

    let upload = read_image_part(multipart).await?;

    let recognizer: Box<dyn PhotoRecognizer> =
        Box::new(OpenAiVision::new(
            state.config.openai_api_key.clone().ok_or_else(|| {
                AppError::Internal(anyhow::anyhow!("vision enabled without a key"))
            })?,
            state.config.vision_model.clone(),
        ));

    let candidates = recognizer
        .recognize(PhotoInput {
            bytes: upload.bytes,
            mime: upload.mime,
        })
        .await
        .map_err(|error| {
            tracing::warn!(%error, "photo recognition failed");
            AppError::bad_request(format!("photo recognition failed: {error}"))
        })?;

    Ok(Json(LookupResponse {
        kind: "photo",
        enabled: true,
        cached: false,
        message: describe(&candidates, "recognised"),
        candidates,
    }))
}

pub struct ImageUpload {
    pub bytes: Vec<u8>,
    pub mime: String,
}

/// Pull the first file part out of a multipart body and validate it as an
/// image by sniffing the bytes, not by trusting the client's content type.
pub async fn read_image_part(mut multipart: Multipart) -> AppResult<ImageUpload> {
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|error| AppError::bad_request(format!("malformed upload: {error}")))?
    {
        let is_file = field.file_name().is_some()
            || matches!(field.name(), Some("photo") | Some("image") | Some("file"));
        if !is_file {
            continue;
        }

        let bytes = field
            .bytes()
            .await
            .map_err(|error| AppError::bad_request(format!("could not read upload: {error}")))?;

        if bytes.len() > MAX_UPLOAD_BYTES {
            return Err(AppError::bad_request(
                "that image is too large (8 MB limit)",
            ));
        }
        if bytes.is_empty() {
            return Err(AppError::bad_request("the uploaded file was empty"));
        }

        let format = crate::images::format_of(&bytes)
            .ok_or_else(|| AppError::bad_request("that file does not look like an image"))?;
        let mime = format.to_mime_type().to_string();

        return Ok(ImageUpload {
            bytes: bytes.to_vec(),
            mime,
        });
    }

    Err(AppError::bad_request("no image was included in the upload"))
}

async fn public_config(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "barcode_lookup": state.config.barcode_lookup,
        "vision_enabled": state.config.vision_enabled(),
        "vision_provider": state.config.vision_provider,
        "image_max_px": state.config.image_max_px,
    }))
}
