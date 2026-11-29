/// Builds an FTS5 `MATCH` expression from free-form user input.
///
/// Input is split into alphanumeric terms, so FTS5 operators typed by the user
/// are treated as plain text. Every term is matched as a token prefix, which
/// keeps search-as-you-type working ("test enan" matches "Testosterone Enanthate").
/// Returns `None` when the input contains nothing searchable.
pub fn fts_query(raw: &str) -> Option<String> {
    let terms: Vec<String> = raw
        .split(|c: char| !c.is_alphanumeric())
        .filter(|term| !term.is_empty())
        .take(8)
        .map(|term| format!("\"{term}\"*"))
        .collect();

    if terms.is_empty() {
        return None;
    }

    Some(terms.join(" AND "))
}

/// Sanitizes a string for SQLite LIKE query (% and _ escaped).
pub fn escape_like(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}
