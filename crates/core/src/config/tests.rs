//! 配置层测试。

// 固定装置失败时直接 panic 能定位到具体用例，这里允许 unwrap/expect。
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::PathBuf;

use crate::domain::{Timestamp, Watch, WatchId, WatchOverrides};
use crate::fs::mem::MemFs;

use super::ConfigError;
use super::input_path::{check_path, normalize};
use super::watchlist_file::{
    load_watchlist, parse_watchlist, serialize_watchlist, write_watchlist,
};

fn watch(id: WatchId, path: &str) -> Watch {
    Watch {
        id,
        path: PathBuf::from(path),
        canonical_path: PathBuf::from(path),
        overrides: WatchOverrides::default(),
        added_at: Timestamp::UNIX_EPOCH,
    }
}

#[test]
fn watchlist_roundtrip_preserves_entries() {
    let watches = vec![
        watch(WatchId::new(), "/w/a"),
        Watch {
            overrides: WatchOverrides {
                exclude: vec!["*.tmp".to_owned()],
                include_hidden: Some(true),
                ..WatchOverrides::default()
            },
            ..watch(WatchId::new(), "/w/b")
        },
    ];
    let text = serialize_watchlist(&watches).expect("serialize");
    assert!(text.starts_with("# This file is maintained by DirScope."));
    let parsed = parse_watchlist(&text).expect("parse");
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].path, PathBuf::from("/w/a"));
    assert_eq!(parsed[1].overrides.exclude, vec!["*.tmp".to_owned()]);
    assert_eq!(parsed[1].overrides.include_hidden, Some(true));
}

#[test]
fn watchlist_empty_has_header_and_no_entries() {
    let text = serialize_watchlist(&[]).expect("serialize");
    assert!(text.starts_with("# This file is maintained by DirScope."));
    assert!(parse_watchlist(&text).expect("parse").is_empty());
}

#[test]
fn watchlist_rejects_invalid_id() {
    let text =
        "[[watch]]\nid = \"abc\"\npath = \"/w\"\nadded_at = \"1970-01-01T00:00:00.000000000Z\"\n";
    assert!(matches!(
        parse_watchlist(text),
        Err(ConfigError::WatchlistInvalid { index: 1, .. })
    ));
}

#[test]
fn watchlist_rejects_relative_path() {
    let text = format!(
        "[[watch]]\nid = \"{}\"\npath = \"relative\"\nadded_at = \"1970-01-01T00:00:00.000000000Z\"\n",
        "a".repeat(32)
    );
    assert!(matches!(
        parse_watchlist(&text),
        Err(ConfigError::WatchlistInvalid { index: 1, .. })
    ));
}

#[test]
fn watchlist_rejects_duplicate_id() {
    let id = "b".repeat(32);
    let text = format!(
        "[[watch]]\nid = \"{id}\"\npath = \"/w/a\"\nadded_at = \"1970-01-01T00:00:00.000000000Z\"\n[[watch]]\nid = \"{id}\"\npath = \"/w/b\"\nadded_at = \"1970-01-01T00:00:00.000000000Z\"\n"
    );
    assert!(matches!(
        parse_watchlist(&text),
        Err(ConfigError::WatchlistInvalid { index: 2, .. })
    ));
}

#[test]
fn watchlist_load_missing_file_is_empty() {
    let dir = tempfile::tempdir().expect("temp dir");
    let missing = dir.path().join("watchlist.toml");
    assert!(load_watchlist(&missing).expect("load").is_empty());
}

#[test]
fn watchlist_atomic_write_survives_roundtrip() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("watchlist.toml");
    let watches = vec![watch(WatchId::new(), "/w")];
    write_watchlist(&path, &watches).expect("write");
    let loaded = load_watchlist(&path).expect("load");
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].path, PathBuf::from("/w"));
    assert!(!path.with_extension("toml.tmp-999999").exists());
}

#[test]
fn normalize_expands_dot_and_parent() {
    let result = normalize("/w/a/./b/../c");
    assert_eq!(result, PathBuf::from("/w/a/c"));
}

#[test]
fn normalize_relative_path_uses_cwd() {
    let result = normalize("relative/path");
    assert!(result.is_absolute());
    assert!(result.ends_with("relative/path"));
}

#[test]
fn check_path_reports_existence_and_type() {
    let fs = MemFs::builder().dir("/w").file("/w/f", 1).build();
    let result = check_path(&fs, "/w", &[]);
    assert!(result.exists && result.is_dir && result.readable);
    let missing = check_path(&fs, "/missing", &[]);
    assert!(!missing.exists);
}

#[test]
fn check_path_detects_duplicate_and_overlap() {
    let fs = MemFs::builder().dir("/w").dir("/w/a").build();
    let existing = vec![(WatchId::new(), PathBuf::from("/w"))];
    let duplicate = check_path(&fs, "/w", &existing);
    assert!(duplicate.duplicate_of.is_some());
    let nested = check_path(&fs, "/w/a", &existing);
    assert_eq!(nested.covered_by.len(), 1);
}

#[test]
fn check_path_detects_symlink() {
    let fs = MemFs::builder().dir("/w").symlink("/w/link", "/w").build();
    let result = check_path(&fs, "/w/link", &[]);
    assert!(result.is_symlink);
}

#[test]
fn oq03_paths_are_not_folded() {
    // 大小写与 Unicode 归一化都不折叠，路径身份按原样比较。
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/W")
        .dir("/é")
        .dir("/e\u{301}")
        .build();
    let existing = vec![(WatchId::new(), PathBuf::from("/w"))];
    let upper = check_path(&fs, "/W", &existing);
    assert!(upper.duplicate_of.is_none(), "case is not folded");
    let nfc = check_path(&fs, "/é", &[]);
    let nfd = check_path(&fs, "/e\u{301}", &[]);
    assert_eq!(nfc.normalized.to_string_lossy(), "/é");
    assert_eq!(nfd.normalized.to_string_lossy(), "/e\u{301}");
}
