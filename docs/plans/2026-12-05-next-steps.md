# 后续推进计划：从 MVP 收口到 P1

| 项 | 内容 |
|---|---|
| 状态 | 方向已由业主于 2026-12-05 交由执行方确定；标了"待业主决定"的节点仍需业主点头 |
| 日期 | 2026-12-05 |
| 依据 | [roadmap.md](../roadmap.md) 第 3 章（验收标准的现状）、[oq.md](../oq.md)（开放问题）、[requirement.md](../requirement.md) 第 3 章（优先级）、[验收记录](../reviews/2026-12-05-acceptance.md)（未验证项） |

## 0. 文档定位

本文只回答"**接下来做什么、按什么顺序、每一步怎样算完成**"。

- 这是临时文件。执行中产生的决定写进 [decision/](../decision/README.md)，实测数据与执行证据写进 [reviews/](../reviews/README.md)，规格与设计的变更写进 spec.md 与 design/。某一段执行完后，把其中需要留存的内容移走，再删掉那一段；全部完成后删除本文。
- 现状不在本文里重复：MVP 评审的 39 项已全部关闭（[处理记录](../reviews/2026-12-05-remediation.md)），扫描默认 4 个工作线程（[ADR-0015](../decision/0015-bounded-concurrency.md)）。

## 1. 现状与缺口

第一段（6-1 至 6-6）已完成并归档到 [roadmap.md](../roadmap.md) 第 1、2 章与 [reviews/](../reviews/README.md)；`v0.1.0` 已打好。下面只列第二段与 Linux 的剩余事项：

| 缺口 | 依据 |
|---|---|
| P1 的五个功能尚未实现 | requirement.md 第 3.2 节、本文第 3 节 |
| macOS 真实终端里的首帧体感与按键延迟未验证（自动化已覆盖状态与退出） | 验收记录第 4 章、NFR-P-01、NFR-P-03 |
| Linux 上只跑过自动化测试，并发与真实终端未验证 | 验收记录第 2 章、本文第 4 节 |

## 3. 第二段：P1 第一批

目标：requirement.md 第 3.2 节的五个功能。每一个都走完整流程：细化需求、写决策记录、更新设计、实现加测试。建议的顺序与理由：

7-1 已完成并归档到 [ADR-0017](../decision/0017-runtime-refresh.md)、[roadmap.md](../roadmap.md) 第 2 章与 [验收记录](../reviews/2026-12-05-acceptance.md) 第 5 章，已从下表移除。

7-2 已完成并归档到 [ADR-0018](../decision/0018-breadcrumb-navigation.md)、[roadmap.md](../roadmap.md) 第 2 章与 [验收记录](../reviews/2026-12-05-acceptance.md) 第 6 章，已从下表移除。

7-3 已完成并归档到 [ADR-0019](../decision/0019-protected-path-hint.md)、[roadmap.md](../roadmap.md) 第 2 章与 [验收记录](../reviews/2026-12-05-acceptance.md) 第 7 章，已从下表移除。

7-4 已完成并归档到 [ADR-0020](../decision/0020-top-n-files.md)、[roadmap.md](../roadmap.md) 第 2 章与 [验收记录](../reviews/2026-12-05-acceptance.md) 第 8 章，已从下表移除。

7-5 已完成并归档到 [ADR-0021](../decision/0021-history-snapshots-and-trend.md)、[roadmap.md](../roadmap.md) 第 2 章与 [验收记录](../reviews/2026-12-05-acceptance.md) 第 9 章，已从下表移除。OQ-15 随之关闭；ADR-0003 的 P1 部分由 ADR-0021 取代并细化。

7-6 已完成并归档到 [ADR-0022](../decision/0022-symlink-following.md)、[roadmap.md](../roadmap.md) 第 2 章与 [验收记录](../reviews/2026-12-05-acceptance.md) 第 10 章，已从下表移除。至此 7-1 至 7-6 均已在动工前分别由业主确认口径并完成。

- 远期（P2）不在本计划里，见 requirement.md 第 3.3 节。

## 4. Linux

业主已决定不在单核的验证机上做进一步验证，Linux 端的手工验收取消，现状如实记为未验证。什么时候重新捡起来：

- 有一台多核的 Linux 机器或持续集成环境时，跑一遍 `scripts/bench/concurrency.sh` 与 `perf.sh`，把基线表补上 Linux 一列。
- 有真实的 Linux 用户反馈时，再做终端键位的手测（OQ-20）。

在此之前，Linux 是"能构建、自动化测试通过、没有做过性能与手工验证"的支持级别，README 与 spec.md 按这个口径描述。

## 5. 风险

| 风险 | 应对 |
|---|---|
| 真实终端问题在自动化里看不到 | 发现的进 reviews/ 的新评审报告，按"先止血"的顺序处理 |
| P1 的顺序被打乱 | 7-1 至 7-6 已逐项确认并完成；后续若启动 P2，仍按单个功能动工前确认 |

## 6. 归档方式

| 执行中产生的内容 | 去处 |
|---|---|
| 新的决定（默认值调整、P1 的口径） | decision/ 新增记录 |
| 基准与剖析数据、验收结果 | reviews/ 新增或更新记录，原始输出放 reviews/data/ |
| 规格与设计变更 | spec.md、design/ |
| 新暴露的未决问题 | 业主确认后进 oq.md |

某一段完成后：把上面这些内容移走，在 roadmap.md 里把对应步骤标成完成，然后删除本文里那一段。
