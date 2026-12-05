//! Text table output: two spaces between columns, no vertical separators, sizes right-aligned.

/// Text table for the watched-directory list. `size` is formatted by the caller according to display preferences.
pub fn watch_table(rows: &[(String, String, u64, String)]) -> String {
    let mut lines = vec![format!("{:<24}  {:>10}  {}", "PATH", "SIZE", "STATE")];
    for (path, size, _bytes, state) in rows {
        lines.push(format!(
            "{:<24}  {:>10}  {}",
            truncate(path, 24),
            size,
            state
        ));
    }
    lines.join("\n")
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let tail: String = text.chars().skip(text.chars().count() - max).collect();
    tail
}
