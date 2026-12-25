# 重测的原始输出

[基准报告](../2026-12-05-benchmark.md)第 13 章各节的原始输出，按节存放。文件由 `scripts/bench/` 的脚本与阶段计时探针直接产生；标明"手工运行"的段落是从终端输出原样粘贴的。

| 文件 | 对应的节 | 内容 |
|---|---|---|
| 2026-12-05-concurrency-warm.txt | 13.4 | 第一组：三棵树，预热后 1、2、4、8 交替 5 轮（`concurrency.sh`） |
| 2026-12-05-concurrency-repeat.txt | 13.4 | 重复组：三棵树各 1 轮 |
| 2026-12-05-concurrency-semicold-a.txt | 13.8 | 半冷 A 组，串行先读 |
| 2026-12-05-concurrency-semicold-b.txt | 13.8 | 半冷 B 组，并行先读 |
| 2026-12-05-deep-trees.txt | 13.6、13.7 | deep1m 的扫描、`list`、库体积、`du`；遍历顺序的对照（手工运行） |
| 2026-12-05-serial-baseline.txt | 13.2、13.3、13.5、13.9 | 串行实现的基线（`perf.sh`）、库体积与 `list`、`report` 的内存、阶段计时、内存构成（后三项为手工运行） |
| 2026-12-05-default-jobs-baseline.txt | 14 | 默认线程数与串行的七形态基线，每棵树预热一次后交替测 3 轮（`perf.sh`，`JOBS` 开关） |
| 2026-12-05-heap-dirs200k.txt | 15 | 评审时与当前二进制的内存对照、`heap`/`vmmap`/`malloc_history` 摘录（手工整理） |
| 2026-12-05-pty-smoke.txt | [验收记录](../2026-12-05-acceptance.md) 第 4 章 | 扫描中 `q`/`y`、Ctrl-C/`y`、方向键与小窗口的伪终端冒烟输出，以及全量测试摘要 |
| 2026-12-06-runtime-refresh-gates.txt | [验收记录](../2026-12-05-acceptance.md) 第 5 章 | 7-1 的格式、clippy、全量测试与文档校验输出 |
| 2026-12-06-breadcrumb-gates.txt | [验收记录](../2026-12-05-acceptance.md) 第 6 章 | 7-2 的格式、clippy、全量测试与文档校验输出 |
| 2026-12-06-protected-path-hint-gates.txt | [验收记录](../2026-12-05-acceptance.md) 第 7 章 | 7-3 的格式、clippy、全量测试与文档校验输出 |
| 2026-12-06-top-n-gates.txt | [验收记录](../2026-12-05-acceptance.md) 第 8 章 | 7-4 的格式、clippy、全量测试与文档校验输出 |
| 2026-12-06-history-trend-gates.txt | [验收记录](../2026-12-05-acceptance.md) 第 9 章 | 7-5 的格式、clippy、全量测试与文档校验输出 |
| 2026-12-06-symlink-following-gates.txt | [验收记录](../2026-12-05-acceptance.md) 第 10 章 | 7-6 的格式、clippy、全量测试与文档校验输出 |
| 2026-12-06-final-gates.txt | [验收记录](../2026-12-05-acceptance.md) 第 11 章 | 临时计划删除后的最终格式、clippy、全量测试与文档校验输出 |
| 2026-12-06-external-disk-h6.txt | [验收记录](../2026-12-05-acceptance.md) §12.6 | 真实外置盘卸载/挂回的 H-6 验证输出（手工运行） |
| 2026-12-06-tcc-denied-h5.txt | [验收记录](../2026-12-05-acceptance.md) §12.7 | 真实 TCC 未授权目录的 H-5 CLI/TUI 验证输出（手工运行） |

文件里的 `maxrss` 是进程峰值常驻内存，`real` 是真实时间（秒）。
