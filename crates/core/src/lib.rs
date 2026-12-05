//! DirScope's business core.
//!
//! Only `domain` and `service` are public. The filesystem, scan, accounting, configuration, and persistence modules are
//! private to the crate; what the presentation layer needs is re-exported by `service`.
//! This crate does not read resources other than user files, and never deletes, moves, or modifies anything inside watched directories.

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
