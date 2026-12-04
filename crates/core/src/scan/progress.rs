//! 进度计数与节流。4-2 在串行工作循环中按间隔发送，工作线程不直接回调。

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::domain::{ProgressSnapshot, Timestamp};

/// 进度计数器。
#[derive(Debug)]
pub(crate) struct ProgressCounter {
    entries: AtomicU64,
    bytes: AtomicU64,
    errors: AtomicU64,
    started_at: Timestamp,
    estimate_base: Option<u64>,
    last_sent: std::sync::Mutex<Option<Instant>>,
}

impl ProgressCounter {
    /// 最小发送间隔，对应每秒 20 次。
    pub(crate) const THROTTLE: Duration = Duration::from_millis(50);

    /// 新建一个计数器。
    pub(crate) fn new(started_at: Timestamp, estimate_base: Option<u64>) -> Self {
        Self {
            entries: AtomicU64::new(0),
            bytes: AtomicU64::new(0),
            errors: AtomicU64::new(0),
            started_at,
            estimate_base,
            last_sent: std::sync::Mutex::new(None),
        }
    }

    /// 累加一个条目的统计。
    pub(crate) fn add_entry(&self, bytes: u64, is_error: bool) {
        self.entries.fetch_add(1, Ordering::Relaxed);
        self.bytes.fetch_add(bytes, Ordering::Relaxed);
        if is_error {
            self.errors.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// 构造一份进度快照。
    pub(crate) fn snapshot(&self, current_path: &std::path::Path) -> ProgressSnapshot {
        let entries = self.entries.load(Ordering::Relaxed);
        let estimate = self.estimate_base.map(|base| {
            if base == 0 {
                0.99_f32
            } else {
                (entries as f64 / base as f64).min(0.99) as f32
            }
        });
        ProgressSnapshot {
            entries,
            bytes: self.bytes.load(Ordering::Relaxed),
            errors: self.errors.load(Ordering::Relaxed),
            started_at: self.started_at,
            current_path: current_path.to_path_buf(),
            estimate,
        }
    }

    /// 距上次发送已满节流间隔时返回 true，并更新发送时刻。
    pub(crate) fn due(&self) -> bool {
        let now = Instant::now();
        let mut last = self.last_sent.lock().unwrap_or_else(|e| e.into_inner());
        match *last {
            Some(previous) if now.duration_since(previous) < Self::THROTTLE => false,
            _ => {
                *last = Some(now);
                true
            }
        }
    }
}

/// 进度通知的构造辅助：把路径转成快照所需的 owned 形式。
pub(crate) fn current_path(path: &str) -> PathBuf {
    PathBuf::from(path)
}
