//! 应用服务层：业务代码获取时间的唯一入口，以及展示层的用例边界。
//!
//! 4-1 只落地 `Clock` 与时间源；用例与视图模型在 4-7 实现。

use crate::domain::Timestamp;

/// 当前时间的来源。业务代码不直接读取系统时钟。
pub trait Clock {
    /// 返回调用时刻的 UTC 时间点。
    fn now(&self) -> Timestamp;
}

/// 生产环境使用的系统时钟。
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        let nanos = jiff::Timestamp::now().as_nanosecond();
        match Timestamp::from_nanoseconds(nanos) {
            Ok(ts) => ts,
            // 系统时钟超出可表示范围时不 panic；回退到 epoch 并交由上层判断。
            Err(_) => Timestamp::UNIX_EPOCH,
        }
    }
}

/// 测试使用的固定时钟，只在 `test-util` feature 下导出。
#[cfg(feature = "test-util")]
#[derive(Clone, Debug)]
pub struct FixedClock {
    now: Timestamp,
}

#[cfg(feature = "test-util")]
impl FixedClock {
    /// 构造一个始终返回同一时间点的时钟。
    pub fn new(now: Timestamp) -> Self {
        Self { now }
    }
}

#[cfg(feature = "test-util")]
impl Clock for FixedClock {
    fn now(&self) -> Timestamp {
        self.now
    }
}
