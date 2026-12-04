//! 全部界面文案，集中管理，均为英文。

/// 应用标题。
pub const TITLE: &str = "DirScope";
/// 帮助提示。
pub const HELP_HINT: &str = "? help  q quit";
/// 终端过小提示。
pub const TOO_SMALL: &str = "Terminal too small";
/// 估算标记。
pub const ESTIMATED: &str = "~";
/// 警告标记。
pub const WARNING: &str = "!";

/// 添加目录弹层标题。
pub const ADD_TITLE: &str = "Add watch directory";
/// 移除确认标题。
pub const REMOVE_TITLE: &str = "Remove watch";
/// 退出确认标题。
pub const QUIT_TITLE: &str = "Quit DirScope";
/// 帮助标题。
pub const HELP_TITLE: &str = "Help";
/// 详情标题。
pub const DETAILS_TITLE: &str = "Watch details";
/// 排序菜单标题。
pub const SORT_TITLE: &str = "Sort by";
/// 错误列表标题。
pub const ERRORS_TITLE: &str = "Scan errors";
/// 阻断错误标题。
pub const FATAL_TITLE: &str = "Cannot start DirScope";

/// 空清单提示。
pub const EMPTY_WATCHES: &str = "No watched directories. Press 'a' to add one.";
/// 没有快照提示。
pub const NO_SNAPSHOT: &str = "never scanned";
/// 扫描中提示。
pub const SCANNING: &str = "scanning";
/// 路径不可访问提示。
pub const MISSING: &str = "path unavailable";
/// 陈旧提示。
pub const STALE: &str = "stale";
/// 不完整提示。
pub const INCOMPLETE: &str = "incomplete";

/// 没有上一份快照时的增减量。
pub const DELTA_NEW: &str = "new";
/// 配置变化时的增减量。
pub const DELTA_UNAVAILABLE: &str = "-";
