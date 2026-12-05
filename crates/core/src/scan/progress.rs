//! Progress counting and throttling. 4-2 sends updates at intervals in the serial work loop; worker threads do not invoke callbacks directly.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::domain::{ProgressSnapshot, Timestamp};

/// Progress counter.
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
    /// Minimum send interval, corresponding to 20 times per second.
    pub(crate) const THROTTLE: Duration = Duration::from_millis(50);

    /// Create a new counter.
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

    /// Accumulate one entry's statistics.
    pub(crate) fn add_entry(&self, bytes: u64, is_error: bool) {
        self.entries.fetch_add(1, Ordering::Relaxed);
        self.bytes.fetch_add(bytes, Ordering::Relaxed);
        if is_error {
            self.errors.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Construct a progress snapshot.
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

    /// Return true when the throttle interval has elapsed since the last send, and update the send time.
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
