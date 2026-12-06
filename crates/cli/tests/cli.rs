//! CLI end-to-end tests: launches the real binary and asserts exit codes, text, and JSON output.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_dirscope")
}

fn run(args: &[&str], config: &Path, data: &Path) -> Output {
    Command::new(bin())
        .args(args)
        .arg("--config")
        .arg(config)
        .arg("--data-dir")
        .arg(data)
        .output()
        .expect("run binary")
}

/// Without `--data-dir`, used to verify the data directory from the configuration.
fn run_with_config_only(args: &[&str], config: &Path) -> Output {
    Command::new(bin())
        .args(args)
        .arg("--config")
        .arg(config)
        .output()
        .expect("run binary")
}

fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().expect("temp dir");
    let config = dir.path().join("config.toml");
    std::fs::write(&config, "").expect("write config");
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).expect("create data dir");
    (dir, config, data)
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn no_subcommand_without_tty_exits_two() {
    let output = Command::new(bin()).output().expect("run binary");
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("not a terminal"));
}

#[test]
fn check_reports_ok_in_text_and_json() {
    let (_dir, config, data) = setup();
    let text = run(&["check"], &config, &data);
    assert_eq!(
        text.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&text.stderr)
    );
    assert!(stdout(&text).contains("cache ok"), "{}", stdout(&text));

    let json_output = run(&["check", "--json"], &config, &data);
    assert_eq!(json_output.status.code(), Some(0));
    let value: serde_json::Value = serde_json::from_str(&stdout(&json_output)).expect("json");
    assert_eq!(value["schema_version"], 1);
    assert_eq!(value["command"], "check");
    assert_eq!(value["ok"], true);
    assert_eq!(value["data"]["ok"], true);
}

#[test]
fn add_and_list_json() {
    let (_dir, config, data) = setup();
    let target = tempfile::tempdir().expect("target dir");
    let path = target.path().to_string_lossy();

    let added = run(&["add", &path, "--json"], &config, &data);
    assert_eq!(
        added.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&added.stderr)
    );
    let json: serde_json::Value = serde_json::from_str(&stdout(&added)).expect("json");
    assert_eq!(json["schema_version"], 1);
    assert_eq!(json["command"], "add");
    assert_eq!(json["ok"], true);
    assert_eq!(json["data"]["added"].as_array().map(|a| a.len()), Some(1));

    let listed = run(&["list", "--json"], &config, &data);
    assert_eq!(listed.status.code(), Some(0));
    let json: serde_json::Value = serde_json::from_str(&stdout(&listed)).expect("json");
    assert_eq!(json["command"], "list");
    assert_eq!(json["data"]["watches"].as_array().map(|w| w.len()), Some(1));
    let watch = &json["data"]["watches"][0];
    assert!(watch["allocated_size"].is_u64());
    assert!(watch["allocated_size_human"].is_string());
}

#[test]
fn duplicate_add_exits_partial() {
    let (_dir, config, data) = setup();
    let target = tempfile::tempdir().expect("target dir");
    let path = target.path().to_string_lossy();
    let first = run(&["add", &path], &config, &data);
    assert_eq!(first.status.code(), Some(0));
    let second = run(&["add", &path], &config, &data);
    // When all paths fail, the spec requires a usage error; only partial success yields 3.
    assert_eq!(second.status.code(), Some(2));
}

#[test]
fn partial_add_json_reports_failure_with_details() {
    let (_dir, config, data) = setup();
    let target = tempfile::tempdir().expect("target dir");
    let path = target.path().to_string_lossy();
    run(&["add", &path], &config, &data);

    let output = run(&["add", &path, "--json"], &config, &data);
    assert_eq!(output.status.code(), Some(2));
    let json: serde_json::Value = serde_json::from_str(&stdout(&output)).expect("json");
    assert_eq!(json["ok"], false, "ok must follow the exit code");
    assert_eq!(json["error"]["exit_code"], 2);
    assert_eq!(
        json["data"]["failed"].as_array().map(|a| a.len()),
        Some(1),
        "partial results must still be available"
    );
}

