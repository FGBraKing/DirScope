//! In-memory filesystem: test double, exported only under the `test-util` feature.
//!
//! The directory tree is fixed at construction; reads look up direct children by path.
//! Supports three kinds of fault injection: `fail_after` makes the n-th directory read fail,
//! `remove_before_scan` simulates a directory disappearing before the scan starts, and `hold` makes the n-th directory read block.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use crate::domain::EntryErrorKind;

use super::{
    DeviceId, EntryError, EntryKind, EntryStat, FollowStat, FsBackend, InodeKey, PathInfo,
};

const DEFAULT_BLOCK_SIZE: u64 = 4096;
const BLOCK_BYTES: u64 = 512;

#[derive(Clone, Debug)]
struct Node {
    path: PathBuf,
    kind: EntryKind,
    size: u64,
    blocks: Option<u64>,
    nlink: Option<u32>,
    inode: Option<InodeKey>,
    dev: DeviceId,
    denied: bool,
    /// Target of a symbolic link, stored as written so relative links resolve against the link's parent.
    symlink_target: Option<PathBuf>,
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => result.push(prefix.as_os_str()),
            Component::RootDir => result.push(Path::new("/")),
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            Component::Normal(part) => result.push(part),
        }
    }
    result
}

fn resolve_target(base: &Path, target: &Path) -> PathBuf {
    if target.is_absolute() {
        normalize_path(target)
    } else {
        normalize_path(&base.join(target))
    }
}

/// A barrier that tests can release.
#[derive(Debug, Default)]
struct Gate {
    released: Mutex<bool>,
    wake: Condvar,
}

impl Gate {
    fn wait_until_released(&self) {
        let mut released = self.released.lock().unwrap_or_else(|e| e.into_inner());
        while !*released {
            released = self.wake.wait(released).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn release(&self) {
        let mut released = self.released.lock().unwrap_or_else(|e| e.into_inner());
        *released = true;
        self.wake.notify_all();
    }
}

#[derive(Debug, Default)]
struct Inner {
    nodes: BTreeMap<PathBuf, Node>,
    children: HashMap<PathBuf, Vec<PathBuf>>,
    read_calls: AtomicU64,
    fail_after: Option<u64>,
    removed: Vec<PathBuf>,
    hold_at: Option<u64>,
    gate: Arc<Gate>,
    active_holds: AtomicUsize,
}

/// In-memory filesystem. Construct with [`MemFs::builder`].
#[derive(Clone, Debug)]
pub struct MemFs {
    inner: Arc<Mutex<Inner>>,
}

impl MemFs {
    /// Creates a new builder.
    pub fn builder() -> MemFsBuilder {
        MemFsBuilder::default()
    }

    /// Releases a blocked read injected by `hold`.
    pub fn release(&self) {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.gate.release();
    }

    /// Returns the number of reads currently blocked by `hold`, so tests can align timing.
    pub fn held_count(&self) -> usize {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.active_holds.load(Ordering::SeqCst)
    }

    /// Removes a path during tests to simulate a watched directory becoming unavailable.
    pub fn remove_path(&self, path: &Path) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.nodes.remove(path);
        if let Some(parent) = path.parent()
            && let Some(children) = inner.children.get_mut(parent)
        {
            children.retain(|candidate| candidate != path);
        }
    }

    /// Follow symlink chains to the final node, with a visited set that bounds cycles.
    fn resolve_node(inner: &Inner, path: &Path) -> Result<(PathBuf, Node), EntryError> {
        let mut current = normalize_path(path);
        let mut visited = HashSet::new();
        loop {
            if !visited.insert(current.clone()) {
                return Err(EntryError::new(
                    EntryErrorKind::Io,
                    format!("symlink loop: {}", current.display()),
                ));
            }
            let Some(node) = inner.nodes.get(&current).cloned() else {
                return Err(EntryError::new(
                    EntryErrorKind::Io,
                    format!("dangling symlink: {}", current.display()),
                ));
            };
            let Some(target) = node.symlink_target.as_ref() else {
                return Ok((current, node));
            };
            let parent = current.parent().unwrap_or_else(|| Path::new("/"));
            current = resolve_target(parent, target);
        }
    }
}

impl FsBackend for MemFs {
    fn stat_root(&self, path: &Path) -> Result<DeviceId, EntryError> {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        match inner.nodes.get(path) {
            Some(node) if node.kind == EntryKind::Dir => Ok(node.dev),
            Some(_) => Err(EntryError::new(
                EntryErrorKind::Io,
                format!("not a directory: {}", path.display()),
            )),
            None => Err(EntryError::new(
                EntryErrorKind::Io,
                format!("no such directory: {}", path.display()),
            )),
        }
    }

