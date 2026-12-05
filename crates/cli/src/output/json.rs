//! JSON 输出：统一信封与辅助构造函数。

use serde::Serialize;

/// 所有命令共用的 JSON 信封。
#[derive(Serialize)]
pub struct Envelope<T: Serialize> {
    /// 结构版本。
    pub schema_version: u32,
    /// 命令名。
    pub command: String,
    /// 是否成功。
    pub ok: bool,
    /// 成功时的数据。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<T>,
    /// 失败时的错误。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorBody>,
    /// 告警。
    pub warnings: Vec<String>,
}

/// 错误体。
#[derive(Serialize)]
pub struct ErrorBody {
    /// 机器可读的错误码。
    pub code: String,
    /// 错误说明。
    pub message: String,
    /// 对应的退出码。
    pub exit_code: i32,
}

/// 构造成功信封。
pub fn success<T: Serialize>(command: &str, data: T, warnings: Vec<String>) -> Envelope<T> {
    Envelope {
        schema_version: 1,
        command: command.to_owned(),
        ok: true,
        data: Some(data),
        error: None,
        warnings,
    }
}

/// 构造失败信封。
pub fn failure<T: Serialize>(
    command: &str,
    code: &str,
    message: String,
    exit_code: i32,
    warnings: Vec<String>,
) -> Envelope<T> {
    Envelope {
        schema_version: 1,
        command: command.to_owned(),
        ok: false,
        data: None,
        error: Some(ErrorBody {
            code: code.to_owned(),
            message,
            exit_code,
        }),
        warnings,
    }
}

/// 输出一个信封到标准输出。
pub fn print<T: Serialize>(envelope: &Envelope<T>) {
    match serde_json::to_string_pretty(envelope) {
        Ok(text) => safe_println!("{text}"),
        Err(error) => eprintln!("cannot serialize output: {error}"),
    }
}