#[test]
fn startup_failure_json_has_failure_envelope() {
    let dir = tempfile::tempdir().expect("temp dir");
    let invalid_config = dir.path().join("invalid.toml");
    std::fs::write(&invalid_config, "this is not valid toml =").expect("write config");
    let data = dir.path().join("data");
    let output = Command::new(bin())
        .args(["list", "--json", "--config"])
        .arg(&invalid_config)
        .arg("--data-dir")
        .arg(&data)
        .output()
        .expect("run binary");
    assert_eq!(output.status.code(), Some(2));
    let json: serde_json::Value = serde_json::from_str(&stdout(&output)).expect("json");
    assert_eq!(json["ok"], false);
    assert_eq!(json["command"], "list");
    assert_eq!(json["error"]["exit_code"], 2);
}

#[test]
fn remove_keep_data_and_report() {
    let (_dir, config, data) = setup();
    let target = tempfile::tempdir().expect("target dir");
    let nested = target.path().join("a").join("b");
    std::fs::create_dir_all(&nested).expect("nested dir");
    std::fs::write(nested.join("f.txt"), b"hello").expect("file");
    let path = target.path().to_string_lossy();
    run(&["add", &path], &config, &data);
    run(&["scan", &path], &config, &data);

    // Report assertions must run before remove, while the watchlist still has watched directories.
    let shallow = run(&["report", "--depth", "1", "--json"], &config, &data);
    assert_eq!(shallow.status.code(), Some(0));
    let shallow: serde_json::Value = serde_json::from_str(&stdout(&shallow)).expect("json");
    let shallow_depths: Vec<u32> = shallow["data"]["watches"][0]["children"]
        .as_array()
        .expect("children")
        .iter()
        .map(|child| child["depth"].as_u64().expect("depth") as u32)
        .collect();
    assert!(
        shallow_depths.contains(&1),
        "depth 1 must include level 1: {shallow_depths:?}"
    );
    assert!(
        shallow_depths.iter().all(|depth| *depth <= 1),
        "depth 1 must not include deeper levels: {shallow_depths:?}"
    );

    let deep = run(&["report", "--depth", "2", "--json"], &config, &data);
    assert_eq!(deep.status.code(), Some(0));
    let deep: serde_json::Value = serde_json::from_str(&stdout(&deep)).expect("json");
    assert_eq!(deep["command"], "report");
    assert!(deep["data"]["generated_at"].is_string());
    let deep_depths: Vec<u32> = deep["data"]["watches"][0]["children"]
        .as_array()
        .expect("children")
        .iter()
        .map(|child| child["depth"].as_u64().expect("depth") as u32)
        .collect();
    assert!(
        deep_depths.contains(&2),
        "depth 2 must include level 2: {deep_depths:?}"
    );

    let removed = run(&["remove", &path, "--keep-data", "--json"], &config, &data);
    assert_eq!(
        removed.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&removed.stderr)
    );
    let json: serde_json::Value = serde_json::from_str(&stdout(&removed)).expect("json");
    assert_eq!(json["data"]["data_deleted"], false);
}

#[test]
fn report_top_json_and_text() {
    let (_dir, config, data) = setup();
    let target = tempfile::tempdir().expect("target dir");
    let big: Vec<u8> = (0..8192).map(|index| (index % 251) as u8).collect();
    std::fs::write(target.path().join("big.bin"), big).expect("big file");
    std::fs::write(target.path().join("small.bin"), b"small").expect("small file");
    let path = target.path().to_string_lossy();
    run(&["add", &path], &config, &data);
    run(&["scan", &path], &config, &data);

    let output = run(&["report", "--top", "2", "--json"], &config, &data);
    assert_eq!(output.status.code(), Some(0));
    let json: serde_json::Value = serde_json::from_str(&stdout(&output)).expect("json");
    let children = json["data"]["watches"][0]["children"]
        .as_array()
        .expect("children");
    let root = children
        .iter()
        .find(|child| child["path"] == "")
        .expect("root directory");
    let files = root["top_files"].as_array().expect("top_files");
    assert_eq!(files.len(), 2);
    let names: Vec<_> = files
        .iter()
        .map(|file| file["name"].as_str().expect("name"))
        .collect();
    assert!(names.contains(&"big.bin"), "{names:?}");
    assert!(names.contains(&"small.bin"), "{names:?}");
    assert!(files.iter().all(|file| file["allocated_size"].is_u64()));
    assert!(files.iter().all(|file| file["logical_size"].is_u64()));

    let text_output = run(&["report", "--top", "2"], &config, &data);
    assert_eq!(text_output.status.code(), Some(0));
    let text = stdout(&text_output);
    assert!(text.contains("big.bin"), "{text}");
    assert!(text.contains("small.bin"), "{text}");
    assert!(text.contains("allocated:"), "{text}");
    assert!(text.contains("logical:"), "{text}");
}

