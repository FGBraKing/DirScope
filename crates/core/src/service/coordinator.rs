//! 扫描协调器：同一监控目录同一时刻只有一个扫描，把队列串行化并汇聚事件。

use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::domain::{ProgressSnapshot, ScanScope, WatchId};

use super::ServiceError;
use super::views::CommitSummary;

/// 扫描事件，发往界面或命令行的事件通道。
#[derive(Clone, Debug)]
pub enum ScanEvent {
    /// 进度更新。
    Progress {
        /// 监控目录。
        watch_id: WatchId,
        /// 进度快照。
        progress: ProgressSnapshot,
    },
    /// 一次扫描结束。错误转成字符串，事件只用于展示；需要类型的调用方用 `scan_blocking`。
    Finished {
        /// 监控目录。
        watch_id: WatchId,
        /// 结果。
        result: Result<CommitSummary, String>,
    },
}

/// 执行实际扫描的契约，由 `AppService` 提供，测试可替换为替身。
pub trait ScanExecutor: Send + Sync {
    /// 执行一个扫描任务。
    fn execute(
        &self,
        watch_id: &WatchId,
        scope: &ScanScope,
        cancel: &CancelTokenHandle,
        emit: &dyn Fn(ProgressSnapshot),
    ) -> Result<CommitSummary, ServiceError>;
}

/// 传给执行器的取消句柄。
#[derive(Clone, Debug, Default)]
pub struct CancelTokenHandle(Arc<AtomicBool>);

impl CancelTokenHandle {
    /// 请求取消。
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// 是否已取消。
    pub fn is_set(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

#[derive(Default)]
struct State {
    queue: VecDeque<(WatchId, ScanScope)>,
    active: Option<(WatchId, CancelTokenHandle, Instant)>,
    progress: Vec<(WatchId, ProgressSnapshot)>,
    queued_or_running: HashSet<WatchId>,
    queued_count: u64,
}

/// 扫描协调器。可克隆，跨线程共享。
#[derive(Clone)]
pub struct ScanCoordinator {
    state: Arc<(Mutex<State>, Condvar)>,
    executor: Arc<dyn ScanExecutor>,
    subscribers: Arc<Mutex<Vec<Sender<ScanEvent>>>>,
    stop: Arc<AtomicBool>,
    worker: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl ScanCoordinator {
    /// 构造协调器。
    pub fn new(executor: Arc<dyn ScanExecutor>) -> Self {
        Self {
            state: Arc::new((Mutex::new(State::default()), Condvar::new())),
            executor,
            subscribers: Arc::new(Mutex::new(Vec::new())),
            stop: Arc::new(AtomicBool::new(false)),
            worker: Arc::new(Mutex::new(None)),
        }
    }

    /// 订阅扫描事件。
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

    /// 入队一个扫描任务。
    pub fn enqueue(&self, watch_id: WatchId, scope: ScanScope) -> Result<(), ServiceError> {
        let (lock, condvar) = &*self.state;
        let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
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

    /// 取消一个任务：队列里的直接移除，正在执行的置取消标志。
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

    /// 取消全部任务。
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

    /// 当前正在扫描或已入队的任务及其进度。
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

    /// 停止调度线程，最多等待 `timeout`。超时返回 false。
    pub fn shutdown(&self, timeout: Duration) -> bool {
        self.stop.store(true, Ordering::SeqCst);
        self.cancel_all();
        let (_, condvar) = &*self.state;
        condvar.notify_all();
        let worker = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take();
        match worker {
            Some(handle) => {
                let deadline = Instant::now() + timeout;
                while Instant::now() < deadline {
                    if handle.is_finished() {
                        let _ = handle.join();
                        return true;
                    }
                    thread::sleep(Duration::from_millis(5));
                }
                false
            }
            None => true,
        }
    }

    /// 累计入队的任务数，供测试断言。
    pub fn queued_count(&self) -> u64 {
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

    fn run_loop(&self) {
        loop {
            if self.stop.load(Ordering::SeqCst) {
                return;
            }
            let task = {
                let (lock, condvar) = &*self.state;
                let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
                while state.queue.is_empty() && !self.stop.load(Ordering::SeqCst) {
                    state = condvar.wait(state).unwrap_or_else(|e| e.into_inner());
                }
                if self.stop.load(Ordering::SeqCst) {
                    return;
                }
                state.queue.pop_front()
            };
            let Some((watch_id, scope)) = task else {
                continue;
            };
            let token = CancelTokenHandle::default();
            {
                let (lock, _) = &*self.state;
                let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
                state.active = Some((watch_id.clone(), token.clone(), Instant::now()));
            }
            let coordinator = self.clone();
            let watch_for_emit = watch_id.clone();
            let result = self
                .executor
                .execute(&watch_id, &scope, &token, &|progress| {
                    coordinator.record_progress(watch_for_emit.clone(), progress);
                });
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
