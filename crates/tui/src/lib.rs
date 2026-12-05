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

/// 渲染阻断错误界面，不构造 App。
pub fn render_fatal(message: &str) -> Result<(), Box<dyn std::error::Error>> {
    let mut output = stdout();
    enable_raw_mode()?;
    execute!(output, EnterAlternateScreen)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(output))?;
    terminal.draw(|frame| {
        let area = frame.area();
        let text = format!("{}: {}", strings::FATAL_TITLE, message);
        frame.render_widget(ratatui::widgets::Paragraph::new(text), area);
    })?;
    // 等待任意按键后恢复终端。
    let _ = crossterm::event::read();
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    Ok(())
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
