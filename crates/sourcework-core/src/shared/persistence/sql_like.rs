//! Escaping helpers for SQL `LIKE` patterns.
//!
//! Parameter binding stops SQL *injection*, but it does not stop a bound value
//! from being interpreted as a `LIKE` pattern. `%` still matches any run of
//! characters and `_` still matches any single character once the value is on
//! the right-hand side of `LIKE`. A user folder called `my_notes` therefore
//! matches `myXnotes`, and a prefix match on `/data/notes` also matches
//! `/data/notes-archive`.
//!
//! Every `LIKE` whose pattern contains user- or filesystem-derived text must
//! route through here and pair the query with `ESCAPE '\'`.

/// The escape character these helpers emit. Callers must append
/// `ESCAPE '\'` to any `LIKE` clause using a pattern from this module.
pub const LIKE_ESCAPE_CHAR: char = '\\';

/// Escapes `LIKE` metacharacters in `input` so it matches literally.
///
/// The backslash must be escaped first, otherwise the backslashes introduced
/// when escaping `%` and `_` would themselves be doubled.
pub fn escape_like(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push(LIKE_ESCAPE_CHAR);
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

/// Builds a `LIKE` pattern matching `input` anywhere in a column
/// (`%needle%`), with metacharacters in `input` escaped.
pub fn contains_pattern(input: &str) -> String {
    format!("%{}%", escape_like(input))
}

/// Builds a `LIKE` pattern matching every path **strictly inside** the
/// directory `dir`.
///
/// Two things matter here and both have bitten this codebase:
///
/// 1. A trailing separator is required. Without it, `/data/notes` also matches
///    `/data/notes-archive`, `/data/notes.bak`, and any other sibling sharing
///    the prefix — deleting documents the user never asked to remove.
/// 2. The path is escaped, so a directory literally named `my_notes` does not
///    also match `myXnotes`.
///
/// Note this deliberately excludes a row whose path *is* `dir` exactly;
/// callers that also want the directory's own row should match it separately
/// with `=` rather than widening the pattern.
pub fn directory_prefix_pattern(dir: &str) -> String {
    let mut prefix = dir.to_string();
    if !prefix.ends_with(std::path::MAIN_SEPARATOR) {
        prefix.push(std::path::MAIN_SEPARATOR);
    }
    format!("{}%", escape_like(&prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_each_metacharacter() {
        assert_eq!(escape_like("my_notes"), r"my\_notes");
        assert_eq!(escape_like("100%"), r"100\%");
        assert_eq!(escape_like(r"a\b"), r"a\\b");
        assert_eq!(escape_like("plain"), "plain");
    }

    #[test]
    fn escapes_backslash_before_other_metacharacters() {
        // If `%` were escaped first, the inserted backslash would then be
        // doubled by the backslash pass, producing `\\%` — a literal backslash
        // followed by a wildcard.
        assert_eq!(escape_like(r"50\%"), r"50\\\%");
    }

    #[test]
    fn directory_pattern_appends_separator() {
        let sep = std::path::MAIN_SEPARATOR;
        let escaped_sep = escape_like(&sep.to_string());
        assert_eq!(
            directory_prefix_pattern("/data/notes"),
            format!("/data/notes{}%", escaped_sep)
        );
        // Already-terminated paths are not double-separated.
        assert_eq!(
            directory_prefix_pattern(&format!("/data/notes{}", sep)),
            format!("/data/notes{}%", escaped_sep)
        );
    }
}
