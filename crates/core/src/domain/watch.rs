//! 监控清单条目与每目录覆盖配置。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::Timestamp;

/// 监控清单条目的稳定标识，UUID v4 的 32 位十六进制形式。
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WatchId(String);

impl WatchId {
    /// 生成一个新的标识。
    pub fn new() -> Self {
        Self(uuid::Uuid::new_v4().simple().to_string())
    }

    /// 返回 32 位十六进制字符串。
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// 从一个 32 位十六进制字符串构造，用于校验清单里的 id。
    pub fn from_hex(text: &str) -> Result<Self, String> {
        if text.len() == 32 && text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            Ok(Self(text.to_owned()))
        } else {
            Err(format!("watch id must be 32 hex digits, got {text:?}"))
        }
    }
}

impl Default for WatchId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for WatchId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for WatchId {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for WatchId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let text = String::deserialize(deserializer)?;
        if text.len() == 32 && text.bytes().all(|b| b.is_ascii_hexdigit()) {
            Ok(Self(text))
        } else {
            Err(serde::de::Error::custom("watch id must be 32 hex digits"))
        }
    }
}

/// 监控清单里的一个条目。
#[derive(Clone, Debug)]
pub struct Watch {
    /// 稳定标识。
    pub id: WatchId,
    /// 用户添加时的绝对路径，用于展示，之后不再改动。
    pub path: PathBuf,
    /// 规范化后的路径，用于判断重复与重叠。
    pub canonical_path: PathBuf,
    /// 每目录覆盖配置。
    pub overrides: WatchOverrides,
    /// 添加时间。
    pub added_at: Timestamp,
}

/// 每个监控目录对全局配置的覆盖。`None` 表示沿用全局配置。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchOverrides {
    /// 额外的排除规则。
    pub exclude: Vec<String>,
    /// 是否不跨文件系统。
    pub same_filesystem: Option<bool>,
    /// 是否包含隐藏条目。
    pub include_hidden: Option<bool>,
    /// 是否对硬链接去重。
    pub dedupe_hardlinks: Option<bool>,
}

impl WatchOverrides {
    /// 所有覆盖项都是默认值时返回 true，序列化时跳过。
    pub fn is_default(&self) -> bool {
        self.exclude.is_empty()
            && self.same_filesystem.is_none()
            && self.include_hidden.is_none()
            && self.dedupe_hardlinks.is_none()
    }
}
