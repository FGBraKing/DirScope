//! UI snapshot tests: render with TestBackend, compare against golden files, and assert key text.

mod snapshot_support;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use dirscope_core::domain::{
    DirTotals, DisplayStatus, ProgressSnapshot, ScanScope, ScanState, SnapshotMeta, Timestamp,
    Watch, WatchId, WatchOverrides, WatchStatus,
};
use dirscope_core::service::{
    AppService, ColorMode, ScanEvent, SizeBasis, SortKey, WatchDetails, format_absolute_time,
};
use dirscope_core::test_util::{MemFs, service_with_memfs};
use dirscope_tui::app::{App, Overlay as UiOverlay, Screen};
use dirscope_tui::event::UiEvent;
use dirscope_tui::strings;
use dirscope_tui::theme::Theme;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::style::Color;
use std::path::PathBuf;

fn terminal(width: u16, height: u16) -> Terminal<TestBackend> {
    Terminal::new(TestBackend::new(width, height)).expect("terminal")
}

fn service(dir: &std::path::Path) -> AppService {
    service_with_fs(dir, MemFs::builder().build(), "")
}

fn service_with_fs(dir: &std::path::Path, fs: MemFs, config: &str) -> AppService {
    service_with_memfs(dir, fs, config)
}

fn app(svc: AppService, size: (u16, u16)) -> App {
    let preferences = svc.display_preferences();
    App::new(svc, size, preferences, Theme::plain())
}

fn render_text(term: &mut Terminal<TestBackend>, app: &App) -> String {
    term.draw(|frame| dirscope_tui::render_for_test(frame, app))
        .expect("draw");
    let buffer = term.backend().buffer();
    let mut lines = Vec::new();
    for y in 0..buffer.area.height {
        let mut line = String::new();
        for x in 0..buffer.area.width {
            line.push_str(buffer[(x, y)].symbol());
        }
        lines.push(line.trim_end().to_owned());
    }
    lines.join("\n")
}

fn key(code: KeyCode) -> UiEvent {
    UiEvent::Key(KeyEvent::new(code, KeyModifiers::empty()))
}

/// Builds details with snapshots in the same newest-first order as `Store::snapshot_history`.
fn details_with_history(entries: &[(u64, u64, &str)]) -> WatchDetails {
    let id = WatchId::new();
    let history: Vec<SnapshotMeta> = entries
        .iter()
        .enumerate()
        .map(|(index, (allocated, logical, digest))| SnapshotMeta {
            scan_id: (entries.len() - index) as i64,
            watch_id: id.clone(),
            status: ScanState::Complete,
            started_at: Timestamp::UNIX_EPOCH,
            finished_at: Timestamp::UNIX_EPOCH,
            totals: DirTotals {
                logical_size: *logical,
                allocated_size: *allocated,
                total_files: 1,
                total_dirs: 1,
                ..DirTotals::default()
            },
            vanished: 0,
            hardlink_skipped: 0,
            hardlink_skipped_bytes: 0,
            errors_total: 0,
            config_digest: (*digest).to_owned(),
            partial_refresh_count: 0,
            last_partial_at: None,
        })
        .collect();
    let current = history.first().cloned();
    WatchDetails {
        watch: Watch {
            id,
            path: PathBuf::from("/w"),
            canonical_path: PathBuf::from("/w"),
            overrides: WatchOverrides::default(),
            added_at: Timestamp::UNIX_EPOCH,
        },
        status: WatchStatus {
            display: DisplayStatus::Complete,
            last_attempt: None,
            data_from: current.clone(),
        },
        current,
        previous: history.get(1).cloned(),
        history,
        top_files_path: String::new(),
        top_files: Vec::new(),
    }
}

#[test]
fn overview_empty_state_snapshot() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut term = terminal(100, 24);
    let app = app(service(dir.path()), (100, 24));
    let text = render_text(&mut term, &app);
    assert!(text.contains("DirScope"), "{text}");
    assert!(text.contains("watches: 0"), "{text}");
    assert!(text.contains(strings::EMPTY_WATCHES), "{text}");
    assert!(text.contains("? help"), "{text}");
    snapshot_support::assert_snapshot("overview_empty", &term);
}

#[test]
fn overview_with_watch_snapshot() {
    let dir = tempfile::tempdir().expect("temp dir");
    let fs = MemFs::builder()
        .dir("/w")
        .file("/w/a.txt", 100)
        .dir("/w/sub")
        .file("/w/sub/b.txt", 200)
        .build();
    let svc = service_with_fs(dir.path(), fs, "");
    let id = svc.add_watch("/w").expect("add /w");
    svc.scan_blocking(&id.id, ScanScope::Full, &mut |_| {})
        .expect("scan");
    let mut app = app(svc, (100, 24));
    app.handle(key(KeyCode::Char('?')));
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("Help"), "{text}");
    snapshot_support::assert_snapshot("help_overlay", &term);
}

#[test]
fn small_terminal_degrades() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = app(service(dir.path()), (30, 8));
    let mut term = terminal(30, 8);
    let text = render_text(&mut term, &app);
    assert!(text.contains("Terminal too small"), "{text}");
    snapshot_support::assert_snapshot("small_terminal", &term);
    app.handle(key(KeyCode::Char('q')));
    assert!(app.quit);
}

