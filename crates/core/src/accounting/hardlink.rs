//! 一次扫描内的硬链接去重集合。

use std::collections::HashSet;
use std::sync::Mutex;

use crate::fs::InodeKey;

/// 记录已见过的多链接文件 inode。第一次见到返回 true。
#[derive(Debug, Default)]
pub struct HardLinkSet(Mutex<HashSet<InodeKey>>);

impl HardLinkSet {
    /// 新建一个空集合。
    pub fn new() -> Self {
        Self::default()
    }

    /// 第一次见到 `key` 时返回 true，之后返回 false。
    pub fn insert(&self, key: InodeKey) -> bool {
        let mut inner = self.0.lock().unwrap_or_else(|error| error.into_inner());
        inner.insert(key)
    }

    /// 集合中已记录的 inode 数；只在测试里断言去重结果。
    #[cfg(test)]
    pub fn len(&self) -> usize {
        let inner = self.0.lock().unwrap_or_else(|error| error.into_inner());
        inner.len()
    }
}
