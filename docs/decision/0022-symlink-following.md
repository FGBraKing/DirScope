# ADR-0022：跟随符号链接与环检测

| 项 | 内容 |
|---|---|
| 状态 | 已确认（2026-12-06） |
| 决策 | 默认不跟随符号链接；`scan.follow_symlinks = true` 开启跟随，扫描层按 `(dev, ino)` 路径栈检测祖先环并跳过，仍遵守 `same_filesystem` |

## 背景

FR-S-16 与 FR-C-05 在 MVP 阶段固定"不跟随、配置键预留"。业主于 2026-12-06 确认 P1 口径：保留默认语义，但允许通过配置开启跟随，并要求避免自环、父子环与共享目标导致的误判。现有 `FsBackend` 只提供不跟随的 `read_dir` 与 `stat_path`；环检测属于遍历语义，不能放进文件系统抽象层。

## 决策

- `ScanConfig.follow_symlinks` 默认 `false`，配置校验接受 `true` 与 `false`。开启时写入 `ScanPolicy.follow_symlinks`，并纳入 config digest；因为它改变计量口径，不与 `top_files.count`、`history.retain` 一样被摘要忽略。
- `FsBackend` 增加 `stat_follow(path) -> FollowStat`：`RealFs` 用 `fs::metadata` 与 `canonicalize`，`MemFs` 保存链接目标并支持相对目标、链式解析、悬空与循环受控错误。`stat_follow` 只返回目标元数据与解析后的路径，不做环判定。
- 扫描树为每个目录保存从根到当前目录的 `(dev, ino)` 栈。根 inode 由 `stat_follow` 获取；普通子目录与跟随的符号链接各把自己的目标 inode 压入新的共享栈，`Child` 随入队携带该栈。兄弟目录使用各自栈副本，不用全局 visited 集合。
- 符号链接始终计入 `symlinks`。开启跟随后：
  - 目标是目录且不在祖先栈时，以链接的相对路径创建子目录节点，但 `read_dir` 走规范目标路径；目标设备在 `same_filesystem = true` 下与根不同则只登记 `MOUNT_SKIPPED` 节点，不入队。
  - 目标的 `(dev, ino)` 已在祖先栈时只计符号链接，不创建节点、不报错、不 fatal。
  - 目标是文件时把目标大小计入当前目录的 `own.logical_size` 与 `own.allocated_size`，但不增加 `direct_files`，符号链接与跟随目标都不进入 Top-N。单次扫描的硬链接去重仍按既有规则适用。
  - 悬空、循环解析错误或其他读取失败记为条目错误，结果为 `Incomplete`，不中止整次扫描。
- 取消检查点、隐藏文件、排除规则、进度节流、聚合与持久化语义均不变。

## 备选方案

- **在 `FsBackend` 内部维护 visited 集合**：接口会变成有状态的遍历器，且兄弟引用同一目标时容易误判；不采用。
- **用全局 visited 集合去重所有已访问 inode**：兄弟链接指向同一目录会被第二个链接误判为环，覆盖合法的 DAG 形态；不采用。
- **只按路径字符串检测环**：硬链接、相对符号链接与 `..` 会绕过检测；改用 `(dev, ino)`。
- **把跟随目标当普通文件进入 Top-N**：会破坏 ADR-0020 中"符号链接不进入 Top-N"的口径，也会让符号链接别名占据大文件候选；不采用。

## 后果

- 默认关闭，7-4 与 7-5 的行为、摘要与快照可比性保持不变。
- 开启后能看到符号链接目标的子树与目标文件的体积，但同一个 inode 可能通过不同链接路径出现多次；单次扫描内只对文件应用硬链接去重，目录别名按路径分别成节点。
- 跨 watch 的别名重复计量仍可能存在：重叠检测基于添加监控目录时的 canonical 路径，两个不同路径的别名不会自动合并为重叠监控。
- 开启跟随会改变体积口径，前后两份快照的 config digest 不同，界面不显示不可比的增减量。
- `MemFs` 需要维护链接目标与 inode 才能覆盖链式解析、悬空和循环；这是测试替身的维护成本，不影响生产后端接口的其他调用方。

## 关联

FR-S-16；FR-C-05；[ADR-0009](./0009-filesystem-abstraction.md)、[ADR-0020](./0020-top-n-files.md)；[design/scanning.md](../design/scanning.md)、[design/config.md](../design/config.md)、[design/testing.md](../design/testing.md)。
