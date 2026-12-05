//! 应用服务的内部状态与实际扫描执行器。

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, RwLock};
use std::time::Instant;

use super::coordinator::{CancelTokenHandle, ScanExecutor};
use super::views::CommitSummary;
use super::{AppPaths, Clock, ServiceError};
use crate::config::digest::config_digest;
use crate::config::watchlist_file::write_watchlist;
use crate::domain::{ProgressSnapshot, ScanFatalError, ScanOutcome, ScanScope, ScanState, WatchId};
use crate::fs::FsBackend;
use crate::scan::ScanEngine;
use crate::scan::cancel::CancelToken;
use crate::scan::policy::{ScanPolicy, build_exclude};
use crate::storage::Store;

/// 应用服务的内部状态。实现 `ScanExecutor` 以执行真实扫描。
pub(super) struct Inner {
    pub(super) paths: AppPaths,
    pub(super) config: crate::config::app_config::AppConfig,
    pub(super) watchlist: RwLock<Vec<crate::domain::Watch>>,
    pub(super) store: Arc<dyn Store>,
    pub(super) fs: Arc<dyn FsBackend>,
    pub(super) clock: Arc<dyn Clock>,
    pub(super) jobs: usize,
    pub(super) stopping: AtomicBool,
}

impl Inner {
    /// 保存当前清单到文件。
    pub(super) fn persist_watchlist(&self) -> Result<(), ServiceError> {
        let watches = self.watchlist.read().unwrap_or_else(|e| e.into_inner());
        write_watchlist(&self.paths.watchlist_file, &watches).map_err(ServiceError::from)
    }

    /// 合成一个监控目录的扫描配置。
    pub(super) fn policy_for(&self, watch_id: &WatchId) -> Result<ScanPolicy, ServiceError> {
        let watches = self.watchlist.read().unwrap_or_else(|e| e.into_inner());
        let watch = watches
            .iter()
            .find(|w| &w.id == watch_id)
            .ok_or_else(|| ServiceError::Message(format!("watch {watch_id} not found")))?;
        let mut patterns = self.config.exclude.patterns.clone();
        patterns.extend(watch.overrides.exclude.iter().cloned());
        let exclude = build_exclude(&patterns, cfg!(target_os = "linux"))
            .map_err(ServiceError::InvalidArgument)?;
        let jobs = if self.jobs == 0 { 1 } else { self.jobs };
        Ok(ScanPolicy {
            jobs,
            include_hidden: watch
                .overrides
                .include_hidden
                .unwrap_or(self.config.scan.include_hidden),
            same_filesystem: watch
                .overrides
                .same_filesystem
                .unwrap_or(self.config.scan.same_filesystem),
            dedupe_hardlinks: watch
                .overrides
                .dedupe_hardlinks
                .unwrap_or(self.config.scan.dedupe_hardlinks),
            // D-08：目录自身 inode 占用计入。APFS 上目录恒为 0 块（V-01），
            // Linux 实测 ext4 空目录为 8 块即 4096 字节，计入后才与 du 一致。
            count_dir_overhead: cfg!(target_os = "linux"),
            exclude,
            exclude_patterns: patterns,
            case_sensitive_exclude: cfg!(target_os = "linux"),
        })
    }

    /// 致命错误统一记账，并转换成服务错误。
    fn fail_scan(&self, watch_id: &WatchId, error: ScanFatalError) -> ServiceError {
        let (status, message) = match &error {
            ScanFatalError::Cancelled => (ScanState::Cancelled, Some("scan cancelled".to_owned())),
            other => (ScanState::Failed, Some(other.to_string())),
        };
        match self
            .store
            .record_attempt(watch_id, status, message.as_deref(), self.clock.now())
        {
            Ok(()) => match error {
                ScanFatalError::Cancelled => ServiceError::Cancelled,
                other => ServiceError::Scan(other),
            },
            Err(error) => ServiceError::Storage(error),
        }
    }

