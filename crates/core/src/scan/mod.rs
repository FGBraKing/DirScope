//! 扫描引擎：验证根目录、串行遍历、聚合、组装结果。
//!
//! 扫描引擎只产出 `ScanOutcome` 与进度事件，不写数据库、不调用界面、
//! 不修改任何用户文件。4-2 只实现 `jobs = 1` 的串行路径。

pub(crate) mod error_class;
pub(crate) mod exclude;
pub(crate) mod node;
pub(crate) mod policy;
pub(crate) mod progress;
pub(crate) mod queue;
#[cfg(test)]
mod tests;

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
    ScanFatalError, ScanOutcome, ScanScope, ScanState, Timestamp, dir_flags,
};
use crate::fs::{DeviceId, EntryError, EntryStat, FsBackend};

use self::error_class::exhausted;
use self::exclude::{is_excluded, join_path};
use self::node::DirNode;
use self::policy::ScanPolicy;
use self::progress::ProgressCounter;
use self::queue::DirQueue;

/// 扫描引擎，持有一个文件系统后端与一份生效配置。
pub struct ScanEngine {
    backend: Arc<dyn FsBackend>,
    policy: ScanPolicy,
    clock: Arc<dyn Clock>,
    /// 显式指定的工作线程数；为 `None` 时串行。
    jobs_override: Option<usize>,
}

impl ScanEngine {
    /// 构造扫描引擎，使用系统时钟。生产路径统一注入服务层的时钟。
    #[cfg(test)]
    pub fn new(backend: Arc<dyn FsBackend>, policy: ScanPolicy) -> Self {
        Self::with_clock(backend, policy, Arc::new(SystemClock))
    }

    /// 构造扫描引擎并注入时钟，供服务层与测试控制扫描结束时间。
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

    /// 显式指定工作线程数。配置里的 `scan.jobs` 经服务层传到这里；测试用它覆盖并行路径。
    pub fn with_jobs(mut self, jobs: usize) -> Self {
        self.jobs_override = Some(jobs.max(1));
        self
    }

    /// 执行一次扫描。
    ///
    /// `root` 始终是监控目录根的绝对路径；`scope` 只决定节点路径是否带前缀。
    /// 子树扫描时节点路径已含子树前缀，文件路径一律按 `root.join(relative)` 解析。
    /// `estimate_base` 是上一份快照的条目数，用于进度估算。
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

        let root_node = DirNode {
            parent: None,
            name: root_name,
            path: subtree_prefix.clone(),
            depth: root_depth,
            ..DirNode::default()
        };

