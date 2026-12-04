//! 存储计量：纯逻辑，无 I/O、无全局状态。
//!
//! 输入是扫描期间的条目与目录节点，输出是统计、标记与视图模型可用的合计。

pub(crate) mod aggregate;
pub(crate) mod classify;
pub(crate) mod estimate;
pub(crate) mod hardlink;
pub(crate) mod overview;
#[cfg(test)]
mod tests;
