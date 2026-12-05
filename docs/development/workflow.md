# 工作流

## 1. 仓库与分支

- 长期分支两条：`main` 与 `dev`。`main` 只放里程碑与定版等已确认的状态，保持主线干净；日常开发全部在 `dev` 上进行。
- 每个实现步骤从 `dev` 切一个功能分支，命名 `feat/<步骤>-<简述>`，例如 `feat/4-2-scan-engine`。修复用 `fix/<简述>`。
- 步骤完成并对照 roadmap.md 的完成标志核对后，合并回 `dev`，不直接进 `main`。
- 里程碑或定版时，从 `dev` 合并回 `main`；合并前按 quality-gates.md 第 2 节的"步骤完成"与"发布候选"跑门禁。
- `Cargo.lock` 提交进仓库。

## 2. 提交

- 提交信息用 Conventional Commits：`<type>(<scope>): <subject>`。
- `type` 取 `feat`、`fix`、`docs`、`refactor`、`test`、`chore`。`scope` 用 crate 或模块名：`scan`、`accounting`、`storage`、`config`、`service`、`tui`、`cli`、`docs`。
- `subject` 用英文祈使句，不超过 72 个字符。正文解释为什么这样做。
- 一个提交只做一件事。提交前先看一遍 diff。
- 不加任何 AI 署名尾巴。
- 不自动 push；不自动 amend、rebase；不 force push；不 `reset --hard`、不 `clean -fd`。

例子：

```
feat(scan): add serial traversal with cancellation
test(storage): cover snapshot retention across three commits
docs(design): clarify the subtree refresh transaction
```

## 3. 每个步骤的做法

一个步骤拆成若干个小目标，每个小目标走一遍下面的循环：

1. 说明这个目标是什么、改哪些文件。
2. 实现。
3. 补测试或更新已有的测试。
4. 跑质量门禁（quality-gates.md），把真实的输出贴出来。
5. 提交。
6. 同步受影响的文档（第 6 节）。

## 4. 步骤任务清单

对应 roadmap.md 第 2 章。

| 步骤 | 任务 | 完成时必须通过 |
|---|---|---|
| 4-1 | 初始化仓库与三个 crate 的工作区；`rust-toolchain.toml`；`Clock` 与 `Timestamp`；测试辅助模块的骨架；clippy 的禁用项配置 | 全部门禁 |
| 4-2 | `FsBackend` trait、`RealFs`、`MemFs`；`DirNode`；串行扫描；取消；进度；排除规则；错误分类；子树范围 | core 的测试 |
| 4-3 | 条目分类；聚合；硬链接去重集合；估算标记；随机树的属性测试 | core 的测试 |
| 4-4 | 清单文件的读写；路径的规范化与校验；重复与重叠检测；原子写入 | core 的测试 |
| 4-5 | 配置结构；加载流程；未知键告警；校验；配置摘要；格式化函数 | core 的测试 |
| 4-6 | 表结构与迁移；提交全量扫描；子树刷新；保留策略；损坏恢复；对账与重置 | core 的测试 |
| 4-7 | 应用服务的全部用例；扫描协调器；视图模型；事件循环；总览视图；帮助、添加、移除确认、详情、排序五个弹层 | core 的测试、界面的快照 |
| 4-8 | 浏览器视图；子树刷新的接入；错误列表弹层 | 界面的快照 |
| 4-9 | 命令定义；六个子命令；文本与 JSON 输出；退出码；启动界面的条件 | 命令行端到端 |
| 4-10 | 阻断错误的界面；退出流程；panic 时恢复终端；补齐测试映射表 | 全部门禁，加 MVP 验收标准逐条核对 |
| 5-1 | 多工作线程与共享队列；并发专测；并发基准 | 基准报告；并发默认值的决策记录 |
| 5-2 | 按基准结果优化；复查内存与数据体积 | 基准报告 |
| 5-3 | 在 macOS 与 Linux 上做真实目录的手工验收 | 验收记录 |

## 5. 提交前自查清单

- [ ] 这个改动只做一件事。
- [ ] 新增或修改的行为有对应的测试；design/testing.md 第 4 节的映射表已经更新。
- [ ] 没有引入清单以外的依赖。
- [ ] 逐条目处理的热路径上没有新增堆分配、日志，也没有跨越系统调用的锁。
- [ ] 用户可见文案在 `strings.rs` 或 `output/` 里，是英文。
- [ ] 没有任何代码路径会删除、移动、修改用户文件。
- [ ] 受影响的设计文档已经同步。

## 6. 文档同步规则

文档与实现不一致，比没有文档更糟。代码改动落到哪一类，就同步到哪里：

| 改动 | 同步到 |
|---|---|
| 公开的类型名、模块名 | architecture.md 第 5 章、design/domain-model.md |
| 算法、事务、接口 | 对应的 design/ 文档 |
| 对外行为、数值口径 | spec.md |
| 需求与优先级 | requirement.md |
| 决策有变化 | 新增一篇 decision/ 记录，不回改旧记录 |
| 发现新的未决问题 | oq.md |
| 完成标志、风险 | roadmap.md |
| 依赖 | development/dependencies.md |

只改文档时不需要跑代码测试，但要跑文档校验：`node scripts/check-docs.mjs`。

## 7. 危险操作

- 本项目对用户文件只读，所以没有需要确认的破坏性操作。反过来说，一旦发现自己在写会改动用户目录的代码或测试，那就是错的。
- 测试与基准生成的目录树放在系统临时目录里，用完即删。不要在真实的用户目录上跑会写东西的测试。
