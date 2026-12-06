//! Scan engine: validate the root directory, traverse serially, aggregate, and assemble results.
//!
//! The scan engine only produces `ScanOutcome` and progress events; it does not write to the database, call the UI,
//! or modify any user files. 4-2 implements only the serial path with `jobs = 1`.

pub(crate) mod error_class;
pub(crate) mod exclude;
pub(crate) mod node;
pub(crate) mod policy;
pub(crate) mod progress;
pub(crate) mod queue;
#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use crate::accounting::classify::{self, Action};
use crate::accounting::hardlink::HardLinkSet;
#[cfg(test)]
use crate::domain::SystemClock;
use crate::domain::{
    CancelToken, Clock, DirOwn, DirRecord, EntryErrorKind, ErrorListBuilder, ProgressSnapshot,
    ScanFatalError, ScanOutcome, ScanScope, ScanState, Timestamp, TopFile, dir_flags,
};
use crate::fs::{DeviceId, EntryError, EntryStat, FsBackend, InodeKey};

use self::error_class::exhausted;
use self::exclude::{is_excluded, join_path};
use self::node::{ScanScratch, child_record, seal_records};
use self::policy::ScanPolicy;
use self::progress::ProgressCounter;
use self::queue::{DirQueue, PendingDir};

/// The scan engine, holding one filesystem backend and one effective configuration.
pub struct ScanEngine {
    backend: Arc<dyn FsBackend>,
    policy: ScanPolicy,
    clock: Arc<dyn Clock>,
    /// Explicit worker thread count; serial when `None`.
    jobs_override: Option<usize>,
}

impl ScanEngine {
    /// Construct a scan engine using the system clock. Production code injects the service-layer clock.
    #[cfg(test)]
    pub fn new(backend: Arc<dyn FsBackend>, policy: ScanPolicy) -> Self {
        Self::with_clock(backend, policy, Arc::new(SystemClock))
    }

