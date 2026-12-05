//! 界面快照测试：用 TestBackend 渲染并断言关键文本。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use dirscope_core::domain::{ScanScope, Timestamp};
use dirscope_core::service::{
    AppPaths, AppService, ColorMode, RunOverrides, SortKey, format_absolute_time,
};
use dirscope_tui::app::{App, Overlay as UiOverlay, Screen};
use dirscope_tui::event::UiEvent;
use dirscope_tui::theme::Theme;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::style::Color;

fn terminal(width: u16, height: u16) -> Terminal<TestBackend> {
    Terminal::new(TestBackend::new(width, height)).expect("terminal")
}

fn service(dir: &std::path::Path) -> AppService {
    let paths = AppPaths::new(
        dir.join("config.toml"),
        dir.join("watchlist.toml"),
        dir.to_path_buf(),
    );
    AppService::open(paths, &RunOverrides::default())
        .expect("open service")
        .0
}

fn service_with_config(dir: &std::path::Path, text: &str) -> AppService {
    std::fs::write(dir.join("config.toml"), text).expect("write config");
    let paths = AppPaths::new(
        dir.join("config.toml"),
        dir.join("watchlist.toml"),
        dir.to_path_buf(),
    );
    AppService::open(paths, &RunOverrides::default())
        .expect("open service with config")
        .0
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

#[test]
fn overview_empty_state_snapshot() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut term = terminal(100, 24);
    let app = app(service(dir.path()), (100, 24));
    let text = render_text(&mut term, &app);
    assert!(text.contains("DirScope"), "{text}");
    assert!(text.contains("watches: 0"), "{text}");
    assert!(text.contains("? help"), "{text}");
}

#[test]
fn overview_with_watch_snapshot() {
    let dir = tempfile::tempdir().expect("temp dir");
    let svc = service(dir.path());
    let id = svc.add_watch("/tmp").expect("add /tmp");
    svc.scan_blocking(&id.id, ScanScope::Full, &mut |_| {})
        .expect("scan");
    let mut app = app(svc, (100, 24));
    app.handle(key(KeyCode::Char('?')));
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("Help"), "{text}");
}

#[test]
fn small_terminal_degrades() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = app(service(dir.path()), (30, 8));
    let mut term = terminal(30, 8);
    let text = render_text(&mut term, &app);
    assert!(text.contains("Terminal too small"), "{text}");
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
}

#[test]
fn details_overlay_snapshot() {
    let dir = tempfile::tempdir().expect("temp dir");
    let svc = service(dir.path());
    let _id = svc.add_watch("/tmp").expect("add");
    let mut app = app(svc, (100, 24));
    app.overview_list.move_to(0, 1, 10);
    app.handle(key(KeyCode::Char('i')));
    assert!(matches!(app.overlay, Some(UiOverlay::Details(_))));
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("Watch details"), "{text}");
}

#[test]
fn confirm_quit_overlay_snapshot() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = app(service(dir.path()), (100, 24));
    app.overlay = Some(UiOverlay::ConfirmQuit);
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("Quit DirScope"), "{text}");
}

#[test]
fn fatal_overlay_snapshot() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = app(service(dir.path()), (100, 24));
    app.overlay = Some(UiOverlay::Fatal("database is corrupt".to_owned()));
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("Cannot start DirScope"), "{text}");
    assert!(text.contains("database is corrupt"), "{text}");
}

#[test]
fn explorer_navigation_snapshot() {
    let dir = tempfile::tempdir().expect("temp dir");
    let svc = service(dir.path());
    let id = svc.add_watch("/tmp").expect("add");
    svc.scan_blocking(&id.id, ScanScope::Full, &mut |_| {})
        .expect("scan");
    let mut app = app(svc, (100, 24));
    app.overview_list.move_to(0, 1, 10);
    app.handle(key(KeyCode::Enter));
    assert_eq!(app.screen, Screen::Explorer);
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("files:"), "{text}");
    app.handle(key(KeyCode::Esc));
    assert_eq!(app.screen, Screen::Overview);
}

/// 准备一个有子目录的快照，返回服务、监控 id 与快照时间。
fn scanned_service(
    config: &str,
) -> (
    tempfile::TempDir,
    AppService,
    dirscope_core::domain::WatchId,
    Timestamp,
) {
    let dir = tempfile::tempdir().expect("temp dir");
    let target = tempfile::tempdir().expect("target dir");
    std::fs::create_dir(target.path().join("child")).expect("child dir");
    std::fs::write(target.path().join("child").join("f.txt"), b"hello").expect("file");
    let svc = service_with_config(dir.path(), config);
    let id = svc
        .add_watch(&target.path().to_string_lossy())
        .expect("add watch");
    svc.scan_blocking(&id.id, ScanScope::Full, &mut |_| {})
        .expect("scan");
    let view = svc.explorer(&id.id, "", SortKey::default()).expect("view");
    let finished = view.snapshot.finished_at;
    (dir, svc, id.id, finished)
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
    // 固定时钟：把 now 拨到扫描完成 10 分钟后。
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
