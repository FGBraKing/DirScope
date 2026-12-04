//! 退出码常量与错误映射。

use dirscope_core::service::ServiceError;

/// 成功。
pub const OK: i32 = 0;
/// 运行时错误。
pub const RUNTIME: i32 = 1;
/// 用法、配置、路径或清单错误。
pub const USAGE: i32 = 2;
/// 部分失败。
pub const PARTIAL: i32 = 3;
/// Ctrl-C。
pub const INTERRUPTED: i32 = 130;

/// 把服务错误映射为退出码。
pub fn code_for(error: &ServiceError) -> i32 {
    match error {
        ServiceError::Config(_) | ServiceError::Watchlist(_) | ServiceError::InvalidArgument(_) => {
            USAGE
        }
        ServiceError::Cancelled => INTERRUPTED,
        _ => RUNTIME,
    }
}
