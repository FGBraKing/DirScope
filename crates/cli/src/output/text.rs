//! 文本表格输出：列间两个空格，不画竖线，大小右对齐。

use dirscope_core::service::Units;
use dirscope_core::service::format_size;

/// 监控目录列表的文本表格。
pub fn watch_table(rows: &[(String, String, u64, String)]) -> String {
    let mut lines = vec![format!("{:<24}  {:>10}  {}", "PATH", "SIZE", "STATE")];
    for (path, size, bytes, state) in rows {
        let _ = size;
        lines.push(format!(
            "{:<24}  {:>10}  {}",
            truncate(path, 24),
            format_size(*bytes, Units::Binary, 1),
            state
        ));
    }
    lines.join("\n")
}

/// 报告文本的树形输出。
pub fn report_tree(lines: &[(u32, String, String)]) -> String {
    lines
        .iter()
        .map(|(depth, name, detail)| {
            let indent = "  ".repeat(*depth as usize);
            format!("{indent}{name}  {detail}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let tail: String = text.chars().skip(text.chars().count() - max).collect();
    tail
}