#[test]
fn add_overlay_snapshot_and_validation() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = app(service(dir.path()), (100, 24));
    app.handle(key(KeyCode::Char('a')));
    assert!(matches!(app.overlay, Some(UiOverlay::AddPath(_))));
    app.handle(key(KeyCode::Char('/')));
    app.handle(key(KeyCode::Char('n')));
    app.handle(key(KeyCode::Char('o')));
    app.handle(key(KeyCode::Char('p')));
    app.handle(key(KeyCode::Char('e')));
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("Add watch directory"), "{text}");
    assert!(text.contains("/nope"), "{text}");
    assert!(text.contains(strings::PATH_NOT_FOUND), "{text}");
    snapshot_support::assert_snapshot("add_overlay", &term);
}

#[test]
fn add_overlay_places_caret_at_the_editable_position() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = app(service(dir.path()), (100, 24));
    let mut term = terminal(100, 24);

    app.handle(key(KeyCode::Char('a')));
    render_text(&mut term, &app);
    term.backend_mut().assert_cursor_position((13, 4));

    for ch in ['a', 'b', 'c'] {
        app.handle(key(KeyCode::Char(ch)));
    }
    app.handle(key(KeyCode::Left));
    app.handle(key(KeyCode::Left));
    render_text(&mut term, &app);
    term.backend_mut().assert_cursor_position((14, 4));

    app.overlay = Some(UiOverlay::AddPath(Box::new(dirscope_tui::app::AddForm {
        input: dirscope_tui::widgets::text_input::TextInput {
            value: "目录x".to_owned(),
            cursor: 2,
        },
        validation: String::new(),
        can_add: false,
    })));
    render_text(&mut term, &app);
    term.backend_mut().assert_cursor_position((17, 4));

    app.overlay = Some(UiOverlay::AddPath(Box::new(dirscope_tui::app::AddForm {
        input: dirscope_tui::widgets::text_input::TextInput {
            value: "a".repeat(100),
            cursor: 100,
        },
        validation: String::new(),
        can_add: false,
    })));
    render_text(&mut term, &app);
    term.backend_mut().assert_cursor_position((88, 4));
}

#[test]
fn help_overlay_closes_with_any_key() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = app(service(dir.path()), (100, 24));
    app.handle(key(KeyCode::Char('?')));
    assert!(matches!(app.overlay, Some(UiOverlay::Help)));
    app.handle(key(KeyCode::Char('x')));
    assert!(app.overlay.is_none());
}

#[test]
fn sort_menu_overlay_snapshot() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = app(service(dir.path()), (100, 24));
    app.handle(key(KeyCode::Char('s')));
    assert!(matches!(app.overlay, Some(UiOverlay::SortMenu(_))));
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("Sort by"), "{text}");
    for label in ["size ↓", "size ↑", "name ↑", "name ↓", "files ↓", "files ↑"] {
        assert!(text.contains(label), "missing {label} in {text}");
    }
    assert!(text.contains(strings::CURRENT_MARK), "{text}");
    snapshot_support::assert_snapshot("sort_menu_overlay", &term);
}

#[test]
fn sort_menu_applies_warning_and_selected_styles() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = app(service(dir.path()), (100, 24));
    app.theme = Theme::from_settings(ColorMode::Always, true, false);
    app.handle(key(KeyCode::Char('s')));
    app.handle(key(KeyCode::Down)); // select size ↑; size ↓ remains current
    let mut term = terminal(100, 24);
    term.draw(|frame| dirscope_tui::render_for_test(frame, &app))
        .expect("draw");
    let buffer = term.backend().buffer();
    // Overlay body starts at (inner.x=11, inner.y+1=4) with clamp(80, 20).
    let current_row_fg = buffer[(12, 4)].fg;
    let selected_row_bg = buffer[(12, 5)].bg;
    assert_eq!(
        current_row_fg,
        Color::Magenta,
        "the (current) row must use the Estimated role"
    );
    assert_eq!(
        selected_row_bg,
        Color::DarkGray,
        "the focused row must use the Selected role"
    );
}

#[test]
fn failed_user_action_is_visible_in_notice() {
    let dir = tempfile::tempdir().expect("config dir");
    let mut app = app(service(dir.path()), (100, 24));
    app.overlay = Some(UiOverlay::ConfirmRemove(WatchId::new()));
    app.handle(key(KeyCode::Char('y')));
    assert!(
        app.notice.is_some(),
        "a failed remove must be reported instead of silently discarded"
    );
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(
        text.contains(app.notice.as_deref().expect("notice")),
        "notice must reach the status line: {text}"
    );
}

#[test]
fn error_list_page_is_bounded() {
    let dir = tempfile::tempdir().expect("config dir");
    let mut app = app(service(dir.path()), (100, 24));
    app.handle(key(KeyCode::Char('e')));
    let UiOverlay::ErrorList(mut state) = app.overlay.clone().expect("error overlay") else {
        panic!("expected error overlay");
    };
    state.page = u32::MAX;
    app.overlay = Some(UiOverlay::ErrorList(state));
    app.handle(key(KeyCode::PageDown));
    let UiOverlay::ErrorList(state) = app.overlay.clone().expect("error overlay") else {
        panic!("expected error overlay");
    };
    assert_eq!(state.page, u32::MAX, "page must not overflow");
}

