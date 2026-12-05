//! UTC 时间点的表示与固定格式序列化。
//!
//! 内部保存自 Unix epoch 起的纳秒整数；对外序列化为固定宽度、9 位小数的
//! RFC 3339 字符串。固定宽度保证字典序等于时间序，可直接作为数据库的排序键。
//! 该保证对 epoch 之后、四位年份以内的时间点成立，这也是本项目的全部使用场景。
//!
//! 系统时钟是业务代码唯一允许读取的环境时间来源，且只经 [`Clock`] 取得；
//! 测试注入 [`FixedClock`] 后结果与真实时间无关。

use std::fmt;
use std::str::FromStr;

use jiff::Timestamp as JiffTimestamp;
use jiff::fmt::strtime;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// 一个 UTC 时间点。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp {
    nanos: i128,
}

/// 解析或构造 [`Timestamp`] 失败。
#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum TimestampError {
    /// 输入不是可识别的 RFC 3339 文本。
    #[error("invalid RFC 3339 timestamp: {0}")]
    InvalidRfc3339(String),
    /// 纳秒数超出 jiff 可表示的范围。
    #[error("timestamp out of representable range: {0}")]
    OutOfRange(i128),
}

impl Timestamp {
    /// Unix epoch。
    pub const UNIX_EPOCH: Self = Self { nanos: 0 };

    /// 从自 epoch 起的纳秒数构造，校验可表示范围。
    pub fn from_nanoseconds(nanos: i128) -> Result<Self, TimestampError> {
        JiffTimestamp::from_nanosecond(nanos).map_err(|_| TimestampError::OutOfRange(nanos))?;
        Ok(Self { nanos })
    }

    /// 返回自 epoch 起的纳秒数。
    pub fn as_nanoseconds(self) -> i128 {
        self.nanos
    }

    /// 序列化为固定格式 `YYYY-MM-DDTHH:MM:SS.nnnnnnnnnZ`。
    pub fn to_rfc3339(self) -> String {
        // 构造时已校验范围；格式串是常量，两处失败在本类型上都不可能。
        #[allow(clippy::expect_used)]
        {
            let ts = JiffTimestamp::from_nanosecond(self.nanos)
                .expect("range was validated at construction");
            strtime::format("%Y-%m-%dT%H:%M:%S%.9fZ", ts).expect("fixed format string is valid")
        }
    }
}

impl FromStr for Timestamp {
    type Err = TimestampError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let parsed = text
            .parse::<JiffTimestamp>()
            .map_err(|_| TimestampError::InvalidRfc3339(text.to_owned()))?;
        Self::from_nanoseconds(parsed.as_nanosecond())
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_rfc3339())
    }
}

impl Serialize for Timestamp {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_rfc3339())
    }
}

impl<'de> Deserialize<'de> for Timestamp {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

/// 当前时间的来源。业务代码不直接读取系统时钟。
pub trait Clock: Send + Sync {
    /// 返回调用时刻的 UTC 时间点。
    fn now(&self) -> Timestamp;
}

/// 生产环境使用的系统时钟。
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        let nanos = JiffTimestamp::now().as_nanosecond();
        match Timestamp::from_nanoseconds(nanos) {
            Ok(ts) => ts,
            Err(_) => Timestamp::UNIX_EPOCH,
        }
    }
}

/// 测试使用的固定时钟，只在 `test-util` feature 下导出。
#[cfg(any(test, feature = "test-util"))]
#[derive(Clone, Debug)]
pub struct FixedClock {
    now: Timestamp,
}

#[cfg(any(test, feature = "test-util"))]
impl FixedClock {
    /// 构造一个始终返回同一时间点的时钟。
    pub fn new(now: Timestamp) -> Self {
        Self { now }
    }
}

#[cfg(any(test, feature = "test-util"))]
impl Clock for FixedClock {
    fn now(&self) -> Timestamp {
        self.now
    }
}

// 固定装置失败时直接 panic 能定位到具体用例，这里允许 unwrap/expect。
#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::{Timestamp, TimestampError};

    #[test]
    fn timestamp_rfc3339_roundtrip() {
        let cases = [
            "1970-01-01T00:00:00.000000000Z",
            "2026-12-05T09:41:07.123456789Z",
            "2000-02-29T23:59:59.999999999Z",
        ];
        for text in cases {
            let ts: Timestamp = text.parse().expect("valid RFC 3339 input");
            assert_eq!(ts.to_rfc3339(), text, "roundtrip for {text}");
        }
    }

    #[test]
    fn timestamp_lexicographic_order_matches_time_order() {
        let mut values = [
            Timestamp::from_nanoseconds(0).unwrap(),
            Timestamp::from_nanoseconds(1_000_000_001).unwrap(),
            Timestamp::from_nanoseconds(1_000_000_000).unwrap(),
            Timestamp::from_nanoseconds(1_800_000_000_000_000_000).unwrap(),
        ];
        values.sort_unstable();

        let mut strings: Vec<String> = values.iter().map(|t| t.to_rfc3339()).collect();
        strings.sort();

        let expected: Vec<String> = values.iter().map(|t| t.to_rfc3339()).collect();
        assert_eq!(strings, expected);
    }

    #[test]
    fn timestamp_rejects_invalid_input() {
        assert!(matches!(
            "2026-12-05".parse::<Timestamp>(),
            Err(TimestampError::InvalidRfc3339(_))
        ));
    }

    #[test]
    fn timestamp_serde_uses_fixed_format() {
        #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
        struct Holder {
            at: Timestamp,
        }

        let holder = Holder {
            at: "2026-12-05T09:41:07.000000001Z"
                .parse()
                .expect("valid input"),
        };
        let encoded = toml::to_string(&holder).expect("serialize");
        assert_eq!(encoded, "at = \"2026-12-05T09:41:07.000000001Z\"\n");
        let back: Holder = toml::from_str(&encoded).expect("deserialize");
        assert_eq!(back, holder);
    }
}