#[test]
fn scan_requires_path_or_all() {
    let (_dir, config, data) = setup();
    let output = run(&["scan"], &config, &data);
    assert_eq!(output.status.code(), Some(2));
    let output = run(&["scan", "/tmp", "--all"], &config, &data);
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn scan_all_commits_and_status() {
    let (_dir, config, data) = setup();
    let target = tempfile::tempdir().expect("target dir");
    std::fs::write(target.path().join("a.txt"), b"hello").expect("write");
    let path = target.path().to_string_lossy();
    run(&["add", &path], &config, &data);
    let scanned = run(&["scan", "--all", "--json"], &config, &data);
    assert_eq!(
        scanned.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&scanned.stderr)
    );
    let json: serde_json::Value = serde_json::from_str(&stdout(&scanned)).expect("json");
    assert_eq!(json["data"]["results"].as_array().map(|r| r.len()), Some(1));

    let status = run(&["status"], &config, &data);
    assert_eq!(status.status.code(), Some(0));
    assert!(stdout(&status).contains("PATH"));
}

#[test]
fn text_output_has_no_table_borders() {
    let (_dir, config, data) = setup();
    let output = run(&["list"], &config, &data);
    assert_eq!(output.status.code(), Some(0));
    let text = stdout(&output);
    assert!(!text.contains('|'));
    assert!(text.contains("PATH"));
}

#[test]
fn invalid_config_exits_two() {
    let dir = tempfile::tempdir().expect("temp dir");
    let config = dir.path().join("config.toml");
    std::fs::write(&config, "[scan\n").expect("write bad config");
    let data = dir.path().join("data");
    let output = run(&["list"], &config, &data);
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn status_contract_and_sort_validation() {
    let (dir, config, data) = setup();
    let alpha = dir.path().join("alpha");
    let beta = dir.path().join("beta");
    std::fs::create_dir(&alpha).expect("alpha");
    std::fs::create_dir(&beta).expect("beta");
    run(
        &["add", alpha.to_str().unwrap(), beta.to_str().unwrap()],
        &config,
        &data,
    );
    assert_eq!(
        run(&["scan", "--all"], &config, &data).status.code(),
        Some(0)
    );

    let status = run(&["status", "--json"], &config, &data);
    assert_eq!(status.status.code(), Some(0));
    let json: serde_json::Value = serde_json::from_slice(&status.stdout).expect("status json");
    assert_eq!(json["command"], "status");
    assert!(json["data"]["aggregate"].is_object());
    assert!(json["data"]["watches"][0]["delta"].is_object());
    assert!(json["data"]["watches"][0]["overlap"].is_array());

    let invalid = run(&["list", "--sort", "bogus"], &config, &data);
    assert_eq!(invalid.status.code(), Some(2));

    let ascending = run(
        &["list", "--sort", "name", "--ascending", "--json"],
        &config,
        &data,
    );
    assert_eq!(ascending.status.code(), Some(0));
    let json: serde_json::Value = serde_json::from_slice(&ascending.stdout).expect("list json");
    assert_eq!(
        json["data"]["watches"][0]["path"].as_str(),
        Some(alpha.to_string_lossy().as_ref())
    );
}

#[test]
fn scan_accepts_unnormalized_path() {
    let (dir, config, data) = setup();
    let target = dir.path().join("tree");
    std::fs::create_dir(&target).expect("tree");
    assert_eq!(
        run(&["add", target.to_str().unwrap()], &config, &data)
            .status
            .code(),
        Some(0)
    );

    let unnormalized = target.join("..").join("tree");
    let output = run(&["scan", unnormalized.to_str().unwrap()], &config, &data);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn scan_rejects_jobs_above_documented_maximum() {
    let (dir, config, data) = setup();
    let target = dir.path().join("tree");
    std::fs::create_dir(&target).expect("tree");
    run(&["add", target.to_str().unwrap()], &config, &data);

    let output = run(
        &["scan", "--jobs", "1000000000", target.to_str().unwrap()],
        &config,
        &data,
    );
    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("jobs"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn report_prints_watch_path_and_unscanned_marker() {
    let (dir, config, data) = setup();
    let target = dir.path().join("tree");
    std::fs::create_dir(&target).expect("tree");
    run(&["add", target.to_str().unwrap()], &config, &data);

    let output = run(&["report"], &config, &data);
    assert_eq!(output.status.code(), Some(0));
    let text = stdout(&output);
    assert!(
        text.contains(&target.to_string_lossy().into_owned()),
        "{text}"
    );
    assert!(text.contains("not scanned"), "{text}");
}

#[test]
#[cfg(unix)]
fn scan_failure_reports_reason_and_real_state() {
    use std::os::unix::fs::PermissionsExt;

    let (dir, config, data) = setup();
    let target = dir.path().join("locked");
    std::fs::create_dir(&target).expect("target dir");
    let added = run(&["add", target.to_str().expect("utf8")], &config, &data);
    assert_eq!(added.status.code(), Some(0));

    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o000)).expect("lock");
    let output = run(&["scan", "--all", "--json"], &config, &data);
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755)).expect("unlock");

    assert_eq!(output.status.code(), Some(3));
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    let result = &json["data"]["results"][0];
    assert_eq!(result["state"], "failed");
    let reason = result["reason"].as_str().expect("failure reason");
    assert!(!reason.is_empty());
}

