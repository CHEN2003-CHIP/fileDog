/// 将查询文本做统一归一化，保证搜索逻辑不受大小写和路径分隔符差异影响。
pub fn normalize_query(input: &str) -> String {
    input.trim().to_lowercase().replace('\\', "/")
}

/// 计算单条结果的相关度分数。
///
/// 排序策略：
/// 1. 前缀命中最高。
/// 2. 连续子串命中次之。
/// 3. 模糊命中再次之。
/// 4. 最后叠加修改时间作为弱排序因子。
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
        return Some(10_000_000 + modified_at);
    }
    if let Some(position) = normalized_file_name.find(query) {
        return Some(8_000_000 - position as i64 * 1000 + modified_at);
    }
    if fuzzy_match(normalized_file_name, query) {
        return Some(4_000_000 + modified_at);
    }
    None
}

/// 判断查询串能否按顺序模糊匹配目标字符串。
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

#[cfg(test)]
mod tests {
    use super::{normalize_query, score_match};

    #[test]
    fn normalizes_backslashes() {
        assert_eq!(normalize_query(" Foo\\Bar "), "foo/bar");
    }

    #[test]
    fn scores_prefix_ahead_of_substring() {
        let prefix = score_match("README.md", "readme.md", "read", 100).unwrap();
        let substring = score_match("my-readme.md", "my-readme.md", "read", 100).unwrap();
        assert!(prefix > substring);
    }

    #[test]
    fn fuzzy_match_is_supported() {
        assert!(score_match("readme.md", "readme.md", "rdm", 100).is_some());
    }
}
