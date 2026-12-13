//! Filament material names, and the tidying a catalogue product name needs.
//!
//! Providers are inconsistent: some fill `material`, some leave it empty and put
//! it in the product name ("PLA+ Black"), and a few write "UNKNOWN". The product
//! name also repeats the material and the brand, neither of which belongs in a
//! colour field.

/// Matched in this order, so a longer name wins: `PLA-CF` over `PLA`, and
/// `PLA+` over `PLA`.
const MATERIALS: [&str; 24] = [
    "PA12-CF", "PETG-CF", "PETG-GF", "PLA-CF", "PLA-GF", "NYLON", "PA12", "PLA+", "PETG", "PEEK",
    "HIPS", "PA6", "ABS", "ASA", "PVA", "PVB", "TPU", "TPE", "POM", "PEI", "PLA", "PC", "PA", "PP",
];

/// True when the provider used a placeholder instead of a material.
pub fn is_unknown(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_uppercase().as_str(),
        "UNKNOWN" | "N/A" | "NA" | "NONE" | "NULL" | "-"
    )
}

/// The material a product name or finish names, if any.
pub fn infer_material(text: &str) -> Option<&'static str> {
    let upper = text.to_ascii_uppercase();
    MATERIALS
        .iter()
        .find(|material| contains_word(&upper, material))
        .copied()
}

/// Boundary-aware search: `PA` must not match inside `PLA`, and `ABS` not
/// inside `TABS`.
fn contains_word(text: &str, needle: &str) -> bool {
    let mut from = 0;
    while let Some(found) = text[from..].find(needle) {
        let start = from + found;
        let end = start + needle.len();
        let before = text[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let after = text[end..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric());
        if before && after {
            return true;
        }
        from = end;
    }
    false
}

/// Drop a word from a product name, ignoring punctuation around it, so
/// "(PLA)" and "PLA+" both disappear when they are the material.
fn strip_word(text: &str, word: &str) -> String {
    let target = word.trim().to_ascii_uppercase();
    if target.is_empty() {
        return text.to_string();
    }

    text.split_whitespace()
        .filter(|token| {
            let bare = token.trim_matches(|c: char| !c.is_alphanumeric() && c != '+');
            !bare.eq_ignore_ascii_case(&target)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The colour part of a product name: the name with the material and the brand
/// taken out. `None` when nothing is left, so the form keeps its own value.
pub fn derive_color_name(name: &str, manufacturer: &str, material: &str) -> Option<String> {
    let mut text = strip_word(name, material);
    // The name often spells the material differently from the column: "PLA+"
    // in the product, "PLA" in `material`.
    if let Some(named) = infer_material(name) {
        text = strip_word(&text, named);
    }
    let brand_stripped = strip_word(&text, manufacturer);

    let cleaned = brand_stripped
        .trim()
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '+')
        .trim();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");

    (!cleaned.is_empty()).then_some(cleaned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infers_a_material_from_a_product_name() {
        assert_eq!(infer_material("PLA+ Black"), Some("PLA+"));
        assert_eq!(infer_material("Sunlu PETG Black"), Some("PETG"));
        assert_eq!(infer_material("Nylon 910"), Some("NYLON"));
        assert_eq!(infer_material("Galaxy Black"), None);
        assert_eq!(infer_material(""), None);
    }

    #[test]
    fn prefers_the_longest_material_name() {
        assert_eq!(infer_material("PLA-CF Black"), Some("PLA-CF"));
        assert_eq!(infer_material("PETG-CF Black"), Some("PETG-CF"));
        assert_eq!(infer_material("PA12-CF Black"), Some("PA12-CF"));
        assert_eq!(infer_material("PLA Black"), Some("PLA"));
    }

    #[test]
    fn does_not_match_inside_a_word() {
        assert_eq!(infer_material("ePLA Matte"), None);
        assert_eq!(infer_material("Plastic"), None);
        assert_eq!(infer_material("TABS Red"), None);
    }

    #[test]
    fn strips_the_material_and_brand_from_a_name() {
        assert_eq!(
            derive_color_name("PLA+ Black", "SUNLU", "PLA+").as_deref(),
            Some("Black")
        );
        assert_eq!(
            derive_color_name("Sunlu PLA+ Black", "SUNLU", "PLA+").as_deref(),
            Some("Black")
        );
        assert_eq!(
            derive_color_name("(PLA) Translucent", "SUNLU", "PLA").as_deref(),
            Some("Translucent")
        );
        assert_eq!(
            derive_color_name("Galaxy Black", "Prusament", "PETG").as_deref(),
            Some("Galaxy Black")
        );
        assert_eq!(derive_color_name("PLA", "SUNLU", "PLA"), None);
    }

    #[test]
    fn recognises_provider_placeholders() {
        assert!(is_unknown("UNKNOWN"));
        assert!(is_unknown(" n/a "));
        assert!(!is_unknown("PLA"));
    }
}
