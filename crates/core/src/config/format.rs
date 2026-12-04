//! 界面与命令行共用的展示格式化函数。

use std::time::Duration;

use crate::domain::Timestamp;

/// 大小单位制。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Units {
    /// 1024 进制，KiB/MiB/GiB/TiB。
    Binary,
    /// 1000 进制，KB/MB/GB/TB。
    Decimal,
}

/// 格式化字节数。
pub fn format_size(bytes: u64, units: Units, precision: u8) -> String {
    let base = match units {
        Units::Binary => 1024_f64,
        Units::Decimal => 1000_f64,
    };
    let labels = match units {
        Units::Binary => ["B", "KiB", "MiB", "GiB", "TiB", "PiB"],
        Units::Decimal => ["B", "KB", "MB", "GB", "TB", "PB"],
    };
    let mut value = bytes as f64;
    let mut index = 0;
    while value >= base && index + 1 < labels.len() {
        value /= base;
        index += 1;
    }
    let precision = precision.min(3) as usize;
    if index == 0 {
        format!("{bytes} {}", labels[0])
    } else {
        format!("{value:.precision$} {}", labels[index])
    }
}

/// 格式化相对时间，`now` 由调用方传入。
pub fn format_relative_time(then: Timestamp, now: Timestamp) -> String {
    let seconds_now = now.as_nanoseconds() / 1_000_000_000;
    let seconds_then = then.as_nanoseconds() / 1_000_000_000;
    let delta = seconds_now.saturating_sub(seconds_then);
    if delta < 60 {
        "just now".to_owned()
    } else if delta < 3600 {
        format!("{} min ago", delta / 60)
    } else if delta < 86_400 {
        format!("{} hours ago", delta / 3600)
    } else {
        format!("{} days ago", delta / 86_400)
    }
}

/// 用本地时区格式化绝对时间。
pub fn format_absolute_time(timestamp: Timestamp) -> String {
    let jiff_ts = match jiff::Timestamp::from_nanosecond(timestamp.as_nanoseconds()) {
        Ok(ts) => ts,
        Err(_) => return timestamp.to_rfc3339(),
    };
    let zoned = jiff_ts.to_zoned(jiff::tz::TimeZone::system());
    jiff::fmt::strtime::format("%Y-%m-%d %H:%M:%S %Z", &zoned)
        .unwrap_or_else(|_| timestamp.to_rfc3339())
}

/// 格式化时长，例如扫描耗时。
pub fn format_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds < 60 {
        format!("{}.{:02}s", seconds, duration.subsec_millis() / 10)
    } else if seconds < 3600 {
        format!("{}m {:02}s", seconds / 60, seconds % 60)
    } else {
        format!("{}h {:02}m", seconds / 3600, (seconds % 3600) / 60)
    }
}