    /// Construct a scan engine with an injected clock, allowing the service layer and tests to control scan end time.
    pub fn with_clock(
        backend: Arc<dyn FsBackend>,
        policy: ScanPolicy,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            backend,
            policy,
            clock,
            jobs_override: None,
        }
    }

    /// Explicitly set the worker thread count. The `scan.jobs` config is passed here by the service layer; tests use this to override the parallel path.
    pub fn with_jobs(mut self, jobs: usize) -> Self {
        self.jobs_override = Some(jobs.max(1));
        self
    }

    /// Run one scan.
    ///
    /// `root` is always the absolute path of the monitored directory root; `scope` only determines whether node paths have a prefix.
    /// During a subtree scan, node paths already include the subtree prefix; file paths are always resolved as `root.join(relative)`.
    /// `estimate_base` is the entry count from the previous snapshot, used for progress estimation.
    pub fn run(
        &self,
        root: &Path,
        scope: ScanScope,
        cancel: &CancelToken,
        started_at: Timestamp,
        estimate_base: Option<u64>,
        progress: &dyn Fn(ProgressSnapshot),
    ) -> Result<ScanOutcome, ScanFatalError> {
        let root_dev = self
            .backend
            .stat_root(root)
            .map_err(|error| ScanFatalError::RootInaccessible(error.message))?;
        if cancel.is_set() {
            return Err(ScanFatalError::Cancelled);
        }

        let subtree_prefix = match &scope {
            ScanScope::Full => String::new(),
            ScanScope::Subtree { path } if path.is_empty() => {
                return Err(ScanFatalError::Internal("empty subtree path".to_owned()));
            }
            ScanScope::Subtree { path } => path.clone(),
        };
        let root_depth = if subtree_prefix.is_empty() {
            0
        } else {
            subtree_prefix.split('/').count() as u32
        };
        let root_name = Path::new(&subtree_prefix)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();

        let root_actual_path = self.absolute_path(root, &subtree_prefix);
        let root_ancestors = if self.policy.follow_symlinks {
            let stat = self
                .backend
                .stat_follow(&root_actual_path)
                .map_err(|error| ScanFatalError::RootInaccessible(error.message))?;
            Arc::new(vec![stat.inode])
        } else {
            Arc::new(Vec::new())
        };
        let root_node = child_record(None, root_depth, root_name, subtree_prefix, false);
        let mut scratch = ScanScratch::default();
        scratch.top_candidates.push(Vec::new());
        let root_pending = PendingDir {
            index: 0,
            actual_path: root_actual_path,
            ancestors: Arc::clone(&root_ancestors),
        };

        let jobs = self.worker_count();
        let walk_context = WalkContext {
            root_dev,
            root_ancestors: root_ancestors.clone(),
            cancel,
            counter: ProgressCounter::new(started_at, estimate_base),
            current: Mutex::new(None),
            hardlinks: HardLinkSet::new(),
            top_file_inodes: Mutex::new(HashSet::new()),
        };
        let (mut nodes, mut scratch, state) = self.walk(
            &walk_context,
            jobs,
            root_node,
            root_pending,
            scratch,
            progress,
        )?;
        if cancel.is_set() {
            return Err(ScanFatalError::Cancelled);
        }

        let WalkState {
            errors,
            vanished,
            hardlink_skipped,
            hardlink_skipped_bytes,
            allocated_is_estimate,
        } = state;

        // Resolve Top-N in deterministic path order, then free the traversal scratch before sealing records.
        finalize_top_files(&mut nodes, &mut scratch, &walk_context);

        // Aggregate bottom-up: each node's totals equal its direct values plus the totals of its direct child directories.
        crate::accounting::aggregate::aggregate(&mut nodes);
        drop(scratch);

        let finished_at = self.clock.now();
        seal_records(&mut nodes, finished_at);
        let status = if errors.total() == 0 {
            ScanState::Complete
        } else {
            ScanState::Incomplete
        };

        Ok(ScanOutcome {
            scope,
            status,
            started_at,
            finished_at,
            dirs: nodes,
            errors: errors.into_list(),
            vanished,
            hardlink_skipped,
            hardlink_skipped_bytes,
            allocated_is_estimate,
            config_digest: String::new(),
        })
    }

    /// Relative paths are always resolved from the monitored root. The `relative` of the subtree root node itself is the subtree prefix,
    /// so it must not fall back to the monitored root; otherwise a subtree refresh would scan the entire monitored directory.
    fn absolute_path(&self, root: &Path, relative: &str) -> PathBuf {
        if relative.is_empty() {
            root.to_path_buf()
        } else {
            root.join(relative)
        }
    }

    #[allow(clippy::too_many_arguments)]
    /// Retry directory reads with 10/20 ms backoff on resource exhaustion, up to three times.
    fn read_dir_with_retry(
        &self,
        path: &Path,
        cancel: &CancelToken,
    ) -> Result<Box<dyn Iterator<Item = Result<EntryStat, EntryError>> + Send>, EntryError> {
        const ATTEMPTS: u32 = 3;
        for attempt in 0..ATTEMPTS {
            match self.backend.read_dir(path) {
                Ok(entries) => return Ok(entries),
                Err(error) if exhausted(&error) && attempt + 1 < ATTEMPTS => {
                    std::thread::sleep(Duration::from_millis(10_u64 << attempt));
                    if cancel.is_set() {
                        return Err(EntryError::new(EntryErrorKind::Other, "scan cancelled"));
                    }
                }
                Err(error) => return Err(error),
            }
        }
        Err(EntryError::new(
            EntryErrorKind::ResourceExhausted,
            "resource exhausted after retries",
        ))
    }

    /// Worker thread count: serial when not explicitly specified.
    fn worker_count(&self) -> usize {
        self.jobs_override.unwrap_or(1)
    }

    /// Traverse the entire tree, returning nodes in creation order and merged accumulators.
    ///
    /// Node-order invariant: a parent always precedes its children. Both serial and parallel paths guarantee this,
    /// which bottom-up aggregation relies on.
    fn walk(
        &self,
        ctx: &WalkContext<'_>,
        jobs: usize,
        root_node: DirRecord,
        root_pending: PendingDir,
        scratch: ScanScratch,
        progress: &dyn Fn(ProgressSnapshot),
    ) -> Result<(Vec<DirRecord>, ScanScratch, WalkState), ScanFatalError> {
        if jobs <= 1 {
            return self.walk_serial(ctx, root_node, root_pending, scratch, progress);
        }
        self.walk_parallel(ctx, jobs, root_node, root_pending, scratch, progress)
    }

    /// Serial traversal: the calling thread exclusively owns the node array and directory stack.
    fn walk_serial(
        &self,
        ctx: &WalkContext<'_>,
        root_node: DirRecord,
        root_pending: PendingDir,
        mut scratch: ScanScratch,
        progress: &dyn Fn(ProgressSnapshot),
    ) -> Result<(Vec<DirRecord>, ScanScratch, WalkState), ScanFatalError> {
        let mut nodes = vec![root_node];
        let mut queue = DirQueue::new();
        queue.push(root_pending);
        let mut state = WalkState::default();

        while let Some(pending) = queue.pop() {
            if ctx.cancel.is_set() {
                return Err(ScanFatalError::Cancelled);
            }
            let index = pending.index;
            let relative = nodes[index as usize].path.clone();
            let current_path = pending.actual_path;
            let ancestors = pending.ancestors;
            let visit = self.visit_dir(
                ctx,
                index,
                &relative,
                &current_path,
                &ancestors,
                &mut state,
                Some(progress),
            )?;
            let parent_depth = nodes[index as usize].depth;
            let node = &mut nodes[index as usize];
            node.own = visit.own;
            node.flags |= visit.flags;
            scratch.top_candidates[index as usize] = visit.top_files;
            for child in visit.children {
                let child_index = nodes.len() as u32;
                let mount_skipped = child.mount_skipped;
                nodes.push(child_record(
                    Some(index),
                    parent_depth + 1,
                    child.name,
                    child.relative,
                    mount_skipped,
                ));
                scratch.top_candidates.push(Vec::new());
                // Cross-filesystem children are recorded but never traversed, matching the parallel path.
                if !mount_skipped {
                    queue.push(PendingDir {
                        index: child_index,
                        actual_path: child.actual_path,
                        ancestors: child.ancestors,
                    });
                }
            }
            if ctx.counter.due() {
                progress(ctx.counter.snapshot(&current_path));
            }
        }

        Ok((nodes, scratch, state))
    }

    /// Parallel traversal (experimental, 5-1): `jobs` threads share one directory stack.
    ///
    /// Each thread accumulates one directory's direct statistics, errors, and counters locally;
    /// only the directory stack and node array are globally shared, with one lock acquisition per directory:
    /// lock the stack when taking a directory, then lock once more when appending all newly found subdirectories to the node array and stack.
    /// The hardlink set and progress counter are thread-safe on their own.
    fn walk_parallel(
        &self,
        ctx: &WalkContext<'_>,
        jobs: usize,
        root_node: DirRecord,
        root_pending: PendingDir,
        scratch: ScanScratch,
        progress: &dyn Fn(ProgressSnapshot),
    ) -> Result<(Vec<DirRecord>, ScanScratch, WalkState), ScanFatalError> {
        let shared = SharedWalk {
            queue: Mutex::new(vec![root_pending]),
            nodes: Mutex::new(vec![root_node]),
            scratch: Mutex::new(scratch),
            abort: Mutex::new(None),
            active: AtomicUsize::new(0),
        };
        let mut states = Vec::new();

        std::thread::scope(|scope| {
            let mut workers = Vec::with_capacity(jobs);
            for worker_index in 0..jobs {
                // `scope.spawn` starts lazily: it only begins running after the current thread yields,
                // and this thread then just sleeps briefly, so workers start late.
                // `Builder::spawn_scoped` starts immediately.
                match std::thread::Builder::new()
                    .name(format!("dirscope-scan-{worker_index}"))
                    .spawn_scoped(scope, || self.walk_worker(ctx, &shared))
                {
                    Ok(worker) => workers.push(worker),
                    Err(error) => {
                        // Cannot start a thread: record the reason; already started threads will exit after seeing it.
                        shared
                            .abort
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .get_or_insert_with(|| {
                                ScanFatalError::Internal(format!(
                                    "cannot start scan thread: {error}"
                                ))
                            });
                        break;
                    }
                }
            }
            // Progress callbacks are emitted only on this thread: take the most recently registered directory from each thread at the throttle interval.
            while !workers.iter().all(|worker| worker.is_finished()) {
                if ctx.counter.due() {
                    let current = ctx
                        .current
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clone();
                    if let Some(current) = current {
                        progress(ctx.counter.snapshot(&current));
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            for worker in workers {
                match worker.join() {
                    // Convert worker panics into failures instead of propagating them to the calling thread.
                    Ok(state) => states.push(state),
                    Err(_) => {
                        let mut abort = shared.abort.lock().unwrap_or_else(|e| e.into_inner());
                        abort.get_or_insert_with(|| {
                            ScanFatalError::Internal("scan worker panicked".to_owned())
                        });
                    }
                }
            }
        });

        if let Some(error) = shared
            .abort
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            return Err(error);
        }

        let mut merged = states.pop().unwrap_or_default();
        for state in states {
            merged.merge(state);
        }
        let nodes = shared.nodes.into_inner().unwrap_or_else(|e| e.into_inner());
        let scratch = shared
            .scratch
            .into_inner()
            .unwrap_or_else(|e| e.into_inner());
        Ok((nodes, scratch, merged))
    }

    /// One worker thread in a parallel traversal: repeatedly take directories from the shared stack until it is empty, cancellation occurs, or an error occurs.
    fn walk_worker(&self, ctx: &WalkContext<'_>, shared: &SharedWalk) -> WalkState {
        let mut state = WalkState::default();
        let result = self.walk_worker_loop(ctx, shared, &mut state);
        if let Err(error) = result {
            // Keep only the first error; other threads exit as soon as they see it.
            shared
                .abort
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get_or_insert(error);
        }
        state
    }

    fn walk_worker_loop(
        &self,
        ctx: &WalkContext<'_>,
        shared: &SharedWalk,
        state: &mut WalkState,
    ) -> Result<(), ScanFatalError> {
        loop {
            if ctx.cancel.is_set() {
                return Err(ScanFatalError::Cancelled);
            }
            if shared
                .abort
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_some()
            {
                return Ok(());
            }
            // An empty stack does not mean there is no work: another thread may still have unregistered subdirectories.
            // Traversal ends only when the stack is empty and no thread is processing a directory.
            let Some(pending) = self.take_dir(ctx, shared) else {
                return Ok(());
            };
            // `take_dir` has registered this worker in `active`. The guard releases it on every
            // exit path, including a panic inside `visit_dir`; a panic also sets `abort` so peers
            // waiting on an empty stack stop instead of parking forever.
            let _active = ActiveGuard { shared };
            let index = pending.index;
            let current_path = pending.actual_path;
            let ancestors = pending.ancestors;
            let (relative, parent_depth) = {
                let nodes = shared.nodes.lock().unwrap_or_else(|e| e.into_inner());
                let node = &nodes[index as usize];
                (node.path.clone(), node.depth)
            };
            let visit = self.visit_dir(
                ctx,
                index,
                &relative,
                &current_path,
                &ancestors,
                state,
                None,
            )?;

            {
                let mut nodes = shared.nodes.lock().unwrap_or_else(|e| e.into_inner());
                let mut scratch = shared.scratch.lock().unwrap_or_else(|e| e.into_inner());
                let node = &mut nodes[index as usize];
                node.own = visit.own;
                node.flags |= visit.flags;
                scratch.top_candidates[index as usize] = visit.top_files;
                if !visit.children.is_empty() {
                    let mut queue = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
                    for child in visit.children {
                        let child_index = nodes.len() as u32;
                        let push = !child.mount_skipped;
                        nodes.push(child_record(
                            Some(index),
                            parent_depth + 1,
                            child.name,
                            child.relative,
                            child.mount_skipped,
                        ));
                        scratch.top_candidates.push(Vec::new());
                        if push {
                            queue.push(PendingDir {
                                index: child_index,
                                actual_path: child.actual_path,
                                ancestors: child.ancestors,
                            });
                        }
                    }
                }
            }
            // Worker threads do not invoke progress callbacks; they only record the current directory; callbacks are emitted by the initiating thread.
            *ctx.current.lock().unwrap_or_else(|e| e.into_inner()) =
                Some(std::sync::Arc::from(current_path));
        }
    }

    /// Take one directory from the shared stack; wait while it is temporarily empty, and return `None` only after confirming all work is done.
    ///
    /// A thread that takes a directory first counts itself in `active`, then decrements it after registering its subdirectories.
    /// Therefore, no new directories can be pushed once "the stack is empty and `active` is 0".
    fn take_dir(&self, ctx: &WalkContext<'_>, shared: &SharedWalk) -> Option<PendingDir> {
        loop {
            let popped = shared.queue.lock().unwrap_or_else(|e| e.into_inner()).pop();
            if let Some(pending) = popped {
                shared.active.fetch_add(1, Ordering::SeqCst);
                return Some(pending);
            }
            if shared.active.load(Ordering::SeqCst) == 0 {
                return None;
            }
            // No need to keep waiting when cancellation or a worker error occurs: the affected thread reports the error.
            if ctx.cancel.is_set()
                || shared
                    .abort
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .is_some()
            {
                return None;
            }
            // The wait is much shorter than one directory read and avoids busy-spinning all cores.
            std::thread::park_timeout(Duration::from_micros(100));
        }
    }

    /// Read and process one directory. Serial and parallel paths share this step, so entry logic exists in only one place.
    ///
    /// If the root directory cannot be read, return a fatal error: there is no data to deliver and the previous snapshot must not be overwritten.
    /// If another directory cannot be read, mark it inaccessible and continue traversal.
    #[allow(clippy::too_many_arguments)]
    fn visit_dir(
        &self,
        ctx: &WalkContext<'_>,
        index: u32,
        relative: &str,
        current_path: &Path,
        ancestors: &[InodeKey],
        state: &mut WalkState,
        // The serial path emits progress directly; the parallel path passes `None`, and the initiating thread emits progress for registered directories.
        progress: Option<&dyn Fn(ProgressSnapshot)>,
    ) -> Result<DirVisit, ScanFatalError> {
        let mut visit = DirVisit::default();
        let entries = match self.read_dir_with_retry(current_path, ctx.cancel) {
            Ok(entries) => entries,
            Err(error) => {
                if exhausted(&error) {
                    // Resource exhaustion is an engine-level failure: if backoff retries still fail, abort instead of delivering a partial snapshot.
                    return Err(ScanFatalError::Internal(format!(
                        "resource exhausted: {}",
                        error.message
                    )));
                }
                if index == 0 {
                    return Err(ScanFatalError::RootInaccessible(error.message));
                }
                visit.flags |= dir_flags::INACCESSIBLE;
                visit.own.errors_here = 1;
                state.errors.push_at(relative, error.kind, &error.message);
                ctx.counter.add_entry(0, true);
                return Ok(visit);
            }
        };

        // Start at exactly Top-N capacity; geometric Vec growth would otherwise over-reserve the side table.
        visit.top_files = Vec::with_capacity(self.policy.top_files);
        let mut processed = 0_u64;
        for entry in entries {
            processed += 1;
            if processed.is_multiple_of(256) {
                if ctx.cancel.is_set() {
                    return Err(ScanFatalError::Cancelled);
                }
                // A wide directory may stay in one `read_dir` for a long time, so emit progress at the throttle interval.
                match progress {
                    Some(progress) if ctx.counter.due() => {
                        progress(ctx.counter.snapshot(current_path));
                    }
                    None => {
                        *ctx.current.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some(std::sync::Arc::from(current_path));
                    }
                    Some(_) => {}
                }
            }
            match entry {
                Ok(stat) => self.collect_entry(
                    stat,
                    relative,
                    current_path,
                    ancestors,
                    ctx,
                    &mut visit,
                    state,
                ),
                Err(error) => {
                    // A file entry vanishing during a scan is not an error; other entry-level errors do not stop traversal.
                    if error_class::entry_vanished(&error) {
                        state.vanished = state.vanished.saturating_add(1);
                    } else {
                        let path = join_path(relative, &format!("<entry#{processed}>"));
                        state.errors.push_at(&path, error.kind, &error.message);
                        ctx.counter.add_entry(0, true);
                    }
                }
            }
        }
        visit.top_files.shrink_to_fit();
        Ok(visit)
    }

    /// Process one entry: add it to direct statistics, or register a newly found subdirectory.
    #[allow(clippy::too_many_arguments)]
    fn collect_entry(
        &self,
        stat: EntryStat,
        parent_relative: &str,
        parent_path: &Path,
        ancestors: &[InodeKey],
        ctx: &WalkContext<'_>,
        visit: &mut DirVisit,
        state: &mut WalkState,
    ) {
        if !self.policy.include_hidden && stat.name.starts_with('.') {
            return;
        }
        // A relative path is only needed by exclusion rules and by directory nodes.
        // Plain files under the default (empty) exclude list need no per-entry allocation.
        let relative =
            (!self.policy.exclude.is_empty()).then(|| join_path(parent_relative, &stat.name));
        if relative
            .as_deref()
            .is_some_and(|relative| is_excluded(&self.policy.exclude, relative))
        {
            visit.own.excluded = visit.own.excluded.saturating_add(1);
            return;
        }

        match classify::classify(&stat) {
            Action::CountFile => {
                visit.own.direct_files = visit.own.direct_files.saturating_add(1);
                let allocated_size = allocated_bytes(&stat);
                retain_top_file(
                    &mut visit.top_files,
                    TopFileCandidate {
                        file: TopFile {
                            name: stat.name.clone(),
                            allocated_size,
                            logical_size: stat.size,
                        },
                        inode: stat.inode,
                    },
                    self.policy.top_files,
                );
                let mut count_size = true;
                if self.policy.dedupe_hardlinks
                    && let (Some(inode), Some(nlink)) = (stat.inode, stat.nlink)
                    && nlink > 1
                    && !ctx.hardlinks.insert(inode)
                {
                    count_size = false;
                    state.hardlink_skipped = state.hardlink_skipped.saturating_add(1);
                    state.hardlink_skipped_bytes =
                        state.hardlink_skipped_bytes.saturating_add(stat.size);
                }
                if count_size {
                    visit.own.logical_size = visit.own.logical_size.saturating_add(stat.size);
                    visit.own.allocated_size =
                        visit.own.allocated_size.saturating_add(allocated_size);
                    if stat.blocks.is_none() {
                        state.allocated_is_estimate = true;
                    }
                }
                ctx.counter.add_entry(allocated_size, false);
            }
            Action::CountDir => {
                let mount_skipped = self.policy.same_filesystem
                    && !self.backend.same_device(ctx.root_dev, stat.dev);
                visit.own.direct_dirs = visit.own.direct_dirs.saturating_add(1);
                if self.policy.count_dir_overhead {
                    visit.own.logical_size = visit.own.logical_size.saturating_add(stat.size);
                    visit.own.allocated_size = visit
                        .own
                        .allocated_size
                        .saturating_add(allocated_bytes(&stat));
                    if stat.blocks.is_none() {
                        state.allocated_is_estimate = true;
                    }
                }
                ctx.counter.add_entry(allocated_bytes(&stat), false);
                let actual_path = parent_path.join(&stat.name);
                let relative = relative.unwrap_or_else(|| join_path(parent_relative, &stat.name));
                let child_ancestors = if self.policy.follow_symlinks {
                    extend_ancestors(ancestors, stat.inode)
                } else {
                    // Without symlink following no cycle can occur; share one empty stack
                    // instead of allocating a fresh Vec for every directory.
                    Arc::clone(&ctx.root_ancestors)
                };
                visit.children.push(Child {
                    name: stat.name,
                    relative,
                    actual_path,
                    ancestors: child_ancestors,
                    mount_skipped,
                });
            }
            Action::CountSymlink => {
                visit.own.symlinks = visit.own.symlinks.saturating_add(1);
                ctx.counter.add_entry(0, false);
                if !self.policy.follow_symlinks {
                    return;
                }
                let relative = relative.unwrap_or_else(|| join_path(parent_relative, &stat.name));
                let link_path = parent_path.join(&stat.name);
                let follow = match self.backend.stat_follow(&link_path) {
                    Ok(follow) => follow,
                    Err(error) => {
                        state.errors.push_at(&relative, error.kind, &error.message);
                        ctx.counter.add_entry(0, true);
                        return;
                    }
                };
                let cross_filesystem = self.policy.same_filesystem
                    && !self.backend.same_device(ctx.root_dev, follow.dev);
                if follow.is_dir {
                    if ancestors.contains(&follow.inode) {
                        // A cycle through an ancestor is counted as a symlink but never produces a child node.
                        return;
                    }
                    visit.own.direct_dirs = visit.own.direct_dirs.saturating_add(1);
                    ctx.counter.add_entry(
                        follow
                            .blocks
                            .map(|blocks| blocks.saturating_mul(512))
                            .unwrap_or(follow.size),
                        false,
                    );
                    visit.children.push(Child {
                        name: stat.name,
                        relative,
                        actual_path: follow.target,
                        ancestors: extend_ancestors(ancestors, Some(follow.inode)),
                        mount_skipped: cross_filesystem,
                    });
                    return;
                }
                if cross_filesystem {
                    return;
                }
                let mut count_size = true;
                if self.policy.dedupe_hardlinks
                    && let Some(nlink) = follow.nlink
                    && nlink > 1
                    && !ctx.hardlinks.insert(follow.inode)
                {
                    count_size = false;
                    state.hardlink_skipped = state.hardlink_skipped.saturating_add(1);
                    state.hardlink_skipped_bytes =
                        state.hardlink_skipped_bytes.saturating_add(follow.size);
                }
                if count_size {
                    let allocated = follow
                        .blocks
                        .map(|blocks| blocks.saturating_mul(512))
                        .unwrap_or(follow.size);
                    visit.own.logical_size = visit.own.logical_size.saturating_add(follow.size);
                    visit.own.allocated_size = visit.own.allocated_size.saturating_add(allocated);
                    if follow.blocks.is_none() {
                        state.allocated_is_estimate = true;
                    }
                }
                ctx.counter.add_entry(
                    follow
                        .blocks
                        .map(|blocks| blocks.saturating_mul(512))
                        .unwrap_or(follow.size),
                    false,
                );
            }
            Action::CountOther => {
                visit.own.others = visit.own.others.saturating_add(1);
                ctx.counter.add_entry(0, false);
            }
        }
    }
}

/// Allocated byte count for one entry: `st_blocks * 512` when available, otherwise `st_size`.
///
/// Both statistics and progress must use this helper. Using `unwrap_or(size) * 512` for the
/// fallback would inflate progress by 512x on platforms without `st_blocks`.
fn allocated_bytes(stat: &EntryStat) -> u64 {
    stat.blocks
        .map(|blocks| blocks.saturating_mul(512))
        .unwrap_or(stat.size)
}

/// A bounded Top-N candidate, carrying the inode needed for deterministic deduplication after traversal.
#[derive(Clone, Debug)]
pub(crate) struct TopFileCandidate {
    file: TopFile,
    inode: Option<InodeKey>,
}

/// Append one inode to a directory's ancestor stack, cloning the shared prefix so sibling directories stay independent.
fn extend_ancestors(ancestors: &[InodeKey], inode: Option<InodeKey>) -> Arc<Vec<InodeKey>> {
    let mut extended = ancestors.to_vec();
    if let Some(inode) = inode {
        extended.push(inode);
    }
    Arc::new(extended)
}

/// Insert one candidate into a directory's bounded Top-N list.
fn retain_top_file(
    candidates: &mut Vec<TopFileCandidate>,
    candidate: TopFileCandidate,
    count: usize,
) {
    if count == 0 {
        return;
    }
    let position = candidates.partition_point(|existing| {
        existing.file.allocated_size > candidate.file.allocated_size
            || (existing.file.allocated_size == candidate.file.allocated_size
                && existing.file.name <= candidate.file.name)
    });
    if position >= count {
        return;
    }
    candidates.insert(position, candidate);
    candidates.truncate(count);
}

/// Deduplicate retained candidates in deterministic directory-path order.
///
/// Traversal can visit directories in different orders in serial and parallel scans. Applying the single-scan inode set only after traversal,
/// over paths in lexicographic order, makes the stored Top-N identical while keeping memory bounded to `count` files per directory.
fn finalize_top_files(nodes: &mut [DirRecord], scratch: &mut ScanScratch, ctx: &WalkContext<'_>) {
    let mut order: Vec<usize> = (0..nodes.len()).collect();
    order.sort_by(|&left, &right| nodes[left].path.cmp(&nodes[right].path));
    let mut seen = ctx
        .top_file_inodes
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    for index in order {
        let candidates = std::mem::take(&mut scratch.top_candidates[index]);
        let retained = candidates
            .into_iter()
            .filter(|candidate| candidate.inode.is_none_or(|inode| seen.insert(inode)))
            .map(|candidate| candidate.file)
            .collect();
        nodes[index].top_files = retained;
    }
}

/// Read-only context shared by all threads in one traversal, plus thread-safe accumulators.
struct WalkContext<'a> {
    /// Device containing the root directory, used to detect cross-filesystem boundaries.
    root_dev: DeviceId,
    /// Ancestor stack of the scan root; queued children carry their own stacks in `PendingDir`.
    root_ancestors: Arc<Vec<InodeKey>>,
    cancel: &'a CancelToken,
    /// Progress counter, itself thread-safe.
    counter: ProgressCounter,
    /// Hardlink deduplication set, itself thread-safe.
    hardlinks: HardLinkSet,
    /// Separate Top-N inode set; hardlink accounting and Top-N ownership are different rules.
    top_file_inodes: Mutex<HashSet<InodeKey>>,
    /// Most recently registered directory from each thread during parallel traversal, used by the initiating thread to emit progress.
    current: Mutex<Option<Arc<Path>>>,
}

