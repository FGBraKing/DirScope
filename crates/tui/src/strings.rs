//! 全部界面文案，集中管理，均为英文。

/// 应用标题。
pub const TITLE: &str = "DirScope";
/// 帮助提示。
pub const HELP_HINT: &str = "? help  q quit  c cancel";
/// 终端过小提示。
pub const TOO_SMALL: &str = "Terminal too small";
/// 估算标记。
pub const ESTIMATED: &str = "≈";
/// 警告标记。
pub const WARNING: &str = "!";
/// 重叠标记。
pub const OVERLAP: &str = "overlap";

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
/// 阻断错误的建议操作。
pub const FATAL_ADVICE: &str =
    "Check the configuration and the data directory. If the cache is corrupt, reset it.";
/// 可恢复时的按键提示。
pub const FATAL_HINT: &str = "r reset cache   q quit";
/// 不可恢复时的按键提示。
pub const FATAL_QUIT_HINT: &str = "q quit";

/// 空清单提示。
pub const EMPTY_WATCHES: &str = "No watched directories. Press 'a' to add one.";
/// 空子目录提示。
pub const EMPTY_CHILDREN: &str = "No subdirectories in this snapshot.";
/// 空错误列表提示。
pub const NO_ERRORS: &str = "No scan errors recorded.";
/// 没有快照提示。
pub const NO_SNAPSHOT: &str = "never scanned";
/// 扫描中提示。
pub const SCANNING: &str = "scanning";
/// 已入队提示。
pub const QUEUED: &str = "queued";
/// 扫描完成提示。
pub const COMPLETE: &str = "complete";
/// 路径不可访问提示。
pub const MISSING: &str = "path unavailable";
/// 失联目录行里数字的历史值提示。
pub const LAST_SNAPSHOT: &str = "last snapshot";
/// 合计含局部刷新数据的提示。
pub const PARTIAL_HINT: &str = "includes partial refresh";
/// 空目录提示。
pub const EMPTY_DIR: &str = "empty";
/// 无权访问的目录提示。
pub const NO_ACCESS: &str = "no access";
/// 陈旧提示。
pub const STALE: &str = "stale";
/// 不完整提示。
pub const INCOMPLETE: &str = "incomplete";

/// 扫描失败提示前缀。
pub const SCAN_FAILED: &str = "scan failed";
/// 扫描取消提示。
pub const SCAN_CANCEL_REQUESTED: &str = "cancel requested";
/// 没有可取消的扫描。
pub const NO_ACTIVE_SCAN: &str = "no active scan to cancel";
/// 扫描进度未知。
pub const SCAN_PROGRESS_NONE: &str = "no active scan";
/// 添加失败提示前缀。
pub const ADD_FAILED: &str = "could not add watch";
/// 路径不存在。
pub const PATH_NOT_FOUND: &str = "path does not exist";
/// 路径不是目录。
pub const PATH_NOT_DIRECTORY: &str = "path is not a directory";
/// 路径不可读。
pub const PATH_NOT_READABLE: &str = "path is not readable";
/// 路径已被监控。
pub const PATH_ALREADY_WATCHED: &str = "path is already watched";
/// 路径与已有监控重叠。
pub const PATH_OVERLAPS: &str = "overlaps an existing watch";
/// 校验通过。
pub const READY_TO_ADD: &str = "ready to add";
/// 路径不在快照中。
pub const PATH_NOT_IN_SNAPSHOT: &str = "path not in snapshot";

/// 没有上一份快照时的增减量。
pub const DELTA_NEW: &str = "new";
/// 配置变化时的增减量。
pub const DELTA_UNAVAILABLE: &str = "-";

/// 排序菜单说明。
pub const SORT_HINT: &str = "↑↓ select  Enter confirm  Esc cancel";
/// 当前生效排序项标记。
pub const CURRENT_MARK: &str = "(current)";
/// 错误列表翻页说明。
pub const ERRORS_HINT: &str = "PgUp/PgDn pages  Esc close";
/// 弹层关闭说明。
pub const CLOSE_HINT: &str = "Esc close";
/// 帮助正文。
pub const HELP_BODY: &str = "? help  q quit  c cancel scan  a add  d remove  s sort  i details  e errors  r refresh subtree  R refresh all  Home/End first/last";
/// 移除确认正文。
pub const REMOVE_BODY: &str = "Remove this watch and its scan data? [y/N]";
/// 退出确认正文。
pub const QUIT_BODY: &str = "A scan is running. Quit and discard it? [y/N]";
/// 错误类别：权限不足。
pub const ERROR_PERMISSION: &str = "permission denied";
/// 错误类别：一般 I/O。
pub const ERROR_IO: &str = "I/O error";
/// 错误类别：资源耗尽。
pub const ERROR_RESOURCE: &str = "resource exhausted";
/// 错误类别：其他。
pub const ERROR_OTHER: &str = "other";

/// 截断文本的省略号。
pub const ELLIPSIS: &str = "…";
/// 标签：监控数。
pub const LABEL_WATCHES: &str = "watches:";
/// 标签：合计。
pub const LABEL_TOTAL: &str = "total:";
/// 标签：文件数。
pub const LABEL_FILES: &str = "files:";
/// 标签：目录数。
pub const LABEL_DIRS: &str = "dirs:";
/// 标签：错误数。
pub const LABEL_ERRORS: &str = "errors:";
/// 简写标签：错误数。
pub const LABEL_ERRORS_SHORT: &str = "err:";
/// 标签：重叠数。
pub const LABEL_OVERLAPS: &str = "overlaps:";
/// 标签：逻辑大小。
pub const LABEL_LOGICAL: &str = "logical:";
/// 标签：直属占用。
pub const LABEL_OWN: &str = "own:";
/// 标签：扫描时间。
pub const LABEL_SCAN: &str = "scan:";
/// 标签：扫描编号。
pub const LABEL_SCAN_ID: &str = "scan";
/// 标签：进度条目数。
pub const LABEL_ENTRIES: &str = "entries:";
/// 标签：进度字节数。
pub const LABEL_BYTES: &str = "bytes:";
/// 标签：当前路径。
pub const LABEL_PATH: &str = "path:";
/// 标签：页码。
pub const LABEL_PAGE: &str = "page:";
/// 标签：错误类别统计。
pub const LABEL_KINDS: &str = "kinds:";
/// 标签：状态。
pub const LABEL_STATUS: &str = "status:";
/// 标签：最近一次尝试。
pub const LABEL_LAST_ATTEMPT: &str = "last attempt:";
/// 详情中的当前快照。
pub const LABEL_CURRENT: &str = "current";
/// 详情中的上一份快照。
pub const LABEL_PREVIOUS: &str = "previous";
/// 标签：扫描结束时间。
pub const LABEL_FINISHED: &str = "finished:";
