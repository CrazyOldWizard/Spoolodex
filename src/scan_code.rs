//! Reducing scanned text to a bare code.
//!
//! Our printed QR labels encode a deep link, so the in-app camera reports
//! `https://host/scan/SP-0001` rather than `SP-0001`. Anything that is not one
//! of our links is returned unchanged, so a typed code or a retail barcode
//! passes through untouched.
//!
//! A printed "info" label carries the same deep link with `INFO-` in front of
//! the code (`INFO-SP-0001`). Scanning one looks the record up and reports it
//! instead of starting a move, which is why the marker lives in the payload the
//! label encodes rather than in server state.

/// Prefix that turns any record code into a read-only lookup payload.
pub const INFO_PREFIX: &str = "INFO";

/// Strip one of our deep links back to the code it points at.
pub fn normalize(raw: &str) -> String {
    let text = raw.trim();

    let path = match strip_prefix_ci(text, "https://").or_else(|| strip_prefix_ci(text, "http://"))
    {
        // Drop the authority; a link with no path carries no code.
        Some(rest) => match rest.find('/') {
            Some(index) => &rest[index..],
            None => return text.to_string(),
        },
        None => text,
    };

    let path = path.split(['?', '#']).next().unwrap_or(path);

    let Some(code) = strip_prefix_ci(path, "/scan/") else {
        return text.to_string();
    };

    let code = code.trim_matches('/');
    if code.is_empty() || code.contains('/') {
        return text.to_string();
    }

    code.to_string()
}

/// The lookup payload a printed info label carries: `SP-0001` → `INFO-SP-0001`.
pub fn info_payload(code: &str) -> String {
    format!("{INFO_PREFIX}-{}", code.trim())
}

/// The record an info payload names, or `None` for an ordinary code.
pub fn info_target(raw: &str) -> Option<String> {
    let code = normalize(raw);
    let rest = strip_prefix_ci(&code, &format!("{INFO_PREFIX}-"))?.trim();
    (!rest.is_empty()).then(|| rest.to_string())
}

fn strip_prefix_ci<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// What an unrecognised code most likely refers to, so a scan that matches
/// nothing can offer to create the record it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreateTarget {
    Spool,
    Location(&'static str),
}

pub fn create_target(raw: &str) -> Option<CreateTarget> {
    let code = normalize(raw);
    let code = info_target(&code).unwrap_or(code);
    if code.is_empty() {
        return None;
    }

    let prefix = code
        .rsplit_once('-')
        .map(|(head, _)| head.trim().to_ascii_uppercase())
        .unwrap_or_default();

    Some(match prefix.as_str() {
        "SP" | "SPOOL" => CreateTarget::Spool,
        "BIN" => CreateTarget::Location("bin"),
        "ROOM" => CreateTarget::Location("room"),
        "SHF" | "SHELF" => CreateTarget::Location("shelf"),
        "PRN" | "PRINTER" => CreateTarget::Location("printer"),
        "LOC" | "LOCATION" => CreateTarget::Location("other"),
        // A retail barcode or an ASIN names a product, so a spool is the most
        // useful guess.
        _ => CreateTarget::Spool,
    })
}

/// Map a label-sheet code onto the form this build generates.
///
/// Pre-printed sheets use names Spoolodex does not produce — `SPOOL-0001` for a
/// spool, `BIN-01` for a bin — and vary in zero padding. Callers try the literal
/// code first and only fall back to this, so a deliberately chosen short code is
/// never shadowed. An info payload keeps its marker: `INFO-SPOOL-0001` becomes
/// `INFO-SP-0001`.
pub fn alias(raw: &str) -> Option<String> {
    let code = normalize(raw);

    match info_target(&code) {
        Some(inner) => canonical(&inner).map(|code| info_payload(&code)),
        None => canonical(&code),
    }
}

fn canonical(code: &str) -> Option<String> {
    let (prefix, digits) = code.rsplit_once('-')?;

    if digits.is_empty() || digits.len() > 6 || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }

    let series = match prefix.trim().to_ascii_uppercase().as_str() {
        "SP" | "SPOOL" => crate::repo::SPOOL_PREFIX,
        "BIN" => "BIN",
        "ROOM" => "ROOM",
        "SHF" | "SHELF" => "SHF",
        "PRN" | "PRINTER" => "PRN",
        "LOC" | "LOCATION" => "LOC",
        _ => return None,
    };

    let number: u32 = digits.parse().ok()?;
    let alias = format!("{series}-{number:04}");

    (alias != code).then_some(alias)
}

#[cfg(test)]
mod tests {
    use super::normalize;

