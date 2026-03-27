pub fn normalize_query(input: &str) -> String {
    input.trim().to_lowercase().replace('\\', "/")
}

pub fn prefix_pattern(query: &str) -> String {
    format!("{}%", escape_like(query))
}

pub fn substring_pattern(query: &str) -> String {
    format!("%{}%", escape_like(query))
}

pub fn fuzzy_pattern(query: &str) -> Option<String> {
    if !should_enable_fuzzy(query) {
        return None;
    }

    let mut pattern = String::from("%");
    for character in query.chars() {
        pattern.push_str(&escape_like(&character.to_string()));
        pattern.push('%');
    }
    Some(pattern)
}

pub fn should_enable_substring(query: &str) -> bool {
    query.chars().count() >= 2
}

pub fn should_enable_fuzzy(query: &str) -> bool {
    query.chars().count() >= 3
}

pub fn score_match(
    file_name: &str,
    normalized_file_name: &str,
    query: &str,
    modified_at: i64,
) -> Option<i64> {
    if query.is_empty() {
        return Some(modified_at);
    }

    let file_name_lower = file_name.to_lowercase();
    if file_name_lower.starts_with(query) {
        return Some(30_000_000 + modified_at);
    }

    if should_enable_substring(query) {
        if let Some(position) = normalized_file_name.find(query) {
            return Some(20_000_000 - position as i64 * 1_000 + modified_at);
        }
    }

    if should_enable_fuzzy(query) && fuzzy_match(normalized_file_name, query) {
        return Some(10_000_000 + modified_at);
    }

    None
}

fn fuzzy_match(target: &str, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }

    let mut chars = query.chars();
    let mut current = match chars.next() {
        Some(character) => character,
        None => return true,
    };

    for candidate in target.chars() {
        if candidate == current {
            match chars.next() {
                Some(next) => current = next,
                None => return true,
            }
        }
    }

    false
}

fn escape_like(input: &str) -> String {
    input
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

#[cfg(test)]
mod tests {
    use super::{
        fuzzy_pattern, normalize_query, prefix_pattern, score_match, should_enable_fuzzy,
        should_enable_substring, substring_pattern,
    };

    #[test]
    fn normalizes_backslashes() {
        assert_eq!(normalize_query(" Foo\\Bar "), "foo/bar");
    }

    #[test]
    fn builds_prefix_pattern() {
        assert_eq!(prefix_pattern("read"), "read%");
    }

    #[test]
    fn builds_substring_pattern() {
        assert_eq!(substring_pattern("read"), "%read%");
    }

    #[test]
    fn fuzzy_pattern_requires_long_enough_query() {
        assert!(fuzzy_pattern("ab").is_none());
        assert_eq!(fuzzy_pattern("rdm").as_deref(), Some("%r%d%m%"));
    }

    #[test]
    fn short_queries_disable_fuzzy() {
        assert!(!should_enable_fuzzy("ab"));
        assert!(should_enable_fuzzy("abc"));
        assert!(!should_enable_substring("a"));
        assert!(should_enable_substring("ab"));
    }

    #[test]
    fn scores_prefix_ahead_of_substring() {
        let prefix = score_match("README.md", "readme.md", "read", 100).unwrap();
        let substring = score_match("my-readme.md", "my-readme.md", "read", 100).unwrap();
        assert!(prefix > substring);
    }

    #[test]
    fn fuzzy_match_is_supported_for_long_queries() {
        assert!(score_match("readme.md", "readme.md", "rdm", 100).is_some());
        assert!(score_match("readme.md", "readme.md", "rd", 100).is_none());
    }
}