#[test]
fn error_list_overlay_snapshot() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = app(service(dir.path()), (100, 24));
    app.handle(key(KeyCode::Char('e')));
    assert!(matches!(app.overlay, Some(UiOverlay::ErrorList(_))));
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("Scan errors"), "{text}");
    assert!(
        text.contains(strings::NO_ERRORS) || text.contains("page:"),
        "{text}"
    );
    snapshot_support::assert_snapshot("error_list_overlay", &term);
}

#[test]
fn details_overlay_snapshot() {
    let dir = tempfile::tempdir().expect("temp dir");
    let fs = MemFs::builder()
        .dir("/w")
        .sparse("/w/a.txt", 100, 4096)
        .sparse("/w/b.txt", 200, 8192)
        .build();
    let svc = service_with_fs(dir.path(), fs, "");
    let id = svc.add_watch("/w").expect("add");
    svc.scan_blocking(&id.id, ScanScope::Full, &mut |_| {})
        .expect("scan");
    let mut app = app(svc, (100, 24));
    app.overview_list.move_to(0, 1, 10);
    app.handle(key(KeyCode::Char('i')));
    assert!(matches!(app.overlay, Some(UiOverlay::Details(_))));
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("Watch details"), "{text}");
    assert!(
        text.contains(strings::LABEL_TOP_FILES.trim_end_matches(':')),
        "{text}"
    );
    assert!(text.contains(strings::TOP_FILES_ROOT), "{text}");
    assert!(text.contains("b.txt"), "{text}");
    assert!(text.contains("a.txt"), "{text}");
    snapshot_support::assert_snapshot("details_overlay", &term);
}

#[test]
fn details_overlay_shows_sparkline_and_size_basis_change() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = app(service(dir.path()), (100, 24));
    app.overlay = Some(UiOverlay::Details(Box::new(details_with_history(&[
        (400, 160, "d"),
        (300, 130, "d"),
        (200, 200, "d"),
        (100, 100, "d"),
    ]))));
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("trend: ▁▃▅█"), "{text}");
    assert!(text.contains("change: +300 B"), "{text}");

    app.preferences.size_basis = SizeBasis::Logical;
    let text = render_text(&mut term, &app);
    assert!(text.contains("trend: ▁█▃▅"), "{text}");
    assert!(text.contains("change: +60 B"), "{text}");
}

#[test]
fn details_overlay_trend_placeholders_for_short_or_incomparable_history() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = app(service(dir.path()), (100, 24));
    let mut term = terminal(100, 24);

    for empty in [&[][..], &[(100, 100, "d")][..]] {
        app.overlay = Some(UiOverlay::Details(Box::new(details_with_history(empty))));
        let text = render_text(&mut term, &app);
        assert!(text.contains("trend: -"), "{text}");
        assert!(text.contains("change: new"), "{text}");
    }

    app.overlay = Some(UiOverlay::Details(Box::new(details_with_history(&[
        (200, 200, "b"),
        (100, 100, "a"),
    ]))));
    let text = render_text(&mut term, &app);
    assert!(text.contains("trend: ▁█"), "{text}");
    assert!(text.contains("change: -"), "{text}");
    assert!(!text.contains("change: +100 B"), "{text}");
}

#[test]
fn details_overlay_keeps_the_snapshot_taken_when_it_opened() {
    let dir = tempfile::tempdir().expect("temp dir");
    let fs = MemFs::builder().dir("/w").file("/w/a.txt", 10).build();
    let svc = service_with_fs(dir.path(), fs, "");
    let watch = svc.add_watch("/w").expect("add watch");
    svc.scan_blocking(&watch.id, ScanScope::Full, &mut |_| {})
        .expect("first scan");
    let mut app = app(svc, (100, 24));
    app.overview_list.move_to(0, 1, 10);
    app.handle(key(KeyCode::Char('i')));
    let opened = match &app.overlay {
        Some(UiOverlay::Details(details)) => details.current.as_ref().map(|meta| meta.scan_id),
        _ => panic!("expected details overlay"),
    };

    app.service
        .scan_blocking(&watch.id, ScanScope::Full, &mut |_| {})
        .expect("second scan");
    app.handle(UiEvent::Scan(ScanEvent::Progress {
        watch_id: watch.id.clone(),
        progress: ProgressSnapshot {
            entries: 1,
            bytes: 10,
            errors: 0,
            started_at: app.service.now_for_ui(),
            current_path: PathBuf::from("/w"),
            estimate: None,
        },
    }));
    let still_open = match &app.overlay {
        Some(UiOverlay::Details(details)) => details.current.as_ref().map(|meta| meta.scan_id),
        _ => panic!("details overlay was replaced"),
    };
    assert_eq!(opened, still_open, "details are read once when opened");
}

#[test]
fn details_overlay_uses_explorer_path_for_top_files() {
    let dir = tempfile::tempdir().expect("temp dir");
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/sub")
        .file("/w/root.txt", 10)
        .sparse("/w/sub/child.txt", 20, 4096)
        .build();
    let svc = service_with_fs(dir.path(), fs, "");
    let id = svc.add_watch("/w").expect("add");
    svc.scan_blocking(&id.id, ScanScope::Full, &mut |_| {})
        .expect("scan");
    let mut app = app(svc, (100, 24));
    app.overview_list.move_to(0, 1, 10);
    app.handle(key(KeyCode::Enter));
    app.handle(key(KeyCode::Down));
    app.handle(key(KeyCode::Enter));
    assert_eq!(
        app.explorer.as_ref().map(|(_, path)| path.as_str()),
        Some("sub")
    );
    app.handle(key(KeyCode::Char('i')));
    let Some(UiOverlay::Details(details)) = &app.overlay else {
        panic!("expected details overlay");
    };
    assert_eq!(details.top_files_path, "sub");
    assert_eq!(details.top_files.len(), 1);
    assert_eq!(details.top_files[0].name, "child.txt");
}

