//! DirScope's terminal UI layer.
//!
//! Depends only on `dirscope-core`'s `service` and `domain`; it does not access the filesystem or database.

#![forbid(unsafe_code)]
#![deny(clippy::expect_used)]
#![deny(clippy::todo)]
#![deny(clippy::unimplemented)]
#![deny(clippy::unwrap_used)]

pub mod app;
pub mod event;
pub mod keys;
mod render;
pub mod strings;
pub mod theme;
pub mod widgets;

use std::io::{self, stdout};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use dirscope_core::service::{AppService, is_corrupt_storage_error};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

use crate::app::App;
use crate::event::{IntegrityFailure, UiEvent, spawn_input_thread, spawn_scan_bridge};

/// Restores every terminal mode acquired by the UI. Kept as a standalone function so the panic
/// hook, normal exit, and error paths all use exactly the same sequence.
fn restore_terminal() {
    let _ = execute!(io::stdout(), crossterm::event::DisableBracketedPaste);
    let _ = execute!(io::stdout(), LeaveAlternateScreen);
    let _ = disable_raw_mode();
    let _ = execute!(io::stdout(), crossterm::cursor::Show);
}

/// Guards the terminal state; `Drop` restores it even when rendering returns early.
struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        restore_terminal();
    }
}

/// How the UI session ended, so the caller can re-open the service after a cache reset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunOutcome {
    /// Normal exit.
    Quit,
    /// The user asked to reset the cache and re-enter from a runtime fatal error.
    Recover,
}

/// Starts the UI, enters the alternate screen and raw mode, and restores the terminal on exit.
pub fn run(service: AppService, color: bool) -> Result<RunOutcome, Box<dyn std::error::Error>> {
    let preferences = service.display_preferences();
    let theme = theme::Theme::new(&preferences, color);
    enable_raw_mode()?;
    let _guard = TerminalGuard;
    let mut output = stdout();
    execute!(
        output,
        EnterAlternateScreen,
        crossterm::event::EnableBracketedPaste
    )?;
    let backend = CrosstermBackend::new(output);
    let mut terminal = Terminal::new(backend)?;
    let size = terminal.size()?;
    let app = App::new(
        service.clone(),
        (size.width, size.height),
        preferences,
        theme,
    );
    service.start_refresh();

    let (threads, rx) = spawn_ui_threads(&service);

    // A whole-file check costs about 0.5 s on a large cache. Run it off the UI thread so the
    // first frame is not delayed; CLI commands still check synchronously in AppService::open.
    let verify_service = service.clone();
    let verify_tx = threads.tx.clone();
    std::thread::spawn(move || {
        let result = verify_service
            .verify_storage()
            .map_err(|error| IntegrityFailure {
                message: error.to_string(),
                recoverable: is_corrupt_storage_error(&error),
            });
        let _ = verify_tx.send(UiEvent::Integrity(result));
    });

    let result = event_loop(&mut terminal, app, rx);
    threads.stop();

    drop(terminal);
    result
}

/// The two helper threads started by the UI. Exit is controlled by flags, not channel closure.
pub(crate) struct UiThreads {
    tx: Sender<UiEvent>,
    input: std::thread::JoinHandle<()>,
    scan: std::thread::JoinHandle<()>,
    stop: Arc<AtomicBool>,
}

impl UiThreads {
    /// Sets the exit flags and waits for both threads to return.
    pub(crate) fn stop(self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.tx.send(UiEvent::Tick);
        let _ = self.input.join();
        let _ = self.scan.join();
    }
}

/// Starts the UI helper threads and returns a control handle and the event channel consumed by the main thread.
/// Does not touch the terminal, so it can be called directly in tests.
pub(crate) fn spawn_ui_threads(service: &AppService) -> (UiThreads, Receiver<UiEvent>) {
    let (tx, rx) = mpsc::channel::<UiEvent>();
    let stop = Arc::new(AtomicBool::new(false));
    let input = spawn_input_thread(tx.clone(), Arc::clone(&stop));
    let scan = spawn_scan_bridge(service.subscribe(), tx.clone(), Arc::clone(&stop));
    (
        UiThreads {
            tx,
            input,
            scan,
            stop,
        },
        rx,
    )
}

fn event_loop<B: ratatui::backend::Backend>(
    terminal: &mut Terminal<B>,
    mut app: App,
    rx: mpsc::Receiver<UiEvent>,
) -> Result<RunOutcome, Box<dyn std::error::Error>>
where
    B::Error: 'static,
{
    while !app.quit {
        // Draw before blocking: App::new starts dirty, so the first frame must
        // appear without waiting for a key press (TD-01).
        if app.dirty {
            terminal.draw(|frame| render::render(frame, &app))?;
            app.dirty = false;
        }
        // A dead input thread leaves the channel open (the service holds a sender), so an
        // unbounded recv() could block forever. Wake periodically to observe app.quit, which
        // InputFailed sets when the terminal can no longer produce events.
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(event) => app.handle(event),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        // Coalesces queued events into a single redraw.
        while let Ok(event) = rx.try_recv() {
            app.handle(event);
        }
        if app.quit {
            break;
        }
    }
    let _ = app.service.shutdown(Duration::from_secs(2));
    Ok(if app.recover_requested {
        RunOutcome::Recover
    } else {
        RunOutcome::Quit
    })
}

