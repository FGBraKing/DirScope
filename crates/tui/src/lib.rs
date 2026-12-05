//! DirScope 的终端界面层。
//!
//! 只依赖 `dirscope-core` 的 `service` 与 `domain`，不访问文件系统与数据库。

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
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use dirscope_core::service::AppService;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;

use crate::app::App;
use crate::event::{UiEvent, spawn_input_thread, spawn_scan_bridge};

/// 启动界面，进入备用屏幕与原始模式，退出时恢复终端。
pub fn run(service: AppService, color: bool) -> Result<(), Box<dyn std::error::Error>> {
    let preferences = service.display_preferences();
    let theme = theme::Theme::new(&preferences, color);
    enable_raw_mode()?;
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

    let (threads, rx) = spawn_ui_threads(&service);

    let result = event_loop(&mut terminal, app, rx);
    threads.stop();

    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        crossterm::event::DisableBracketedPaste
    )?;
    terminal.show_cursor()?;
    result
}

/// 界面启动的两个辅助线程。退出由标志位控制，不依赖通道关闭。
pub(crate) struct UiThreads {
    tx: Sender<UiEvent>,
    input: std::thread::JoinHandle<()>,
    scan: std::thread::JoinHandle<()>,
    stop: Arc<AtomicBool>,
}

impl UiThreads {
    /// 置退出标志并等待两个线程返回。
    pub(crate) fn stop(self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.tx.send(UiEvent::Tick);
        let _ = self.input.join();
        let _ = self.scan.join();
    }
}

/// 启动界面辅助线程，返回控制句柄与主线程要消费的事件通道。
/// 不碰终端，可在测试中直接调用。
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
) -> Result<(), Box<dyn std::error::Error>>
where
    B::Error: 'static,
{
    while !app.quit {
        let Some(event) = rx.recv().ok() else {
            break;
        };
        app.handle(event);
        // 合并积压事件，只重绘一次。
        while let Ok(event) = rx.try_recv() {
            app.handle(event);
        }
        if app.quit {
            break;
        }
        if app.dirty {
            terminal.draw(|frame| render::render(frame, &app))?;
            app.dirty = false;
        }
    }
    let _ = app.service.shutdown(Duration::from_secs(2));
    Ok(())
}

/// 阻断错误屏的按键结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FatalAction {
    /// 退出。
    Quit,
    /// 重置缓存后重试打开。
    Recover,
}

/// 渲染阻断错误屏：说明、建议与按键提示。不构造 App，可由测试直接调用。
pub fn render_fatal_frame(frame: &mut ratatui::Frame<'_>, message: &str, recoverable: bool) {
    let hint = if recoverable {
        strings::FATAL_HINT
    } else {
        strings::FATAL_QUIT_HINT
    };
    let text = format!(
        "{}\n\n{}\n\n{}\n\n{}",
        strings::FATAL_TITLE,
        message,
        strings::FATAL_ADVICE,
        hint
    );
    frame.render_widget(ratatui::widgets::Paragraph::new(text), frame.area());
}

/// 阻断错误屏的按键映射；不可恢复时 `r` 不触发恢复。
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

/// 渲染阻断错误屏并等待按键；这一屏只响应恢复与退出。
pub fn run_fatal_screen(
    message: &str,
    recoverable: bool,
) -> Result<FatalAction, Box<dyn std::error::Error>> {
    let mut output = stdout();
    enable_raw_mode()?;
    execute!(output, EnterAlternateScreen)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(output))?;
    let action = loop {
        terminal.draw(|frame| render_fatal_frame(frame, message, recoverable))?;
        if let crossterm::event::Event::Key(key) = crossterm::event::read()? {
            if let Some(action) = fatal_action_for_key(key, recoverable) {
                break action;
            }
        }
    };
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    Ok(action)
}

/// 供快照测试渲染一帧，不依赖真实终端。
pub fn render_for_test(frame: &mut ratatui::Frame<'_>, app: &App) {
    render::render(frame, app);
}

/// 安装 panic hook，保证退出前恢复终端。
pub fn install_panic_hook() {
    let original = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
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
        // 服务持有扫描事件发送端：旧实现会卡在桥接线程的 recv() 上。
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
