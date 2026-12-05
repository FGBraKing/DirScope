//! 应用服务的公开用例。

use std::sync::{Arc, RwLock};
use std::time::Duration;

use super::coordinator::{ScanCoordinator, ScanEvent};
use super::inner::Inner;
use super::views::{CommitSummary, WatchDetails};
use super::{
    AppPaths, Clock, DisplayPreferences, RunOverrides, ServiceError, SystemClock, WatchlistError,
};
use crate::config::ConfigWarning;
use crate::config::app_config::load_config_file;
use crate::config::input_path::{PathCheck, check_path as check_input_path, normalize};
use crate::config::paths::ensure_data_dir;
use crate::config::watchlist_file::load_watchlist;
use crate::domain::{
    CancelToken, DisplayStatus, ProgressSnapshot, ScanScope, ScanState, Timestamp, Watch, WatchId,
    WatchStatus,
};
use crate::fs::real::RealFs;
use crate::fs::{FsBackend, PathInfo};
use crate::storage::Store;
use crate::storage::sqlite::SqliteStore;

/// 应用服务的轻量可克隆句柄。
#[derive(Clone)]
pub struct AppService {
    inner: Arc<Inner>,
    coordinator: ScanCoordinator,
}

impl AppService {
    /// 打开配置、清单与存储，构造服务。
    pub fn open(
        paths: AppPaths,
        overrides: &RunOverrides,
    ) -> Result<(Self, Vec<ConfigWarning>), ServiceError> {
        let (config, warnings) = load_config_file(&paths.config_file)?;
        let watches = load_watchlist(&paths.watchlist_file)?;
        ensure_data_dir(&paths.data_dir)?;
        let database = paths.data_dir.join("dirscope.db");
        let store = Arc::new(SqliteStore::open(&database)?);
        // 清单加载成功时做启动对账。
        let ids: Vec<WatchId> = watches.iter().map(|w| w.id.clone()).collect();
        let _ = store.delete_scans_not_in(&ids)?;

        let fs: Arc<dyn FsBackend> = Arc::new(RealFs);
        // 清单文件只存用户路径；启动时重新计算规范路径，保证重复与重叠判断一致。
        let mut watches = watches;
        for watch in &mut watches {
            if let Ok(canonical) = fs.canonicalize(&watch.path) {
                watch.canonical_path = canonical;
            }
        }
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let inner = Arc::new(Inner {
            paths,
            config,
            watchlist: RwLock::new(watches),
            store,
            fs,
            clock,
            jobs: overrides.jobs.unwrap_or(0),
            stopping: std::sync::atomic::AtomicBool::new(false),
        });
        let coordinator = ScanCoordinator::new(inner.clone());
        Ok((Self { inner, coordinator }, warnings))
    }

    /// 为测试构造服务，注入替身依赖。
    #[cfg(any(test, feature = "test-util"))]
    pub fn with_dependencies(
        paths: AppPaths,
        config: crate::config::app_config::AppConfig,
        watches: Vec<Watch>,
        store: Arc<dyn Store>,
        fs: Arc<dyn FsBackend>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let inner = Arc::new(Inner {
            paths,
            config,
            watchlist: RwLock::new(watches),
            store,
            fs,
            clock,
            jobs: 1,
            stopping: std::sync::atomic::AtomicBool::new(false),
        });
        let coordinator = ScanCoordinator::new(inner.clone());
        Self { inner, coordinator }
    }

