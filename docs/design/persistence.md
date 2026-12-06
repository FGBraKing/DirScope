# 详细设计：持久化

| 项 | 内容 |
|---|---|
| 对应需求 | FR-D-01 至 FR-D-08、FR-O-09、FR-E-07、NFR-R 系列、NFR-D 系列 |
| 关联规格 | spec.md 第 6 章 |
| 关联决策 | [ADR-0003](../decision/0003-history-snapshot-scope.md)、[ADR-0007](../decision/0007-persistence-engine.md)、[ADR-0011](../decision/0011-subtree-refresh-storage.md)、[ADR-0020](../decision/0020-top-n-files.md)、[ADR-0021](../decision/0021-history-snapshots-and-trend.md) |
| 位置 | `crates/core/src/storage/` |

## 1. 文件布局

| 路径 | 内容 | 写入方 |
|---|---|---|
| `<data_dir>/dirscope.db` | SQLite 主文件 | storage |
| `<data_dir>/dirscope.db-wal`、`-shm` | WAL 的伴随文件 | SQLite |
| `<data_dir>/locks/<watch_id>.lock` | 扫描互斥锁 | service |
| `<data_dir>/logs/` | 运行日志 | cli 的日志初始化 |

配置文件的位置见 design/config.md。

## 2. 表结构（schema v2）

v2 相对 v1 只新增 `top_files` 表，其余表保持不变。

```sql
CREATE TABLE meta (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

-- 一份已提交的快照。
CREATE TABLE scans (
  scan_id                INTEGER PRIMARY KEY,
  watch_id               TEXT NOT NULL,
  status                 TEXT NOT NULL CHECK (status IN ('complete', 'incomplete')),
  started_at             TEXT NOT NULL,
  finished_at            TEXT NOT NULL,
  -- 监控目录根的合计
  logical_size           INTEGER NOT NULL,
  allocated_size         INTEGER NOT NULL,
  total_files            INTEGER NOT NULL,
  total_dirs             INTEGER NOT NULL,
  subtree_errors         INTEGER NOT NULL,
  vanished               INTEGER NOT NULL,
  hardlink_skipped       INTEGER NOT NULL,
  hardlink_skipped_bytes INTEGER NOT NULL,
  errors_total           INTEGER NOT NULL,
  config_digest          TEXT NOT NULL,
  partial_refresh_count  INTEGER NOT NULL DEFAULT 0,
  last_partial_at        TEXT
);

-- 一个目录一行。
CREATE TABLE dir_stats (
  scan_id            INTEGER NOT NULL REFERENCES scans(scan_id) ON DELETE CASCADE,
  dir_id             INTEGER NOT NULL,
  parent_id          INTEGER,
  name               TEXT NOT NULL,
  depth              INTEGER NOT NULL,
  path               TEXT NOT NULL,
  -- 直属部分
  own_logical_size   INTEGER NOT NULL,
  own_allocated_size INTEGER NOT NULL,
  direct_files       INTEGER NOT NULL,
  direct_dirs        INTEGER NOT NULL,
  symlinks           INTEGER NOT NULL,
  others             INTEGER NOT NULL,
  excluded           INTEGER NOT NULL,
  errors_here        INTEGER NOT NULL,
  -- 合计部分
  logical_size       INTEGER NOT NULL,
  allocated_size     INTEGER NOT NULL,
  total_files        INTEGER NOT NULL,
  total_dirs         INTEGER NOT NULL,
  subtree_errors     INTEGER NOT NULL,
  flags              INTEGER NOT NULL DEFAULT 0,
  scanned_at         TEXT NOT NULL,
  PRIMARY KEY (scan_id, dir_id)
);

CREATE INDEX dir_stats_parent ON dir_stats (scan_id, parent_id);
CREATE INDEX dir_stats_path   ON dir_stats (scan_id, path);

-- 每目录的有界 Top-N 候选，按排序位置保存。
CREATE TABLE top_files (
  scan_id        INTEGER NOT NULL REFERENCES scans(scan_id) ON DELETE CASCADE,
  dir_id         INTEGER NOT NULL,
  seq            INTEGER NOT NULL,
  name           TEXT NOT NULL,
  allocated_size INTEGER NOT NULL,
  logical_size   INTEGER NOT NULL,
  PRIMARY KEY (scan_id, dir_id, seq),
  FOREIGN KEY (scan_id, dir_id) REFERENCES dir_stats(scan_id, dir_id) ON DELETE CASCADE
);

CREATE TABLE scan_errors (
  scan_id INTEGER NOT NULL REFERENCES scans(scan_id) ON DELETE CASCADE,
  seq     INTEGER NOT NULL,
  path    TEXT NOT NULL,
  kind    TEXT NOT NULL,
  message TEXT NOT NULL,
  PRIMARY KEY (scan_id, seq)
);

-- 每个监控目录指向它的当前快照与上一份快照，并记录最近一次尝试。
CREATE TABLE watch_state (
  watch_id             TEXT PRIMARY KEY,
  current_scan_id      INTEGER REFERENCES scans(scan_id),
  previous_scan_id     INTEGER REFERENCES scans(scan_id),
  last_attempt_status  TEXT NOT NULL,
  last_attempt_at      TEXT,
  last_attempt_message TEXT
);
```

