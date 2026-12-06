//! Configuration digest: a stable hash of the effective scan configuration, used to determine whether two snapshots are comparable.

use crate::scan::policy::ScanPolicy;

const FNV_OFFSET: u64 = 0xcbf29ce484222325;
const FNV_PRIME: u64 = 0x100000001b3;

/// FNV-1a 64-bit hash, output as 16 lowercase hexadecimal digits.
pub fn config_digest(policy: &ScanPolicy) -> String {
    let canonical = canonical_string(policy);
    let mut hash = FNV_OFFSET;
    for byte in canonical.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    format!("{hash:016x}")
}

/// Serialize the scan configuration into a canonical string with a fixed field order.
fn canonical_string(policy: &ScanPolicy) -> String {
    let mut canonical = format!(
        "include_hidden={}|follow_symlinks={}|same_filesystem={}|dedupe_hardlinks={}|count_dir_overhead={}|case_sensitive_exclude={}|exclude=",
        policy.include_hidden,
        policy.follow_symlinks,
        policy.same_filesystem,
        policy.dedupe_hardlinks,
        policy.count_dir_overhead,
        policy.case_sensitive_exclude,
    );
    // Length-prefix each pattern so a comma inside a glob cannot collide with a pattern boundary.
    for pattern in &policy.exclude_patterns {
        canonical.push_str(&pattern.len().to_string());
        canonical.push(':');
        canonical.push_str(pattern);
        canonical.push('|');
    }
    canonical
}
