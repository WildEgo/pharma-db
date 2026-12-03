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

/// Data-quality values accepted when writing formulations.
pub const DATA_QUALITY_VALUES: &[&str] = &["verified", "estimated", "unverified", "low_confidence"];

/// Validates and trims a slug: lowercase ASCII letters, digits, `-` and `_`.
pub fn validate_slug(raw: &str) -> Result<String, String> {
    let slug = raw.trim();
    if slug.is_empty() {
        return Err("slug must not be empty".into());
    }
    if slug.len() > 120 {
        return Err("slug must be at most 120 characters".into());
    }
    if !slug
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        return Err("slug may only contain lowercase letters, digits, '-' and '_'".into());
    }
    Ok(slug.to_string())
}

/// Validates and trims a human-readable name.
pub fn validate_name(raw: &str, field: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(format!("{field} must not be empty"));
    }
    if name.len() > 200 {
        return Err(format!("{field} must be at most 200 characters"));
    }
    Ok(name.to_string())
}

/// Validates the keys and values of a locale -> name map.
pub fn validate_locales(locales: &std::collections::HashMap<String, String>) -> Result<(), String> {
    for (locale, name) in locales {
        if !crate::middlewares::locale::SUPPORTED.contains(&locale.as_str()) {
            return Err(format!(
                "unsupported locale '{locale}'; expected one of: {}",
                crate::middlewares::locale::SUPPORTED.join(", ")
            ));
        }
        validate_name(name, &format!("locales.{locale}"))?;
    }
    Ok(())
}

/// Validates a data-quality label against [`DATA_QUALITY_VALUES`].
pub fn validate_data_quality(raw: &str) -> Result<String, String> {
    let quality = raw.trim();
    if !DATA_QUALITY_VALUES.contains(&quality) {
        return Err(format!(
            "unsupported data_quality '{quality}'; expected one of: {}",
            DATA_QUALITY_VALUES.join(", ")
        ));
    }
    Ok(quality.to_string())
}

/// Sanitizes a string for SQLite LIKE query (% and _ escaped).
pub fn escape_like(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}
