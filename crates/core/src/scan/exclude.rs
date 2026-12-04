//! 排除规则的匹配。规则作用于条目相对监控目录根的路径。

use globset::GlobSet;

/// 路径是否被排除规则命中。
pub(crate) fn is_excluded(exclude: &GlobSet, relative_path: &str) -> bool {
    !exclude.is_empty() && exclude.is_match(relative_path)
}

/// 把父目录的相对路径与条目名拼成新的相对路径。
pub(crate) fn join_path(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_owned()
    } else {
        format!("{parent}/{name}")
    }
}
