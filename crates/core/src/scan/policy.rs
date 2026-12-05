//! 生效扫描配置。全局配置与每目录覆盖配置的合并在 4-5 实现。

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};

/// 一次扫描生效的配置。
pub struct ScanPolicy {
    /// 工作线程数，至少为 1。1 为串行；默认值见 [`default_jobs`]。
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

/// 内置默认的工作线程数。基准报告 13.4 节：4 线程在三种树形态上都不慢于 8 线程，
/// 8 线程会把能效核也用上而没有额外收益。
pub const DEFAULT_JOBS: usize = 4;

/// 配置与命令行里允许的最大线程数。再大的值没有收益，只会多占内存与文件描述符。
pub const MAX_JOBS: usize = 64;

/// 内置默认值：不超过逻辑核心数。单核机器上就是 1，与串行相同。
pub fn default_jobs() -> usize {
    std::thread::available_parallelism()
        .map(|cores| cores.get())
        .unwrap_or(1)
        .clamp(1, DEFAULT_JOBS)
}

/// 求实际生效的线程数。命令行优先于配置文件，两者都是 0（未指定）时取内置默认值。
pub fn resolve_jobs(cli: usize, configured: usize) -> usize {
    if cli != 0 {
        cli
    } else if configured != 0 {
        configured
    } else {
        default_jobs()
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