    /// 校验用户输入的路径，包括重复与重叠关系。
    pub fn check_path(&self, input: &str) -> PathCheck {
        let existing: Vec<(WatchId, std::path::PathBuf)> = self
            .inner
            .watchlist
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|w| (w.id.clone(), w.canonical_path.clone()))
            .collect();
        check_input_path(self.inner.fs.as_ref(), input, &existing)
    }

    /// 添加一个监控目录。
    pub fn add_watch(&self, input: &str) -> Result<Watch, ServiceError> {
        let check = self.check_path(input);
        if !check.exists {
            return Err(WatchlistError::NotFound(check.normalized.display().to_string()).into());
        }
        // 符号链接作为监控目录时允许添加，但检查它指向的目标是否是目录。
        let target_info = if check.is_symlink {
            check
                .canonical
                .as_deref()
                .and_then(|path| self.inner.fs.stat_path(path).ok())
                .unwrap_or(check_info_from_path_check(&check))
        } else {
            check_info_from_path_check(&check)
        };
        if !target_info.is_dir {
            return Err(
                WatchlistError::NotDirectory(check.normalized.display().to_string()).into(),
            );
        }
        if !target_info.readable {
            return Err(WatchlistError::Unreadable(check.normalized.display().to_string()).into());
        }
        if let Some(id) = check.duplicate_of {
            return Err(WatchlistError::Duplicate(id.to_string()).into());
        }
        let canonical = check.canonical.unwrap_or_else(|| check.normalized.clone());
        let watch = Watch {
            id: WatchId::new(),
            path: normalize(input),
            canonical_path: canonical,
            overrides: crate::domain::WatchOverrides::default(),
            added_at: self.inner.clock.now(),
        };
        {
            let mut watches = self
                .inner
                .watchlist
                .write()
                .unwrap_or_else(|e| e.into_inner());
            watches.push(watch.clone());
        }
        self.inner.persist_watchlist()?;
        Ok(watch)
    }

    /// 移除一个监控目录。
    pub fn remove_watch(&self, id: &WatchId, keep_data: bool) -> Result<(), ServiceError> {
        {
            let mut watches = self
                .inner
                .watchlist
                .write()
                .unwrap_or_else(|e| e.into_inner());
            let index = watches
                .iter()
                .position(|w| &w.id == id)
                .ok_or_else(|| WatchlistError::NotFoundWatch(id.to_string()))?;
            watches.remove(index);
        }
        self.inner.persist_watchlist()?;
        if !keep_data {
            self.inner.store.delete_watch_data(id)?;
        }
        Ok(())
    }

    /// 列出全部监控目录，按添加顺序。
    pub fn watches(&self) -> Vec<Watch> {
        self.inner
            .watchlist
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// 读取一个监控目录的详情。
    pub fn watch_details(&self, id: &WatchId) -> Result<WatchDetails, ServiceError> {
        let watches = self
            .inner
            .watchlist
            .read()
            .unwrap_or_else(|e| e.into_inner());
        let watch = watches
            .iter()
            .find(|w| &w.id == id)
            .ok_or_else(|| WatchlistError::NotFoundWatch(id.to_string()))?
            .clone();
        drop(watches);
        let (current, previous) = self.inner.store.snapshots(id)?.unzip();
        let status = self.derive_status(&watch)?;
        Ok(WatchDetails {
            watch,
            status,
            current,
            previous: previous.flatten(),
        })
    }
}

impl AppService {
    pub(super) fn derive_status(&self, watch: &Watch) -> Result<WatchStatus, ServiceError> {
        let running = self.coordinator.is_running(&watch.id);
        let queued = self
            .coordinator
            .active_scans()
            .iter()
            .any(|(id, _)| id == &watch.id);
        if running || queued {
            return Ok(WatchStatus {
                display: if running {
                    DisplayStatus::Running
                } else {
                    DisplayStatus::Queued
                },
                last_attempt: None,
                data_from: self.inner.store.snapshots(&watch.id)?.map(|(c, _)| c),
            });
        }
        // 用户路径可能是符号链接；契约只要求规范路径可读，扫描也走规范路径。
        let check_path = if watch.canonical_path.as_os_str().is_empty() {
            &watch.path
        } else {
            &watch.canonical_path
        };
        let info = self.inner.fs.stat_path(check_path).unwrap_or(PathInfo {
            exists: false,
            is_dir: false,
            readable: false,
            is_symlink: false,
        });
        if !info.exists || !info.is_dir || !info.readable {
            return Ok(WatchStatus {
                display: DisplayStatus::Missing,
                last_attempt: None,
                data_from: self.inner.store.snapshots(&watch.id)?.map(|(c, _)| c),
            });
        }
        let record = self.inner.store.watch_status(&watch.id)?;
        let last_attempt = record
            .last_attempt_status
            .map(|status| crate::domain::AttemptRecord {
                status,
                at: record.last_attempt_at.unwrap_or(Timestamp::UNIX_EPOCH),
                message: record.last_attempt_message.clone(),
            });
        let Some((current, _)) = self.inner.store.snapshots(&watch.id)? else {
            return Ok(WatchStatus {
                display: DisplayStatus::NeverScanned,
                last_attempt,
                data_from: None,
            });
        };
        if super::is_stale(
            self.inner.clock.now(),
            current.finished_at,
            super::stale_threshold(&self.inner.config),
        ) {
            return Ok(WatchStatus {
                display: DisplayStatus::Stale,
                last_attempt,
                data_from: Some(current),
            });
        }
        let display = match current.status {
            ScanState::Incomplete => DisplayStatus::Incomplete,
            _ => DisplayStatus::Complete,
        };
        Ok(WatchStatus {
            display,
            last_attempt,
            data_from: Some(current),
        })
    }

