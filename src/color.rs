//! The colour vocabulary search matches against.
//!
//! `spools_fts` can only find the words somebody typed into `color_name`, so a
//! spool that only carries a hex — a catalogue import, or a swatch picked from
//! the form — was invisible to "red". Each name here has a reference RGB and a
//! family: the plain family word matches every shade in it ("red" finds maroon),
//! while a specific shade only matches itself.

pub struct NamedColor {
    pub name: &'static str,
    /// Words a query may use that mean this colour.
    pub aliases: &'static [&'static str],
    /// The plain word people search for, e.g. `red` for `maroon`.
    pub family: &'static str,
    pub rgb: (u8, u8, u8),
}

/// Reference colours. Deliberately small: a name a user would actually type,
/// not the full CSS list, and the sample RGBs match the form's swatches where
/// there is one.
const PALETTE: [NamedColor; 23] = [
    NamedColor {
        name: "black",
        aliases: &[],
        family: "black",
        rgb: (18, 18, 18),
    },
    NamedColor {
        name: "white",
        aliases: &[],
        family: "white",
        rgb: (245, 245, 245),
    },
    NamedColor {
        name: "grey",
        aliases: &["gray"],
        family: "grey",
        rgb: (139, 143, 150),
    },
    NamedColor {
        name: "silver",
        aliases: &[],
        family: "grey",
        rgb: (192, 196, 201),
    },
    NamedColor {
        name: "red",
        aliases: &["crimson", "scarlet"],
        family: "red",
        rgb: (198, 40, 40),
    },
    NamedColor {
        name: "maroon",
        aliases: &["burgundy", "wine"],
        family: "red",
        rgb: (128, 0, 0),
    },
    NamedColor {
        name: "orange",
        aliases: &[],
        family: "orange",
        rgb: (239, 108, 0),
    },
    NamedColor {
        name: "amber",
        aliases: &[],
        family: "orange",
        rgb: (255, 191, 0),
    },
    NamedColor {
        name: "yellow",
        aliases: &[],
        family: "yellow",
        rgb: (249, 194, 46),
    },
    NamedColor {
        name: "gold",
        aliases: &["golden"],
        family: "yellow",
        rgb: (201, 162, 39),
    },
    NamedColor {
        name: "lime",
        aliases: &["chartreuse"],
        family: "green",
        rgb: (174, 234, 0),
    },
    NamedColor {
        name: "green",
        aliases: &[],
        family: "green",
        rgb: (46, 125, 50),
    },
    NamedColor {
        name: "olive",
        aliases: &[],
        family: "green",
        rgb: (128, 128, 0),
    },
    NamedColor {
        name: "teal",
        aliases: &[],
        family: "cyan",
        rgb: (0, 137, 123),
    },
    NamedColor {
        name: "cyan",
        aliases: &["aqua", "turquoise"],
        family: "cyan",
        rgb: (0, 188, 212),
    },
    NamedColor {
        name: "blue",
        aliases: &[],
        family: "blue",
        rgb: (21, 101, 192),
    },
    NamedColor {
        name: "navy",
        aliases: &[],
        family: "blue",
        rgb: (13, 27, 76),
    },
    NamedColor {
        name: "purple",
        aliases: &[],
        family: "purple",
        rgb: (106, 27, 154),
    },
    NamedColor {
        name: "violet",
        aliases: &[],
        family: "purple",
        rgb: (156, 39, 176),
    },
    NamedColor {
        name: "magenta",
        aliases: &["fuchsia"],
        family: "pink",
        rgb: (199, 21, 133),
    },
    NamedColor {
        name: "pink",
        aliases: &[],
        family: "pink",
        rgb: (236, 64, 122),
    },
    NamedColor {
        name: "brown",
        aliases: &["chocolate"],
        family: "brown",
        rgb: (121, 85, 72),
    },
    NamedColor {
        name: "beige",
        aliases: &["tan", "cream"],
        family: "brown",
        rgb: (215, 196, 163),
    },
];

/// Read `#rrggbb`, `rrggbb` or an eight-digit value whose alpha is dropped.
pub fn parse_hex(raw: &str) -> Option<(u8, u8, u8)> {
    let digits: String = raw
        .trim()
        .trim_start_matches('#')
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect();

    if digits.len() < 6 {
        return None;
    }

    let channel = |start: usize| u8::from_str_radix(&digits[start..start + 2], 16).ok();
    Some((channel(0)?, channel(2)?, channel(4)?))
}

/// Weighted RGB distance. Close enough to perceptual for naming a filament,
/// and it needs no dependencies.
fn distance(a: (u8, u8, u8), b: (u8, u8, u8)) -> u32 {
    let dr = a.0 as i32 - b.0 as i32;
    let dg = a.1 as i32 - b.1 as i32;
    let db = a.2 as i32 - b.2 as i32;
    (2 * dr * dr + 4 * dg * dg + 3 * db * db) as u32
}

