//! 生效扫描配置。全局配置与每目录覆盖配置的合并在 4-5 实现。

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};

/// 一次扫描生效的配置。
pub struct ScanPolicy {
    /// 工作线程数，至少为 1。MVP 保持串行，大于 1 时按 1 处理；
    /// 5-1 实测未达并发收益门槛，此键标为预留（OQ-01）。
    pub jobs: usize,
    /// 是否包含隐藏条目。
    pub include_hidden: bool,
    /// 是否不跨文件系统。
    pub same_filesystem: bool,
    /// 是否对硬链接去重。
    pub dedupe_hardlinks: bool,
    /// 是否把目录自身 inode 的块计入直属占用。
    pub count_dir_overhead: bool,
    /// 排除规则。
    pub exclude: GlobSet,
    /// 原始排除规则字符串，按输入顺序保存，用于配置摘要。
    pub exclude_patterns: Vec<String>,
    /// 排除规则是否大小写敏感。
    pub case_sensitive_exclude: bool,
}

impl std::fmt::Debug for ScanPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScanPolicy")
            .field("jobs", &self.jobs)
            .field("include_hidden", &self.include_hidden)
            .field("same_filesystem", &self.same_filesystem)
            .field("dedupe_hardlinks", &self.dedupe_hardlinks)
            .field("count_dir_overhead", &self.count_dir_overhead)
            .field("exclude_patterns", &self.exclude_patterns)
            .field("case_sensitive_exclude", &self.case_sensitive_exclude)
            .finish()
    }
}

impl Default for ScanPolicy {
    fn default() -> Self {
        Self {
            jobs: 1,
            include_hidden: true,
            same_filesystem: true,
            dedupe_hardlinks: true,
            count_dir_overhead: false,
            exclude: GlobSet::empty(),
            exclude_patterns: Vec::new(),
            case_sensitive_exclude: cfg!(target_os = "linux"),
        }
    }
}

/// 从字符串规则构建 `GlobSet`，返回第一个非法规则。
pub(crate) fn build_exclude(patterns: &[String], case_sensitive: bool) -> Result<GlobSet, String> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        // 决策（RV-16）：不带斜杠的模式匹配任意层级的同名条目，`*` 可跨越分隔符。
        let effective = if pattern.contains('/') {
            pattern.clone()
        } else {
            format!("**/{pattern}")
        };
        let glob = GlobBuilder::new(&effective)
            .case_insensitive(!case_sensitive)
            .literal_separator(false)
            .build()
            .map_err(|e| format!("invalid exclude pattern {pattern:?}: {e}"))?;
        builder.add(glob);
    }
    builder.build().map_err(|e| e.to_string())
}
