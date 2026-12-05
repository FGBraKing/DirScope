//! 协作式取消令牌，由扫描引擎与服务层共用。
//!
//! 放在 domain 是为了避免两层各定义一份等价类型，也避免为了传递取消状态
//! 而在每次扫描时额外起一个轮询线程。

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