#[test]
fn recover_cache_does_not_touch_newer_schema() {
    let (_dir, config, data) = setup();
    let db = data.join("dirscope.db");
    let created = run(&["list", "--json"], &config, &data);
    assert_eq!(created.status.code(), Some(0));

    // Bytes 60..64 of the SQLite header are user_version; change them to a future version.
    let mut bytes = std::fs::read(&db).expect("db");
    bytes[60..64].copy_from_slice(&999_u32.to_be_bytes());
    std::fs::write(&db, &bytes).expect("patch user_version");

    let output = run(&["list", "--recover-cache"], &config, &data);
    assert_ne!(output.status.code(), Some(0), "--recover-cache must refuse");
    assert_eq!(std::fs::read(&db).expect("unchanged db"), bytes);
    let renamed: Vec<_> = std::fs::read_dir(&data)
        .expect("read dir")
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .contains("dirscope.db.corrupt-")
        })
        .collect();
    assert!(renamed.is_empty(), "a newer schema must not be renamed");
}

#[test]
fn storage_data_dir_from_config_is_used() {
    let dir = tempfile::tempdir().expect("temp dir");
    let config = dir.path().join("config.toml");
    let data = dir.path().join("data-from-config");
    std::fs::write(
        &config,
        format!("[storage]\ndata_dir = {:?}\n", data.to_string_lossy()),
    )
    .expect("write config");

    let output = run_with_config_only(&["list"], &config);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(data.join("dirscope.db").exists());
    assert!(data.join("locks").is_dir());
    assert!(data.join("logs").is_dir());
    assert!(!dir.path().join("dirscope.db").exists());
}

