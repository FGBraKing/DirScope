//! CLI 端到端测试：启动真实二进制，断言退出码、文本与 JSON 输出。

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
    assert_eq!(second.status.code(), Some(3));
}

#[test]
fn remove_keep_data_and_report() {
    let (_dir, config, data) = setup();
    let target = tempfile::tempdir().expect("target dir");
    let path = target.path().to_string_lossy();
    run(&["add", &path], &config, &data);
    let removed = run(&["remove", &path, "--keep-data", "--json"], &config, &data);
    assert_eq!(
        removed.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&removed.stderr)
    );
    let json: serde_json::Value = serde_json::from_str(&stdout(&removed)).expect("json");
    assert_eq!(json["data"]["data_deleted"], false);

    let report = run(&["report", "--depth", "2", "--json"], &config, &data);
    assert_eq!(report.status.code(), Some(0));
    let json: serde_json::Value = serde_json::from_str(&stdout(&report)).expect("json");
    assert_eq!(json["command"], "report");
    assert!(json["data"]["generated_at"].is_string());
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
    // 恢复后会新建一个可用的数据库文件，损坏文件改名保留。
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
