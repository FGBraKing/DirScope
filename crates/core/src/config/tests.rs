//! Configuration layer tests.

// Panicking on fixture failures pinpoints the exact test case, so unwrap/expect is allowed here.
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
fn concurrent_watchlist_writes_leave_no_temporary_files() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("watchlist.toml");
    let watches: Vec<_> = (0..20)
        .map(|index| watch(WatchId::new(), &format!("/w{index:02}")))
        .collect();

    let threads: Vec<_> = (0..8)
        .map(|_| {
            let path = path.clone();
            let watches = watches.clone();
            std::thread::spawn(move || write_watchlist(&path, &watches).expect("write"))
        })
        .collect();
    for thread in threads {
        thread.join().expect("writer thread");
    }
    let final_watches = load_watchlist(&path).expect("final load");
    assert_eq!(final_watches.len(), watches.len());
    let leftovers: Vec<_> = std::fs::read_dir(dir.path())
        .expect("read dir")
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .contains("watchlist.tmp-")
        })
        .collect();
    assert!(
        leftovers.is_empty(),
        "concurrent writers must not collide on temporary files"
    );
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
    // Neither case nor Unicode normalization is folded; path identity is compared as-is.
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

use super::app_config::{AppConfig, load_config};
use super::digest::config_digest;
use super::format::{Units, format_duration, format_relative_time, format_size};
use super::paths::{ensure_data_dir, resolve_paths};
use crate::scan::policy::ScanPolicy;
use std::time::Duration;

#[test]
fn app_config_defaults_match_spec() {
    let config = AppConfig::default();
    assert_eq!(config.scan.jobs, 0);
    assert!(config.scan.include_hidden);
    assert!(!config.scan.follow_symlinks);
    assert!(config.scan.same_filesystem);
    assert!(config.scan.dedupe_hardlinks);
    assert_eq!(config.refresh.schedule, "5m");
    assert_eq!(
        config.refresh_interval(),
        Some(std::time::Duration::from_secs(300))
    );
    assert!(config.history.enabled);
    assert_eq!(config.history.retain, 5);
    assert_eq!(config.display.size_basis, "allocated");
    assert_eq!(config.display.units, "binary");
    assert_eq!(config.display.precision, 1);
    assert_eq!(config.display.stale_after, "24h");
    assert_eq!(config.display.color, "auto");
    assert_eq!(config.top_files.count, 10);
}

#[test]
fn app_config_loads_full_config() {
    let text = r#"
[scan]
jobs = 4
include_hidden = false
[exclude]
patterns = ["*.tmp"]
[display]
precision = 2
size_basis = "logical"
[top_files]
count = 3
"#;
    let (config, warnings) = load_config(text, std::path::Path::new("config.toml")).expect("load");
    assert_eq!(config.scan.jobs, 4);
    assert!(!config.scan.include_hidden);
    assert_eq!(config.exclude.patterns, vec!["*.tmp"]);
    assert_eq!(config.display.precision, 2);
    assert_eq!(config.display.size_basis, "logical");
    assert_eq!(config.top_files.count, 3);
    // jobs is an effective configuration key and no longer produces a warning.
    assert!(warnings.is_empty(), "got {warnings:?}");
}

#[test]
fn app_config_rejects_too_many_jobs() {
    let text = "[scan]\njobs = 65\n";
    let err = load_config(text, std::path::Path::new("config.toml")).expect_err("invalid");
    assert!(matches!(err, ConfigError::InvalidValue { .. }));
}

#[test]
fn jobs_resolution_prefers_cli_then_config_then_default() {
    use crate::scan::policy::{DEFAULT_JOBS, default_jobs, resolve_jobs};
    let default = default_jobs();
    assert_eq!(default, std::cmp::min(DEFAULT_JOBS, default));
    assert_eq!(resolve_jobs(0, 0), default);
    assert_eq!(resolve_jobs(0, 2), 2);
    assert_eq!(resolve_jobs(8, 2), 8);
    // An explicit 1 still means serial execution and is not overridden by the default.
    assert_eq!(resolve_jobs(1, 4), 1);
    assert_eq!(resolve_jobs(0, 1), 1);
}