#[test]
fn confirm_quit_overlay_snapshot() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = app(service(dir.path()), (100, 24));
    app.overlay = Some(UiOverlay::ConfirmQuit);
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("Quit DirScope"), "{text}");
    snapshot_support::assert_snapshot("confirm_quit_overlay", &term);
}

#[test]
fn details_overlay_reveals_metadata_on_wider_terminals() {
    let details = details_with_history(&[(1024, 2048, "abc123")]);
    let dir = tempfile::tempdir().expect("temp dir");
    let mut narrow = app(service(dir.path()), (50, 24));
    narrow.overlay = Some(UiOverlay::Details(Box::new(details.clone())));
    let mut narrow_term = terminal(50, 24);
    let narrow_text = render_text(&mut narrow_term, &narrow);
    assert!(narrow_text.contains("path:"), "{narrow_text}");
    assert!(!narrow_text.contains("canonical:"), "{narrow_text}");
    assert!(!narrow_text.contains("started:"), "{narrow_text}");

    let dir2 = tempfile::tempdir().expect("temp dir");
    let mut wide = app(service(dir2.path()), (100, 24));
    wide.overlay = Some(UiOverlay::Details(Box::new(details)));
    let mut wide_term = terminal(100, 24);
    let wide_text = render_text(&mut wide_term, &wide);
    assert!(wide_text.contains("canonical:"), "{wide_text}");
    assert!(wide_text.contains("started:"), "{wide_text}");
    assert!(wide_text.contains("config: abc123"), "{wide_text}");
}

#[test]
fn fatal_overlay_snapshot() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = app(service(dir.path()), (100, 24));
    app.overlay = Some(UiOverlay::Fatal {
        message: "database is corrupt".to_owned(),
        recoverable: true,
    });
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("Cannot start DirScope"), "{text}");
    assert!(text.contains("database is corrupt"), "{text}");
    assert!(text.contains("reset cache"), "{text}");
    snapshot_support::assert_snapshot("fatal_overlay", &term);
}

#[test]
fn fatal_overlay_hides_recover_hint_when_unrecoverable() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = app(service(dir.path()), (100, 24));
    app.overlay = Some(UiOverlay::Fatal {
        message: "schema is too new".to_owned(),
        recoverable: false,
    });
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("schema is too new"), "{text}");
    assert!(!text.contains("r reset cache"), "{text}");
    assert!(text.contains("q quit"), "{text}");
}

#[test]
fn explorer_navigation_snapshot() {
    let dir = tempfile::tempdir().expect("temp dir");
    let fs = MemFs::builder().dir("/w").file("/w/a.txt", 100).build();
    let svc = service_with_fs(dir.path(), fs, "");
    let id = svc.add_watch("/w").expect("add");
    svc.scan_blocking(&id.id, ScanScope::Full, &mut |_| {})
        .expect("scan");
    let mut app = app(svc, (100, 24));
    app.overview_list.move_to(0, 1, 10);
    app.handle(key(KeyCode::Enter));
    assert_eq!(app.screen, Screen::Explorer);
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("files:"), "{text}");
    snapshot_support::assert_snapshot("explorer_navigation", &term);
    app.handle(key(KeyCode::Esc));
    assert_eq!(app.screen, Screen::Overview);
}

#[test]
fn explorer_breadcrumb_snapshot_and_jump() {
    let (_dir, mut app) = deep_scanned_app();
    app.handle(key(KeyCode::Enter));
    app.handle(key(KeyCode::Enter));
    assert_eq!(
        app.explorer.as_ref().map(|(_, path)| path.as_str()),
        Some("a/b")
    );

    app.handle(key(KeyCode::Char('b')));
    assert_eq!(app.breadcrumb, Some(2));
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("/w / a / [b]"), "{text}");
    snapshot_support::assert_snapshot("explorer_breadcrumb", &term);

    app.handle(key(KeyCode::Char('h')));
    app.handle(key(KeyCode::Char('h')));
    assert_eq!(app.breadcrumb, Some(0));
    app.handle(key(KeyCode::Enter));
    assert_eq!(
        app.explorer.as_ref().map(|(_, path)| path.as_str()),
        Some("")
    );
    assert_eq!(app.breadcrumb, None);
}

/// Prepares a snapshot with subdirectories and returns the service, watch id, and snapshot time.
fn scanned_service(
    config: &str,
) -> (
    tempfile::TempDir,
    AppService,
    dirscope_core::domain::WatchId,
    Timestamp,
) {
    let dir = tempfile::tempdir().expect("temp dir");
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/child")
        .file("/w/child/f.txt", 5)
        .build();
    let svc = service_with_fs(dir.path(), fs, config);
    let id = svc.add_watch("/w").expect("add watch");
    svc.scan_blocking(&id.id, ScanScope::Full, &mut |_| {})
        .expect("scan");
    let view = svc.explorer(&id.id, "", SortKey::default()).expect("view");
    let finished = view.snapshot.finished_at;
    (dir, svc, id.id, finished)
}