/// Accumulators private to each traversal thread; merged after parallel traversal ends.
#[derive(Default)]
struct WalkState {
    errors: ErrorListBuilder,
    vanished: u64,
    hardlink_skipped: u64,
    hardlink_skipped_bytes: u64,
    allocated_is_estimate: bool,
}

impl WalkState {
    /// Merge another thread's accumulators into this one.
    fn merge(&mut self, other: Self) {
        self.errors.merge(other.errors);
        self.vanished = self.vanished.saturating_add(other.vanished);
        self.hardlink_skipped = self.hardlink_skipped.saturating_add(other.hardlink_skipped);
        self.hardlink_skipped_bytes = self
            .hardlink_skipped_bytes
            .saturating_add(other.hardlink_skipped_bytes);
        self.allocated_is_estimate |= other.allocated_is_estimate;
    }
}

/// Direct result of processing one directory.
#[derive(Default)]
struct DirVisit {
    /// Direct statistics.
    own: DirOwn,
    /// Flags set for this directory during processing.
    flags: u8,
    /// Newly discovered subdirectories.
    children: Vec<Child>,
    /// Bounded Top-N candidates for this directory.
    top_files: Vec<TopFileCandidate>,
}

/// One newly discovered subdirectory.
struct Child {
    name: String,
    relative: String,
    /// Absolute path used by `read_dir`; a followed symlink uses its canonical target path.
    actual_path: PathBuf,
    /// Ancestor stack including the target inode, propagated to descendants of this child.
    ancestors: Arc<Vec<InodeKey>>,
    /// On another filesystem: register the node but do not descend into it.
    mount_skipped: bool,
}

