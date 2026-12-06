//! SIGINT: the handler only sets an atomic flag; the CLI exits after checking at a safe point.
//!
//! No allocation, locking, or service calls in the signal handler, avoiding reentrancy.

use std::sync::atomic::{AtomicBool, Ordering};

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

/// Sets the interrupt flag; the signal handler performs only this one atomic write.
pub(crate) fn flag_interrupted() {
    INTERRUPTED.store(true, Ordering::SeqCst);
}

extern "C" fn on_sigint(_: i32) {
    flag_interrupted();
}

unsafe extern "C" {
    fn signal(signum: i32, handler: extern "C" fn(i32)) -> usize;
}

const SIGINT: i32 = 2;

/// Installs the SIGINT handler. On installation failure, keeps the system default behavior (also exits with 130).
pub fn install() {
    // signal(2) is used here only to register a C function pointer as the handler; the handler itself only writes the atomic flag.
    unsafe {
        signal(SIGINT, on_sigint);
    }
}

/// Whether the process has received SIGINT.
pub fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::SeqCst)
}

/// Checks for interruption at a safe point: reports the exit code, writes a log entry, and exits with 130.
pub fn exit_if_interrupted(command: &str, json: bool) {
    if interrupted() {
        crate::output::interrupted(command, json);
        tracing::warn!("interrupted by SIGINT");
        std::process::exit(crate::exit::INTERRUPTED);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sigint_flag_is_set_and_read() {
        // The flag is process-wide; this only verifies that setting it is visible at the safe point, without assuming an initial state.
        flag_interrupted();
        assert!(
            interrupted(),
            "handler must set the flag visible to the safe point"
        );
        INTERRUPTED.store(false, Ordering::SeqCst);
    }

    #[test]
    fn interrupted_exit_code_is_130() {
        assert_eq!(crate::exit::INTERRUPTED, 130);
    }
}