#[test]
fn resolve_jobs_clamps_to_the_documented_maximum() {
    use crate::scan::policy::{MAX_JOBS, resolve_jobs};
    assert_eq!(resolve_jobs(usize::MAX, 0), MAX_JOBS);
    assert_eq!(resolve_jobs(0, usize::MAX), MAX_JOBS);
    assert_eq!(resolve_jobs(MAX_JOBS + 1, 2), MAX_JOBS);
}

#[test]
fn config_digest_distinguishes_commas_inside_patterns() {
    use super::digest::config_digest;
    use crate::scan::policy::{ScanPolicy, build_exclude};

    let policy = |patterns: &[&str]| {
        let owned: Vec<String> = patterns.iter().map(|p| (*p).to_owned()).collect();
        ScanPolicy {
            exclude: build_exclude(&owned, true).expect("valid patterns"),
            exclude_patterns: owned,
            ..ScanPolicy::default()
        }
    };
    let single = policy(&["a,b"]);
    let pair = policy(&["a", "b"]);
    assert_ne!(
        config_digest(&single),
        config_digest(&pair),
        "a comma inside one glob must not collide with two separate globs"
    );
}

#[test]
fn scan_policy_carries_follow_symlinks() {
    assert!(!ScanPolicy::default().follow_symlinks);
    let following = ScanPolicy {
        follow_symlinks: true,
        ..ScanPolicy::default()
    };
    assert!(following.follow_symlinks);
}

#[test]
fn app_config_empty_uses_defaults() {
    let (config, _) = load_config("", std::path::Path::new("config.toml")).expect("load");
    assert_eq!(config.scan.jobs, 0);
    assert_eq!(config.display.units, "binary");
}

#[test]
fn app_config_accepts_follow_symlinks_both_ways() {
    for value in [false, true] {
        let text = format!("[scan]\nfollow_symlinks = {value}\n");
        let (config, warnings) =
            load_config(&text, std::path::Path::new("config.toml")).expect("valid");
        assert_eq!(config.scan.follow_symlinks, value);
        assert!(warnings.is_empty(), "{text}: {warnings:?}");
    }
}

#[test]
fn app_config_jobs_one_does_not_warn() {
    let text = "[scan]\njobs = 1\n";
    let (config, warnings) = load_config(text, std::path::Path::new("config.toml")).expect("load");
    assert_eq!(config.scan.jobs, 1);
    assert!(
        warnings.is_empty(),
        "jobs=1 is a valid serial value, got {warnings:?}"
    );
}

#[test]
fn app_config_warns_on_non_mvp_values() {
    let text = "[refresh]\non_startup = true\n[history]\nenabled = false\n";
    let (_, warnings) = load_config(text, std::path::Path::new("config.toml")).expect("load");
    assert!(warnings.iter().any(|w| w.key == "refresh.on_startup"));
    assert!(warnings.iter().any(|w| w.key == "history.enabled"));
}

#[test]
fn app_config_accepts_valid_history_retain() {
    for retain in [2, 5, 20] {
        let text = format!("[history]\nretain = {retain}\n");
        let (config, warnings) =
            load_config(&text, std::path::Path::new("config.toml")).expect("valid retain");
        assert_eq!(config.history.retain, retain);
        assert!(warnings.is_empty(), "retain={retain}: {warnings:?}");
    }
}

#[test]
fn app_config_rejects_history_retain_outside_range() {
    for retain in [1, 21] {
        let text = format!("[history]\nretain = {retain}\n");
        let err = load_config(&text, std::path::Path::new("config.toml")).expect_err("invalid");
        assert!(
            matches!(err, ConfigError::InvalidValue { ref key, .. } if key == "history.retain")
        );
    }
}

