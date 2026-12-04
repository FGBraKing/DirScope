//! 协作式取消令牌。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// 扫描的取消令牌。检查点由扫描引擎决定。
#[derive(Clone, Debug, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    /// 构造一个未取消的令牌。
    pub fn new() -> Self {
        Self::default()
    }

    /// 请求取消。幂等。
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// 是否已请求取消。
    pub fn is_set(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}