/// Key outcome for the blocking-error screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FatalAction {
    /// Quit.
    Quit,
    /// Resets the cache and retries opening.
    Recover,
}

/// Renders the blocking-error screen: description, advice, and key hints. Does not construct an App and can be called directly by tests.
pub fn render_fatal_frame(frame: &mut ratatui::Frame<'_>, message: &str, recoverable: bool) {
    let text = format!(
        "{}\n\n{}",
        strings::FATAL_TITLE,
        strings::fatal_body(message, recoverable)
    );
    frame.render_widget(ratatui::widgets::Paragraph::new(text), frame.area());
}

/// Key mapping for the blocking-error screen; when unrecoverable, `r` does not trigger recovery.
pub fn fatal_action_for_key(
    key: crossterm::event::KeyEvent,
    recoverable: bool,
) -> Option<FatalAction> {
    if key.code == crossterm::event::KeyCode::Char('r') && recoverable {
        return Some(FatalAction::Recover);
    }
    if keys::is_quit(&key) || key.code == crossterm::event::KeyCode::Esc {
        return Some(FatalAction::Quit);
    }
    None
}

/// Renders the blocking-error screen and waits for a key; this screen only responds to recovery and quit.
pub fn run_fatal_screen(
    message: &str,
    recoverable: bool,
) -> Result<FatalAction, Box<dyn std::error::Error>> {
    let mut output = stdout();
    enable_raw_mode()?;
    let _guard = TerminalGuard;
    execute!(output, EnterAlternateScreen)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(output))?;
    let action = loop {
        terminal.draw(|frame| render_fatal_frame(frame, message, recoverable))?;
        if let crossterm::event::Event::Key(key) = crossterm::event::read()?
            && let Some(action) = fatal_action_for_key(key, recoverable)
        {
            break action;
        }
    };
    drop(terminal);
    Ok(action)
}

/// Renders one frame for snapshot tests without a real terminal.
pub fn render_for_test(frame: &mut ratatui::Frame<'_>, app: &App) {
    render::render(frame, app);
}

