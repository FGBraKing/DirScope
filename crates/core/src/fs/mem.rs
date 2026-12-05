//! 内存文件系统：测试替身，只在 `test-util` feature 下导出。
//!
//! 目录树在构造时一次性确定，读取时按路径查找直接子项。
//! 支持三类故障注入：`fail_after` 让第 n 次读目录失败，
//! `remove_before_scan` 模拟扫描开始前目录消失，`hold` 让第 n 次读目录阻塞。

use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use crate::domain::EntryErrorKind;

use super::{DeviceId, EntryError, EntryKind, EntryStat, FsBackend, InodeKey, PathInfo};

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
}

/// 一块可被测试放行的屏障。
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

/// 内存文件系统。通过 [`MemFs::builder`] 构造。
#[derive(Clone, Debug)]
pub struct MemFs {
    inner: Arc<Mutex<Inner>>,
}

impl MemFs {
    /// 新建一个 builder。
    pub fn builder() -> MemFsBuilder {
        MemFsBuilder::default()
    }

    /// 放行 `hold` 注入的阻塞读取。
    pub fn release(&self) {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.gate.release();
    }

    /// 返回当前被 `hold` 阻塞的读取次数，供测试对齐时机。
    pub fn held_count(&self) -> usize {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.active_holds.load(Ordering::SeqCst)
    }

    /// 测试时移除一个路径，模拟监控目录失联。
    pub fn remove_path(&self, path: &Path) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.nodes.remove(path);
        if let Some(parent) = path.parent()
            && let Some(children) = inner.children.get_mut(parent)
        {
            children.retain(|candidate| candidate != path);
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

    fn read_dir(
        &self,
        dir: &Path,
    ) -> Result<Box<dyn Iterator<Item = Result<EntryStat, EntryError>> + Send>, EntryError> {
        // 只有序号恰好等于 hold_at 的这一次读取会等待；其余调用不受影响。
        // 屏障必须在锁外等待，否则会阻塞其他读取与 release。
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
        if inner.nodes.contains_key(path) {
            Ok(path.to_path_buf())
        } else {
            Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("no such path: {}", path.display()),
            ))
        }
    }

    fn same_device(&self, a: DeviceId, b: DeviceId) -> bool {
        a == b
    }
}

/// [`MemFs`] 的构造器。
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
                self.inner.nodes.insert(
                    parent.to_path_buf(),
                    Node {
                        path: parent.to_path_buf(),
                        kind: EntryKind::Dir,
                        size: 0,
                        blocks: Some(0),
                        nlink: Some(2),
                        inode: None,
                        dev,
                        denied: false,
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

    fn next_inode(&mut self) -> InodeKey {
        self.next_inode += 1;
        InodeKey {
            dev: 1,
            ino: self.next_inode,
        }
    }

    /// 添加一个常规文件，块数按 4096 字节向上取整。
    pub fn file(mut self, path: &str, size: u64) -> Self {
        let blocks = size.div_ceil(DEFAULT_BLOCK_SIZE) * (DEFAULT_BLOCK_SIZE / BLOCK_BYTES);
        let inode = self.next_inode();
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
            },
        );
        self
    }

    /// 添加一个目录。
    pub fn dir(mut self, path: &str) -> Self {
        self.insert(
            path,
            Node {
                path: Self::normalize(path),
                kind: EntryKind::Dir,
                size: 0,
                blocks: Some(0),
                nlink: Some(2),
                inode: None,
                dev: DeviceId(1),
                denied: false,
            },
        );
        self
    }

    /// 添加一个符号链接，逻辑大小等于目标路径的长度。
    pub fn symlink(mut self, path: &str, target: &str) -> Self {
        let inode = self.next_inode();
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
            },
        );
        self
    }

    /// 添加两个共享 inode 的文件，模拟硬链接。
    pub fn hardlink(mut self, a: &str, b: &str, size: u64) -> Self {
        let inode = self.next_inode();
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
                },
            );
        }
        self
    }

    /// 添加一个稀疏文件：`size` 是逻辑大小，`allocated_bytes` 是实际分配字节数。
    pub fn sparse(mut self, path: &str, size: u64, allocated_bytes: u64) -> Self {
        let inode = self.next_inode();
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
            },
        );
        self
    }

    /// 添加一个读取时返回权限错误的目录。
    pub fn denied(mut self, path: &str) -> Self {
        self.insert(
            path,
            Node {
                path: Self::normalize(path),
                kind: EntryKind::Dir,
                size: 0,
                blocks: Some(0),
                nlink: Some(2),
                inode: None,
                dev: DeviceId(1),
                denied: true,
            },
        );
        self
    }

    /// 添加一个位于不同设备上的目录。
    pub fn mount(mut self, path: &str, dev: DeviceId) -> Self {
        self.insert(
            path,
            Node {
                path: Self::normalize(path),
                kind: EntryKind::Dir,
                size: 0,
                blocks: Some(0),
                nlink: Some(2),
                inode: None,
                dev,
                denied: false,
            },
        );
        self
    }

    /// 让第 `n` 次读目录返回权限错误。
    pub fn fail_after(mut self, n: u64) -> Self {
        self.inner.fail_after = Some(n);
        self
    }

    /// 让指定路径在扫描开始前消失。
    pub fn remove_before_scan(mut self, path: &str) -> Self {
        self.inner.removed.push(Self::normalize(path));
        self
    }

    /// 让第 `n` 次读目录阻塞，直到调用 [`MemFs::release`]。
    pub fn hold(mut self, n: u64) -> Self {
        self.inner.hold_at = Some(n);
        self
    }

    /// 构造 [`MemFs`]。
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