        let jobs = self.worker_count();
        let (mut nodes, state) = self.walk(
            &WalkContext {
                root,
                root_dev,
                cancel,
                counter: ProgressCounter::new(started_at, estimate_base),
                current: Mutex::new(None),
                hardlinks: HardLinkSet::new(),
            },
            jobs,
            root_node,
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

        // 自底向上聚合：每个节点的合计等于直属值加直接子目录合计之和。
        crate::accounting::aggregate::aggregate(&mut nodes);

        let finished_at = self.clock.now();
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
            dirs: nodes
                .into_iter()
                .enumerate()
                .map(|(index, node)| DirRecord {
                    dir_id: index as u64,
                    parent_id: node.parent.map(|parent| parent as u64),
                    name: node.name,
                    depth: node.depth,
                    path: node.path,
                    own: node.own,
                    totals: node.totals,
                    flags: node.flags,
                    scanned_at: finished_at,
                })
                .collect(),
            errors: errors.into_list(),
            vanished,
            hardlink_skipped,
            hardlink_skipped_bytes,
            allocated_is_estimate,
            config_digest: String::new(),
        })
    }

    /// 相对路径一律相对监控根解析。子树根节点自身的 `relative` 就是子树前缀，
    /// 不能再回退到监控根，否则子树刷新会扫到整个监控目录。
    fn absolute_path(&self, root: &Path, relative: &str) -> PathBuf {
        if relative.is_empty() {
            root.to_path_buf()
        } else {
            root.join(relative)
        }
    }

    #[allow(clippy::too_many_arguments)]
    /// 目录读取遇到资源耗尽时按 10/20 ms 退避重试，最多三次。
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

    /// 工作线程数：未显式指定时串行。
    fn worker_count(&self) -> usize {
        self.jobs_override.unwrap_or(1)
    }

    /// 遍历整棵树，返回按创建顺序排列的节点与合并后的累积量。
    ///
    /// 节点顺序的不变量：父节点总在子节点之前。串行与并行两条路径都保证这一点，
    /// 自底向上的聚合依赖它。
    fn walk(
        &self,
        ctx: &WalkContext<'_>,
        jobs: usize,
        root_node: DirNode,
        progress: &dyn Fn(ProgressSnapshot),
    ) -> Result<(Vec<DirNode>, WalkState), ScanFatalError> {
        if jobs <= 1 {
            return self.walk_serial(ctx, root_node, progress);
        }
        self.walk_parallel(ctx, jobs, root_node, progress)
    }

    /// 串行遍历：调用线程独占节点数组与目录栈。
    fn walk_serial(
        &self,
        ctx: &WalkContext<'_>,
        root_node: DirNode,
        progress: &dyn Fn(ProgressSnapshot),
    ) -> Result<(Vec<DirNode>, WalkState), ScanFatalError> {
        let mut nodes = vec![root_node];
        let mut queue = DirQueue::new();
        queue.push(0);
        let mut state = WalkState::default();

        while let Some(index) = queue.pop() {
            if ctx.cancel.is_set() {
                return Err(ScanFatalError::Cancelled);
            }
            let relative = nodes[index as usize].path.clone();
            let current_path = self.absolute_path(ctx.root, &relative);
            let visit = self.visit_dir(
                ctx,
                index,
                &relative,
                &current_path,
                &mut state,
                Some(progress),
            )?;
            let parent_depth = nodes[index as usize].depth;
            let node = &mut nodes[index as usize];
            node.own = visit.own;
            node.flags |= visit.flags;
            for child in visit.children {
                let child_index = nodes.len() as u32;
                nodes.push(child.into_node(Some(index), parent_depth + 1));
                queue.push(child_index);
            }
            if ctx.counter.due() {
                progress(ctx.counter.snapshot(&current_path));
            }
        }

        Ok((nodes, state))
    }

    /// 并行遍历（实验，5-1）：`jobs` 个线程共享一个目录栈。
    ///
    /// 每个线程把一个目录的直属统计、错误与计数累积在自己手里，
    /// 全局共享的只有目录栈与节点数组，每个目录各取一次锁：
    /// 取目录时锁栈，把新发现的子目录一次追加进节点数组与栈时再锁一次。
    /// 硬链接集合与进度计数自身是线程安全的。
    fn walk_parallel(
        &self,
        ctx: &WalkContext<'_>,
        jobs: usize,
        root_node: DirNode,
        progress: &dyn Fn(ProgressSnapshot),
    ) -> Result<(Vec<DirNode>, WalkState), ScanFatalError> {
        let shared = SharedWalk {
            queue: Mutex::new(vec![0]),
            nodes: Mutex::new(vec![root_node]),
            abort: Mutex::new(None),
            active: AtomicUsize::new(0),
        };
        let mut states = Vec::new();

        std::thread::scope(|scope| {
            let mut workers = Vec::with_capacity(jobs);
            for worker_index in 0..jobs {
                // `scope.spawn` 是惰性启动：要等当前线程让出才会真正开始跑，
                // 而本线程接下来只是短暂睡眠，工作线程会迟迟不启动。
                // `Builder::spawn_scoped` 立刻启动。
                match std::thread::Builder::new()
                    .name(format!("dirscope-scan-{worker_index}"))
                    .spawn_scoped(scope, || self.walk_worker(ctx, &shared))
                {
                    Ok(worker) => workers.push(worker),
                    Err(error) => {
                        // 起不了线程：记下原因，已启动的线程看到之后自行退出。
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
            // 进度回调只在本线程发出：按节流间隔取各线程最近登记的目录。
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
                    // 执行器的 panic 转成失败，不传播到调用线程。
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
        Ok((nodes, merged))
    }

    /// 并行遍历的一个工作线程：反复从共享栈取目录，直到栈空、被取消或出错。
    fn walk_worker(&self, ctx: &WalkContext<'_>, shared: &SharedWalk) -> WalkState {
        let mut state = WalkState::default();
        let result = self.walk_worker_loop(ctx, shared, &mut state);
        if let Err(error) = result {
            // 只保留第一个错误；其余线程看到它之后尽快退出。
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
            // 栈空不等于没事可做：别的线程手里可能还有没登记完的子目录。
            // 只有栈空且没有线程在处理目录时才算遍历结束。
            let Some(index) = self.take_dir(ctx, shared) else {
                return Ok(());
            };
            let (relative, parent_depth) = {
                let nodes = shared.nodes.lock().unwrap_or_else(|e| e.into_inner());
                let node = &nodes[index as usize];
                (node.path.clone(), node.depth)
            };
            let current_path = self.absolute_path(ctx.root, &relative);
            let visit = match self.visit_dir(ctx, index, &relative, &current_path, state, None) {
                Ok(visit) => visit,
                Err(error) => {
                    // 出错的线程也要交还 `active`，否则等待的线程等不到"全部做完"。
                    shared.active.fetch_sub(1, Ordering::SeqCst);
                    return Err(error);
                }
            };

            {
                let mut nodes = shared.nodes.lock().unwrap_or_else(|e| e.into_inner());
                let node = &mut nodes[index as usize];
                node.own = visit.own;
                node.flags |= visit.flags;
                if !visit.children.is_empty() {
                    let mut queue = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
                    for child in visit.children {
                        let child_index = nodes.len() as u32;
                        let push = !child.mount_skipped;
                        nodes.push(child.into_node(Some(index), parent_depth + 1));
                        if push {
                            queue.push(child_index);
                        }
                    }
                }
            }
            // 子目录已全部登记，本线程不再持有目录。
            shared.active.fetch_sub(1, Ordering::SeqCst);
            // 工作线程不调用进度回调，只登记当前目录；回调由发起线程发出。
            *ctx.current.lock().unwrap_or_else(|e| e.into_inner()) =
                Some(std::sync::Arc::from(current_path));
        }
    }

    /// 从共享栈取一个目录；栈暂时为空时等待，确认全部做完才返回 `None`。
    ///
    /// 取到目录的线程先把自己计入 `active`，登记完子目录再减回去。
    /// 所以"栈空且 `active` 为 0"时不会再有新目录入栈。
    fn take_dir(&self, ctx: &WalkContext<'_>, shared: &SharedWalk) -> Option<u32> {
        loop {
            let popped = shared.queue.lock().unwrap_or_else(|e| e.into_inner()).pop();
            if let Some(index) = popped {
                shared.active.fetch_add(1, Ordering::SeqCst);
                return Some(index);
            }
            if shared.active.load(Ordering::SeqCst) == 0 {
                return None;
            }
            // 取消或有线程出错时不必再等：错误由当事线程报告。
            if ctx.cancel.is_set()
                || shared
                    .abort
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .is_some()
            {
                return None;
            }
            // 等待的时长远小于一次目录读取，又不会空转占满核心。
            std::thread::park_timeout(Duration::from_micros(100));
        }
    }

    /// 读取并处理一个目录。串行与并行路径共用这一步，所以两条路径的条目逻辑只有一份。
    ///
    /// 根目录读不到时返回致命错误：没有任何数据可交付，不能覆盖上一份快照。
    /// 其他目录读不到时记为无法访问，遍历继续。
    fn visit_dir(
        &self,
        ctx: &WalkContext<'_>,
        index: u32,
        relative: &str,
        current_path: &Path,
        state: &mut WalkState,
        // 串行路径直接发进度；并行路径传 `None`，由发起线程按登记的目录发。
        progress: Option<&dyn Fn(ProgressSnapshot)>,
    ) -> Result<DirVisit, ScanFatalError> {
        let mut visit = DirVisit::default();
        let entries = match self.read_dir_with_retry(current_path, ctx.cancel) {
            Ok(entries) => entries,
            Err(error) => {
                if exhausted(&error) {
                    // 资源耗尽是引擎级故障：退避重试仍失败就中止，不交付残缺快照。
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

        let mut processed = 0_u64;
        for entry in entries {
            processed += 1;
            if processed.is_multiple_of(256) {
                if ctx.cancel.is_set() {
                    return Err(ScanFatalError::Cancelled);
                }
                // 宽目录可能长时间待在同一个 read_dir 里，按节流间隔发进度。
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
                Ok(stat) => self.collect_entry(stat, relative, ctx, &mut visit, state),
                Err(error) => {
                    // 文件条目在扫描中消失不算错误；其他条目级错误不中断遍历。
                    if error_class::entry_vanished(&error) {
                        state.vanished += 1;
                    } else {
                        let path = join_path(relative, &format!("<entry#{processed}>"));
                        state.errors.push_at(&path, error.kind, &error.message);
                        ctx.counter.add_entry(0, true);
                    }
                }
            }
        }
        Ok(visit)
    }

    /// 处理一个条目：计入直属统计，或登记一个新发现的子目录。
    fn collect_entry(
        &self,
        stat: EntryStat,
        parent_relative: &str,
        ctx: &WalkContext<'_>,
        visit: &mut DirVisit,
        state: &mut WalkState,
    ) {
        let relative = join_path(parent_relative, &stat.name);

        if !self.policy.include_hidden && stat.name.starts_with('.') {
            return;
        }
        if is_excluded(&self.policy.exclude, &relative) {
            visit.own.excluded += 1;
            return;
        }

        match classify::classify(&stat) {
            Action::CountFile => {
                visit.own.direct_files += 1;
                let mut count_size = true;
                if self.policy.dedupe_hardlinks
                    && let (Some(inode), Some(nlink)) = (stat.inode, stat.nlink)
                    && nlink > 1
                    && !ctx.hardlinks.insert(inode)
                {
                    count_size = false;
                    state.hardlink_skipped += 1;
                    state.hardlink_skipped_bytes += stat.size;
                }
                if count_size {
                    visit.own.logical_size += stat.size;
                    match stat.blocks {
                        Some(blocks) => visit.own.allocated_size += blocks.saturating_mul(512),
                        None => {
                            visit.own.allocated_size += stat.size;
                            state.allocated_is_estimate = true;
                        }
                    }
                }
                ctx.counter
                    .add_entry(stat.blocks.unwrap_or(stat.size).saturating_mul(512), false);
            }
            Action::CountDir => {
                let mount_skipped = self.policy.same_filesystem
                    && !self.backend.same_device(ctx.root_dev, stat.dev);
                visit.own.direct_dirs += 1;
                if self.policy.count_dir_overhead {
                    visit.own.logical_size += stat.size;
                    match stat.blocks {
                        Some(blocks) => visit.own.allocated_size += blocks.saturating_mul(512),
                        None => {
                            visit.own.allocated_size += stat.size;
                            state.allocated_is_estimate = true;
                        }
                    }
                }
                ctx.counter
                    .add_entry(stat.blocks.unwrap_or(stat.size).saturating_mul(512), false);
                visit.children.push(Child {
                    name: stat.name,
                    relative,
                    mount_skipped,
                });
            }
            Action::CountSymlink => {
                visit.own.symlinks += 1;
                ctx.counter.add_entry(0, false);
            }
            Action::CountOther => {
                visit.own.others += 1;
                ctx.counter.add_entry(0, false);
            }
        }
    }
}

/// 一次遍历中各线程共享的只读上下文与线程安全的累积器。
struct WalkContext<'a> {
    /// 监控目录根的绝对路径。
    root: &'a Path,
    /// 根目录所在设备，用于判断是否跨文件系统。
    root_dev: DeviceId,
    cancel: &'a CancelToken,
    /// 进度计数，自身线程安全。
    counter: ProgressCounter,
    /// 硬链接去重集合，自身线程安全。
    hardlinks: HardLinkSet,
    /// 并行遍历时各线程最近登记的目录，供发起线程发进度。
    current: Mutex<Option<Arc<Path>>>,
}

/// 每个遍历线程私有的累积量；并行遍历结束后合并。
#[derive(Default)]
struct WalkState {
    errors: ErrorListBuilder,
    vanished: u64,
    hardlink_skipped: u64,
    hardlink_skipped_bytes: u64,
    allocated_is_estimate: bool,
}

impl WalkState {
    /// 并入另一个线程的累积量。
    fn merge(&mut self, other: Self) {
        self.errors.merge(other.errors);
        self.vanished += other.vanished;
        self.hardlink_skipped += other.hardlink_skipped;
        self.hardlink_skipped_bytes += other.hardlink_skipped_bytes;
        self.allocated_is_estimate |= other.allocated_is_estimate;
    }
}

/// 一个目录处理完的直接产物。
#[derive(Default)]
struct DirVisit {
    /// 直属统计。
    own: DirOwn,
    /// 处理中给这个目录打的标记。
    flags: u8,
    /// 新发现的子目录。
    children: Vec<Child>,
}

/// 新发现的一个子目录。
struct Child {
    name: String,
    relative: String,
    /// 跨文件系统，登记节点但不深入。
    mount_skipped: bool,
}

impl Child {
    /// 转成节点数组里的一项。
    fn into_node(self, parent: Option<u32>, depth: u32) -> DirNode {
        DirNode {
            parent,
            name: self.name,
            path: self.relative,
            depth,
            flags: if self.mount_skipped {
                dir_flags::MOUNT_SKIPPED
            } else {
                0
            },
            ..DirNode::default()
        }
    }
}

/// 并行遍历时线程间共享的可变状态。
struct SharedWalk {
    /// 待处理目录的栈，后进先出。
    queue: Mutex<Vec<u32>>,
    /// 节点数组，按创建顺序追加，所以父节点总在子节点之前。
    nodes: Mutex<Vec<DirNode>>,
    /// 第一个致命错误；一旦有值，各线程尽快退出。
    abort: Mutex<Option<ScanFatalError>>,
    /// 正在处理目录的线程数，用来判断遍历是否真的结束。
    active: AtomicUsize,
}
