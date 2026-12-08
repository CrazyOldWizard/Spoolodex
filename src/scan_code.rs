//! Reducing scanned text to a bare code.
//!
//! Our printed QR labels encode a deep link, so the in-app camera reports
//! `https://host/scan/SP-0001` rather than `SP-0001`. Anything that is not one
//! of our links is returned unchanged, so a typed code or a retail barcode
//! passes through untouched.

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

fn strip_prefix_ci<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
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
