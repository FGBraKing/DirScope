//! 文本表格输出：列间两个空格，不画竖线，大小右对齐。

/// 监控目录列表的文本表格。`size` 已由调用方按展示偏好格式化。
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
