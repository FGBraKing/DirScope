//! 界面快照测试：用 TestBackend 渲染并断言关键文本。

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use dirscope_core::domain::ScanScope;
use dirscope_core::service::{AppPaths, AppService, RunOverrides};
use dirscope_tui::app::{App, Overlay as UiOverlay, Screen};
use dirscope_tui::event::UiEvent;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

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
    let app = App::new(service(dir.path()), (100, 24));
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
    let mut app = App::new(svc, (100, 24));
    app.handle(key(KeyCode::Char('?')));
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("Help"), "{text}");
}

#[test]
fn small_terminal_degrades() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = App::new(service(dir.path()), (30, 8));
    let mut term = terminal(30, 8);
    let text = render_text(&mut term, &app);
    assert!(text.contains("Terminal too small"), "{text}");
    app.handle(key(KeyCode::Char('q')));
    assert!(app.quit);
}

#[test]
fn add_overlay_snapshot_and_validation() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = App::new(service(dir.path()), (100, 24));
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
    let mut app = App::new(service(dir.path()), (100, 24));
    app.handle(key(KeyCode::Char('?')));
    assert!(matches!(app.overlay, Some(UiOverlay::Help)));
    app.handle(key(KeyCode::Char('x')));
    assert!(app.overlay.is_none());
}

#[test]
fn sort_menu_overlay_snapshot() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = App::new(service(dir.path()), (100, 24));
    app.handle(key(KeyCode::Char('s')));
    assert!(matches!(app.overlay, Some(UiOverlay::SortMenu(_))));
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("Sort by"), "{text}");
}

#[test]
fn error_list_overlay_snapshot() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = App::new(service(dir.path()), (100, 24));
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
    let mut app = App::new(svc, (100, 24));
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
    let mut app = App::new(service(dir.path()), (100, 24));
    app.overlay = Some(UiOverlay::ConfirmQuit);
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("Quit DirScope"), "{text}");
}

#[test]
fn fatal_overlay_snapshot() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = App::new(service(dir.path()), (100, 24));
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
    let mut app = App::new(svc, (100, 24));
    app.overview_list.move_to(0, 1, 10);
    app.handle(key(KeyCode::Enter));
    assert_eq!(app.screen, Screen::Explorer);
    let mut term = terminal(100, 24);
    let text = render_text(&mut term, &app);
    assert!(text.contains("files:"), "{text}");
    app.handle(key(KeyCode::Esc));
    assert_eq!(app.screen, Screen::Overview);
}
