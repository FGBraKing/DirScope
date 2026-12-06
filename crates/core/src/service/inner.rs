//! Internal state of the application service and the actual scan executor.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Instant;

use super::coordinator::ScanExecutor;
use super::views::CommitSummary;
use super::{AppPaths, Clock, ServiceError};
use crate::config::digest::config_digest;
use crate::config::watchlist_file::write_watchlist;
use crate::domain::{
    CancelToken, ProgressSnapshot, ScanFatalError, ScanOutcome, ScanScope, ScanState, WatchId,
};
use crate::fs::FsBackend;
use crate::scan::ScanEngine;
use crate::scan::policy::{ScanPolicy, build_exclude};
use crate::storage::{StorageError, Store};

/// Internal state of the application service. Implements `ScanExecutor` to run real scans.
pub(super) struct Inner {
    pub(super) paths: AppPaths,
    pub(super) config: crate::config::app_config::AppConfig,
    pub(super) watchlist: RwLock<Vec<crate::domain::Watch>>,
    pub(super) store: Arc<dyn Store>,
    pub(super) fs: Arc<dyn FsBackend>,
    pub(super) clock: Arc<dyn Clock>,
    pub(super) jobs: usize,
    pub(super) stopping: AtomicBool,
    /// Incremented by `reset_cache`; scans started before a reset must not commit afterwards.
    pub(super) generation: AtomicU64,
}

impl Inner {
    /// Persist the current watchlist to a file.
    /// Persist an already locked watchlist slice, keeping mutation and disk write atomic.
    pub(super) fn persist_watches(
        &self,
        watches: &[crate::domain::Watch],
    ) -> Result<(), ServiceError> {
        write_watchlist(&self.paths.watchlist_file, watches).map_err(ServiceError::from)
    }

