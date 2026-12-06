# 质量门禁

## 1. 命令

外部命令一律用绝对路径。cargo 与 rustc 在 `$HOME/.cargo/bin/`。

| 用途 | 命令 |
|---|---|
| 格式检查 | `cargo fmt --all --check` |
| 格式化 | `cargo fmt --all` |
| Lint | `cargo clippy --workspace --all-targets -- -D warnings` |
| 全部测试 | `cargo test --workspace` |
| 只测 core | `cargo test -p dirscope-core` |
| 更新界面快照 | `UPDATE_SNAPSHOTS=1 cargo test -p dirscope-tui` |
| 基准 | 仓库没有 `benches/`，按 [基准报告](../reviews/2026-12-05-benchmark.md) 第 12 章用 `/usr/bin/time` 加进程内探针；脚本已在 `scripts/bench/` |
| 核对依赖 | `cargo tree --workspace --depth 1` |
| 文档校验 | `node scripts/check-docs.mjs` |
| 发布构建 | `cargo build --release` |

## 2. 分级

| 级别 | 何时 | 内容 |
|---|---|---|
| 提交前 | 每次提交 | 格式检查、lint、受影响 crate 的测试 |
| 步骤完成 | 每个实现步骤结束 | 全部测试、界面快照、依赖核对、文档校验，并对照 roadmap.md 里这一步的完成标志 |
| 基准 | 5-1、5-2 | 跑基准并记录结果 |
| 发布候选 | 5-3 | 发布构建加手工验收 |

提交前通过不了，就不要提交。步骤完成的核对结果要贴出真实的输出。

## 3. 规则

- **clippy 的警告就是错误**：命令里带 `-D warnings`，不接受"暂时先留着"。
- **快照评审**：更新快照的提交，评审时必须逐个看差异。快照变了意味着用户可见的界面变了。
- **性能回归**：基准的结果记录在 Phase 5 的报告里。并发默认值（`DEFAULT_JOBS`）的任何变更都需要一篇决策记录，现行依据是 [ADR-0015](../decision/0015-bounded-concurrency.md)。
- **覆盖率**：不设硬性的百分比。两条规则代替它：spec.md 第 9 章的场景清单必须全部有测试；修每个缺陷之前先写一个能复现它的失败测试。
- **真实文件系统的测试**默认包含在 `cargo test` 里。它们跑在临时目录里，秒级完成。以 root 运行时权限相关的用例会跳过并说明原因。
- **基准**不进常规检查，按需手动运行。

## 4. 文档校验

`scripts/check-docs.mjs` 检查 docs/ 下的全部 Markdown：

- 每张表格各行的列数一致。
- 引用到的编号（需求、裁决、风险、开放问题、不变量）都有定义，且没有重复定义。
- `文件名.md §N` 形式的章节引用指向确实存在的章节。
- 相对链接指向确实存在的文件。

任何文档改动之后都要跑。只改文档时，这是唯一需要跑的检查。

## 5. 持续集成

CI 已引入且仅 `workflow_dispatch` 手动触发，平台收敛为 `ubuntu-latest`，步骤为 fmt、clippy、test、check-docs，与第 2 节"步骤完成"的内容一致。macOS 不再列入 CI 需求，按本地开发门禁执行。

Linux 门禁以 CI 的 Ubuntu runner 为准；[oq.md](../oq.md) 的 OQ-11 记录保留为早期远程验证环境，不再作为日常门禁方式。
