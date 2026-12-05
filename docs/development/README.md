# 开发规范与约束（development/）

Phase 4 动工之前定下来的"**怎么写代码、按什么流程写、门禁是什么**"。实现阶段的每个提交都受这里约束。

## 索引

| 文档 | 内容 |
|---|---|
| [conventions.md](./conventions.md) | 编码规范：工具链、风格、命名、错误处理、日志、注释、可见性与边界 |
| [workflow.md](./workflow.md) | 工作流：仓库与分支、提交、每个步骤的做法、评审清单、文档同步 |
| [dependencies.md](./dependencies.md) | 依赖清单与政策 |
| [quality-gates.md](./quality-gates.md) | 质量门禁：命令、分级、快照评审、性能回归 |

## 动工前检查清单

2026-12-05 重新核对，六项全部满足；证据见 [roadmap.md](../roadmap.md) 第 1 章与[处理记录](../reviews/2026-12-05-remediation.md)。

- [x] Phase 3 的设计评审通过，decision/0005 至 0011 的状态改为"已确认"。
- [x] dependencies.md 里的生产依赖清单得到确认；RV-35 删除零引用依赖后再次核对。
- [x] macOS 上的平台行为实测（oq.md 的 V-01 至 V-06）已完成，结论回填到 spec.md 第 2 章。
- [x] oq.md 里阻塞 4-1 与 4-2 的问题已经解决：OQ-11、OQ-05、OQ-10、OQ-16。
- [x] 仓库已经初始化，分支策略按 workflow.md。
- [x] Linux 验证环境就绪（OQ-11）：用 `ssh <linux-host>` 的 Ubuntu，格式检查、lint、全部测试已通过；真实目录的手工验收已取消，见[验收记录](../reviews/2026-12-05-acceptance.md)。

## 贯穿全程的约束

- **只读**：任何代码路径都不得删除、移动、修改用户文件。测试与基准只在临时目录里写东西。
- **小步**：一次只完成一个明确目标，完成即验证，不攒改动。
- **验证**：改完必须跑对应的检查，并把真实输出贴出来，不能只说"已修复"。
- **依赖**：未经确认不得新增生产依赖。清单以外的 crate 进入 `Cargo.toml` 视为违规。
- **Git**：日常开发在 `dev` 分支，里程碑或定版等重要节点才合并回 `main`，保持 `main` 主线干净；不自动 push；不 force push、不 `reset --hard`、不 `clean -fd`；不自动 amend、rebase。
- **绝对路径**：调用外部命令一律写绝对路径。cargo 与 rustc 在 `$HOME/.cargo/bin/`。