fn deep_scanned_app() -> (tempfile::TempDir, App) {
    let dir = tempfile::tempdir().expect("temp dir");
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/a")
        .dir("/w/a/b")
        .dir("/w/a/b/c")
        .file("/w/a/b/c/f.txt", 5)
        .build();
    let svc = service_with_fs(dir.path(), fs, "");
    let id = svc.add_watch("/w").expect("add watch");
    svc.scan_blocking(&id.id, ScanScope::Full, &mut |_| {})
        .expect("scan");
    (dir, into_explorer(app(svc, (100, 24))))
}

fn into_explorer(mut app: App) -> App {
    app.overview_list.move_to(0, 1, 10);
    app.handle(key(KeyCode::Enter));
    assert_eq!(app.screen, Screen::Explorer);
    app
}

#[test]
fn explorer_scan_time_uses_relative_time_preference() {
    let (_dir, svc, _id, finished) = scanned_service("[display]\nrelative_time = true\n");
    let mut app = into_explorer(app(svc, (100, 24)));
    // Fixed clock: advances now to 10 minutes after the scan finished.
    app.now = Timestamp::from_nanoseconds(finished.as_nanoseconds() + 600 * 1_000_000_000)
        .expect("later timestamp");
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("10 min ago"), "{text}");
    assert!(!text.contains(&finished.to_string()), "{text}");
}

#[test]
fn explorer_scan_time_uses_absolute_time_when_preference_is_off() {
    let (_dir, svc, _id, finished) = scanned_service("[display]\nrelative_time = false\n");
    let mut app = into_explorer(app(svc, (100, 24)));
    app.now = Timestamp::from_nanoseconds(finished.as_nanoseconds() + 600 * 1_000_000_000)
        .expect("later timestamp");
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains(&format_absolute_time(finished)), "{text}");
    assert!(!text.contains("ago"), "{text}");
}

#[test]
fn explorer_sizes_use_units_and_precision_preferences() {
    let (_dir, svc, _id, _finished) =
        scanned_service("[display]\nunits = \"decimal\"\nprecision = 0\n");
    let prefs = svc.display_preferences();
    let app = into_explorer(app(svc, (100, 24)));
    let view = app.explorer_cache.get("").expect("root view");
    let expected = dirscope_core::service::format_size(
        view.dir.totals.allocated_size,
        prefs.units,
        prefs.precision,
    );
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains(&expected), "{text}");
    assert!(!text.contains("KiB"), "{text}");
}

#[test]
fn theme_reaches_renderer_and_respects_color_switches() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut colored = app(service(dir.path()), (100, 24));
    colored.theme = Theme::from_settings(ColorMode::Always, true, false);
    let mut no_color_flag = app(service(dir.path()), (100, 24));
    no_color_flag.theme = Theme::from_settings(ColorMode::Always, false, false);
    let mut no_color_env = app(service(dir.path()), (100, 24));
    no_color_env.theme = Theme::from_settings(ColorMode::Always, true, true);
    let plain = app(service(dir.path()), (100, 24));

    let mut colored_term = terminal(100, 24);
    let colored_text = render_text(&mut colored_term, &colored);
    assert_eq!(
        colored_term.backend().buffer()[(0, 0)].fg,
        Color::Cyan,
        "the theme passed to App must reach the renderer"
    );

    for other in [&no_color_flag, &no_color_env, &plain] {
        let mut term = terminal(100, 24);
        assert_eq!(render_text(&mut term, other), colored_text);
        assert_eq!(term.backend().buffer()[(0, 0)].fg, Color::Reset);
    }
}

/// Builds a browser with many subdirectories to verify virtualization and Home/End.
fn many_children_app(count: usize) -> App {
    let config = tempfile::tempdir().expect("config dir");
    let mut builder = MemFs::builder().dir("/w");
    for index in 0..count {
        builder = builder.dir(&format!("/w/child-{index:04}"));
    }
    let svc = service_with_fs(config.path(), builder.build(), "");
    let id = svc.add_watch("/w").expect("add watch");
    svc.scan_blocking(&id.id, ScanScope::Full, &mut |_| {})
        .expect("scan");
    let mut app = app(svc, (100, 24));
    app.overview_list.move_to(0, 1, 10);
    app.handle(key(KeyCode::Enter));
    assert_eq!(app.screen, Screen::Explorer);
    app
}

#[test]
fn explorer_rows_are_bounded_by_viewport_not_total_children() {
    let app = many_children_app(500);
    assert_eq!(
        app.explorer_cache
            .get("")
            .expect("root view")
            .children
            .len(),
        500
    );
    assert_eq!(app.list_height(), 18);
    assert!(app.rendered_row_count() <= app.list_height());
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    let rendered = text.matches("child-").count();
    assert!(
        rendered <= app.list_height(),
        "rendered rows {rendered} must not exceed viewport {}",
        app.list_height()
    );
    assert!(rendered > 0, "visible rows must still be rendered: {text}");
}

