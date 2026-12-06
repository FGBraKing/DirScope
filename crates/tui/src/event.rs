//! UI events and input threads.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use dirscope_core::service::ScanEvent;

/// UI events. The main thread is the only consumer.
pub enum UiEvent {
    /// Key press.
    Key(crossterm::event::KeyEvent),
    /// Pasted text.
    Paste(String),
    /// Terminal resize.
    Resize(u16, u16),
    /// Clock event emitted once per second.
    Tick,
    /// Scan event.
    Scan(ScanEvent),
    /// Result of the integrity check deferred until after the first frame.
    Integrity(Result<(), IntegrityFailure>),
    /// The input thread stopped after a terminal error; the main loop must not wait forever.
    InputFailed(String),
}

/// A deferred integrity failure, with enough context to decide whether recovery is possible.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntegrityFailure {
    /// Human-readable reason.
    pub message: String,
    /// Whether a cache reset can repair it.
    pub recoverable: bool,
}

/// Spawns the input thread, sending key presses, pastes, and resizes to the channel; emits a Tick every second while idle.
///
/// Exits within 200 ms at the latest after `stop` is set, without relying on channel closure.
pub fn spawn_input_thread(
    tx: Sender<UiEvent>,
    stop: Arc<AtomicBool>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        input_loop(tx, stop, crossterm::event::poll, crossterm::event::read);
    })
}

/// The input loop with injectable terminal functions, so a poll/read failure can be reproduced
/// deterministically. On an error it emits `InputFailed` before exiting; the sender is still held
/// by the service, so channel closure alone would never wake the main loop.
fn input_loop<P, R>(tx: Sender<UiEvent>, stop: Arc<AtomicBool>, mut poll: P, mut read: R)
where
    P: FnMut(Duration) -> std::io::Result<bool>,
    R: FnMut() -> std::io::Result<crossterm::event::Event>,
{
    let mut last_tick = Instant::now();
    loop {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        match poll(Duration::from_millis(200)) {
            Ok(true) => match read() {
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
                Err(error) => {
                    let _ = tx.send(UiEvent::InputFailed(format!(
                        "terminal read failed: {error}"
                    )));
                    break;
                }
            },
            Ok(false) => {
                if last_tick.elapsed() >= Duration::from_secs(1) && tx.send(UiEvent::Tick).is_err()
                {
                    break;
                }
                last_tick = Instant::now();
            }
            Err(error) => {
                let _ = tx.send(UiEvent::InputFailed(format!(
                    "terminal poll failed: {error}"
                )));
                break;
            }
        }
    }
}

/// Bridges scan events to the UI event channel.
///
/// Exits immediately once `stop` is set. It cannot wait for `rx` to close: the sender is held by the service,
/// which releases it only after the UI thread exits.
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
    fn input_thread_reports_poll_failure_before_exiting() {
        let (tx, rx) = mpsc::channel::<UiEvent>();
        let stop = Arc::new(AtomicBool::new(false));
        let poll_error = |_| Err(std::io::Error::other("injected poll failure"));
        let read_ok = || {
            Ok(crossterm::event::Event::Key(
                crossterm::event::KeyEvent::new(
                    crossterm::event::KeyCode::Char('x'),
                    crossterm::event::KeyModifiers::empty(),
                ),
            ))
        };
        input_loop(tx, stop, poll_error, read_ok);

        match rx.try_recv() {
            Ok(UiEvent::InputFailed(reason)) => {
                assert!(reason.contains("poll failed"), "{reason}");
            }
            _ => panic!("input failure must be reported explicitly"),
        }
    }

    #[test]
    fn input_thread_reports_read_failure_before_exiting() {
        let (tx, rx) = mpsc::channel::<UiEvent>();
        let stop = Arc::new(AtomicBool::new(false));
        let poll_ok = |_| Ok(true);
        let read_error = || Err(std::io::Error::other("injected read failure"));
        input_loop(tx, stop, poll_ok, read_error);

        match rx.try_recv() {
            Ok(UiEvent::InputFailed(reason)) => {
                assert!(reason.contains("read failed"), "{reason}");
            }
            _ => panic!("input failure must be reported explicitly"),
        }
    }

    #[test]
    fn scan_bridge_stops_within_a_second_while_sender_is_held() {
        // Holds the scan-event sender to simulate a live service; an implementation waiting for channel closure would hang here.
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