    /// 入队一个扫描任务。
    pub fn enqueue_scan(&self, id: &WatchId, scope: ScanScope) -> Result<(), ServiceError> {
        let exists = self
            .inner
            .watchlist
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|w| &w.id == id);
        if !exists {
            return Err(WatchlistError::NotFoundWatch(id.to_string()).into());
        }
        self.coordinator.enqueue(id.clone(), scope)
    }

    /// 入队所有监控目录的全量扫描，返回成功入队的 id。
    pub fn enqueue_all(&self) -> Vec<WatchId> {
        let ids: Vec<WatchId> = self
            .inner
            .watchlist
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|w| w.id.clone())
            .collect();
        let mut queued = Vec::new();
        for id in ids {
            if self.enqueue_scan(&id, ScanScope::Full).is_ok() {
                queued.push(id);
            }
        }
        queued
    }

    /// 取消一个扫描任务。
    pub fn cancel(&self, id: &WatchId) -> bool {
        self.coordinator.cancel(id)
    }

    /// 取消全部扫描任务。
    pub fn cancel_all(&self) {
        self.coordinator.cancel_all();
    }

    /// 当前活跃或排队的扫描及其进度。
    pub fn active_scans(&self) -> Vec<(WatchId, Option<ProgressSnapshot>)> {
        self.coordinator.active_scans()
    }

    /// 订阅扫描事件。
    pub fn subscribe(&self) -> std::sync::mpsc::Receiver<ScanEvent> {
        self.coordinator.subscribe()
    }

    /// 在调用线程上同步执行扫描。
    pub fn scan_blocking(
        &self,
        id: &WatchId,
        scope: ScanScope,
        progress: &mut dyn FnMut(ProgressSnapshot),
    ) -> Result<CommitSummary, ServiceError> {
        let cancel = CancelToken::new();
        let cell = std::cell::RefCell::new(progress);
        self.inner
            .perform_scan(id, &scope, &cancel, &|snapshot| cell.borrow_mut()(snapshot))
    }

    /// 等待队列与在途扫描结束，最多等 `timeout`。
    pub(super) fn wait_for_scans_idle(&self, timeout: Duration) -> bool {
        self.coordinator.wait_for_idle(timeout)
    }

    /// 等待扫描线程结束，最多等 `timeout`。
    pub fn shutdown(&self, timeout: Duration) -> bool {
        self.inner
            .stopping
            .store(true, std::sync::atomic::Ordering::SeqCst);
        self.coordinator.shutdown(timeout)
    }
}

impl AppService {
    pub(super) fn inner_store_snapshots(
        &self,
        id: &WatchId,
    ) -> Result<
        Option<(
            crate::domain::SnapshotMeta,
            Option<crate::domain::SnapshotMeta>,
        )>,
        ServiceError,
    > {
        Ok(self.inner.store.snapshots(id)?)
    }

    pub(super) fn inner_store_dir(
        &self,
        scan_id: i64,
        path: &str,
    ) -> Result<Option<crate::domain::DirRecord>, ServiceError> {
        Ok(self.inner.store.dir(scan_id, path)?)
    }

    pub(super) fn inner_store_children(
        &self,
        scan_id: i64,
        parent_id: u64,
    ) -> Result<Vec<crate::domain::DirRecord>, ServiceError> {
        Ok(self.inner.store.children(scan_id, parent_id)?)
    }

    pub(super) fn inner_store_errors(
        &self,
        scan_id: i64,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<crate::domain::ErrorEntry>, ServiceError> {
        Ok(self.inner.store.errors(scan_id, offset, limit)?)
    }

    pub(super) fn inner_store_error_counts(
        &self,
        scan_id: i64,
    ) -> Result<Vec<(crate::domain::EntryErrorKind, u32)>, ServiceError> {
        Ok(self.inner.store.error_counts(scan_id)?)
    }

    pub(super) fn inner_store_dirs_up_to_depth(
        &self,
        scan_id: i64,
        depth: u32,
    ) -> Result<Vec<crate::domain::DirRecord>, ServiceError> {
        Ok(self.inner.store.directories_up_to_depth(scan_id, depth)?)
    }

    pub(super) fn inner_now(&self) -> Timestamp {
        self.inner.clock.now()
    }
}

impl AppService {
    pub(super) fn inner_store(&self) -> &Arc<dyn Store> {
        &self.inner.store
    }

    pub(super) fn inner_config(&self) -> &crate::config::app_config::AppConfig {
        &self.inner.config
    }
}

impl AppService {
    /// 当前生效的展示偏好，由启动时加载的配置派生。
    pub fn display_preferences(&self) -> DisplayPreferences {
        DisplayPreferences::from_config(&self.inner.config)
    }

    /// 供界面显示使用的当前时间，由注入的 Clock 提供。
    pub fn now_for_ui(&self) -> Timestamp {
        self.inner.clock.now()
    }
}

fn check_info_from_path_check(check: &crate::config::input_path::PathCheck) -> crate::fs::PathInfo {
    crate::fs::PathInfo {
        exists: check.exists,
        is_dir: check.is_dir,
        readable: check.readable,
        is_symlink: check.is_symlink,
    }
}