设计要点：

- **直属部分单独存列**，而不是只存合计。子树刷新后重算祖先时，需要"自身直属值加子目录合计之和"，有了这两组列，一条 `UPDATE` 就能完成（不变量 I-1 的直接体现）。
- **时间**是固定格式的 RFC 3339 UTC 文本（9 位小数），字典序等于时间序。
- **`path` 存相对路径**，并且建索引。子树刷新要按路径前缀删除，浏览时要按路径定位。
- **`meta`** 在 schema v1 里就没有读写方；版本判断用 SQLite 的 `user_version` 而非这张表，建表是为后续扩展留位（见 [ADR-0007](../decision/0007-persistence-engine.md)）。
- **`top_files.seq`** 是目录内排序位置；主键 `(scan_id, dir_id, seq)` 与到 `dir_stats`、`scans` 的级联删除保证快照清理和子树替换不会留下孤儿候选（ADR-0020）。

## 3. 存储接口

```rust
pub trait Store: Send + Sync {
    // 写入
    fn commit_full_scan(&self, watch_id: &WatchId, outcome: &ScanOutcome, retain: u32)
        -> Result<SnapshotMeta, StorageError>;
    fn apply_subtree_refresh(&self, watch_id: &WatchId, outcome: &ScanOutcome)
        -> Result<SnapshotMeta, StorageError>;
    fn record_attempt(&self, watch_id: &WatchId, status: ScanState, message: Option<&str>)
        -> Result<(), StorageError>;
    fn delete_watch_data(&self, watch_id: &WatchId) -> Result<(), StorageError>;
    fn delete_scans_not_in(&self, watch_ids: &[WatchId]) -> Result<u64, StorageError>;
    fn reset(&self) -> Result<(), StorageError>;

    // 读取
    /// 返回（当前快照，上一份快照）。
    fn snapshots(&self, watch_id: &WatchId)
        -> Result<Option<(SnapshotMeta, Option<SnapshotMeta>)>, StorageError>;
    /// 返回最多 limit 份快照，新→旧（ADR-0021）。
    fn snapshot_history(&self, watch_id: &WatchId, limit: u32)
        -> Result<Vec<SnapshotMeta>, StorageError>;
    fn watch_status(&self, watch_id: &WatchId) -> Result<WatchStatusRecord, StorageError>;
    fn dir(&self, scan_id: i64, path: &str) -> Result<Option<DirRecord>, StorageError>;
    fn children(&self, scan_id: i64, parent_id: u64) -> Result<Vec<DirRecord>, StorageError>;
    fn top_files(&self, scan_id: i64, dir_id: u64, limit: usize)
        -> Result<Vec<TopFile>, StorageError>;
    fn errors(&self, scan_id: i64, offset: u32, limit: u32)
        -> Result<Vec<ErrorEntry>, StorageError>;
    fn directories_up_to_depth(&self, scan_id: i64, max_depth: u32)
        -> Result<Vec<DirRecord>, StorageError>;

    // 维护
    fn integrity_check(&self) -> Result<(), StorageError>;
}
```

