//! Scan coordinator: at most one scan per watched directory at a time; it serializes the queue and aggregates events.

use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::domain::{CancelToken, ProgressSnapshot, ScanScope, WatchId};

use super::ServiceError;
use super::views::CommitSummary;

/// Scan events sent to the UI or CLI event channel.
#[derive(Clone, Debug)]
pub enum ScanEvent {
    /// Progress update.
    Progress {
        /// Watched directory.
        watch_id: WatchId,
        /// Progress snapshot.
        progress: ProgressSnapshot,
    },
    /// A scan has finished. Errors are converted to strings because events are display-only; callers needing typed errors should use `scan_blocking`.
    Finished {
        /// Watched directory.
        watch_id: WatchId,
        /// Result.
        result: Result<CommitSummary, String>,
    },
}

/// Supplies the watched directories to enqueue on each scheduled refresh.
pub type WatchProvider = Arc<dyn Fn() -> Vec<WatchId> + Send + Sync>;

/// Contract for running actual scans, provided by `AppService` and replaceable with test doubles.
pub trait ScanExecutor: Send + Sync {
    /// Run one scan task.
    fn execute(
        &self,
        watch_id: &WatchId,
        scope: &ScanScope,
        cancel: &CancelToken,
        emit: &dyn Fn(ProgressSnapshot),
    ) -> Result<CommitSummary, ServiceError>;
}

#[derive(Default)]
struct State {
    queue: VecDeque<(WatchId, ScanScope)>,
    active: Option<(WatchId, CancelToken, Instant)>,
    progress: Vec<(WatchId, ProgressSnapshot)>,
    queued_or_running: HashSet<WatchId>,
    queued_count: u64,
}

/// Scan coordinator. Cloneable and shareable across threads.
///
/// `queued_count` is an internal test hook and is deliberately not part of the public API:
///
/// ```compile_fail
/// use dirscope_core::service::coordinator::ScanCoordinator;
/// fn probe(coordinator: &ScanCoordinator) -> u64 { coordinator.queued_count() }
/// ```
#[derive(Clone)]
pub struct ScanCoordinator {
    state: Arc<(Mutex<State>, Condvar)>,
    executor: Arc<dyn ScanExecutor>,
    subscribers: Arc<Mutex<Vec<Sender<ScanEvent>>>>,
    stop: Arc<AtomicBool>,
    worker: Arc<Mutex<Option<JoinHandle<()>>>>,
    scheduler: Arc<Mutex<Option<JoinHandle<()>>>>,
    /// Test-only gates to hold an enqueue between its early stop check and the state lock.
    #[cfg(test)]
    enqueue_gate: Option<(TestGate, TestGate)>,
}

#[cfg(test)]
type TestGate = Arc<(Mutex<bool>, Condvar)>;

fn join_until(handle: Option<JoinHandle<()>>, deadline: Instant) -> bool {
    let Some(handle) = handle else {
        return true;
    };
    while Instant::now() < deadline {
        if handle.is_finished() {
            let _ = handle.join();
            return true;
        }
        thread::sleep(
            Duration::from_millis(5).min(deadline.saturating_duration_since(Instant::now())),
        );
    }
    false
}

impl ScanCoordinator {
    /// Construct a coordinator.
    pub fn new(executor: Arc<dyn ScanExecutor>) -> Self {
        Self {
            state: Arc::new((Mutex::new(State::default()), Condvar::new())),
            executor,
            subscribers: Arc::new(Mutex::new(Vec::new())),
            stop: Arc::new(AtomicBool::new(false)),
            worker: Arc::new(Mutex::new(None)),
            scheduler: Arc::new(Mutex::new(None)),
            #[cfg(test)]
            enqueue_gate: None,
        }
    }

