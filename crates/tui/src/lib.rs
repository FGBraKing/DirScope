//! DirScope 的终端界面层。
//!
//! 只依赖 `dirscope-core` 的 `service` 与 `domain`，不访问文件系统与数据库。

#![forbid(unsafe_code)]
#![deny(clippy::expect_used)]
#![deny(clippy::todo)]
#![deny(clippy::unimplemented)]
#![deny(clippy::unwrap_used)]