#[test]
fn home_and_end_jump_to_first_and_last_visible_row() {
    let mut app = many_children_app(60);
    app.handle(key(KeyCode::End));
    assert_eq!(app.explorer_list.cursor(), 59);
    let (start, end) = app.explorer_list.visible_range(60, app.list_height());
    assert!(start <= 59 && 59 < end);
    app.handle(key(KeyCode::Home));
    assert_eq!(app.explorer_list.cursor(), 0);
    assert_eq!(app.explorer_list.offset(), 0);
}

#[test]
fn explorer_scrolled_rows_fill_viewport_and_show_cursor_row() {
    let mut app = many_children_app(60);
    let height = app.list_height();
    assert!(height >= 10, "test needs a meaningful viewport: {height}");

    app.handle(key(KeyCode::End));
    assert_eq!(app.explorer_list.cursor(), 59);
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    let rendered = text.matches("child-").count();
    assert!(
        rendered >= 10,
        "expected a full viewport after End, got {rendered}: {text}"
    );
    assert!(
        text.contains("child-0059"),
        "cursor row must be visible: {text}"
    );

    // Explorer has no PgUp binding; scroll up into an earlier window with Up.
    for _ in 0..height {
        app.handle(key(KeyCode::Up));
    }
    assert_eq!(app.explorer_list.cursor(), 59 - height);
    let text = render_text(&mut term, &app);
    let rendered = text.matches("child-").count();
    assert!(
        rendered >= 10,
        "expected a full viewport after scrolling up, got {rendered}: {text}"
    );
    assert!(
        text.contains(&format!("child-{:04}", 59 - height)),
        "cursor row must be visible after scrolling up: {text}"
    );
}

#[test]
fn overview_scrolled_rows_fill_viewport_and_show_cursor_row() {
    let config = tempfile::tempdir().expect("config dir");
    let mut builder = MemFs::builder();
    let paths: Vec<String> = (0..60).map(|index| format!("/w{index:02}")).collect();
    for path in &paths {
        builder = builder.dir(path);
    }
    let svc = service_with_fs(config.path(), builder.build(), "");
    for path in &paths {
        svc.add_watch(path).expect("add watch");
    }
    let mut app = app(svc, (100, 24));
    let height = app.list_height();
    assert!(height >= 10, "test needs a meaningful viewport: {height}");

    app.handle(key(KeyCode::End));
    assert_eq!(app.overview_list.cursor(), 59);
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    let rendered = text.matches("/w").count();
    assert!(
        rendered >= 10,
        "expected a full viewport after End, got {rendered}: {text}"
    );
    assert!(text.contains("/w59"), "cursor row must be visible: {text}");

    app.handle(key(KeyCode::PageUp));
    assert_eq!(app.overview_list.cursor(), 59 - height);
    let text = render_text(&mut term, &app);
    let rendered = text.matches("/w").count();
    assert!(
        rendered >= 10,
        "expected a full viewport after PgUp, got {rendered}: {text}"
    );
    assert!(
        text.contains(&format!("/w{:02}", 59 - height)),
        "cursor row must be visible after PgUp: {text}"
    );
}

#[test]
fn progress_event_shows_entries_and_cancel_key_gives_feedback() {
    let dir = tempfile::tempdir().expect("temp dir");
    let fs = MemFs::builder().dir("/w").file("/w/f.txt", 1).build();
    let svc = service_with_fs(dir.path(), fs, "");
    let id = svc.add_watch("/w").expect("add watch");
    let mut app = app(svc, (100, 24));
    let progress = ProgressSnapshot {
        entries: 7,
        bytes: 1234,
        errors: 1,
        started_at: app.service.now_for_ui(),
        current_path: PathBuf::from("/tmp/scan"),
        estimate: Some(0.5),
    };
    app.handle(UiEvent::Scan(ScanEvent::Progress {
        watch_id: id.id.clone(),
        progress,
    }));
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("entries: 7"), "{text}");

    let _ = app.service.enqueue_scan(&id.id, ScanScope::Full);
    app.handle(key(KeyCode::Char('c')));
    assert!(
        app.notice
            .as_ref()
            .is_some_and(|notice| notice.contains("cancel")),
        "cancel key must report feedback: {:?}",
        app.notice
    );
    let text = render_text(&mut term, &app);
    assert!(text.contains("cancel"), "{text}");
}

#[test]
fn details_overlay_shows_watch_and_snapshot_facts() {
    let (_dir, svc, _id, _finished) = scanned_service("[display]\nrelative_time = false\n");
    let mut app = app(svc, (100, 24));
    app.overview_list.move_to(0, 1, 10);
    let path = app.overview.watches[0].watch.path.display().to_string();
    app.handle(key(KeyCode::Char('i')));
    assert!(matches!(app.overlay, Some(UiOverlay::Details(_))));
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains(&path), "{text}");
    assert!(text.contains("scan "), "{text}");
    assert!(text.contains("files:"), "{text}");
}

#[test]
fn error_list_overlay_shows_real_entries_instead_of_placeholder() {
    let config = tempfile::tempdir().expect("config dir");
    let fs = MemFs::builder()
        .dir("/w")
        .denied("/w/blocked")
        .file("/w/a.txt", 100)
        .build();
    let svc = service_with_fs(config.path(), fs, "");
    let id = svc.add_watch("/w").expect("add watch");
    svc.scan_blocking(&id.id, ScanScope::Full, &mut |_| {})
        .expect("scan");
    let total = svc
        .explorer(&id.id, "", SortKey::default())
        .expect("view")
        .snapshot
        .errors_total;
    assert!(total > 0, "fixture should produce a scan error");

    let mut app = app(svc, (100, 24));
    app.overview_list.move_to(0, 1, 10);
    app.handle(key(KeyCode::Char('e')));
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("Scan errors"), "{text}");
    assert!(text.contains("blocked"), "{text}");
}

