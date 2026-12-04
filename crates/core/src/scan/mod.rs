//! 扫描引擎：验证根目录、串行遍历、聚合、组装结果。
//!
//! 扫描引擎只产出 `ScanOutcome` 与进度事件，不写数据库、不调用界面、
//! 不修改任何用户文件。4-2 只实现 `jobs = 1` 的串行路径。

pub(crate) mod cancel;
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

use crate::domain::{
    DirRecord, DirTotals, ErrorListBuilder, ProgressSnapshot, ScanFatalError, ScanOutcome,
    ScanScope, ScanState, Timestamp, dir_flags,
};
use crate::fs::{DeviceId, EntryKind, EntryStat, FsBackend, InodeKey};
use crate::service::{Clock, SystemClock};

use self::cancel::CancelToken;
use self::exclude::{is_excluded, join_path};
use self::node::DirNode;
use self::policy::ScanPolicy;
use self::progress::ProgressCounter;
use self::queue::DirQueue;

/// 扫描引擎，持有一个文件系统后端与一份生效配置。
pub struct ScanEngine {
    backend: Arc<dyn FsBackend>,
    policy: ScanPolicy,
}

impl ScanEngine {
    /// 构造扫描引擎。
    pub fn new(backend: Arc<dyn FsBackend>, policy: ScanPolicy) -> Self {
        Self { backend, policy }
    }

    /// 执行一次扫描。
    ///
    /// `root` 是被扫描目录的绝对路径；`scope` 决定节点路径是否带前缀。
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
        let root_depth = subtree_prefix.split('/').count() as u32;
        let root_name = Path::new(&subtree_prefix)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();

        let mut nodes = vec![DirNode {
            parent: None,
            name: root_name,
            path: subtree_prefix.clone(),
            depth: root_depth,
            ..DirNode::default()
        }];
        let mut queue = DirQueue::new();
        queue.push(0);

        let counter = ProgressCounter::new(started_at, estimate_base);
        let mut errors = ErrorListBuilder::default();
        let mut hardlinks: HashSet<InodeKey> = HashSet::new();
        let mut vanished = 0_u64;
        let mut hardlink_skipped = 0_u64;
        let mut hardlink_skipped_bytes = 0_u64;
        let mut allocated_is_estimate = false;

        while let Some(index) = queue.pop() {
            if cancel.is_set() {
                return Err(ScanFatalError::Cancelled);
            }
            let current_path =
                self.absolute_path(root, &subtree_prefix, &nodes[index as usize].path);
            let relative = nodes[index as usize].path.clone();

            match self.backend.read_dir(&current_path) {
                Ok(entries) => {
                    let mut processed = 0_u64;
                    for entry in entries {
                        processed += 1;
                        if processed.is_multiple_of(256) && cancel.is_set() {
                            return Err(ScanFatalError::Cancelled);
                        }
                        match entry {
                            Ok(stat) => self.process_entry(
                                &stat,
                                &relative,
                                index,
                                root_dev,
                                &mut nodes,
                                &mut queue,
                                &mut hardlinks,
                                &mut hardlink_skipped,
                                &mut hardlink_skipped_bytes,
                                &mut allocated_is_estimate,
                                &counter,
                            ),
                            Err(error) => {
                                // 文件条目在扫描中消失不算错误；其他条目级错误不中断遍历。
                                if error.vanished {
                                    vanished += 1;
                                } else {
                                    let path = join_path(&relative, "<unknown>");
                                    errors.push_at(&path, error.kind, &error.message);
                                    counter.add_entry(0, true);
                                }
                            }
                        }
                    }
                }
                Err(error) => {
                    let node = &mut nodes[index as usize];
                    node.flags |= dir_flags::INACCESSIBLE;
                    node.own.errors_here = 1;
                    errors.push_at(&relative, error.kind, &error.message);
                    counter.add_entry(0, true);
                }
            }

            if counter.due() {
                progress(counter.snapshot(&current_path));
            }
        }

        if cancel.is_set() {
            return Err(ScanFatalError::Cancelled);
        }