    #[test]
    fn leaves_bare_codes_alone() {
        assert_eq!(normalize("SP-0001"), "SP-0001");
        assert_eq!(normalize("  sp-0001  "), "sp-0001");
        assert_eq!(normalize("BIN-0001"), "BIN-0001");
        assert_eq!(normalize("600603327544"), "600603327544");
        assert_eq!(normalize("X004QSUT0T"), "X004QSUT0T");
        assert_eq!(normalize(""), "");
    }

    #[test]
    fn extracts_the_code_from_our_own_qr_payload() {
        assert_eq!(
            normalize("https://test-pi.tail3d9119.ts.net/scan/SP-0001"),
            "SP-0001"
        );
        assert_eq!(normalize("http://localhost:8080/scan/BIN-0002"), "BIN-0002");
        assert_eq!(normalize("/scan/SP-0007"), "SP-0007");
    }

    #[test]
    fn ignores_trailing_slash_query_and_fragment() {
        assert_eq!(normalize("https://host/scan/SP-0001/"), "SP-0001");
        assert_eq!(normalize("https://host/scan/SP-0001?src=qr"), "SP-0001");
        assert_eq!(normalize("https://host/scan/SP-0001#top"), "SP-0001");
        assert_eq!(normalize("HTTPS://HOST/scan/SP-0001"), "SP-0001");
    }

    #[test]
    fn maps_label_sheet_codes_onto_the_generated_form() {
        use super::alias;

        // The sheet uses SPOOL-0001; this build generates SP-0001.
        assert_eq!(alias("SPOOL-0001").as_deref(), Some("SP-0001"));
        assert_eq!(alias("spool-42").as_deref(), Some("SP-0042"));
        assert_eq!(alias("SP-1").as_deref(), Some("SP-0001"));

        // Different padding for bins, which is the common 30-up sheet layout.
        assert_eq!(alias("BIN-01").as_deref(), Some("BIN-0001"));
        assert_eq!(alias("BIN-10").as_deref(), Some("BIN-0010"));

        // Already canonical, or not one of ours: no alias to offer.
        assert_eq!(alias("SP-0001"), None);
        assert_eq!(alias("BIN-0001"), None);
        assert_eq!(alias("600603327544"), None);
        assert_eq!(alias("X004QSUT0T"), None);
        assert_eq!(alias("SP-"), None);
        assert_eq!(alias("SP-ABCD"), None);
    }

    #[test]
    fn alias_understands_other_location_kinds() {
        use super::alias;

        assert_eq!(alias("ROOM-1").as_deref(), Some("ROOM-0001"));
        assert_eq!(alias("SHELF-3").as_deref(), Some("SHF-0003"));
        assert_eq!(alias("PRINTER-2").as_deref(), Some("PRN-0002"));
    }

    #[test]
    fn alias_also_strips_a_deep_link() {
        use super::alias;

        assert_eq!(
            alias("https://host/scan/SPOOL-0007").as_deref(),
            Some("SP-0007")
        );
    }

    #[test]
    fn info_payloads_name_their_record() {
        use super::{info_payload, info_target};

        assert_eq!(info_payload("SP-0001"), "INFO-SP-0001");
        assert_eq!(info_target("INFO-SP-0001").as_deref(), Some("SP-0001"));
        assert_eq!(info_target("  info-bin-0002 ").as_deref(), Some("bin-0002"));

        // A deep link, as the camera reports it, works the same way.
        assert_eq!(
            info_target("https://host/scan/INFO-SP-0007").as_deref(),
            Some("SP-0007")
        );

        // Ordinary codes are not info payloads.
        assert_eq!(info_target("SP-0001"), None);
        assert_eq!(info_target("INFO-"), None);
        assert_eq!(info_target("INFO-   "), None);
        assert_eq!(info_target("600603327544"), None);
    }

    #[test]
    fn alias_keeps_an_info_marker() {
        use super::alias;

        assert_eq!(alias("INFO-SPOOL-0007").as_deref(), Some("INFO-SP-0007"));
        assert_eq!(alias("INFO-BIN-01").as_deref(), Some("INFO-BIN-0001"));
        assert_eq!(alias("INFO-SP-0001"), None);
        assert_eq!(alias("INFO-NOPE"), None);
    }

    #[test]
    fn foreign_urls_and_paths_are_not_rewritten() {
        assert_eq!(
            normalize("https://polymaker.com/products/petg-red"),
            "https://polymaker.com/products/petg-red"
        );
        assert_eq!(normalize("https://host/"), "https://host/");
        assert_eq!(normalize("https://host"), "https://host");
        assert_eq!(normalize("/scan/"), "/scan/");
        assert_eq!(normalize("/scan/a/b"), "/scan/a/b");
    }
}
