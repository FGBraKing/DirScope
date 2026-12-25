# 参与贡献

欢迎为 DirScope 提交问题报告、文档改进与代码补丁。提交前请阅读以下约定。

## 开发环境

- Rust 1.100.1（工具链固定见 `rust-toolchain.toml`）与 C 编译器（macOS 为 Xcode 命令行工具，Linux 为 GCC）。
- Node.js：用于文档校验脚本 `scripts/check-docs.mjs`。

## 贡献方式

1. 先在 [Issues](https://github.com/FGBraKing/DirScope/issues) 描述问题或提议，避免重复劳动；涉及行为口径或较大改动的，先讨论再动手。
2. 从 `dev` 分支切出短生命周期分支，一次只做一个明确目标。
3. 提交信息遵循 Conventional Commits（如 `fix(core): ...`、`docs(reviews): ...`）。
4. 提 PR 时合并到 `dev`，说明改动动机、验证命令与真实输出；不要包含临时产物或本机绝对路径。

## 提交前检查

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
node scripts/check-docs.mjs
```

- 修改 `docs/` 下任何文档后，必须运行 `node scripts/check-docs.mjs`。
- 更新 TUI 黄金快照时使用 `UPDATE_SNAPSHOTS=1 cargo test -p dirscope-tui`，并逐个核对差异。
- 新增生产依赖、改变扫描/计量口径或持久化格式前，先补对应的决策记录（`docs/decision/`）并讨论。

## 行为红线

- DirScope 对被监控目录**只读**：任何代码路径都不得删除、移动或修改用户文件。
- 测试与基准只在临时目录中写入。
- 对外行为、配置键与键位以 `docs/spec.md` 为准；改动需同步更新规格与 `docs/usage.md`、`README.md`。

## 许可证

贡献即表示同意按本项目 [Apache-2.0](./LICENSE) 许可证授权你的贡献，详见 [NOTICE](./NOTICE)。