生产环境只有 `SqliteStore` 一个实现。测试也用它，数据库文件放在临时目录或用 `:memory:`。`WatchStatusRecord` 是 `watch_state` 表一行的直接映射：当前与上一份的扫描 ID，以及最近一次尝试的状态、时间、原因。

## 4. 事务

所有写操作都在一个事务里完成，用 `BEGIN IMMEDIATE` 开始，尽早取得写锁。

### 4.1 提交全量扫描

```
BEGIN IMMEDIATE
  state = SELECT current_scan_id, previous_scan_id FROM watch_state WHERE watch_id
  ids = SELECT scan_id FROM scans WHERE watch_id ORDER BY scan_id DESC
  对 ids 末尾超出 retain 的旧 id：
      UPDATE watch_state 解除 current/previous 对它的引用
      DELETE FROM scans WHERE scan_id = 旧 id                  级联删除明细
  new_id = INSERT INTO scans (...) VALUES (...)                  status 取自 outcome
  批量 INSERT INTO dir_stats                                     预处理语句，每批 512 行
  批量 INSERT INTO top_files                                     每目录最多 N 行，seq 为候选顺序
  批量 INSERT INTO scan_errors                                   最多 1000 条
  INSERT OR UPDATE watch_state
      SET previous_scan_id = state.current_scan_id
          current_scan_id  = new_id
          last_attempt_*  = 本次结果
COMMIT
```

- 任何一步失败都回滚，旧快照不受影响。
- 首次扫描时 `current_scan_id` 为空，`previous_scan_id` 保持为空。
- `state.current_scan_id` 在清理前读取；即使触发清理，它也不会被删除（`retain >= 2`），因此仍可作为新的 `previous`。
- 事务在扫描线程上执行，不在界面线程上（design/service.md）。

### 4.2 子树刷新

```
BEGIN IMMEDIATE
  state = SELECT current_scan_id FROM watch_state WHERE watch_id
      为空则返回 NotFound，由应用服务回退为全量扫描
  target = SELECT dir_id, parent_id FROM dir_stats
           WHERE scan_id = current AND path = 子树根路径
      不存在则返回 NotFound
  DELETE FROM top_files WHERE scan_id = current AND dir_id IN (
      SELECT dir_id FROM dir_stats
      WHERE scan_id = current AND (path = 子树根路径 OR 路径在子树路径前缀内)
  )
  DELETE FROM dir_stats
      WHERE scan_id = current AND path >= 子树根路径 || '/' AND path < 子树根路径 || '0'
  DELETE FROM dir_stats WHERE scan_id = current AND dir_id = (子树根的 dir_id)
  base = SELECT MAX(dir_id) FROM dir_stats WHERE scan_id = current
  批量 INSERT：outcome.dirs 的 dir_id 加上 base + 1；范围根的 parent_id 设为 target.parent_id
  批量 INSERT INTO top_files：按新 dir_id 写入本轮候选
  沿祖先链重算：从 target.parent_id 开始，逐级向上直到根
      UPDATE dir_stats SET
        logical_size   = own_logical_size   + 子目录 logical_size 之和
        allocated_size = own_allocated_size + 子目录 allocated_size 之和
        total_files    = direct_files       + 子目录 total_files 之和
        total_dirs     = direct_dirs        + 子目录 total_dirs 之和
        subtree_errors = errors_here        + 子目录 subtree_errors 之和
        flags          = flags | TOTALS_PARTIAL
      WHERE scan_id = current AND dir_id = 当前祖先
  UPDATE scans SET 根的合计 = 根行的新合计,
                   partial_refresh_count = partial_refresh_count + 1,
                   last_partial_at = outcome.finished_at
  UPDATE watch_state SET last_attempt_* = 本次结果
COMMIT
```