#[cfg(target_os = "macos")]
#[test]
fn error_list_shows_protected_path_hint() {
    let home = PathBuf::from(std::env::var_os("HOME").expect("HOME"));
    let protected = home.join("Documents/protected");
    let config = tempfile::tempdir().expect("config dir");
    let fs = MemFs::builder()
        .dir(protected.to_string_lossy().as_ref())
        .denied(protected.join("blocked").to_string_lossy().as_ref())
        .build();
    let svc = service_with_fs(config.path(), fs, "");
    let id = svc
        .add_watch(&protected.to_string_lossy())
        .expect("add watch");
    svc.scan_blocking(&id.id, ScanScope::Full, &mut |_| {})
        .expect("scan");
    let mut app = app(svc, (100, 24));
    app.overview_list.move_to(0, 1, 10);
    app.handle(key(KeyCode::Char('e')));
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains(strings::PRIVACY_HINT), "{text}");
}

#[test]
fn explorer_empty_state_is_explicit() {
    let config = tempfile::tempdir().expect("config dir");
    let fs = MemFs::builder().dir("/w").build();
    let svc = service_with_fs(config.path(), fs, "");
    let id = svc.add_watch("/w").expect("add watch");
    svc.scan_blocking(&id.id, ScanScope::Full, &mut |_| {})
        .expect("scan");
    let app = into_explorer(app(svc, (100, 24)));
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains(strings::EMPTY_CHILDREN), "{text}");
}

#[test]
fn finished_error_is_rendered_with_reason() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = app(service(dir.path()), (100, 24));
    app.handle(UiEvent::Scan(ScanEvent::Finished {
        watch_id: WatchId::new(),
        result: Err("disk offline".to_owned()),
    }));
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains(strings::SCAN_FAILED), "{text}");
    assert!(text.contains("disk offline"), "{text}");
    assert!(!text.contains(strings::PRIVACY_HINT), "{text}");
}

#[cfg(target_os = "macos")]
#[test]
fn protected_root_failure_notice_shows_hint() {
    let home = PathBuf::from(std::env::var_os("HOME").expect("HOME"));
    let protected = home.join("Desktop/protected");
    let config = tempfile::tempdir().expect("config dir");
    let fs = MemFs::builder()
        .dir(protected.to_string_lossy().as_ref())
        .build();
    let svc = service_with_fs(config.path(), fs, "");
    let id = svc
        .add_watch(&protected.to_string_lossy())
        .expect("add watch");
    let mut app = app(svc, (100, 24));
    app.handle(UiEvent::Scan(ScanEvent::Finished {
        watch_id: id.id,
        result: Err("Operation not permitted (os error 1)".to_owned()),
    }));
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("grant access in System Settings"), "{text}");
}

#[test]
fn add_overlay_keeps_service_error_visible() {
    let dir = tempfile::tempdir().expect("temp dir");
    let fs = MemFs::builder().dir("/w").build();
    let svc = service_with_fs(dir.path(), fs, "");
    let duplicate = svc.add_watch("/w").expect("add watch");
    let mut app = app(svc, (100, 24));
    // Directly builds a "validation passed" form so Enter reaches service.add_watch and receives a duplicate-path error.
    app.overlay = Some(UiOverlay::AddPath(Box::new(dirscope_tui::app::AddForm {
        input: dirscope_tui::widgets::text_input::TextInput {
            value: duplicate.path.display().to_string(),
            cursor: 0,
        },
        validation: strings::READY_TO_ADD.to_owned(),
        can_add: true,
    })));
    app.handle(key(KeyCode::Enter));
    assert!(
        matches!(app.overlay, Some(UiOverlay::AddPath(_))),
        "overlay must stay open so the service error is visible"
    );
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains(strings::ADD_FAILED), "{text}");
}

#[test]
fn warning_rows_use_the_warning_role() {
    let config = tempfile::tempdir().expect("config dir");
    let fs = MemFs::builder().dir("/w").dir("/w/inner").build();
    let svc = service_with_fs(config.path(), fs, "");
    let outer = svc.add_watch("/w").expect("outer");
    let inner = svc.add_watch("/w/inner").expect("inner");
    for id in [outer.id, inner.id] {
        svc.scan_blocking(&id, ScanScope::Full, &mut |_| {})
            .expect("scan");
    }
    let mut app = app(svc, (100, 24));
    app.theme = Theme::from_settings(ColorMode::Always, true, false);
    // Keep the cursor on the first row and mark the second stale so it is not selected.
    app.overview.watches[1].status.display = DisplayStatus::Stale;
    app.overview.watches[1].estimated.estimated = false;
    let mut term = terminal(100, 24);
    term.draw(|frame| dirscope_tui::render_for_test(frame, &app))
        .expect("draw");
    let buffer = term.backend().buffer();
    assert_eq!(
        buffer[(2, 2)].fg,
        Color::Yellow,
        "a stale row must use the Warning role"
    );
}

