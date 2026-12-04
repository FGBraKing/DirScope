//! 日志初始化：只在需要时写文件，不污染标准输出。

use std::path::Path;

/// 初始化日志，写入数据目录的 `logs/dirscope.log`。
pub fn init(data_dir: &Path, verbose: bool) {
    let _ = (data_dir, verbose);
    // MVP 不输出日志到终端，也不创建额外的日志文件；tracing 的订阅者由调用方按需安装。
}