- **路径前缀删除**用范围查询。`/` 的下一个 ASCII 字符是 `0`，所以区间 `[P/, P0)` 恰好覆盖 P 之下所有的路径，并命中 `dir_stats_path` 索引。
- **`dir_id` 接着分配**，保证快照内不重复（不变量 I-3）。
- **祖先链**的长度就是子树根的深度，通常在十几层以内，每层一条 `UPDATE`。
- 子树刷新不产生新的 `scans` 行，也不切换当前与上一份快照。
- `top_files` 先按子树路径对应的 `dir_id` 显式删除再按新 `dir_id` 插入；不依赖级联删除，避免刷新后读到上一版候选（ADR-0020）。

### 4.3 删除与重置

| 操作 | 内容 |
|---|---|
| `delete_watch_data` | 一个事务里删除该监控目录的全部 `scans` 与 `watch_state`，明细级联删除 |
| `delete_scans_not_in` | 启动对账：删除清单里已经没有的监控目录的扫描数据，返回删除的监控目录数（不是扫描份数） |
| `reset` | 清空全部业务表，然后 `VACUUM` |

## 5. 保留策略

每个监控目录最多 `history.retain` 份（默认 5、允许 2..=20；ADR-0021）。清理发生在提交新快照的同一个事务里，且**先解除 `watch_state.current/previous_scan_id` 对旧快照的引用并删除最旧快照，再插入新快照**：反过来做会让释放的页来不及复用，库文件涨到 `retain+1` 份的页数。删除数量是 `已有份数 + 1 - retain`（下限 0）；`retain >= 2` 保证刚提交的快照和成为新 `previous` 的旧 `current` 不会被删。`watch_state` 的两列仍只描述主列表 delta，与保留份数无关。

`snapshot_history(watch_id, limit)` 按 `scan_id` 倒序返回元数据，先查 `scans` 的 id 列表再逐条复用 `load_scan_meta`；`scans(watch_id, scan_id DESC)` 索引已追加到 v2 的 `SCHEMA_SQL` 与 `MIGRATIONS[0]`，不新增 schema 版本。

## 6. 模块划分

| 文件 | 内容 |
|---|---|
| `mod.rs` | `Store` trait 与 `StorageError` |
| `sqlite/mod.rs` | `SqliteStore`：打开、连接管理、PRAGMA |
| `sqlite/schema.rs` | 建表语句 |
| `sqlite/migrate.rs` | 版本管理与迁移 |
| `sqlite/queries.rs` | 写操作的 SQL：提交、子树刷新、祖先重算 |
| `sqlite/queries_read.rs` | 读操作的 SQL：当前/上一份快照、历史快照列表、状态、目录行、Top-N 候选、错误明细、按类别统计整份快照的错误数 |
| `sqlite/queries_maintenance.rs` | 维护操作的 SQL：尝试记录、删除、对账、重置 |

## 7. 迁移

- schema 版本存在 `PRAGMA user_version` 里，当前版本是 2。
- 迁移脚本是有序数组，每一项是一个版本的 SQL。`MIGRATIONS[0]` 对应 v1→v2，旧库打开时从 `version - 1` 开始取脚本；这修正了原先按数组下标直接当版本导致的 off-by-one。新库直接执行 `SCHEMA_SQL` 建到 v2，不重复跑迁移。
- 每个脚本一个事务，结束后把 `user_version` 更新到目标版本。
- 版本比程序认识的最大版本还大：返回 `StorageError::SchemaTooNew`。拒绝打开并提示升级程序，不动任何数据。
- 版本较旧且没有可用的迁移脚本：返回 `StorageError::CannotMigrate`，调用方丢弃数据并重建。