#[test]
fn sort_menu_lists_six_keys_and_enter_applies_selection() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = app(service(dir.path()), (100, 24));
    app.handle(key(KeyCode::Char('s')));
    app.handle(key(KeyCode::Down));
    app.handle(key(KeyCode::Down));
    app.handle(key(KeyCode::Enter));
    assert_eq!(app.overview_sort, SortKey::NameAsc);
    assert!(app.overlay.is_none());
    app.handle(key(KeyCode::Char('s')));
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("> name ↑"), "{text}");
    assert!(text.contains(strings::CURRENT_MARK), "{text}");
    snapshot_support::assert_snapshot("sort_menu_applied", &term);
}

#[test]
fn overview_shows_status_total_estimate_errors_and_overlap() {
    let config = tempfile::tempdir().expect("config dir");
    let fs = MemFs::builder().dir("/w").dir("/w/inner").build();
    let svc = service_with_fs(config.path(), fs, "");
    let outer = svc.add_watch("/w").expect("add outer");
    let inner_watch = svc.add_watch("/w/inner").expect("add inner");
    for id in [outer.id, inner_watch.id] {
        svc.scan_blocking(&id, ScanScope::Full, &mut |_| {})
            .expect("scan");
    }
    let app = app(svc, (100, 24));
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(
        text.lines().any(|line| line.starts_with("/w/inner")),
        "overview must show the full watch path, not just its basename: {text}"
    );
    assert!(text.contains(strings::OVERLAP), "{text}");
    assert!(text.contains(strings::ESTIMATED), "{text}");
    assert!(text.contains("files:"), "{text}");
    assert!(text.contains("err:"), "{text}");
    snapshot_support::assert_snapshot("overview_status", &term);
}

#[test]
#[ignore = "wall-clock frame budget; run explicitly on a quiet machine"]
fn wide_dir_render_stays_within_a_frame_budget() {
    let app = many_children_app(50000);
    let mut term = terminal(120, 40);
    let begin = std::time::Instant::now();
    for _ in 0..20 {
        render_text(&mut term, &app);
    }
    let per_frame = begin.elapsed() / 20;
    assert!(
        per_frame < std::time::Duration::from_millis(16),
        "one frame must stay under 16 ms, got {per_frame:?}"
    );
}

#[test]
fn missing_watch_keeps_last_snapshot_number_with_historical_label() {
    let dir = tempfile::tempdir().expect("config dir");
    let fs = MemFs::builder().dir("/w").file("/w/a.txt", 100).build();
    let svc = service_with_fs(dir.path(), fs.clone(), "");
    let id = svc.add_watch("/w").expect("add watch");
    svc.scan_blocking(&id.id, ScanScope::Full, &mut |_| {})
        .expect("scan");
    fs.remove_path(std::path::Path::new("/w"));
    let mut app = app(svc, (100, 24));
    app.refresh_overview();
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains(strings::MISSING), "{text}");
    assert!(text.contains("last snapshot"), "{text}");
    assert!(
        text.contains("files: 1"),
        "last snapshot number is kept: {text}"
    );
}

#[test]
fn explorer_marks_partial_refresh_totals() {
    let (_dir, svc, _id, _finished) = scanned_service("");
    let mut app = into_explorer(app(svc, (100, 24)));
    if let Some(view) = app.explorer_cache.get_mut("") {
        view.dir.flags |= dirscope_core::domain::dir_flags::TOTALS_PARTIAL;
    } else {
        panic!("root view missing");
    }
    let mut term = terminal(120, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("includes partial refresh"), "{text}");
}

#[test]
fn explorer_distinguishes_empty_and_inaccessible_children() {
    let dir = tempfile::tempdir().expect("config dir");
    let fs = MemFs::builder()
        .dir("/w")
        .dir("/w/empty")
        .dir("/w/denied")
        .file("/w/denied/f.txt", 10)
        .build();
    let svc = service_with_fs(dir.path(), fs, "");
    let id = svc.add_watch("/w").expect("add watch");
    svc.scan_blocking(&id.id, ScanScope::Full, &mut |_| {})
        .expect("scan");
    let mut app = into_explorer(app(svc, (100, 24)));
    let view = app.explorer_cache.get_mut("").expect("root view");
    for child in &mut view.children {
        if child.record.name == "denied" {
            child.record.flags |= dirscope_core::domain::dir_flags::INACCESSIBLE;
            child.record.totals.subtree_errors = 1;
        }
    }
    let mut term = terminal(120, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("empty"), "{text}");
    assert!(text.contains("no access"), "{text}");
}

#[test]
fn long_paths_are_truncated_with_ellipsis() {
    let config = tempfile::tempdir().expect("config dir");
    let long_name = "x".repeat(90);
    let long_path = format!("/w/{long_name}");
    let fs = MemFs::builder()
        .dir("/w")
        .dir(&long_path)
        .file(&format!("{long_path}/f.txt"), 1)
        .build();
    let svc = service_with_fs(config.path(), fs, "");
    let id = svc.add_watch("/w").expect("add watch");
    svc.scan_blocking(&id.id, ScanScope::Full, &mut |_| {})
        .expect("scan");
    let app = into_explorer(app(svc, (100, 24)));
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains('…'), "{text}");
    assert!(
        !text.contains(&long_name),
        "long path must be truncated: {text}"
    );
    assert!(
        text.lines().all(|line| line.len() <= 100),
        "rendered lines must respect terminal width: {text}"
    );
}