    fn stat_path(&self, path: &Path) -> Result<PathInfo, EntryError> {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        match inner.nodes.get(path) {
            None => Ok(PathInfo {
                exists: false,
                is_dir: false,
                readable: false,
                is_symlink: false,
            }),
            Some(node) => Ok(PathInfo {
                exists: true,
                is_dir: node.kind == EntryKind::Dir,
                readable: !node.denied,
                is_symlink: node.kind == EntryKind::Symlink,
            }),
        }
    }

    fn stat_follow(&self, path: &Path) -> Result<FollowStat, EntryError> {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let (target, node) = Self::resolve_node(&inner, path)?;
        let inode = node.inode.ok_or_else(|| {
            EntryError::new(
                EntryErrorKind::Io,
                format!("missing inode: {}", target.display()),
            )
        })?;
        Ok(FollowStat {
            target,
            dev: node.dev,
            inode,
            is_dir: node.kind == EntryKind::Dir,
            size: node.size,
            blocks: node.blocks,
            nlink: node.nlink,
        })
    }

    fn read_dir(
        &self,
        dir: &Path,
    ) -> Result<Box<dyn Iterator<Item = Result<EntryStat, EntryError>> + Send>, EntryError> {
        // Only the read whose sequence number equals hold_at waits; other calls are unaffected.
        // The barrier must be waited on outside the lock, or it would block other reads and release.
        let (should_wait, gate) = {
            let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let call = inner.read_calls.fetch_add(1, Ordering::SeqCst) + 1;
            if inner.fail_after == Some(call) {
                return Err(EntryError::new(
                    EntryErrorKind::PermissionDenied,
                    format!("injected failure at read {call}"),
                ));
            }
            let should_wait = inner.hold_at == Some(call);
            if should_wait {
                inner.active_holds.fetch_add(1, Ordering::SeqCst);
            }
            (should_wait, Arc::clone(&inner.gate))
        };
        if should_wait {
            gate.wait_until_released();
            let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.active_holds.fetch_sub(1, Ordering::SeqCst);
        }

        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.removed.iter().any(|path| path.as_path() == dir) {
            let mut error = EntryError::new(
                EntryErrorKind::Io,
                format!("no such directory: {}", dir.display()),
            );
            error.vanished = true;
            return Err(error);
        }
        match inner.nodes.get(dir) {
            None => Err(EntryError::new(
                EntryErrorKind::Io,
                format!("no such directory: {}", dir.display()),
            )),
            Some(node) if node.kind != EntryKind::Dir => Err(EntryError::new(
                EntryErrorKind::Io,
                format!("not a directory: {}", dir.display()),
            )),
            Some(node) if node.denied => Err(EntryError::new(
                EntryErrorKind::PermissionDenied,
                format!("permission denied: {}", dir.display()),
            )),
            Some(_) => {
                let paths = inner.children.get(dir).cloned().unwrap_or_default();
                let mut children = Vec::with_capacity(paths.len());
                for path in paths {
                    let Some(candidate) = inner.nodes.get(&path) else {
                        continue;
                    };
                    children.push(EntryStat {
                        name: candidate
                            .path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        kind: candidate.kind,
                        size: candidate.size,
                        blocks: candidate.blocks,
                        nlink: candidate.nlink,
                        inode: candidate.inode,
                        dev: candidate.dev,
                    });
                }
                Ok(Box::new(children.into_iter().map(Ok)))
            }
        }
    }

    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        Self::resolve_node(&inner, path)
            .map(|(target, _)| target)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error.message))
    }

    fn same_device(&self, a: DeviceId, b: DeviceId) -> bool {
        a == b
    }
}

/// Builder for [`MemFs`].
#[derive(Debug, Default)]
pub struct MemFsBuilder {
    inner: Inner,
    next_inode: u64,
}

impl MemFsBuilder {
    fn normalize(path: &str) -> PathBuf {
        PathBuf::from(path)
    }

    fn ensure_parents(&mut self, path: &Path, dev: DeviceId) {
        let mut current = path.parent();
        while let Some(parent) = current {
            if parent.as_os_str().is_empty() || parent == Path::new("/") {
                break;
            }
            if !self.inner.nodes.contains_key(parent) {
                let inode = self.next_inode(dev);
                self.inner.nodes.insert(
                    parent.to_path_buf(),
                    Node {
                        path: parent.to_path_buf(),
                        kind: EntryKind::Dir,
                        size: 0,
                        blocks: Some(0),
                        nlink: Some(2),
                        inode: Some(inode),
                        dev,
                        denied: false,
                        symlink_target: None,
                    },
                );
            }
            current = parent.parent();
        }
    }

    fn insert(&mut self, path: &str, node: Node) {
        let path = Self::normalize(path);
        self.ensure_parents(&path, node.dev);
        self.inner.nodes.insert(path, node);
    }

    fn next_inode(&mut self, dev: DeviceId) -> InodeKey {
        self.next_inode += 1;
        InodeKey {
            dev: dev.0,
            ino: self.next_inode,
        }
    }