#[test]
fn app_config_warns_and_ignores_disabled_history() {
    let (config, warnings) = load_config(
        "[history]\nenabled = false\n",
        std::path::Path::new("config.toml"),
    )
    .expect("load");
    // "Ignored" means no code path disables retention; the parsed value is kept but only a warning is emitted.
    assert!(!config.history.enabled);
    assert_eq!(config.history.retain, 5);
    let warning = warnings
        .iter()
        .find(|w| w.key == "history.enabled")
        .expect("warning");
    assert!(warning.message.contains("ignored"));
}

#[test]
fn app_config_accepts_refresh_duration_and_rejects_invalid() {
    let (config, warnings) = load_config(
        "[refresh]\nschedule = \"1h30m\"\n",
        std::path::Path::new("config.toml"),
    )
    .expect("valid schedule");
    assert_eq!(
        config.refresh_interval(),
        Some(std::time::Duration::from_secs(5400))
    );
    assert!(warnings.is_empty());

    let err = load_config(
        "[refresh]\nschedule = \"daily\"\n",
        std::path::Path::new("config.toml"),
    )
    .expect_err("invalid schedule");
    assert!(matches!(err, ConfigError::InvalidValue { key, .. } if key == "refresh.schedule"));
}

#[test]
fn app_config_accepts_zero_top_files_count() {
    let (config, warnings) = load_config(
        "[top_files]\ncount = 0\n",
        std::path::Path::new("config.toml"),
    )
    .expect("valid");
    assert_eq!(config.top_files.count, 0);
    assert!(warnings.is_empty());
}

#[test]
fn app_config_rejects_top_files_count_above_max() {
    let text = "[top_files]\ncount = 101\n";
    let err = load_config(text, std::path::Path::new("config.toml")).expect_err("invalid");
    assert!(
        matches!(err, ConfigError::InvalidValue { ref key, .. } if key == "top_files.count"),
        "{text}: {err}"
    );
}

#[test]
fn app_config_warns_on_unknown_top_files_key() {
    let text = "[top_files]\nlimit = 5\n";
    let (_, warnings) = load_config(text, std::path::Path::new("config.toml")).expect("load");
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].key, "top_files.limit");
}

#[test]
fn app_config_warns_on_unknown_key_with_full_path() {
    let text = "[display]\nfont_size = 12\n";
    let (_, warnings) = load_config(text, std::path::Path::new("config.toml")).expect("load");
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].key, "display.font_size");
    assert!(warnings[0].message.contains("display.font_size"));
}

#[test]
fn app_config_accepts_minute_and_compound_durations() {
    for (text, seconds) in [
        ("[display]\nstale_after = \"30m\"\n", 30 * 60),
        ("[display]\nstale_after = \"90m\"\n", 90 * 60),
        ("[display]\nstale_after = \"1h30m\"\n", 90 * 60),
        (
            "[display]\nstale_after = \"1d2h3m4s\"\n",
            24 * 3600 + 2 * 3600 + 3 * 60 + 4,
        ),
    ] {
        let (config, _) = load_config(text, std::path::Path::new("config.toml")).expect(text);
        assert_eq!(
            super::app_config::parse_duration(&config.display.stale_after).map(|d| d.as_secs()),
            Some(seconds),
            "{text}"
        );
    }
}

#[test]
fn app_config_reports_syntax_line_and_column() {
    let text = "[scan]\njobs = ?\n";
    let err = load_config(text, std::path::Path::new("/tmp/config.toml")).expect_err("syntax");
    match err {
        ConfigError::Syntax { line, column, .. } => {
            assert_eq!(line, 2, "error points at the bad token line");
            assert_eq!(column, 8, "error points at the bad token column");
        }
        other => panic!("unexpected error: {other}"),
    }
}

#[test]
fn app_config_warns_on_unknown_top_level_key_and_names_it() {
    let text = "bogus = 1\n[display]\nfont_size = 12\n";
    let (_, warnings) = load_config(text, std::path::Path::new("config.toml")).expect("load");
    assert!(
        warnings
            .iter()
            .any(|w| w.key == "bogus" && w.message.contains("bogus"))
    );
    assert!(
        warnings
            .iter()
            .any(|w| w.key == "display.font_size" && w.message.contains("font_size"))
    );
}

