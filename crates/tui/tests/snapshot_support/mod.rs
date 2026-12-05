//! Serialization and comparison of golden snapshots, used by `tests/snapshots.rs`.
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use ratatui::Terminal;
use ratatui::backend::TestBackend;

/// Replaces random 32-bit hexadecimal watch ids with a stable placeholder.
fn normalize(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut replacements = Vec::new();
    let mut index = 0;
    while index + 32 <= bytes.len() {
        let is_id = bytes[index..index + 32]
            .iter()
            .all(|byte| byte.is_ascii_hexdigit())
            && (index == 0 || !bytes[index - 1].is_ascii_hexdigit())
            && (index + 32 == bytes.len() || !bytes[index + 32].is_ascii_hexdigit());
        if is_id {
            replacements.push((index, index + 32));
            index += 32;
        } else {
            index += 1;
        }
    }
    if replacements.is_empty() {
        return line.to_owned();
    }
    let mut out = String::with_capacity(line.len());
    let mut cursor = 0;
    for (start, end) in replacements {
        out.push_str(&line[cursor..start]);
        out.push_str("<watch-id>");
        cursor = end;
    }
    out.push_str(&line[cursor..]);
    out
}

/// Renders one frame as reviewable text: first outputs characters line by line, then lists cells with non-default styles.
pub fn render(term: &Terminal<TestBackend>) -> String {
    let buffer = term.backend().buffer();
    let mut lines = Vec::new();
    for y in 0..buffer.area.height {
        let mut line = String::new();
        for x in 0..buffer.area.width {
            line.push_str(buffer[(x, y)].symbol());
        }
        lines.push(normalize(line.trim_end()));
    }
    let mut out = lines.join("\n");
    out.push_str("\n-- styles --\n");
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            let cell = &buffer[(x, y)];
            if cell.fg != ratatui::style::Color::Reset
                || cell.bg != ratatui::style::Color::Reset
                || cell.modifier != ratatui::style::Modifier::empty()
            {
                out.push_str(&format!(
                    "{x},{y}: fg={:?} bg={:?} mod={:?}\n",
                    cell.fg, cell.bg, cell.modifier
                ));
            }
        }
    }
    out
}

fn snapshot_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("snapshots")
        .join(format!("{name}.snap"))
}

/// Compares against the golden file; when `UPDATE_SNAPSHOTS=1`, writes it first and then returns.
pub fn assert_snapshot(name: &str, term: &Terminal<TestBackend>) {
    let actual = render(term);
    let path = snapshot_path(name);
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::create_dir_all(path.parent().expect("snapshot dir")).expect("create snapshot dir");
        std::fs::write(&path, &actual).expect("write snapshot");
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "missing snapshot {} ({error}); run UPDATE_SNAPSHOTS=1 cargo test -p dirscope-tui",
            path.display()
        )
    });
    assert_eq!(actual, expected, "snapshot mismatch for {name}");
}