        // 4-2 的临时聚合：合计等于直属值。4-3 替换为自底向上聚合。
        for node in &mut nodes {
            node.totals = DirTotals {
                logical_size: node.own.logical_size,
                allocated_size: node.own.allocated_size,
                total_files: node.own.direct_files,
                total_dirs: 1 + node.own.direct_dirs,
                subtree_errors: node.own.errors_here,
            };
        }

        let finished_at = SystemClock.now();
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

    fn absolute_path(&self, root: &Path, prefix: &str, relative: &str) -> PathBuf {
        if prefix.is_empty() {
            if relative.is_empty() {
                root.to_path_buf()
            } else {
                root.join(relative)
            }
        } else {
            match relative.strip_prefix(prefix) {
                Some("") => root.to_path_buf(),
                Some(rest) => root.join(rest.trim_start_matches('/')),
                None => root.to_path_buf(),
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn process_entry(
        &self,
        stat: &EntryStat,
        parent_relative: &str,
        parent_index: u32,
        root_dev: DeviceId,
        nodes: &mut Vec<DirNode>,
        queue: &mut DirQueue,
        hardlinks: &mut HashSet<InodeKey>,
        hardlink_skipped: &mut u64,
        hardlink_skipped_bytes: &mut u64,
        allocated_is_estimate: &mut bool,
        counter: &ProgressCounter,
    ) {
        let relative = join_path(parent_relative, &stat.name);

        if !self.policy.include_hidden && stat.name.starts_with('.') {
            return;
        }
        if is_excluded(&self.policy.exclude, &relative) {
            nodes[parent_index as usize].own.excluded += 1;
            return;
        }

        match stat.kind {
            EntryKind::File => {
                let node = &mut nodes[parent_index as usize];
                node.own.direct_files += 1;
                let mut count_size = true;
                if self.policy.dedupe_hardlinks
                    && let (Some(inode), Some(nlink)) = (stat.inode, stat.nlink)
                    && nlink > 1
                    && !hardlinks.insert(inode)
                {
                    count_size = false;
                    *hardlink_skipped += 1;
                    *hardlink_skipped_bytes += stat.size;
                }
                if count_size {
                    node.own.logical_size += stat.size;
                    match stat.blocks {
                        Some(blocks) => node.own.allocated_size += blocks.saturating_mul(512),
                        None => {
                            node.own.allocated_size += stat.size;
                            *allocated_is_estimate = true;
                        }
                    }
                }
                counter.add_entry(stat.blocks.unwrap_or(stat.size).saturating_mul(512), false);
            }
            EntryKind::Dir => {
                let skipped =
                    self.policy.same_filesystem && !self.backend.same_device(root_dev, stat.dev);
                nodes[parent_index as usize].own.direct_dirs += 1;
                if self.policy.count_dir_overhead {
                    nodes[parent_index as usize].own.logical_size += stat.size;
                    match stat.blocks {
                        Some(blocks) => {
                            nodes[parent_index as usize].own.allocated_size +=
                                blocks.saturating_mul(512);
                        }
                        None => {
                            nodes[parent_index as usize].own.allocated_size += stat.size;
                            *allocated_is_estimate = true;
                        }
                    }
                }
                counter.add_entry(stat.blocks.unwrap_or(stat.size).saturating_mul(512), false);

                let child_index = nodes.len() as u32;
                let child_depth = nodes[parent_index as usize].depth + 1;
                nodes.push(DirNode {
                    parent: Some(parent_index),
                    name: stat.name.clone(),
                    path: relative,
                    depth: child_depth,
                    ..DirNode::default()
                });
                if skipped {
                    nodes[child_index as usize].flags |= dir_flags::MOUNT_SKIPPED;
                } else {
                    queue.push(child_index);
                }
            }
            EntryKind::Symlink => {
                nodes[parent_index as usize].own.symlinks += 1;
                counter.add_entry(0, false);
            }
            EntryKind::Other => {
                nodes[parent_index as usize].own.others += 1;
                counter.add_entry(0, false);
            }
        }
    }
}