    /// Start periodic full scans. Repeated calls have no effect; shutdown stops the timer.
    pub fn start_refresh(&self, provider: WatchProvider, interval: Duration) {
        if interval.is_zero() || self.stop.load(Ordering::SeqCst) {
            return;
        }
        let mut scheduler = self
            .scheduler
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if scheduler.is_some() {
            return;
        }
        let coordinator = self.clone();
        *scheduler = Some(thread::spawn(move || {
            coordinator.run_scheduler(provider, interval)
        }));
    }

    /// Subscribe to scan events.
    pub fn subscribe(&self) -> Receiver<ScanEvent> {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut subscribers = self.subscribers.lock().unwrap_or_else(|e| e.into_inner());
        subscribers.push(tx);
        rx
    }

    fn emit(&self, event: ScanEvent) {
        let mut subscribers = self.subscribers.lock().unwrap_or_else(|e| e.into_inner());
        subscribers.retain(|tx| tx.send(event.clone()).is_ok());
    }

    /// Enqueue a scan task.
    pub fn enqueue(&self, watch_id: WatchId, scope: ScanScope) -> Result<(), ServiceError> {
        if self.stop.load(Ordering::SeqCst) {
            return Err(ServiceError::Message(
                "coordinator is shutting down".to_owned(),
            ));
        }
        #[cfg(test)]
        if let Some((checked, proceed)) = &self.enqueue_gate {
            {
                let (lock, cvar) = &**checked;
                let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                *guard = true;
                cvar.notify_all();
            }
            let (lock, cvar) = &**proceed;
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            while !*guard {
                guard = cvar.wait(guard).unwrap_or_else(|e| e.into_inner());
            }
        }
        let (lock, condvar) = &*self.state;
        let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
        // `stop` can be set between the early check and acquiring the lock; recheck here so an
        // enqueue racing shutdown cannot leave a task queued after `cancel_all` has drained it.
        if self.stop.load(Ordering::SeqCst) {
            return Err(ServiceError::Message(
                "coordinator is shutting down".to_owned(),
            ));
        }
        if state.queued_or_running.contains(&watch_id) {
            return Err(ServiceError::AlreadyScanning(watch_id));
        }
        state.queued_or_running.insert(watch_id.clone());
        state.queue.push_back((watch_id, scope));
        state.queued_count += 1;
        drop(state);
        condvar.notify_all();
        self.ensure_worker();
        Ok(())
    }

    /// Cancel a task: remove queued tasks directly, or set the cancel flag if it is running.
    pub fn cancel(&self, watch_id: &WatchId) -> bool {
        let (lock, condvar) = &*self.state;
        let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(index) = state.queue.iter().position(|(id, _)| id == watch_id)
            && let Some((id, _)) = state.queue.remove(index)
        {
            state.queued_or_running.remove(&id);
            self.emit(ScanEvent::Finished {
                watch_id: id,
                result: Err("scan cancelled".to_owned()),
            });
            drop(state);
            condvar.notify_all();
            return true;
        }
        if let Some((id, token, _)) = &state.active
            && id == watch_id
        {
            token.cancel();
            return true;
        }
        false
    }

    /// Cancel all tasks.
    pub fn cancel_all(&self) {
        let (lock, _) = &*self.state;
        let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
        let queued: Vec<WatchId> = state.queue.drain(..).map(|(id, _)| id).collect();
        for id in &queued {
            state.queued_or_running.remove(id);
        }
        let active_token = state.active.as_ref().map(|(_, token, _)| token.clone());
        drop(state);
        for id in &queued {
            self.emit(ScanEvent::Finished {
                watch_id: id.clone(),
                result: Err("scan cancelled".to_owned()),
            });
        }
        if let Some(token) = active_token {
            token.cancel();
        }
    }

    /// Whether a watched directory is currently running a scan; excludes tasks that are queued but not started.
    pub fn is_running(&self, watch_id: &WatchId) -> bool {
        let (lock, _) = &*self.state;
        let state = lock.lock().unwrap_or_else(|e| e.into_inner());
        state
            .active
            .as_ref()
            .is_some_and(|(id, _, _)| id == watch_id)
    }

