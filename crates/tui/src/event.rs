//! 界面事件与输入线程。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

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
///
/// `stop` 置位后最迟 200 ms 内退出，不依赖通道关闭。
pub fn spawn_input_thread(
    tx: Sender<UiEvent>,
    stop: Arc<AtomicBool>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut last_tick = Instant::now();
        loop {
            if stop.load(Ordering::SeqCst) {
                break;
            }
            match crossterm::event::poll(Duration::from_millis(200)) {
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
                    if last_tick.elapsed() >= Duration::from_secs(1)
                        && tx.send(UiEvent::Tick).is_err()
                    {
                        break;
                    }
                    last_tick = Instant::now();
                }
                Err(_) => break,
            }
        }
    })
}

/// 把扫描事件桥接到界面事件通道。
///
/// `stop` 置位后立即退出。不能等 `rx` 关闭：发送端由服务持有，
/// 而服务要等界面线程结束后才会释放。
pub fn spawn_scan_bridge(
    rx: Receiver<ScanEvent>,
    tx: Sender<UiEvent>,
    stop: Arc<AtomicBool>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        loop {
            if stop.load(Ordering::SeqCst) {
                break;
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(event) => {
                    if tx.send(UiEvent::Scan(event)).is_err() {
                        break;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used)]

    use super::*;
    use std::sync::mpsc;
    use std::thread;

    #[test]
    fn scan_bridge_stops_within_a_second_while_sender_is_held() {
        // 持有扫描事件的发送端，模拟服务仍然存活；等待通道关闭的实现会挂在这里。
        let (_held_tx, scan_rx) = mpsc::channel::<ScanEvent>();
        let (ui_tx, _ui_rx) = mpsc::channel::<UiEvent>();
        let stop = Arc::new(AtomicBool::new(false));
        let handle = spawn_scan_bridge(scan_rx, ui_tx, Arc::clone(&stop));
        thread::sleep(Duration::from_millis(50));
        stop.store(true, Ordering::SeqCst);

        let (done_tx, done_rx) = mpsc::channel::<()>();
        thread::spawn(move || {
            let _ = handle.join();
            let _ = done_tx.send(());
        });
        done_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("scan bridge must stop within 1s");
    }
}