/// With only `--data-dir` passed, the watchlist and configuration must also live in the data directory,
/// and must not read or write the user's platform-default configuration directory (NFR-D-02).
#[test]
fn data_dir_alone_keeps_watchlist_out_of_default_config_dir() {
    let home = tempfile::tempdir().expect("fake home");
    let dir = tempfile::tempdir().expect("temp dir");
    let data = dir.path().join("data");
    let watch = dir.path().join("watch");
    std::fs::create_dir_all(&watch).expect("create watch dir");
    let run = |args: &[&str]| {
        Command::new(bin())
            .args(args)
            .arg("--data-dir")
            .arg(&data)
            // Keep XDG variables pointing elsewhere to prove they are ignored (ADR-0026).
            .env("HOME", home.path())
            .env("XDG_CONFIG_HOME", home.path().join("xdg-config"))
            .env("XDG_DATA_HOME", home.path().join("xdg-data"))
            .output()
            .expect("run binary")
    };

    let added = run(&["add", watch.to_str().expect("utf-8 path")]);
    assert_eq!(
        added.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&added.stderr)
    );

    let watchlist = std::fs::read_to_string(data.join("watchlist.toml"))
        .expect("watchlist lives in the data dir");
    assert!(watchlist.contains("watch"), "{watchlist}");
    for default_location in [
        home.path().join(".dirscope"),
        home.path().join("Library/Application Support/dirscope"),
        home.path().join(".config/dirscope"),
        home.path().join("xdg-config/dirscope"),
        home.path().join("xdg-data/dirscope"),
    ] {
        assert!(
            !default_location.exists(),
            "data-dir alone must not touch {}",
            default_location.display()
        );
    }

    let listed = run(&["list"]);
    assert_eq!(listed.status.code(), Some(0));
    let output = stdout(&listed);
    assert!(output.contains("/watch"), "{output}");
}

/// Without any path override, every platform puts configuration and data in `$HOME/.dirscope` (ADR-0026).
#[test]
fn default_paths_live_in_home_dirscope() {
    let home = tempfile::tempdir().expect("fake home");
    let watch = tempfile::tempdir().expect("watch dir");
    let output = Command::new(bin())
        .args(["add", watch.path().to_str().expect("utf-8 path")])
        .env("HOME", home.path())
        .env("XDG_CONFIG_HOME", home.path().join("xdg-config"))
        .env("XDG_DATA_HOME", home.path().join("xdg-data"))
        .output()
        .expect("run binary");
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let default_dir = home.path().join(".dirscope");
    assert!(default_dir.join("watchlist.toml").exists());
    assert!(default_dir.join("dirscope.db").exists());
    assert!(default_dir.join("locks").is_dir());
    assert!(default_dir.join("logs").is_dir());
    assert!(!home.path().join("xdg-config/dirscope").exists());
    assert!(!home.path().join("xdg-data/dirscope").exists());
}

#[test]
fn text_output_uses_display_units_and_precision() {
    let dir = tempfile::tempdir().expect("temp dir");
    let config = dir.path().join("config.toml");
    let data = dir.path().join("data");
    std::fs::write(&config, "[display]\nunits = \"decimal\"\nprecision = 0\n")
        .expect("write config");
    let target = tempfile::tempdir().expect("target dir");
    std::fs::create_dir(target.path().join("child")).expect("child dir");
    std::fs::write(target.path().join("child").join("f.txt"), b"hello").expect("file");
    let path = target.path().to_string_lossy();

    assert_eq!(run(&["add", &path], &config, &data).status.code(), Some(0));
    assert_eq!(
        run(&["scan", "--all"], &config, &data).status.code(),
        Some(0)
    );

    let listed = run(&["list", "--json"], &config, &data);
    let json: serde_json::Value = serde_json::from_str(&stdout(&listed)).expect("json");
    let bytes = json["data"]["watches"][0]["allocated_size"]
        .as_u64()
        .expect("allocated size");
    let expected =
        dirscope_core::service::format_size(bytes, dirscope_core::service::Units::Decimal, 0);
    let binary =
        dirscope_core::service::format_size(bytes, dirscope_core::service::Units::Binary, 1);
    let text = stdout(&run(&["list"], &config, &data));
    assert!(text.contains(&expected), "{text}");
    assert!(!text.contains(&binary), "{text}");

    let report_json = run(&["report", "--depth", "2", "--json"], &config, &data);
    let json: serde_json::Value = serde_json::from_str(&stdout(&report_json)).expect("json");
    let child_bytes = json["data"]["watches"][0]["children"][0]["allocated_size"]
        .as_u64()
        .expect("child size");
    let child_expected =
        dirscope_core::service::format_size(child_bytes, dirscope_core::service::Units::Decimal, 0);
    let report = stdout(&run(&["report", "--depth", "2"], &config, &data));
    assert!(report.contains(&child_expected), "{report}");
    assert!(!report.contains("KiB"), "{report}");
}