    /// Currently running or queued tasks and their progress.
    pub fn active_scans(&self) -> Vec<(WatchId, Option<ProgressSnapshot>)> {
        let (lock, _) = &*self.state;
        let state = lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut result: Vec<(WatchId, Option<ProgressSnapshot>)> = Vec::new();
        if let Some((id, _, _)) = &state.active {
            let progress = state
                .progress
                .iter()
                .find(|(watch_id, _)| watch_id == id)
                .map(|(_, progress)| progress.clone());
            result.push((id.clone(), progress));
        }
        for (id, _) in &state.queue {
            result.push((id.clone(), None));
        }
        result
    }

    /// Wait until both the queue and running tasks are empty, up to `timeout`. Returns false on timeout.
    pub fn wait_for_idle(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            {
                let (lock, _) = &*self.state;
                let state = lock.lock().unwrap_or_else(|e| e.into_inner());
                if state.active.is_none() && state.queue.is_empty() {
                    return true;
                }
            }
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Stop the scheduling thread, waiting up to `timeout` in total. Returns false on timeout.
    pub fn shutdown(&self, timeout: Duration) -> bool {
        let (lock, condvar) = &*self.state;
        {
            // Set the flag and drain the queue in one critical section so a racing enqueue can
            // never insert a task after `cancel_all` has finished.
            let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
            self.stop.store(true, Ordering::SeqCst);
            let queued: Vec<WatchId> = state.queue.drain(..).map(|(id, _)| id).collect();
            for id in &queued {
                state.queued_or_running.remove(id);
            }
            drop(state);
            for id in &queued {
                self.emit(ScanEvent::Finished {
                    watch_id: id.clone(),
                    result: Err("scan cancelled".to_owned()),
                });
            }
        }
        if let Some((_, token, _)) = self
            .state
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .active
            .as_ref()
        {
            token.cancel();
        }
        condvar.notify_all();
        let worker = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take();
        let scheduler = self
            .scheduler
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        // One shared deadline: a slow worker cannot hand the scheduler a fresh full timeout.
        // One shared deadline: a slow worker cannot hand the scheduler a fresh full timeout.
        let deadline = Instant::now() + timeout;
        let worker_ok = join_until(worker, deadline);
        let scheduler_ok = join_until(scheduler, deadline);
        worker_ok && scheduler_ok
    }

    /// Total number of enqueued tasks, for test assertions.
    #[cfg(test)]
    pub(crate) fn queued_count(&self) -> u64 {
        let (lock, _) = &*self.state;
        let state = lock.lock().unwrap_or_else(|e| e.into_inner());
        state.queued_count
    }

    fn ensure_worker(&self) {
        let mut worker = self.worker.lock().unwrap_or_else(|e| e.into_inner());
        if worker.as_ref().is_some_and(|handle| !handle.is_finished()) {
            return;
        }
        let coordinator = self.clone();
        let handle = thread::spawn(move || coordinator.run_loop());
        *worker = Some(handle);
    }

    /// Wake on the shared condition variable so shutdown is immediate, then enqueue a full scan
    /// for each watched directory. Duplicate enqueues are rejected by `enqueue` itself.
    fn run_scheduler(&self, provider: WatchProvider, interval: Duration) {
        let mut next = Instant::now() + interval;
        loop {
            {
                let (lock, condvar) = &*self.state;
                let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                while !self.stop.load(Ordering::SeqCst) {
                    let now = Instant::now();
                    if now >= next {
                        break;
                    }
                    let (waiting, _) = condvar
                        .wait_timeout(guard, next - now)
                        .unwrap_or_else(|e| e.into_inner());
                    guard = waiting;
                }
                if self.stop.load(Ordering::SeqCst) {
                    return;
                }
                next = Instant::now() + interval;
            }
            for id in provider() {
                let _ = self.enqueue(id, ScanScope::Full);
            }
        }
    }

    fn run_loop(&self) {
        loop {
            if self.stop.load(Ordering::SeqCst) {
                return;
            }
            let task = {
                let (lock, _) = &*self.state;
                let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
                // Once the queue drains, the worker exits; a later enqueue starts a new one instead of staying alive until process exit.
                if self.stop.load(Ordering::SeqCst) || state.queue.is_empty() {
                    return;
                }
                state.queue.pop_front()
            };
            let Some((watch_id, scope)) = task else {
                continue;
            };
            let token = CancelToken::new();
            {
                let (lock, _) = &*self.state;
                let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
                state.active = Some((watch_id.clone(), token.clone(), Instant::now()));
            }
            let coordinator = self.clone();
            let watch_for_emit = watch_id.clone();
            let executed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.executor
                    .execute(&watch_id, &scope, &token, &|progress| {
                        coordinator.record_progress(watch_for_emit.clone(), progress);
                    })
            }));
            // An executor panic must not leave a directory stuck as "scanning"; convert it to a failure and clean up as usual.
            let mut result = executed.unwrap_or_else(|_| {
                Err(ServiceError::Message("scan executor panicked".to_owned()))
            });
            // D-2: a cancel request arriving after the executor returned but before publication
            // must not be reported as a successful finish.
            if token.is_set() && result.is_ok() {
                result = Err(ServiceError::Cancelled);
            }
            {
                let (lock, _) = &*self.state;
                let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
                state.active = None;
                state.queued_or_running.remove(&watch_id);
                state.progress.retain(|(id, _)| id != &watch_id);
            }
            self.emit(ScanEvent::Finished {
                watch_id: watch_id.clone(),
                result: result.map_err(|error| error.to_string()),
            });
        }
    }

    fn record_progress(&self, watch_id: WatchId, progress: ProgressSnapshot) {
        {
            let (lock, _) = &*self.state;
            let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
            state.progress.retain(|(id, _)| id != &watch_id);
            state.progress.push((watch_id.clone(), progress.clone()));
        }
        self.emit(ScanEvent::Progress { watch_id, progress });
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;

    struct NoopExecutor;

    impl ScanExecutor for NoopExecutor {
        fn execute(
            &self,
            _watch_id: &WatchId,
            _scope: &ScanScope,
            _cancel: &CancelToken,
            _emit: &dyn Fn(ProgressSnapshot),
        ) -> Result<CommitSummary, ServiceError> {
            Err(ServiceError::Message("noop executor".to_owned()))
        }
    }

    struct PanicExecutor;

    impl ScanExecutor for PanicExecutor {
        fn execute(
            &self,
            _watch_id: &WatchId,
            _scope: &ScanScope,
            _cancel: &CancelToken,
            _emit: &dyn Fn(ProgressSnapshot),
        ) -> Result<CommitSummary, ServiceError> {
            panic!("executor blew up");
        }
    }

    struct BlockingExecutor {
        gate: Arc<(Mutex<(bool, bool)>, Condvar)>,
    }

    impl ScanExecutor for BlockingExecutor {
        fn execute(
            &self,
            _watch_id: &WatchId,
            _scope: &ScanScope,
            _cancel: &CancelToken,
            _emit: &dyn Fn(ProgressSnapshot),
        ) -> Result<CommitSummary, ServiceError> {
            let (lock, cvar) = &*self.gate;
            let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
            state.0 = true;
            cvar.notify_all();
            while !state.1 {
                state = cvar.wait(state).unwrap_or_else(|e| e.into_inner());
            }
            Err(ServiceError::Cancelled)
        }
    }

    #[test]
    fn shutdown_returns_false_within_timeout_when_worker_is_stuck() {
        let gate = Arc::new((Mutex::new((false, false)), Condvar::new()));
        let coordinator = ScanCoordinator::new(Arc::new(BlockingExecutor {
            gate: Arc::clone(&gate),
        }));
        coordinator
            .enqueue(WatchId::new(), ScanScope::Full)
            .expect("enqueue");
        {
            let (lock, cvar) = &*gate;
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            while !guard.0 {
                guard = cvar.wait(guard).unwrap_or_else(|e| e.into_inner());
            }
        }
        let begin = Instant::now();
        assert!(!coordinator.shutdown(Duration::from_millis(50)));
        assert!(
            begin.elapsed() < Duration::from_millis(500),
            "shutdown must not wait beyond its timeout"
        );
        let (lock, cvar) = &*gate;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        guard.1 = true;
        cvar.notify_all();
    }

    fn wait_for_flag(gate: &Arc<(Mutex<bool>, Condvar)>) {
        let (lock, cvar) = &**gate;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        while !*guard {
            guard = cvar.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn open_gate(gate: &Arc<(Mutex<bool>, Condvar)>) {
        let (lock, cvar) = &**gate;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        *guard = true;
        cvar.notify_all();
    }

    #[test]
    fn enqueue_racing_shutdown_leaves_no_queued_task() {
        let mut coordinator = ScanCoordinator::new(Arc::new(NoopExecutor));
        let checked = Arc::new((Mutex::new(false), Condvar::new()));
        let proceed = Arc::new((Mutex::new(false), Condvar::new()));
        coordinator.enqueue_gate = Some((Arc::clone(&checked), Arc::clone(&proceed)));
        let watch = WatchId::new();
        let racing = coordinator.clone();
        let handle = thread::spawn(move || racing.enqueue(watch, ScanScope::Full));
        // The enqueue thread has passed its early stop check. Shut down (which drains the queue)
        // before allowing it to acquire the state lock.
        wait_for_flag(&checked);
        assert!(coordinator.shutdown(Duration::from_millis(100)));
        open_gate(&proceed);
        let result = handle.join().expect("enqueue thread");
        assert!(
            matches!(result, Err(ServiceError::Message(_))),
            "enqueue during shutdown must be rejected, got {result:?}"
        );
        assert!(
            coordinator.active_scans().is_empty(),
            "no task may stay queued after shutdown"
        );
    }

    #[test]
    fn coordinator_rejects_enqueue_after_shutdown() {
        let coordinator = ScanCoordinator::new(Arc::new(NoopExecutor));
        assert!(coordinator.shutdown(Duration::from_secs(1)));
        let result = coordinator.enqueue(WatchId::new(), ScanScope::Full);
        assert!(
            matches!(result, Err(ServiceError::Message(_))),
            "shutdown must reject new work, got {result:?}"
        );
    }

    #[test]
    fn coordinator_worker_exits_after_queue_drains() {
        let coordinator = ScanCoordinator::new(Arc::new(NoopExecutor));
        let rx = coordinator.subscribe();
        coordinator
            .enqueue(WatchId::new(), ScanScope::Full)
            .expect("enqueue");
        let _ = rx
            .recv_timeout(Duration::from_secs(1))
            .expect("finished event");
        let worker = coordinator
            .worker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .expect("worker handle");
        for _ in 0..100 {
            if worker.is_finished() {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            worker.is_finished(),
            "worker must exit once the queue is empty"
        );
    }

    #[test]
    fn refresh_timer_enqueues_and_stops_on_shutdown() {
        let coordinator = ScanCoordinator::new(Arc::new(NoopExecutor));
        let id = WatchId::new();
        let provider: WatchProvider = Arc::new(move || vec![id.clone()]);
        coordinator.start_refresh(provider, Duration::from_millis(40));

        let deadline = Instant::now() + Duration::from_secs(2);
        while coordinator.queued_count() < 2 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(
            coordinator.queued_count() >= 2,
            "timer must enqueue repeatedly"
        );

        assert!(coordinator.shutdown(Duration::from_secs(1)));
        let stopped_at = coordinator.queued_count();
        thread::sleep(Duration::from_millis(100));
        assert_eq!(coordinator.queued_count(), stopped_at, "timer must stop");
    }

    /// Executor that cancels its token and still returns success, simulating a late cancel.
    struct LateCancelExecutor;

    impl ScanExecutor for LateCancelExecutor {
        fn execute(
            &self,
            watch_id: &WatchId,
            _scope: &ScanScope,
            cancel: &CancelToken,
            _emit: &dyn Fn(ProgressSnapshot),
        ) -> Result<CommitSummary, ServiceError> {
            cancel.cancel();
            Ok(CommitSummary {
                scan_id: 1,
                watch_id: watch_id.clone(),
                status: crate::domain::ScanState::Complete,
                scope: ScanScope::Full,
                totals: crate::domain::DirTotals::default(),
                errors_total: 0,
                duration: Duration::ZERO,
            })
        }
    }

    #[test]
    fn late_cancel_is_not_reported_as_finished_success() {
        let coordinator = ScanCoordinator::new(Arc::new(LateCancelExecutor));
        let rx = coordinator.subscribe();
        coordinator
            .enqueue(WatchId::new(), ScanScope::Full)
            .expect("enqueue");
        let event = rx
            .recv_timeout(Duration::from_secs(1))
            .expect("finished event");
        assert!(
            matches!(event, ScanEvent::Finished { result: Err(_), .. }),
            "late cancel must not publish a successful finish: {event:?}"
        );
        coordinator.shutdown(Duration::from_secs(1));
    }

    #[test]
    fn shutdown_uses_one_deadline_for_worker_and_scheduler() {
        let gate = Arc::new((Mutex::new((false, false)), Condvar::new()));
        let provider_gate = Arc::new((Mutex::new(false), Condvar::new()));
        let provider_entered = Arc::new((Mutex::new(false), Condvar::new()));
        let coordinator = ScanCoordinator::new(Arc::new(BlockingExecutor {
            gate: Arc::clone(&gate),
        }));
        let provider: WatchProvider = {
            let provider_gate = Arc::clone(&provider_gate);
            let provider_entered = Arc::clone(&provider_entered);
            Arc::new(move || {
                {
                    let (lock, cvar) = &*provider_entered;
                    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                    *guard = true;
                    cvar.notify_all();
                }
                let (lock, cvar) = &*provider_gate;
                let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                while !*guard {
                    guard = cvar.wait(guard).unwrap_or_else(|e| e.into_inner());
                }
                Vec::new()
            })
        };
        coordinator.start_refresh(provider, Duration::from_millis(5));
        coordinator
            .enqueue(WatchId::new(), ScanScope::Full)
            .expect("enqueue");
        {
            let (lock, cvar) = &*gate;
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            while !guard.0 {
                guard = cvar.wait(guard).unwrap_or_else(|e| e.into_inner());
            }
        }
        wait_for_flag(&provider_entered);
        let begin = Instant::now();
        assert!(!coordinator.shutdown(Duration::from_millis(100)));
        assert!(
            begin.elapsed() < Duration::from_millis(180),
            "shutdown must share one deadline, took {:?}",
            begin.elapsed()
        );
        {
            let (lock, cvar) = &*gate;
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            guard.1 = true;
            cvar.notify_all();
        }
        // Keep the provider blocked until after shutdown returns so the scheduler is stuck too.
        drop(provider_gate);
    }

    #[test]
    fn coordinator_recovers_from_executor_panic() {
        let coordinator = ScanCoordinator::new(Arc::new(PanicExecutor));
        let rx = coordinator.subscribe();
        let id = WatchId::new();
        coordinator
            .enqueue(id.clone(), ScanScope::Full)
            .expect("enqueue");
        let event = rx
            .recv_timeout(Duration::from_secs(1))
            .expect("finished event after panic");
        assert!(
            matches!(event, ScanEvent::Finished { result: Err(_), .. }),
            "a panic must be reported as a failed scan"
        );
        let again = coordinator.enqueue(id, ScanScope::Full);
        assert!(
            again.is_ok(),
            "a panicked executor must not leave the watch stuck: {again:?}"
        );
        coordinator.shutdown(Duration::from_secs(1));
    }
}