/// RAII release of one worker's `active` slot. On unwind from a worker panic, it also records an
/// internal failure so peers parked in `take_dir` exit instead of waiting forever.
struct ActiveGuard<'a> {
    shared: &'a SharedWalk,
}

impl Drop for ActiveGuard<'_> {
    fn drop(&mut self) {
        self.shared.active.fetch_sub(1, Ordering::SeqCst);
        if std::thread::panicking() {
            let mut abort = self.shared.abort.lock().unwrap_or_else(|e| e.into_inner());
            abort
                .get_or_insert_with(|| ScanFatalError::Internal("scan worker panicked".to_owned()));
        }
    }
}

/// Mutable state shared between threads during parallel traversal.
struct SharedWalk {
    /// Stack of directories awaiting processing, last in first out; each carries its own path and ancestor stack.
    queue: Mutex<Vec<PendingDir>>,
    /// Node array, appended in creation order so a parent always precedes its children.
    nodes: Mutex<Vec<DirRecord>>,
    /// Traversal-only state indexed in lockstep with `nodes`.
    scratch: Mutex<ScanScratch>,
    /// First fatal error; once present, all threads exit as soon as possible.
    abort: Mutex<Option<ScanFatalError>>,
    /// Number of threads currently processing directories, used to determine whether traversal has truly finished.
    active: AtomicUsize,
}
