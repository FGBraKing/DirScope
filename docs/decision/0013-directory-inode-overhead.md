# ADR-0013：目录自身 inode 占用的平台实现

| 项 | 内容 |
|---|---|
| 状态 | 已确认（2026-12-05） |
| 决策 | 按 D-08"计入"执行：Linux 上把目录自身的 `st_blocks` 计入父目录的分配占用；APFS 上目录恒为 0 块，等效于不计入，不需要平台特例代码 |

## 背景

RV-17 发现 `ScanPolicy.count_dir_overhead` 在生产代码里恒为 `false`，与 D-08 的裁决不符。处理计划第 3 章第 3 项要求先在 Linux 上实测再定。

2026-12-05 在 `ssh <linux-host>` 的 Ubuntu 26.04.1（单核、ext2/ext3 类型输出）上用临时目录实测：

| 对象 | 结果 |
|---|---|
| 空目录 | `st_blocks = 8`（4096 字节），`st_size = 4096` |
| 含 100 个文件的目录 | `st_blocks = 8`，`st_size = 4096` |
| 1 GiB 稀疏文件 | `st_blocks = 0`，`st_size = 1073741824` |
| 符号链接 | `st_blocks = 0`，`st_size = 37`（目标路径长度） |

macOS 的 APFS 数据见 oq.md 的 V-01：目录 `st_blocks` 恒为 0。

## 决策

- 保持 D-08 不变，不改为"不计入"。
- `count_dir_overhead` 在 Linux 上为 `true`，其他平台为 `false`（APFS 上计入也等于加 0）。
- 目录自身的块计入父目录的直属占用，保持 `du` 的口径与现有聚合公式。
- 该开关影响配置摘要；Linux 与 macOS 的快照摘要不同是预期结果。

## 备选方案

- 修订 D-08 为不计入：Linux 上会与 `du` 的口径不一致。
- 所有平台都设为 true：APFS 上没有数值差异，但语义上更一致；权衡后选择按平台区分，避免把"实测为 0"误写成"规则如此"。

## 后果

- Linux 上扫描结果与 `du` 的目录块口径一致；macOS 结果不变。
- 需要平台相关的回归测试：`scan_directory_inode_overhead_is_optional`。
- 配置摘要在 Linux 上变化，跨平台的旧快照不能做增减量比较。

## 关联

RV-17；D-08；处理计划第 3 章第 3 项；oq.md 的 V-01、V-06；spec.md 第 2 章。
