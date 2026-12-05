//! Exit-code constants and error mapping.

use dirscope_core::service::ServiceError;

/// Success.
pub const OK: i32 = 0;
/// Runtime error.
pub const RUNTIME: i32 = 1;
/// Usage, configuration, path, or watchlist error.
pub const USAGE: i32 = 2;
/// Partial failure.
pub const PARTIAL: i32 = 3;
/// Ctrl-C。
pub const INTERRUPTED: i32 = 130;

/// Maps a service error to an exit code.
pub fn code_for(error: &ServiceError) -> i32 {
    match error {
        ServiceError::Config(_) | ServiceError::Watchlist(_) | ServiceError::InvalidArgument(_) => {
            USAGE
        }
        ServiceError::Cancelled => INTERRUPTED,
        _ => RUNTIME,
    }
}