    /// Adds a regular file, with the block count rounded up to 4096-byte units.
    pub fn file(mut self, path: &str, size: u64) -> Self {
        let blocks = size.div_ceil(DEFAULT_BLOCK_SIZE) * (DEFAULT_BLOCK_SIZE / BLOCK_BYTES);
        let inode = self.next_inode(DeviceId(1));
        self.insert(
            path,
            Node {
                path: Self::normalize(path),
                kind: EntryKind::File,
                size,
                blocks: Some(blocks),
                nlink: Some(1),
                inode: Some(inode),
                dev: DeviceId(1),
                denied: false,
                symlink_target: None,
            },
        );
        self
    }

    /// Adds a directory.
    pub fn dir(mut self, path: &str) -> Self {
        let inode = self.next_inode(DeviceId(1));
        self.insert(
            path,
            Node {
                path: Self::normalize(path),
                kind: EntryKind::Dir,
                size: 0,
                blocks: Some(0),
                nlink: Some(2),
                inode: Some(inode),
                dev: DeviceId(1),
                denied: false,
                symlink_target: None,
            },
        );
        self
    }

    /// Adds a symbolic link, with logical size equal to the length of the target path.
    pub fn symlink(mut self, path: &str, target: &str) -> Self {
        let inode = self.next_inode(DeviceId(1));
        self.insert(
            path,
            Node {
                path: Self::normalize(path),
                kind: EntryKind::Symlink,
                size: target.len() as u64,
                blocks: Some(0),
                nlink: Some(1),
                inode: Some(inode),
                dev: DeviceId(1),
                denied: false,
                symlink_target: Some(PathBuf::from(target)),
            },
        );
        self
    }

    /// Adds two files sharing an inode to simulate hard links.
    pub fn hardlink(mut self, a: &str, b: &str, size: u64) -> Self {
        let inode = self.next_inode(DeviceId(1));
        let blocks = size.div_ceil(DEFAULT_BLOCK_SIZE) * (DEFAULT_BLOCK_SIZE / BLOCK_BYTES);
        for path in [a, b] {
            self.insert(
                path,
                Node {
                    path: Self::normalize(path),
                    kind: EntryKind::File,
                    size,
                    blocks: Some(blocks),
                    nlink: Some(2),
                    inode: Some(inode),
                    dev: DeviceId(1),
                    denied: false,
                    symlink_target: None,
                },
            );
        }
        self
    }

    /// Adds a sparse file: `size` is the logical size and `allocated_bytes` is the actual allocated byte count.
    pub fn sparse(mut self, path: &str, size: u64, allocated_bytes: u64) -> Self {
        let inode = self.next_inode(DeviceId(1));
        self.insert(
            path,
            Node {
                path: Self::normalize(path),
                kind: EntryKind::File,
                size,
                blocks: Some(allocated_bytes / BLOCK_BYTES),
                nlink: Some(1),
                inode: Some(inode),
                dev: DeviceId(1),
                denied: false,
                symlink_target: None,
            },
        );
        self
    }

    /// Adds a directory that returns a permission error when read.
    pub fn denied(mut self, path: &str) -> Self {
        let inode = self.next_inode(DeviceId(1));
        self.insert(
            path,
            Node {
                path: Self::normalize(path),
                kind: EntryKind::Dir,
                size: 0,
                blocks: Some(0),
                nlink: Some(2),
                inode: Some(inode),
                dev: DeviceId(1),
                denied: true,
                symlink_target: None,
            },
        );
        self
    }

    /// Adds a directory on a different device.
    pub fn mount(mut self, path: &str, dev: DeviceId) -> Self {
        let inode = self.next_inode(dev);
        self.insert(
            path,
            Node {
                path: Self::normalize(path),
                kind: EntryKind::Dir,
                size: 0,
                blocks: Some(0),
                nlink: Some(2),
                inode: Some(inode),
                dev,
                denied: false,
                symlink_target: None,
            },
        );
        self
    }

    /// Makes the `n`-th directory read return a permission error.
    pub fn fail_after(mut self, n: u64) -> Self {
        self.inner.fail_after = Some(n);
        self
    }

    /// Makes a specified path disappear before the scan starts.
    pub fn remove_before_scan(mut self, path: &str) -> Self {
        self.inner.removed.push(Self::normalize(path));
        self
    }

    /// Makes the `n`-th directory read block until [`MemFs::release`] is called.
    pub fn hold(mut self, n: u64) -> Self {
        self.inner.hold_at = Some(n);
        self
    }

    /// Constructs [`MemFs`].
    pub fn build(mut self) -> MemFs {
        for path in self.inner.nodes.keys() {
            if let Some(parent) = path.parent() {
                self.inner
                    .children
                    .entry(parent.to_path_buf())
                    .or_default()
                    .push(path.clone());
            }
        }
        MemFs {
            inner: Arc::new(Mutex::new(self.inner)),
        }
    }
}
