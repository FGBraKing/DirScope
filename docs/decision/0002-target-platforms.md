# ADR-0002：MVP 目标平台

| 项 | 内容 |
|---|---|
| 状态 | 已确认（2026-12-05） |
| 决策 | MVP 支持 macOS 与 Linux；Windows 延后 |

## 背景

task.md 要求"如果支持跨平台，需验证跨平台兼容"，没有指定范围。候选范围有三个：仅 macOS（业主的日常环境）、macOS 与 Linux、再加 Windows。范围直接决定计量语义要分多少支，以及测试矩阵有多大。

## 决策

macOS（APFS、HFS+）与 Linux（ext4、xfs、btrfs、tmpfs）在 MVP 中一等支持：同一套实现，两个平台都跑完整测试。Windows 放到 P2。

## 备选方案

- 仅 macOS：范围最小。但 Linux 是终端工具的主要分发目标，延后意味着架构缺少一次可移植性检验。
- 加 Windows：分配大小要另取（`st_blocks` 不适用），硬链接识别要按句柄取文件 ID，权限模型也不同，工作量和测试矩阵明显增加，与"简单"原则冲突。

## 后果

- 平台差异集中在一处：core 的 fs 模块按编译目标选择实现。
- 两个平台都是 Unix，`st_blocks`、`st_nlink`、`st_ino`、`st_dev` 语义一致，计量策略（spec.md 第 2 章）不需要按平台分叉，只有数值细节不同（macOS 部分已实测，见 oq.md；Linux 部分待补）。
- Linux 上的验证需要 Linux 环境，而开发机是 macOS，环境如何提供见 OQ-11。
- Windows 是 P2。架构不为其预留分支，但有了 fs 抽象层，将来接入时不需要改扫描引擎。

## 关联

需求决策 D-02；NFR-X-01；[ADR-0001](./0001-tech-stack.md)；[ADR-0009](./0009-filesystem-abstraction.md)。
