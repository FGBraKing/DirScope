//! 配置摘要：对生效扫描配置取稳定哈希，用于判断两份快照是否可比。

use crate::scan::policy::ScanPolicy;

const FNV_OFFSET: u64 = 0xcbf29ce484222325;
const FNV_PRIME: u64 = 0x100000001b3;

/// FNV-1a 64 位哈希，输出 16 位小写十六进制。
pub fn config_digest(policy: &ScanPolicy) -> String {
    let canonical = canonical_string(policy);
    let mut hash = FNV_OFFSET;
    for byte in canonical.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    format!("{hash:016x}")
}

/// 把扫描配置序列化为字段顺序固定的规范字符串。
fn canonical_string(policy: &ScanPolicy) -> String {
    let patterns = &policy.exclude_patterns;
    format!(
        "jobs={}|include_hidden={}|same_filesystem={}|dedupe_hardlinks={}|count_dir_overhead={}|case_sensitive_exclude={}|exclude={}",
        policy.jobs,
        policy.include_hidden,
        policy.same_filesystem,
        policy.dedupe_hardlinks,
        policy.count_dir_overhead,
        policy.case_sensitive_exclude,
        patterns.join(","),
    )
}