## 8. 损坏与恢复

| 情况 | 怎么发现 | 怎么处理 |
|---|---|---|
| 文件不是数据库，或者页损坏 | 打开失败，或 `quick_check` 失败（TUI 在首帧后的后台、显式 `dirscope check` 在运行时；普通 CLI 命令不主动跑） | `StorageError::Corrupt`。界面的阻断错误界面提供恢复入口：调用导出的独立函数 `recover_corrupt_database(data_dir)`，把文件改名为 `dirscope.db.corrupt-<时间戳>` 后新建，不直接删除。它不经过应用服务，因为此时服务还打不开 |
| 上次异常退出留下未完成的扫描 | 不需要发现 | 未提交的扫描在事务回滚后不存在，没有残留 |
| 清单里的目录在数据库里留下孤儿数据 | 启动对账 | 删除孤儿扫描。清单文件本身损坏时跳过对账，避免误删 |
| 数据库被另一个进程锁住 | `SQLITE_BUSY` 超过 `busy_timeout` | `StorageError::Busy`，提示稍后重试 |
| 磁盘满 | 写入返回错误 | 回滚，旧快照不受影响，提示用户 |

## 9. 并发

- **连接**：`SqliteStore` 持有两个连接，一个读、一个写，各由一把互斥锁保护。
- **PRAGMA**：每个连接打开时设置 `journal_mode = WAL`、`synchronous = NORMAL`、`foreign_keys = ON`、`busy_timeout = 5000`。
- **读写互不阻塞**：WAL 模式下，读连接在写事务进行期间照常读取，读到的是事务开始前的完整快照。
- **进程内**：只有一个写连接，写操作天然串行。
- **跨进程**：多个进程的写操作由 SQLite 的文件锁串行化，等待超过 `busy_timeout` 报 `Busy`。
- **扫描互斥**不在这一层：由应用服务用文件锁处理（design/service.md）。

## 10. 查询

| 用途 | 查询 | 用到的索引 |
|---|---|---|
| 列出直接子目录 | `WHERE scan_id = ? AND parent_id = ?` | `dir_stats_parent` |
| 按路径定位目录 | `WHERE scan_id = ? AND path = ?` | `dir_stats_path` |
| 读取目录 Top-N | `WHERE scan_id = ? AND dir_id = ? ORDER BY seq LIMIT ?` | 主键 |
| 错误明细分页 | `WHERE scan_id = ? ORDER BY seq LIMIT ? OFFSET ?` | 主键 |
| 报告按深度取目录 | `WHERE scan_id = ? AND depth <= ? ORDER BY path` | `dir_stats_path` |

子目录的排序在服务层做，SQL 不带 `ORDER BY`。

## 11. 体积估算

`dir_stats` 每行约 200 字节（含路径与两个索引）【经验值】。10 万个目录一份快照约 20 MB，两份约 40 MB，在 NFR-D-01 的预算内；按 ADR-0021 保留 5 份时约 100 MB，20 份时约 400 MB，超出 NFR-D-01 的单份口径，是配置上限的已知代价。`top_files` 每目录最多 N 行，默认 N 为 10，上限 100；体积按目录数乘以保留份数再乘以 N 增长，不随文件总数增长。

如果实测超出预算，备选方案是把重复出现的名称（`src`、`node_modules` 这类）归一化成整数 ID，放进单独的名称表。

## 12. 错误类型

```rust
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("cannot open or migrate the database: {0}")]
    Open(String),
    #[error("database file is corrupt: {0}")]
    Corrupt(String),
    #[error("database was created by a newer version of DirScope")]
    SchemaTooNew,
    #[error("database schema cannot be migrated")]
    CannotMigrate,
    #[error("database is busy")]
    Busy,
    #[error("requested data was not found")]
    NotFound,
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}
```
