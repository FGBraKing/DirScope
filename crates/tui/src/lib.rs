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
use std::sync::mpsc;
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
    let _theme = theme::Theme::new(color);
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
    let app = App::new(service.clone(), (size.width, size.height));

    let (tx, rx) = mpsc::channel::<UiEvent>();
    let input = spawn_input_thread(tx.clone());
    let scan_rx = service.subscribe();
    let scan = spawn_scan_bridge(scan_rx, tx.clone());

    let result = event_loop(&mut terminal, app, rx);
    let _ = tx.send(UiEvent::Tick);
    let _ = input.join();
    let _ = scan.join();

    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        crossterm::event::DisableBracketedPaste
    )?;
    terminal.show_cursor()?;
    result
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
