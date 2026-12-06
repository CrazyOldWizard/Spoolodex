//! Photo storage: decode, downscale, and re-encode to keep the Pi's disk and
//! bandwidth sane.

use anyhow::{Context, Result};
use image::imageops::FilterType;
use image::ImageFormat;
use std::io::Cursor;
use std::path::{Path, PathBuf};

const JPEG_QUALITY: u8 = 80;

pub struct StoredImage {
    pub filename: String,
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
}

/// Decode an uploaded image, scale it so neither edge exceeds `max_px`, and
/// write it as JPEG under `images_dir/{spool_id}.jpg`.
///
/// Blocking work; call from `spawn_blocking`.
pub fn store_spool_photo(
    images_dir: &Path,
    spool_id: i64,
    upload: &[u8],
    max_px: u32,
) -> Result<StoredImage> {
    std::fs::create_dir_all(images_dir)
        .with_context(|| format!("creating {}", images_dir.display()))?;

    let decoded = image::load_from_memory(upload).context("decoding the uploaded image")?;

    // Only ever shrink; upscaling a small photo gains nothing.
    let scaled = if decoded.width() > max_px || decoded.height() > max_px {
        decoded.resize(max_px, max_px, FilterType::Lanczos3)
    } else {
        decoded
    };

    let mut buffer = Vec::new();
    let mut cursor = Cursor::new(&mut buffer);
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut cursor, JPEG_QUALITY);
    encoder
        .encode_image(&scaled)
        .context("encoding the photo as JPEG")?;
    drop(encoder);

    let filename = format!("{spool_id}.jpg");
    let path = images_dir.join(&filename);
    std::fs::write(&path, &buffer).with_context(|| format!("writing {}", path.display()))?;

    Ok(StoredImage {
        filename,
        width: scaled.width(),
        height: scaled.height(),
        bytes: buffer.len(),
    })
}

/// Guard for `GET /images/{file}`: ids are ours, so refuse anything else.
pub fn resolve_stored_image(images_dir: &Path, requested: &str) -> Option<PathBuf> {
    let stem = requested.strip_suffix(".jpg")?;
    if stem.is_empty() || !stem.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }

    let path = images_dir.join(requested);
    path.is_file().then_some(path)
}

pub fn format_of(bytes: &[u8]) -> Option<ImageFormat> {
    image::guess_format(bytes).ok()
}
