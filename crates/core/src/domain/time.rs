//! Representation of UTC instants and fixed-format serialization.
//!
//! Internally stores an integer count of nanoseconds since the Unix epoch; externally it is serialized as a fixed-width
//! RFC 3339 string with 9 fractional digits. Fixed width ensures lexicographic order matches chronological order, so it can be used directly as a database sort key.
//! This guarantee holds for instants after the epoch with four-digit years, which covers all use cases in this project.
//!
//! The system clock is the only source of ambient time that business code may read, and only through [`Clock`];
//! after tests inject [`FixedClock`], results are independent of real time.

use std::fmt;
use std::str::FromStr;

use jiff::Timestamp as JiffTimestamp;
use jiff::fmt::strtime;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A UTC instant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp {
    nanos: i128,
}

/// Failure to parse or construct a [`Timestamp`].
#[derive(Clone, Debug, thiserror::Error, PartialEq, Eq)]
pub enum TimestampError {
    /// Input is not recognizable RFC 3339 text.
    #[error("invalid RFC 3339 timestamp: {0}")]
    InvalidRfc3339(String),
    /// Nanosecond count is outside the range representable by jiff.
    #[error("timestamp out of representable range: {0}")]
    OutOfRange(i128),
}

impl Timestamp {
    /// Unix epoch.
    pub const UNIX_EPOCH: Self = Self { nanos: 0 };

    /// Constructs from a nanosecond count since the epoch, validating the representable range.
    pub fn from_nanoseconds(nanos: i128) -> Result<Self, TimestampError> {
        JiffTimestamp::from_nanosecond(nanos).map_err(|_| TimestampError::OutOfRange(nanos))?;
        Ok(Self { nanos })
    }

    /// Returns the nanosecond count since the epoch.
    pub fn as_nanoseconds(self) -> i128 {
        self.nanos
    }

    /// Serializes in the fixed format `YYYY-MM-DDTHH:MM:SS.nnnnnnnnnZ`.
    pub fn to_rfc3339(self) -> String {
        // Range was validated at construction; the format string is constant, so neither failure is possible for this type.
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

/// Source of the current time. Business code does not read the system clock directly.
pub trait Clock: Send + Sync {
    /// Returns the UTC instant at the time of the call.
    fn now(&self) -> Timestamp;
}

/// System clock used in production.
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

/// Fixed clock for tests, exported only under the `test-util` feature.
#[cfg(any(test, feature = "test-util"))]
#[derive(Clone, Debug)]
pub struct FixedClock {
    now: Timestamp,
}

#[cfg(any(test, feature = "test-util"))]
impl FixedClock {
    /// Constructs a clock that always returns the same instant.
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

// Panicking immediately on fixture failure identifies the specific test case; unwrap/expect are allowed here.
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