#[test]
fn check_reports_corrupt_database_and_recovers() {
    let (_dir, config, data) = setup();
    let db = data.join("dirscope.db");
    std::fs::write(&db, b"not a database").expect("write corrupt db");

    let failed = run(&["check"], &config, &data);
    assert_eq!(failed.status.code(), Some(1));

    let recovered = run(&["check", "--recover-cache", "--json"], &config, &data);
    assert_eq!(
        recovered.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&recovered.stderr)
    );
    let value: serde_json::Value = serde_json::from_str(&stdout(&recovered)).expect("json");
    assert_eq!(value["data"]["ok"], true);
}

#[test]
fn recover_cache_renames_corrupt_database() {
    let (_dir, config, data) = setup();
    let db = data.join("dirscope.db");
    std::fs::write(&db, b"not a database").expect("write corrupt db");
    let output = run(&["list", "--recover-cache", "--json"], &config, &data);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    // After recovery, a usable database file is created and the corrupt file is kept under a new name.
    assert!(
        std::fs::read(&db)
            .expect("new db")
            .starts_with(b"SQLite format 3")
    );
    let recovered: Vec<_> = std::fs::read_dir(&data)
        .expect("read dir")
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .contains("dirscope.db.corrupt-")
        })
        .collect();
    assert_eq!(recovered.len(), 1);
}

#[test]
fn verbose_writes_debug_level_to_the_log_file() {
    let (_dir, config, data) = setup();
    let output = run(&["list", "--verbose"], &config, &data);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let log = std::fs::read_to_string(data.join("logs").join("dirscope.log")).expect("log file");
    assert!(log.contains("cli started"), "{log}");
    assert!(log.contains("DEBUG"), "verbose must enable DEBUG: {log}");
}

/// A tree with many names pointing at one inode must count the allocated blocks once,
/// and the total must agree with `du`.
#[test]
#[cfg(unix)]
fn scan_many_hardlinks_counts_once_and_matches_du() {
    use std::os::unix::fs::MetadataExt;

    let (_dir, config, data) = setup();
    let target = tempfile::tempdir().expect("target dir");
    let original = target.path().join("data.bin");
    std::fs::write(&original, vec![0x5a; 64 * 1024]).expect("write original");
    for index in 0..64 {
        let link = target.path().join(format!("link-{index:03}.bin"));
        std::fs::hard_link(&original, link).expect("hard link");
    }

    let du = Command::new("/usr/bin/du")
        .arg("-sk")
        .arg(target.path())
        .output()
        .expect("run du");
    assert!(
        du.status.success(),
        "du failed: {}",
        String::from_utf8_lossy(&du.stderr)
    );
    let du_bytes: u64 = String::from_utf8_lossy(&du.stdout)
        .split_whitespace()
        .next()
        .expect("du value")
        .parse::<u64>()
        .expect("du number")
        * 1024;

    let path = target.path().to_string_lossy();
    assert_eq!(run(&["add", &path], &config, &data).status.code(), Some(0));
    let scanned = run(&["scan", &path, "--json"], &config, &data);
    assert_eq!(
        scanned.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&scanned.stderr)
    );

    let listed = run(&["list", "--json"], &config, &data);
    let json: serde_json::Value = serde_json::from_slice(&listed.stdout).expect("json");
    let allocated = json["data"]["watches"][0]["allocated_size"]
        .as_u64()
        .expect("allocated size");
    // ADR-0013: a directory's own blocks are charged to its parent. `du` includes the
    // watched root itself, but DirScope cannot charge it to an unscanned parent.
    let root_blocks = std::fs::metadata(target.path())
        .expect("stat target")
        .blocks()
        * 512;
    assert_eq!(
        allocated,
        du_bytes.saturating_sub(root_blocks),
        "hard links must be counted once and agree with du modulo the watch root inode"
    );
    assert!(
        allocated < 2 * 64 * 1024,
        "allocated {allocated} implies hard links were counted repeatedly"
    );
}

