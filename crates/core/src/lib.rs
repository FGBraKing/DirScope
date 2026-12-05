//! DirScope 的业务内核。
//!
//! 只对外公开 `domain` 与 `service`。文件系统、扫描、计量、配置与持久化都是
//! crate 私有模块，展示层需要的内容由 `service` 重新导出。
//! 本 crate 不读取用户文件以外的资源，不删除、移动或修改被监控目录里的任何内容。

#![forbid(unsafe_code)]
#![deny(clippy::expect_used)]
#![deny(clippy::todo)]
#![deny(clippy::unimplemented)]
#![deny(clippy::unwrap_used)]

pub mod domain;
pub mod service;

mod accounting;
mod config;
mod fs;
mod scan;
mod storage;

#[cfg(feature = "test-util")]
pub mod test_util;
