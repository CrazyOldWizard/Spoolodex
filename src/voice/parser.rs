//! Rule-based intent parsing for spoken and typed queries.
//!
//! Deliberately a hand-written tokenizer and slot filler rather than anything
//! clever: it runs on the Pi, costs nothing, and covering ten phrasings well is
//! worth more than covering a thousand badly. Unmatched input falls back to a
//! plain search rather than failing.

/// Polymer codes we recognise in speech. "PLA plus" is folded in separately.
const MATERIALS: [&str; 16] = [
    "pla", "petg", "abs", "asa", "tpu", "nylon", "pc", "hips", "pva", "pet", "pp", "peek", "pekk",
    "plaplus", "pcabs", "asaplus",
];

const COLORS: [&str; 22] = [
    "red",
    "orange",
    "yellow",
    "green",
    "teal",
    "cyan",
    "blue",
    "indigo",
    "violet",
    "purple",
    "pink",
    "magenta",
    "brown",
    "black",
    "white",
    "grey",
    "gray",
    "silver",
    "gold",
    "clear",
    "transparent",
    "natural",
];

const STOPWORDS: [&str; 45] = [
    "what",
    "whats",
    "which",
    "where",
    "when",
    "who",
    "is",
    "are",
    "was",
    "were",
    "the",
    "a",
    "an",
    "of",
    "in",
    "on",
    "at",
    "to",
    "from",
    "for",
    "with",
    "have",
    "has",
    "had",
    "contain",
    "contains",
    "spool",
    "spools",
    "filament",
    "filaments",
    "bin",
    "bins",
    "location",
    "locations",
    "show",
    "list",
    "find",
    "me",
    "how",
    "many",
    "much",
    "do",
    "does",
    "i",
    "my",
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Intent {
    /// "where is the red PLA"
    WhereIs,
    /// "what bins have red PLA"
    WhatBinsHave,
    /// "what is in BIN-0001"
    WhatIsIn,
    /// "how many PETG spools"
    HowMany,
    /// "list red PLA" / "show me Prusament"
    List,
    /// "how many spools"
    CountAll,
    /// "which spools are unassigned"
    Unassigned,
    /// "move SP-0001 to BIN-0002"
    Move,
    #[default]
    Unknown,
}

impl Intent {
    pub fn label(&self) -> &'static str {
        match self {
            Self::WhereIs => "where_is",
            Self::WhatBinsHave => "what_bins_have",
            Self::WhatIsIn => "what_is_in",
            Self::HowMany => "how_many",
            Self::List => "list",
            Self::CountAll => "count_all",
            Self::Unassigned => "unassigned",
            Self::Move => "move",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    pub intent: Intent,
    pub material: Option<String>,
    pub color: Option<String>,
    /// Whatever text was left over, used as a brand/product guess.
    pub brand: Option<String>,
    pub location: Option<String>,
    pub code: Option<String>,
}

impl Query {
    pub fn has_filter(&self) -> bool {
        self.material.is_some()
            || self.color.is_some()
            || self.brand.is_some()
            || self.location.is_some()
            || self.code.is_some()
    }
}

pub fn parse(input: &str) -> Query {
    let text = normalize(input);
    if text.is_empty() {
        return Query::default();
    }

    let material = find_material(&text);
    let color = find_color(&text);
    let code = find_code(&text);

    let mut intent = detect_intent(&text);
    // No verb, but recognisable search terms: treat it as a plain search.
    if intent == Intent::Unknown && (material.is_some() || color.is_some() || code.is_some()) {
        intent = Intent::List;
    }

    let mut query = Query {
        intent,
        material,
        color,
        code,
        ..Default::default()
    };

    if intent == Intent::Unknown {
        return query;
    }

    match intent {
        Intent::Move => {
            if let Some((left, right)) = split_once_word(&text, "to") {
                query.code = find_code(&left).or(query.code);
                query.location = extract_location(&right);
            }
        }
        Intent::WhatIsIn => {
            if let Some((_, right)) = split_once_word(&text, "in") {
                query.location = extract_location(&right);
            }
        }
        _ => {}
    }

    if query.location.is_none() {
        query.location = find_location_after(&text, &["in", "at"]);
    }

    // Anything meaningful that is not already a slot is probably a brand.
    query.brand = leftover_brand(&text);

    query
}

fn normalize(input: &str) -> String {
    let lowered = input.to_lowercase();
    // Keep '+' and '-' so "PLA+" and "BIN-0001" survive; '+' is folded below.
    let cleaned: String = lowered
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '+' || c == '-' || c.is_whitespace() {
                c
            } else {
                ' '
            }
        })
        .collect();

    cleaned
        .replace("pla+", " plaplus ")
        .replace("pla plus", " plaplus ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn detect_intent(text: &str) -> Intent {
    let starts = |prefix: &str| text == prefix || text.starts_with(&format!("{prefix} "));

    if starts("move") {
        return Intent::Move;
    }
    if text.contains("how many") {
        return if text.split_whitespace().any(|t| MATERIALS.contains(&t)) {
            Intent::HowMany
        } else {
            Intent::CountAll
        };
    }
    if text.contains("unassigned") || text.contains("not in a bin") || text.contains("no bin") {
        return Intent::Unassigned;
    }
    if starts("what is in") || starts("whats in") || starts("whats inside") {
        return Intent::WhatIsIn;
    }
    if text.contains("what bins")
        || text.contains("which bins")
        || text.contains("what locations")
        || text.contains("which locations")
        || text.contains("what shelves")
    {
        return Intent::WhatBinsHave;
    }
    if starts("where") {
        return Intent::WhereIs;
    }
    if starts("list") || starts("show") || starts("find") {
        return Intent::List;
    }
    Intent::Unknown
}

fn find_material(text: &str) -> Option<String> {
    for token in text.split_whitespace() {
        if MATERIALS.contains(&token) {
            return Some(if token == "plaplus" {
                "PLA+".to_string()
            } else {
                token.to_ascii_uppercase()
            });
        }
    }
    None
}

fn find_color(text: &str) -> Option<String> {
    for token in text.split_whitespace() {
        if COLORS.contains(&token) {
            return Some(if token == "gray" {
                "grey".to_string()
            } else {
                token.to_string()
            });
        }
    }
    None
}

fn is_code(token: &str) -> bool {
    const PREFIXES: [&str; 6] = ["sp", "bin", "prn", "shf", "room", "loc"];

    if let Some((prefix, rest)) = token.split_once('-') {
        return PREFIXES.contains(&prefix)
            && !rest.is_empty()
            && rest.chars().all(|c| c.is_ascii_digit());
    }

    // Bare sticker codes are all digits.
    token.len() >= 4 && token.chars().all(|c| c.is_ascii_digit())
}

fn find_code(text: &str) -> Option<String> {
    text.split_whitespace()
        .find(|token| is_code(token))
        .map(|token| token.to_ascii_uppercase())
}

fn split_once_word(text: &str, word: &str) -> Option<(String, String)> {
    let needle = format!(" {word} ");
    let padded = format!(" {text} ");
    let index = padded.find(&needle)?;
    let left = padded[..index].trim().to_string();
    let right = padded[index + needle.len()..].trim().to_string();
    Some((left, right))
}

fn extract_location(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Some(code) = find_code(trimmed) {
        return Some(code);
    }

    // Otherwise the whole remainder is the location's spoken name.
    let words: Vec<&str> = trimmed
        .split_whitespace()
        .filter(|t| !STOPWORDS.contains(t))
        .collect();

    (!words.is_empty()).then(|| words.join(" "))
}

fn find_location_after(text: &str, prepositions: &[&str]) -> Option<String> {
    for preposition in prepositions {
        if let Some((_, right)) = split_once_word(text, preposition) {
            if let Some(location) = extract_location(&right) {
                return Some(location);
            }
        }
    }
    None
}

fn leftover_brand(text: &str) -> Option<String> {
    let words: Vec<&str> = text
        .split_whitespace()
        .filter(|token| !STOPWORDS.contains(token))
        .filter(|token| !MATERIALS.contains(token))
        .filter(|token| !COLORS.contains(token))
        .filter(|token| !is_code(token))
        .collect();

    // A code, a material and a colour are usually the whole query; anything
    // left is most likely a brand.
    (!words.is_empty()).then(|| words.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn intent(text: &str) -> Intent {
        parse(text).intent
    }

    #[test]
    fn understands_where_is() {
        let query = parse("where is the red PLA?");
        assert_eq!(query.intent, Intent::WhereIs);
        assert_eq!(query.color.as_deref(), Some("red"));
        assert_eq!(query.material.as_deref(), Some("PLA"));
    }

    #[test]
    fn understands_what_bins_have() {
        let query = parse("what bins have red PLA");
        assert_eq!(query.intent, Intent::WhatBinsHave);
        assert_eq!(query.color.as_deref(), Some("red"));
        assert_eq!(query.material.as_deref(), Some("PLA"));
    }

    #[test]
    fn understands_material_only_question() {
        let query = parse("Where is the PETG");
        assert_eq!(query.intent, Intent::WhereIs);
        assert_eq!(query.material.as_deref(), Some("PETG"));
        assert_eq!(query.color, None);
    }

    #[test]
    fn understands_pla_plus() {
        let query = parse("show me PLA+ spools");
        assert_eq!(query.intent, Intent::List);
        assert_eq!(query.material.as_deref(), Some("PLA+"));
    }

    #[test]
    fn understands_what_is_in_a_bin() {
        let query = parse("what is in BIN-0001");
        assert_eq!(query.intent, Intent::WhatIsIn);
        assert_eq!(query.location.as_deref(), Some("BIN-0001"));
    }

    #[test]
    fn understands_how_many() {
        let query = parse("how many PETG spools");
        assert_eq!(query.intent, Intent::HowMany);
        assert_eq!(query.material.as_deref(), Some("PETG"));

        assert_eq!(intent("how many spools"), Intent::CountAll);
    }

    #[test]
    fn understands_move() {
        let query = parse("move SP-0001 to BIN-0002");
        assert_eq!(query.intent, Intent::Move);
        assert_eq!(query.code.as_deref(), Some("SP-0001"));
        assert_eq!(query.location.as_deref(), Some("BIN-0002"));
    }

    #[test]
    fn understands_unassigned() {
        assert_eq!(intent("which spools are unassigned"), Intent::Unassigned);
        assert_eq!(intent("what is not in a bin"), Intent::Unassigned);
    }

    #[test]
    fn treats_numeric_sticker_codes_as_codes() {
        let query = parse("where is 0001234567");
        assert_eq!(query.code.as_deref(), Some("0001234567"));
    }

    #[test]
    fn picks_up_a_brand_when_present() {
        let query = parse("where is prusament galaxy black pla");
        assert_eq!(query.material.as_deref(), Some("PLA"));
        assert_eq!(query.color.as_deref(), Some("black"));
        assert_eq!(query.brand.as_deref(), Some("prusament galaxy"));
    }

    #[test]
    fn normalises_american_spelling() {
        assert_eq!(parse("where is gray PLA").color.as_deref(), Some("grey"));
    }

    #[test]
    fn unmatched_speech_does_not_error() {
        let query = parse("hmm");
        assert_eq!(query.intent, Intent::Unknown);
        assert!(!query.has_filter());
    }

    #[test]
    fn empty_input_is_unknown() {
        assert_eq!(parse("").intent, Intent::Unknown);
        assert_eq!(parse("   ").intent, Intent::Unknown);
    }
}
