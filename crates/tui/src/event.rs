//! 界面事件与输入线程。

use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

use dirscope_core::service::ScanEvent;

/// 界面事件。主线程是唯一消费者。
pub enum UiEvent {
    /// 按键。
    Key(crossterm::event::KeyEvent),
    /// 粘贴文本。
    Paste(String),
    /// 终端尺寸变化。
    Resize(u16, u16),
    /// 每秒一次的时钟事件。
    Tick,
    /// 扫描事件。
    Scan(ScanEvent),
}

/// 启动输入线程，把按键、粘贴与尺寸变化送进通道；空闲时每秒发一次 Tick。
pub fn spawn_input_thread(tx: Sender<UiEvent>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        loop {
            match crossterm::event::poll(Duration::from_secs(1)) {
                Ok(true) => match crossterm::event::read() {
                    Ok(crossterm::event::Event::Key(key)) => {
                        if tx.send(UiEvent::Key(key)).is_err() {
                            break;
                        }
                    }
                    Ok(crossterm::event::Event::Paste(text)) => {
                        if tx.send(UiEvent::Paste(text)).is_err() {
                            break;
                        }
                    }
                    Ok(crossterm::event::Event::Resize(width, height)) => {
                        if tx.send(UiEvent::Resize(width, height)).is_err() {
                            break;
                        }
                    }
                    Ok(_) => {}
                    Err(_) => break,
                },
                Ok(false) => {
                    if tx.send(UiEvent::Tick).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    })
}

/// 把扫描事件桥接到界面事件通道。
pub fn spawn_scan_bridge(
    rx: Receiver<ScanEvent>,
    tx: Sender<UiEvent>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        while let Ok(event) = rx.recv() {
            if tx.send(UiEvent::Scan(event)).is_err() {
                break;
            }
        }
    })
}
