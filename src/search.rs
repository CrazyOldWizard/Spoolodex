//! Full-text search helpers.
//!
//! User text is never passed to FTS5 raw: it is split into alphanumeric terms
//! and each becomes a prefix query, which both avoids syntax errors from stray
//! quotes or operators and makes "prus" match "Prusament".

/// Build an FTS5 MATCH expression from free text, or `None` if there is
/// nothing searchable in it.
pub fn fts_query(raw: &str) -> Option<String> {
    let mut terms = Vec::new();

    for token in raw.split(|c: char| !c.is_alphanumeric()) {
        let term = token.trim().to_ascii_lowercase();
        if !term.is_empty() {
            terms.push(format!("{term}*"));
        }
    }

    (!terms.is_empty()).then(|| terms.join(" "))
}

/// Merge two ranked id lists, keeping first-seen order and dropping duplicates.
pub fn merge_ids(primary: &[i64], secondary: &[i64]) -> Vec<i64> {
    let mut seen = std::collections::HashSet::new();
    primary
        .iter()
        .chain(secondary.iter())
        .filter(|id| seen.insert(**id))
        .copied()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_prefix_queries() {
        assert_eq!(fts_query("PLA"), Some("pla*".to_string()));
        assert_eq!(fts_query("red pla"), Some("red* pla*".to_string()));
        assert_eq!(fts_query("prus"), Some("prus*".to_string()));
    }

    #[test]
    fn strips_punctuation_that_would_break_the_parser() {
        // Quotes and operators must not reach FTS5 as syntax.
        assert_eq!(
            fts_query("\"red\" OR NEAR"),
            Some("red* or* near*".to_string())
        );
        assert_eq!(
            fts_query("galaxy-black"),
            Some("galaxy* black*".to_string())
        );
        assert_eq!(fts_query("SP-0001"), Some("sp* 0001*".to_string()));
    }

    #[test]
    fn ignores_unsearchable_input() {
        assert_eq!(fts_query(""), None);
        assert_eq!(fts_query("   "), None);
        assert_eq!(fts_query("!!! ... ???"), None);
    }

    #[test]
    fn merges_lists_without_duplicates() {
        assert_eq!(merge_ids(&[3, 1], &[1, 7, 3]), vec![3, 1, 7]);
        assert_eq!(merge_ids(&[], &[5, 6]), vec![5, 6]);
        assert_eq!(merge_ids(&[9], &[]), vec![9]);
    }
}