/// The vocabulary entry a word names, if it names one at all.
pub fn lookup(term: &str) -> Option<&'static NamedColor> {
    let term = term.trim().to_ascii_lowercase();
    if term.is_empty() {
        return None;
    }
    PALETTE
        .iter()
        .find(|color| color.name == term || color.aliases.contains(&term.as_str()))
}

/// The closest name for a stored hex value.
pub fn nearest(hex: &str) -> Option<&'static NamedColor> {
    let rgb = parse_hex(hex)?;
    PALETTE.iter().min_by_key(|color| distance(rgb, color.rgb))
}

/// Colour words in a free-text query, deduplicated. Everything else is left to
/// full-text search.
pub fn query_terms(text: &str) -> Vec<&'static NamedColor> {
    let mut found: Vec<&'static NamedColor> = Vec::new();

    for token in text.split(|c: char| !c.is_alphanumeric()) {
        let Some(color) = lookup(token) else {
            continue;
        };
        if !found.iter().any(|seen| seen.name == color.name) {
            found.push(color);
        }
    }

    found
}

/// Intensity words that only sharpen a colour ("dark red"). They must not
/// narrow a colour match to spools whose text literally contains the word.
pub fn is_modifier(word: &str) -> bool {
    const MODIFIERS: [&str; 8] = [
        "dark", "light", "deep", "pale", "bright", "neon", "vivid", "pastel",
    ];
    MODIFIERS.contains(&word.trim().to_ascii_lowercase().as_str())
}

/// True when a spool is the colour the query asked about: either the colour's
/// name says so, or its hex is that shade (or a shade of the same family).
pub fn matches(term: &NamedColor, color_name: Option<&str>, color_hex: Option<&str>) -> bool {
    if let Some(name) = color_name {
        let name = name.to_ascii_lowercase();
        let named =
            name.contains(term.name) || term.aliases.iter().any(|alias| name.contains(alias));
        if named {
            return true;
        }
    }

    match color_hex.and_then(nearest) {
        Some(found) if found.name == term.name => true,
        // "red" is happy with any red shade; "maroon" is not happy with every
        // red, or the specific name would mean nothing.
        Some(found) => term.name == term.family && found.family == term.family,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term(word: &str) -> &'static NamedColor {
        lookup(word).expect("known colour")
    }

    #[test]
    fn reads_hex_with_or_without_a_hash() {
        assert_eq!(parse_hex("#c62828"), Some((198, 40, 40)));
        assert_eq!(parse_hex("C62828"), Some((198, 40, 40)));
        assert_eq!(parse_hex("#c62828ff"), Some((198, 40, 40)));
        assert_eq!(parse_hex("#abc"), None);
        assert_eq!(parse_hex("nope"), None);
    }

    #[test]
    fn names_the_obvious_colours() {
        assert_eq!(nearest("#c62828").unwrap().name, "red");
        assert_eq!(nearest("#800000").unwrap().name, "maroon");
        assert_eq!(nearest("#1565c0").unwrap().name, "blue");
        assert_eq!(nearest("#0d1b4c").unwrap().name, "navy");
        assert_eq!(nearest("#f5f5f5").unwrap().name, "white");
        assert_eq!(nearest("#1a1a1a").unwrap().name, "black");
        assert!(nearest("not a colour").is_none());
    }

    #[test]
    fn family_words_match_their_shades() {
        assert!(matches(term("red"), None, Some("#800000")));
        assert!(matches(term("red"), None, Some("#c62828")));
        assert!(!matches(term("maroon"), None, Some("#c62828")));
        assert!(matches(term("maroon"), None, Some("#800000")));
        assert!(!matches(term("red"), None, Some("#1565c0")));
    }

    #[test]
    fn a_colour_name_matches_without_a_hex() {
        assert!(matches(term("red"), Some("Cherry Red"), None));
        assert!(matches(term("cyan"), Some("Turquoise"), None));
        assert!(!matches(term("red"), Some("Galaxy Black"), None));
    }

    #[test]
    fn aliases_resolve_to_their_colour() {
        assert_eq!(term("gray").name, "grey");
        assert_eq!(term("aqua").name, "cyan");
        assert_eq!(term("burgundy").name, "maroon");
    }

    #[test]
    fn picks_colour_words_out_of_a_question() {
        let found = query_terms("where is the dark red pla");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "red");

        assert!(query_terms("where is the pla").is_empty());
        // "gray" and "grey" are one colour, so they are not counted twice.
        assert_eq!(query_terms("gray grey").len(), 1);
    }
}