/// A watched volume that disappears must show as missing, drop out of the aggregate,
/// and be scannable again after it is reattached.
#[test]
#[cfg(target_os = "macos")]
fn detached_volume_watch_is_missing_excluded_and_recovers() {
    use std::path::PathBuf;

    struct DetachGuard(PathBuf);
    impl Drop for DetachGuard {
        fn drop(&mut self) {
            let _ = Command::new("/usr/bin/hdiutil")
                .arg("detach")
                .arg(&self.0)
                .arg("-force")
                .arg("-quiet")
                .status();
        }
    }

    let (_dir, config, data) = setup();
    let image = tempfile::tempdir().expect("image dir");
    let dmg = image.path().join("test.dmg");
    let mount = image.path().join("mnt");
    std::fs::create_dir(&mount).expect("mount point");

    let created = Command::new("/usr/bin/hdiutil")
        .args([
            "create",
            "-size",
            "10m",
            "-fs",
            "HFS+",
            "-volname",
            "DirScopeTest",
            "-quiet",
        ])
        .arg(&dmg)
        .status()
        .expect("hdiutil create");
    assert!(created.success());

    let attach = || {
        Command::new("/usr/bin/hdiutil")
            .arg("attach")
            .arg("-mountpoint")
            .arg(&mount)
            .arg(&dmg)
            .arg("-quiet")
            .status()
            .expect("hdiutil attach")
    };
    assert!(attach().success());
    let _guard = DetachGuard(mount.clone());
    std::fs::write(mount.join("f.txt"), b"hello").expect("write on volume");

    let path = mount.to_string_lossy();
    assert_eq!(run(&["add", &path], &config, &data).status.code(), Some(0));
    let scanned = run(&["scan", &path, "--json"], &config, &data);
    assert_eq!(
        scanned.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&scanned.stderr)
    );

    let before = run(&["list", "--json"], &config, &data);
    let before: serde_json::Value = serde_json::from_slice(&before.stdout).expect("json");
    assert_eq!(before["data"]["watches"][0]["missing"], false);
    let before_bytes = before["data"]["watches"][0]["allocated_size"]
        .as_u64()
        .expect("allocated");
    assert!(before_bytes > 0);

    let detached = Command::new("/usr/bin/hdiutil")
        .arg("detach")
        .arg(&mount)
        .arg("-quiet")
        .status()
        .expect("hdiutil detach");
    assert!(detached.success());
    // A real external volume disappearing also removes its mount point; an empty
    // directory left behind would still be a valid, readable directory.
    std::fs::remove_dir(&mount).expect("remove mount point");

    let after = run(&["list", "--json"], &config, &data);
    let after: serde_json::Value = serde_json::from_slice(&after.stdout).expect("json");
    assert_eq!(after["data"]["watches"][0]["missing"], true);
    assert_eq!(after["data"]["watches"][0]["state"], "missing");
    // The row keeps the last snapshot's totals; the aggregate is what excludes it.
    assert_eq!(after["data"]["watches"][0]["allocated_size"], before_bytes);
    let aggregate_bytes = after["data"]["aggregate"]["allocated_size"]
        .as_u64()
        .unwrap_or(0);
    assert_eq!(aggregate_bytes, 0, "missing watch must be excluded");

    std::fs::create_dir(&mount).expect("recreate mount point");
    assert!(attach().success());
    let rescanned = run(&["scan", &path, "--json"], &config, &data);
    assert_eq!(
        rescanned.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&rescanned.stderr)
    );
    let restored = run(&["list", "--json"], &config, &data);
    let restored: serde_json::Value = serde_json::from_slice(&restored.stdout).expect("json");
    assert_eq!(restored["data"]["watches"][0]["missing"], false);
    assert!(
        restored["data"]["watches"][0]["allocated_size"]
            .as_u64()
            .expect("allocated")
            > 0
    );
}

#[test]
fn default_level_omits_debug_from_the_log_file() {
    let (_dir, config, data) = setup();
    let output = run(&["list"], &config, &data);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let log = std::fs::read_to_string(data.join("logs").join("dirscope.log")).expect("log file");
    assert!(log.contains("INFO"), "{log}");
    assert!(
        !log.contains("DEBUG"),
        "default level must omit DEBUG: {log}"
    );
}