#[test]
fn app_config_rejects_bad_enum_values() {
    for text in [
        "[display]\nsize_basis = \"both\"\n",
        "[display]\nunits = \"si\"\n",
        "[display]\nprecision = 5\n",
        "[display]\ncolor = \"rainbow\"\n",
        "[display]\nstale_after = \"0h\"\n",
        "[exclude]\npatterns = [\"[\"]\n",
    ] {
        assert!(
            load_config(text, std::path::Path::new("config.toml")).is_err(),
            "{text}"
        );
    }
}

#[test]
fn app_config_reports_syntax_error_location() {
    let text = "[scan\njobs = 1\n";
    let err = load_config(text, std::path::Path::new("/tmp/config.toml")).expect_err("syntax");
    match err {
        ConfigError::Syntax {
            path,
            line,
            message,
            ..
        } => {
            assert_eq!(path, std::path::PathBuf::from("/tmp/config.toml"));
            assert!(line > 0);
            assert!(!message.is_empty());
        }
        other => panic!("unexpected error: {other}"),
    }
}

#[test]
fn config_digest_ignores_jobs_and_tracks_scan_behavior() {
    let a = ScanPolicy::default();
    let digest_a = config_digest(&a);
    assert_eq!(digest_a.len(), 16);
    assert_eq!(digest_a, config_digest(&a));

    // Concurrency does not affect results and must not make two comparable snapshots appear to have different configurations.
    let more_jobs = ScanPolicy {
        jobs: 4,
        ..ScanPolicy::default()
    };
    assert_eq!(digest_a, config_digest(&more_jobs));

    // Top-N retention does not change size totals and must not make snapshots incomparable.
    let more_top_files = ScanPolicy {
        top_files: 25,
        ..ScanPolicy::default()
    };
    assert_eq!(digest_a, config_digest(&more_top_files));

    // Configuration that affects results must change the digest.
    let hidden = ScanPolicy {
        include_hidden: !a.include_hidden,
        ..ScanPolicy::default()
    };
    assert_ne!(digest_a, config_digest(&hidden));

    // Following symlinks changes what is counted and must make snapshots incomparable.
    let following = ScanPolicy {
        follow_symlinks: true,
        ..ScanPolicy::default()
    };
    assert_ne!(digest_a, config_digest(&following));
}

#[test]
fn format_size_uses_binary_and_decimal_units() {
    assert_eq!(format_size(512, Units::Binary, 1), "512 B");
    assert_eq!(format_size(2048, Units::Binary, 1), "2.0 KiB");
    assert_eq!(format_size(1_000_000, Units::Decimal, 1), "1.0 MB");
}

#[test]
fn format_relative_time_and_duration() {
    let now = Timestamp::from_nanoseconds(1_800_000_000_000_000_000).unwrap();
    let then = Timestamp::from_nanoseconds(now.as_nanoseconds() - 3_600_000_000_000).unwrap();
    assert_eq!(format_relative_time(then, now), "1 hours ago");
    assert_eq!(format_duration(Duration::from_secs(90)), "1m 30s");
}

#[test]
fn resolve_paths_respects_overrides() {
    let dir = tempfile::tempdir().expect("temp dir");
    let config = dir.path().join("cfg").join("config.toml");
    let data = dir.path().join("data");
    let paths = resolve_paths(Some(&config), Some(&data), None).expect("resolve");
    assert_eq!(paths.config_file, config);
    assert_eq!(
        paths.watchlist_file,
        dir.path().join("cfg").join("watchlist.toml")
    );
    assert_eq!(paths.data_dir, data);
    ensure_data_dir(&paths.data_dir).expect("create dirs");
    assert!(paths.data_dir.join("locks").exists());
    assert!(paths.data_dir.join("logs").exists());
}
