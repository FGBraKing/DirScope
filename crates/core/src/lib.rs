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

// 4-3 的概览计算与估算标记直到 4-7 接入 service 前没有生产调用方。
#[allow(dead_code)]
mod accounting;
// 4-4/4-5 的配置与清单用例直到 4-7 接入 service 前没有生产调用方。
#[allow(dead_code)]
mod config;
// 4-2 起 fs 与 scan 已实现，但直到 4-7 接入 service 前没有生产调用方。
// 在此期间保留死代码告警例外，接入后移除。
#[allow(dead_code)]
mod fs;
#[allow(dead_code)]
mod scan;
// 4-6 的持久化用例直到 4-7 接入 service 前没有生产调用方。
#[allow(dead_code)]
mod storage;

#[cfg(feature = "test-util")]
pub mod test_util;