    /// Build the scan policy for a watched directory.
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
        let jobs = crate::scan::policy::resolve_jobs(self.jobs, self.config.scan.jobs);
        Ok(ScanPolicy {
            jobs,
            include_hidden: watch
                .overrides
                .include_hidden
                .unwrap_or(self.config.scan.include_hidden),
            follow_symlinks: self.config.scan.follow_symlinks,
            same_filesystem: watch
                .overrides
                .same_filesystem
                .unwrap_or(self.config.scan.same_filesystem),
            dedupe_hardlinks: watch
                .overrides
                .dedupe_hardlinks
                .unwrap_or(self.config.scan.dedupe_hardlinks),
            // D-08: Count the directory's own inode overhead. On APFS directories are always 0 blocks (V-01),
            // while Linux ext4 measurements show an empty directory uses 8 blocks (4096 bytes); counting it matches du.
            count_dir_overhead: cfg!(target_os = "linux"),
            exclude,
            exclude_patterns: patterns,
            case_sensitive_exclude: cfg!(target_os = "linux"),
            top_files: self.config.top_files.count,
        })
    }

    /// Record a failed attempt without letting a storage failure replace the original error.
    fn record_failure(&self, watch_id: &WatchId, status: ScanState, message: &str) {
        let _ = self
            .store
            .record_attempt(watch_id, status, Some(message), self.clock.now());
    }

    /// Record fatal errors consistently and convert them into service errors.
    fn fail_scan(&self, watch_id: &WatchId, error: ScanFatalError) -> ServiceError {
        let (status, message) = match &error {
            ScanFatalError::Cancelled => (ScanState::Cancelled, "scan cancelled".to_owned()),
            other => (ScanState::Failed, other.to_string()),
        };
        self.record_failure(watch_id, status, &message);
        match error {
            ScanFatalError::Cancelled => ServiceError::Cancelled,
            other => ServiceError::Scan(other),
        }
    }

    /// Record a commit failure, then return the original storage error.
    fn fail_commit(&self, watch_id: &WatchId, error: StorageError) -> ServiceError {
        self.record_failure(watch_id, ScanState::Failed, &error.to_string());
        ServiceError::Storage(error)
    }

    /// Reject subtree paths that are empty, absolute, or try to escape the watch root.
    pub(super) fn validate_scope(scope: &ScanScope) -> Result<(), ServiceError> {
        let ScanScope::Subtree { path } = scope else {
            return Ok(());
        };
        let candidate = std::path::Path::new(path);
        let safe = !path.is_empty()
            && !candidate.is_absolute()
            && !candidate
                .components()
                .any(|component| matches!(component, std::path::Component::ParentDir));
        if safe {
            Ok(())
        } else {
            Err(ServiceError::InvalidArgument(format!(
                "invalid subtree path: {path}"
            )))
        }
    }

    /// Run one scan and commit the result, returning a summary.
    pub(super) fn perform_scan(
        &self,
        watch_id: &WatchId,
        scope: &ScanScope,
        cancel: &CancelToken,
        emit: &dyn Fn(ProgressSnapshot),
    ) -> Result<CommitSummary, ServiceError> {
        // One file lock per watched directory: the UI and CLI share this entry point, and locks also exclude other processes.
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
        lock_file.try_lock().map_err(|error| match error {
            // Only a genuine "already locked" result means another scan owns the file.
            std::fs::TryLockError::WouldBlock => ServiceError::AlreadyScanning(watch_id.clone()),
            std::fs::TryLockError::Error(error) => {
                ServiceError::Storage(crate::storage::StorageError::Io(error))
            }
        })?;

        let started = Instant::now();
        let started_at = self.clock.now();
        let generation = self.generation.load(Ordering::SeqCst);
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
            .and_then(|(current, _)| u64::from(current.totals.total_files).into());
        let jobs = policy.jobs;
        let mut engine =
            ScanEngine::with_clock(Arc::clone(&self.fs), policy, Arc::clone(&self.clock));
        if jobs > 1 {
            engine = engine.with_jobs(jobs);
        }
        let run_scan = |scope: ScanScope| -> Result<ScanOutcome, ScanFatalError> {
            engine.run(&root, scope, cancel, started_at, estimate_base, emit)
        };

        let wanted_subtree = matches!(scope, ScanScope::Subtree { .. });
        let (mut outcome, mut effective_scope) = match run_scan(scope.clone()) {
            Ok(outcome) => (outcome, scope.clone()),
            // When the subtree root is inaccessible (including an inaccessible watch root), fall back to a full scan.
            Err(ScanFatalError::RootInaccessible(_)) if wanted_subtree => {
                match run_scan(ScanScope::Full) {
                    Ok(full) => (full, ScanScope::Full),
                    Err(error) => return Err(self.fail_scan(watch_id, error)),
                }
            }
            Err(error) => return Err(self.fail_scan(watch_id, error)),
        };
        if cancel.is_set() {
            return Err(self.fail_scan(watch_id, ScanFatalError::Cancelled));
        }
        if self.generation.load(Ordering::SeqCst) != generation {
            // A reset ran while this scan was in flight; its result is stale and must not be committed.
            return Err(self.fail_scan(watch_id, ScanFatalError::Cancelled));
        }
        outcome.config_digest = digest.clone();

        let retain = self.config.history.retain;
        let meta = match effective_scope.clone() {
            ScanScope::Full => self
                .store
                .commit_full_scan(watch_id, &outcome, retain)
                .map_err(|error| self.fail_commit(watch_id, error))?,
            ScanScope::Subtree { .. } => match self.store.apply_subtree_refresh(watch_id, &outcome)
            {
                Ok(meta) => meta,
                Err(StorageError::NotFound) => {
                    // When the subtree path is absent from the current snapshot, fall back only once here as well.
                    let mut full = match run_scan(ScanScope::Full) {
                        Ok(full) => full,
                        Err(error) => return Err(self.fail_scan(watch_id, error)),
                    };
                    if cancel.is_set() || self.generation.load(Ordering::SeqCst) != generation {
                        return Err(self.fail_scan(watch_id, ScanFatalError::Cancelled));
                    }
                    full.config_digest = digest.clone();
                    outcome = full;
                    effective_scope = ScanScope::Full;
                    self.store
                        .commit_full_scan(watch_id, &outcome, retain)
                        .map_err(|error| self.fail_commit(watch_id, error))?
                }
                Err(error) => return Err(self.fail_commit(watch_id, error)),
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
        cancel: &CancelToken,
        emit: &dyn Fn(ProgressSnapshot),
    ) -> Result<CommitSummary, ServiceError> {
        self.perform_scan(watch_id, scope, cancel, emit)
    }
}
