//! 待处理目录的队列。4-2 只跑串行路径，队列由调用线程独占。

use std::collections::VecDeque;

/// 后进先出的目录栈，保存节点在节点数组中的下标。
///
/// 深度优先让相邻目录的元数据更可能还在内核缓存里；深树上的遍历耗时因此下降。
#[derive(Debug, Default)]
pub(crate) struct DirQueue {
    pending: VecDeque<u32>,
}

impl DirQueue {
    /// 新建一个空队列。
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// 入队一个目录节点。
    pub(crate) fn push(&mut self, node: u32) {
        self.pending.push_back(node);
    }

    /// 取出下一个目录节点：最近入队的子目录优先。
    pub(crate) fn pop(&mut self) -> Option<u32> {
        self.pending.pop_back()
    }

    /// 队列里还有多少待处理目录。
    pub(crate) fn len(&self) -> usize {
        self.pending.len()
    }
}
