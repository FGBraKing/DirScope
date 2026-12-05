//! SIGINT：处理器只置一个原子标志，命令行在安全点检查后退出。
//!
//! 不在信号处理器里做分配、加锁或调用服务，避免重入。

use std::sync::atomic::{AtomicBool, Ordering};

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

/// 置中断标志；信号处理器只做这一次原子写。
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

/// 安装 SIGINT 处理器。安装失败时保留系统默认行为（同样以 130 退出）。
pub fn install() {
    // signal(2) 在这里只用于把一个 C 函数指针登记为处理器；处理器本身只写原子标志。
    unsafe {
        signal(SIGINT, on_sigint);
    }
}

/// 进程是否收到过 SIGINT。
pub fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::SeqCst)
}

/// 在安全点检查中断：写一条日志并以约定的 130 退出。
pub fn exit_if_interrupted() {
    if interrupted() {
        tracing::warn!("interrupted by SIGINT");
        std::process::exit(crate::exit::INTERRUPTED);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sigint_flag_is_set_and_read() {
        // 标志是进程级的，这里只验证置位后对安全点可见，不假设初始状态。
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
