//! JSON output: unified envelope and helper constructors.

use serde::Serialize;

/// JSON envelope shared by all commands.
#[derive(Serialize)]
pub struct Envelope<T: Serialize> {
    /// Envelope version.
    pub schema_version: u32,
    /// Command name.
    pub command: String,
    /// Whether the command succeeded.
    pub ok: bool,
    /// Data on success.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<T>,
    /// Error on failure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorBody>,
    /// Warnings.
    pub warnings: Vec<String>,
}

/// Error body.
#[derive(Serialize)]
pub struct ErrorBody {
    /// Machine-readable error code.
    pub code: String,
    /// Error description.
    pub message: String,
    /// Corresponding exit code.
    pub exit_code: i32,
}

/// Constructs a success envelope.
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

/// Constructs a failure envelope that still carries partial results.
pub fn partial_failure<T: Serialize>(
    command: &str,
    code: &str,
    message: String,
    exit_code: i32,
    data: T,
    warnings: Vec<String>,
) -> Envelope<T> {
    Envelope {
        schema_version: 1,
        command: command.to_owned(),
        ok: false,
        data: Some(data),
        error: Some(ErrorBody {
            code: code.to_owned(),
            message,
            exit_code,
        }),
        warnings,
    }
}

/// Constructs a failure envelope.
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

/// Writes one envelope to stdout.
pub fn print<T: Serialize>(envelope: &Envelope<T>) {
    match serde_json::to_string_pretty(envelope) {
        Ok(text) => safe_println!("{text}"),
        Err(error) => eprintln!("cannot serialize output: {error}"),
    }
}