    /// 执行一次扫描并提交，返回摘要。
    pub(super) fn perform_scan(
        &self,
        watch_id: &WatchId,
        scope: &ScanScope,
        cancel: &CancelTokenHandle,
        emit: &dyn Fn(ProgressSnapshot),
    ) -> Result<CommitSummary, ServiceError> {
        // 每个监控目录一个文件锁：界面与命令行共用这个入口，跨进程也互斥。
        let lock_path = self
            .paths
            .data_dir
            .join("locks")
            .join(format!("{}.lock", watch_id.as_str()));
        if let Some(parent) = lock_path.parent() {
            std::fs::create_dir_all(parent).map_err(crate::storage::StorageError::from)?;
        }
        let lock_file =
            std::fs::File::create(&lock_path).map_err(crate::storage::StorageError::from)?;
        lock_file
            .try_lock()
            .map_err(|_| ServiceError::AlreadyScanning(watch_id.clone()))?;

        let started = Instant::now();
        let started_at = self.clock.now();
        let policy = self.policy_for(watch_id)?;
        let digest = config_digest(&policy);
        let root = {
            let watches = self.watchlist.read().unwrap_or_else(|e| e.into_inner());
            watches
                .iter()
                .find(|w| &w.id == watch_id)
                .map(|w| w.canonical_path.clone())
                .ok_or_else(|| ServiceError::Message(format!("watch {watch_id} not found")))?
        };

        let estimate_base = self
            .store
            .snapshots(watch_id)?
            .and_then(|(current, _)| current.totals.total_files.into());
        let token = CancelToken::new();
        let engine = ScanEngine::with_clock(Arc::clone(&self.fs), policy, Arc::clone(&self.clock));
        let run_scan = |scope: ScanScope| -> Result<ScanOutcome, ScanFatalError> {
            let bridge = token.clone();
            let bridge_stop = cancel.clone();
            let bridge_done = Arc::new(AtomicBool::new(false));
            let done_for_thread = Arc::clone(&bridge_done);
            let bridge_thread = std::thread::spawn(move || {
                while !bridge_stop.is_set()
                    && !done_for_thread.load(std::sync::atomic::Ordering::SeqCst)
                {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                if bridge_stop.is_set() {
                    bridge.cancel();
                }
            });
            let result = engine.run(&root, scope, &token, started_at, estimate_base, emit);
            bridge_done.store(true, std::sync::atomic::Ordering::SeqCst);
            let _ = bridge_thread.join();
            result
        };

        let wanted_subtree = matches!(scope, ScanScope::Subtree { .. });
        let (mut outcome, mut effective_scope) = match run_scan(scope.clone()) {
            Ok(outcome) => (outcome, scope.clone()),
            // 子树根不可访问（监控根本身不可访问也走这里）时回退为全量扫描。
            Err(ScanFatalError::RootInaccessible(_)) if wanted_subtree => {
                match run_scan(ScanScope::Full) {
                    Ok(full) => (full, ScanScope::Full),
                    Err(error) => return Err(self.fail_scan(watch_id, error)),
                }
            }
            Err(error) => return Err(self.fail_scan(watch_id, error)),
        };
        outcome.config_digest = digest.clone();

        let meta = match effective_scope.clone() {
            ScanScope::Full => self.store.commit_full_scan(watch_id, &outcome)?,
            ScanScope::Subtree { .. } => match self.store.apply_subtree_refresh(watch_id, &outcome)
            {
                Ok(meta) => meta,
                Err(crate::storage::StorageError::NotFound) => {
                    // 子树路径不在当前快照里：同样只回退一次。
                    let mut full = match run_scan(ScanScope::Full) {
                        Ok(full) => full,
                        Err(error) => return Err(self.fail_scan(watch_id, error)),
                    };
                    full.config_digest = digest.clone();
                    outcome = full;
                    effective_scope = ScanScope::Full;
                    self.store.commit_full_scan(watch_id, &outcome)?
                }
                Err(error) => return Err(ServiceError::Storage(error)),
            },
        };

        Ok(CommitSummary {
            scan_id: meta.scan_id,
            watch_id: watch_id.clone(),
            status: meta.status,
            scope: effective_scope,
            totals: outcome.dirs.first().map(|d| d.totals).unwrap_or_default(),
            errors_total: meta.errors_total,
            duration: started.elapsed(),
        })
    }
}

impl ScanExecutor for Inner {
    fn execute(
        &self,
        watch_id: &WatchId,
        scope: &ScanScope,
        cancel: &CancelTokenHandle,
        emit: &dyn Fn(ProgressSnapshot),
    ) -> Result<CommitSummary, ServiceError> {
        self.perform_scan(watch_id, scope, cancel, emit)
    }
}
