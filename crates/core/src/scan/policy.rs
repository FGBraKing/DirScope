//! Effective scan configuration. Merging global configuration with per-directory overrides is implemented in 4-5.

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};

/// Configuration in effect for one scan.
#[derive(Clone)]
pub struct ScanPolicy {
    /// Worker thread count, at least 1. 1 means serial; see [`default_jobs`] for the default.
    pub jobs: usize,
    /// Whether to include hidden entries.
    pub include_hidden: bool,
    /// Whether to follow symbolic links during traversal (ADR-0022).
    pub follow_symlinks: bool,
    /// Whether to stay within one filesystem.
    pub same_filesystem: bool,
    /// Whether to deduplicate hardlinks.
    pub dedupe_hardlinks: bool,
    /// Whether to count blocks of a directory's own inode in its direct usage.
    pub count_dir_overhead: bool,
    /// Exclusion rules.
    pub exclude: GlobSet,
    /// Original exclusion rule strings, kept in input order for the configuration digest.
    pub exclude_patterns: Vec<String>,
    /// Whether exclusion rules are case-sensitive.
    pub case_sensitive_exclude: bool,
    /// Maximum number of largest direct files retained per directory.
    pub top_files: usize,
}

impl std::fmt::Debug for ScanPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScanPolicy")
            .field("jobs", &self.jobs)
            .field("include_hidden", &self.include_hidden)
            .field("follow_symlinks", &self.follow_symlinks)
            .field("same_filesystem", &self.same_filesystem)
            .field("dedupe_hardlinks", &self.dedupe_hardlinks)
            .field("count_dir_overhead", &self.count_dir_overhead)
            .field("exclude_patterns", &self.exclude_patterns)
            .field("case_sensitive_exclude", &self.case_sensitive_exclude)
            .field("top_files", &self.top_files)
            .finish()
    }
}

/// Built-in default worker thread count. Benchmark report section 13.4: with 4 threads, all three tree shapes are at least as fast as 8 threads,
/// and 8 threads also use efficiency cores without additional benefit.
pub const DEFAULT_JOBS: usize = 4;

/// Maximum thread count allowed in the configuration and CLI. Larger values provide no benefit and only consume more memory and file descriptors.
pub const MAX_JOBS: usize = 64;

/// Built-in number of Top-N file records retained per directory.
pub const DEFAULT_TOP_FILES: usize = 10;

/// Upper bound for the configured number of Top-N file records per directory.
pub const MAX_TOP_FILES: usize = 100;

/// Built-in default: no more than the number of logical cores. On a single-core machine this is 1, the same as serial execution.
pub fn default_jobs() -> usize {
    std::thread::available_parallelism()
        .map(|cores| cores.get())
        .unwrap_or(1)
        .clamp(1, DEFAULT_JOBS)
}

/// Determine the effective thread count. The CLI takes precedence over the config file; when both are 0 (unspecified), use the built-in default.
pub fn resolve_jobs(cli: usize, configured: usize) -> usize {
    if cli != 0 {
        cli.min(MAX_JOBS)
    } else if configured != 0 {
        configured.min(MAX_JOBS)
    } else {
        default_jobs()
    }
}

impl Default for ScanPolicy {
    fn default() -> Self {
        Self {
            jobs: 1,
            include_hidden: true,
            follow_symlinks: false,
            same_filesystem: true,
            dedupe_hardlinks: true,
            count_dir_overhead: false,
            exclude: GlobSet::empty(),
            exclude_patterns: Vec::new(),
            case_sensitive_exclude: cfg!(target_os = "linux"),
            top_files: DEFAULT_TOP_FILES,
        }
    }
}

/// Build a `GlobSet` from string patterns, returning the first invalid pattern.
pub(crate) fn build_exclude(patterns: &[String], case_sensitive: bool) -> Result<GlobSet, String> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        // Decision (RV-16): a pattern without a slash matches same-named entries at any level, and `*` may cross separators.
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