/// Installs a panic hook to restore the terminal before exit.
pub fn install_panic_hook() {
    let original = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal();
        original(info);
    }));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used)]

    use super::*;
    use dirscope_core::service::{AppPaths, RunOverrides};
    use std::time::Instant;

    #[test]
    fn first_frame_is_drawn_before_any_event() {
        // The old loop blocked in recv() before its first draw, leaving the
        // alternate screen blank until a key press arrived (TD-01).
        use ratatui::backend::TestBackend;
        let temp = tempfile::tempdir().expect("temp dir");
        let paths = AppPaths::new(
            temp.path().join("config.toml"),
            temp.path().join("watchlist.toml"),
            temp.path().to_path_buf(),
        );
        let (service, _) = AppService::open(paths, &RunOverrides::default()).expect("service");
        let preferences = service.display_preferences();
        let app = App::new(service, (80, 24), preferences, crate::theme::Theme::plain());
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("terminal");
        let (tx, rx) = mpsc::channel::<UiEvent>();
        drop(tx); // no events at all: the old loop broke before drawing anything

        event_loop(&mut terminal, app, rx).expect("event loop");

        let text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(
            text.contains("DirScope"),
            "first frame must render before any key press: {text}"
        );
    }

    #[test]
    fn input_failure_exits_the_event_loop_while_sender_is_held() {
        use ratatui::backend::TestBackend;
        let temp = tempfile::tempdir().expect("temp dir");
        let paths = AppPaths::new(
            temp.path().join("config.toml"),
            temp.path().join("watchlist.toml"),
            temp.path().to_path_buf(),
        );
        let (service, _) = AppService::open(paths, &RunOverrides::default()).expect("service");
        let preferences = service.display_preferences();
        let mut app = App::new(service, (80, 24), preferences, crate::theme::Theme::plain());
        app.dirty = false;
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("terminal");
        let (tx, rx) = mpsc::channel::<UiEvent>();
        // Keep the sender alive to simulate the service-held channel of a dead input thread.
        tx.send(UiEvent::InputFailed("terminal poll failed".to_owned()))
            .expect("send");

        let started = Instant::now();
        event_loop(&mut terminal, app, rx).expect("event loop");
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "the loop must exit promptly on input failure: {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn event_loop_returns_recover_after_fatal_reset_key() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        use ratatui::backend::TestBackend;
        let temp = tempfile::tempdir().expect("temp dir");
        let paths = AppPaths::new(
            temp.path().join("config.toml"),
            temp.path().join("watchlist.toml"),
            temp.path().to_path_buf(),
        );
        let (service, _) = AppService::open(paths, &RunOverrides::default()).expect("service");
        let preferences = service.display_preferences();
        let mut app = App::new(service, (80, 24), preferences, crate::theme::Theme::plain());
        app.overlay = Some(crate::app::Overlay::Fatal {
            message: "database is corrupt".to_owned(),
            recoverable: true,
        });
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("terminal");
        let (tx, rx) = mpsc::channel::<UiEvent>();
        tx.send(UiEvent::Key(KeyEvent::new(
            KeyCode::Char('r'),
            KeyModifiers::empty(),
        )))
        .expect("send");

        let outcome = event_loop(&mut terminal, app, rx).expect("event loop");
        assert_eq!(outcome, RunOutcome::Recover);
    }

    #[test]
    fn integrity_failure_shows_recovery_notice() {
        let temp = tempfile::tempdir().expect("temp dir");
        let paths = AppPaths::new(
            temp.path().join("config.toml"),
            temp.path().join("watchlist.toml"),
            temp.path().to_path_buf(),
        );
        let (service, _) = AppService::open(paths, &RunOverrides::default()).expect("service");
        let preferences = service.display_preferences();
        let mut app = App::new(service, (80, 24), preferences, crate::theme::Theme::plain());
        app.dirty = false;

        app.handle(UiEvent::Integrity(Err(IntegrityFailure {
            message: "database disk image is malformed".to_owned(),
            recoverable: true,
        })));

        assert!(app.dirty, "a fatal overlay must trigger a repaint");
        match app.overlay {
            Some(crate::app::Overlay::Fatal { recoverable, .. }) => {
                assert!(recoverable, "corruption must offer recovery");
            }
            other => panic!("integrity failure must show the fatal overlay: {other:?}"),
        }
    }

    #[test]
    fn fatal_screen_shows_advice_and_recover_hint() {
        use ratatui::backend::TestBackend;
        let mut terminal = Terminal::new(TestBackend::new(120, 12)).expect("terminal");
        terminal
            .draw(|frame| render_fatal_frame(frame, "cache is corrupt", true))
            .expect("draw");
        let text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(text.contains("Cannot start DirScope"), "{text}");
        assert!(text.contains("cache is corrupt"), "{text}");
        assert!(text.contains("reset it"), "advice is missing: {text}");
        assert!(
            text.contains("r reset cache"),
            "recover hint is missing: {text}"
        );
    }

    #[test]
    fn fatal_screen_without_recovery_hides_the_reset_hint() {
        use ratatui::backend::TestBackend;
        let mut terminal = Terminal::new(TestBackend::new(80, 12)).expect("terminal");
        terminal
            .draw(|frame| render_fatal_frame(frame, "bad config", false))
            .expect("draw");
        let text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(
            !text.contains("r reset cache"),
            "hint must be hidden: {text}"
        );
    }

    #[test]
    fn fatal_screen_shows_each_startup_failure_category() {
        use ratatui::backend::TestBackend;
        for (message, recoverable) in [
            ("invalid config: bad key", false),
            ("watchlist is unreadable", false),
            ("database is corrupt", true),
            ("database schema is too new", false),
        ] {
            let mut terminal = Terminal::new(TestBackend::new(120, 12)).expect("terminal");
            terminal
                .draw(|frame| render_fatal_frame(frame, message, recoverable))
                .expect("draw");
            let text: String = terminal
                .backend()
                .buffer()
                .content()
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(text.contains(message), "missing failure detail: {text}");
            assert!(
                text.contains(strings::FATAL_ADVICE),
                "missing advice: {text}"
            );
            assert_eq!(
                text.contains("r reset cache"),
                recoverable,
                "recovery hint must follow recoverable: {text}"
            );
        }
    }

    #[test]
    fn fatal_key_recovers_only_when_allowed() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let r = KeyEvent::new(KeyCode::Char('r'), KeyModifiers::empty());
        assert_eq!(fatal_action_for_key(r, true), Some(FatalAction::Recover));
        assert_eq!(fatal_action_for_key(r, false), None);
        let quit = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::empty());
        assert_eq!(fatal_action_for_key(quit, true), Some(FatalAction::Quit));
        let other = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::empty());
        assert_eq!(fatal_action_for_key(other, true), None);
    }

    #[test]
    fn panic_hook_installs_and_preserves_unwinding() {
        install_panic_hook();
        let result = std::panic::catch_unwind(|| panic!("hook test"));
        assert!(
            result.is_err(),
            "panic must still unwind after hook installation"
        );
    }

    #[test]
    fn ui_threads_stop_within_a_second_while_service_is_alive() {
        // The service holds the scan-event sender: the old implementation would block in the bridge thread's recv().
        let dir = tempfile::tempdir().expect("temp dir");
        let paths = AppPaths::new(
            dir.path().join("config.toml"),
            dir.path().join("watchlist.toml"),
            dir.path().to_path_buf(),
        );
        let (service, _) = AppService::open(paths, &RunOverrides::default()).expect("service");
        let (threads, _rx) = spawn_ui_threads(&service);

        let started = Instant::now();
        threads.stop();
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "ui threads must stop within 1s, took {:?}",
            started.elapsed()
        );
    }
}
