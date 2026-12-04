//! 扫描期间的目录节点。节点按创建顺序存放，父节点总在子节点之前。

use crate::domain::{DirOwn, DirTotals};

/// 扫描期间一个目录的直属统计与父子关系。
#[derive(Clone, Debug, Default)]
pub struct DirNode {
    /// 父节点在节点数组中的下标，根是 `None`。
    pub parent: Option<u32>,
    /// 目录名。
    pub name: String,
    /// 相对监控目录根的路径，用 `/` 分隔，根是空字符串。
    pub path: String,
    /// 相对监控目录根的深度，根是 0。
    pub depth: u32,
    /// 直属统计。
    pub own: DirOwn,
    /// 合计统计。4-2 先用直属值填充，4-3 替换为自底向上聚合。
    pub totals: DirTotals,
    /// 标记位。
    pub flags: u8,
}
