//! DirScope command-line entry point.

/// Writes one line to stdout; exits silently if the downstream pipe closes early, without triggering a panic.
macro_rules! safe_println {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stdout(), $($arg)*);
    }};
}

mod commands;
mod exit;
mod logging;
mod output;
mod signal;

use std::io::IsTerminal;
use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "dirscope",
    version,
    about = "Monitor and explore storage usage of directories"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    /// Path to the configuration file.
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    /// Path to the data directory.
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,
    /// Disable colored output.
    #[arg(long, global = true)]
    no_color: bool,
    /// Emit machine-readable JSON.
    #[arg(long, global = true)]
    json: bool,
    /// Suppress progress and warnings.
    #[arg(long, global = true, short = 'q')]
    quiet: bool,
    /// Enable debug-level file logging.
    #[arg(long, global = true, short = 'v')]
    verbose: bool,
    /// Save a corrupt cache aside and rebuild it.
    #[arg(long, global = true)]
    recover_cache: bool,
}

#[derive(Subcommand)]
enum Command {
    /// Add a watched directory.
    Add {
        /// Directory paths to add; multiple values are accepted.
        paths: Vec<PathBuf>,
    },
    /// Remove a watched directory.
    Remove {
        /// Path of the watch to remove.
        path: PathBuf,
        /// Keep the cached scan data.
        #[arg(long)]
        keep_data: bool,
    },
    /// List watched directories.
    List {
        /// Sort field.
        #[arg(long)]
        sort: Option<String>,
        /// Sort in ascending order.
        #[arg(long)]
        ascending: bool,
    },
    /// Run a scan.
    Scan {
        /// Watched directories to scan.
        paths: Vec<PathBuf>,
        /// Scan every watched directory.
        #[arg(long)]
        all: bool,
        /// Number of worker threads.
        #[arg(long, value_parser = clap::builder::RangedU64ValueParser::<usize>::new().range(0..=(dirscope_core::service::MAX_JOBS as u64)))]
        jobs: Option<usize>,
    },
    /// Show watch status.
    Status,
    /// Verify the whole scan cache with a full integrity check.
    Check,
    /// Print a storage report.
    Report {
        /// Watched directory to report; omit for all.
        path: Option<PathBuf>,
        /// Maximum directory depth.
        #[arg(long, default_value_t = 1)]
        depth: u32,
        /// Include up to N largest direct files for each reported directory.
        #[arg(long, value_name = "N")]
        top: Option<usize>,
    },
}

fn main() {
    let cli = Cli::parse();
    // In UI mode, crossterm handles Ctrl-C as a key press; taking over SIGINT would lose its default quit behavior.
    if cli.command.is_some() {
        signal::install();
    }
    let code = run(cli);
    std::process::exit(code);
}

/// Reason for an open failure: exit code, display text, and whether a cache-recovery entry point is available.
struct OpenFailure {
    code: i32,
    message: String,
    recoverable: bool,
}

fn open_service(
    paths: &dirscope_core::service::AppPaths,
    overrides: &dirscope_core::service::RunOverrides,
    recover: bool,
    deferred_check: bool,
) -> Result<(dirscope_core::service::AppService, Vec<String>), OpenFailure> {
    let open_now = || {
        if deferred_check {
            dirscope_core::service::AppService::open_deferred_check(paths.clone(), overrides)
        } else {
            dirscope_core::service::AppService::open(paths.clone(), overrides)
        }
    };
    match open_now() {
        Ok(result) => Ok((result.0, result.1.into_iter().map(|w| w.message).collect())),
        Err(error) if recover && dirscope_core::service::is_corrupt_storage_error(&error) => {
            match dirscope_core::service::recover_corrupt_database(
                &paths.data_dir,
                &dirscope_core::service::SystemClock,
            ) {
                Ok(renamed) => {
                    let note = format!("saved corrupt database as {}", renamed.display());
                    match open_now() {
                        Ok(result) => {
                            Ok((result.0, result.1.into_iter().map(|w| w.message).collect()))
                        }
                        Err(retry) => Err(OpenFailure {
                            code: exit::code_for(&retry),
                            message: format!("{note}: {retry}"),
                            recoverable: false,
                        }),
                    }
                }
                Err(recovery_error) => Err(OpenFailure {
                    code: exit::RUNTIME,
                    message: format!("cannot recover database: {recovery_error} ({error})"),
                    recoverable: false,
                }),
            }
        }
        Err(error) => Err(OpenFailure {
            code: exit::code_for(&error),
            message: error.to_string(),
            recoverable: dirscope_core::service::is_corrupt_storage_error(&error),
        }),
    }
}

fn command_label(command: Option<&Command>) -> &'static str {
    match command {
        None => "tui",
        Some(Command::Add { .. }) => "add",
        Some(Command::Remove { .. }) => "remove",
        Some(Command::List { .. }) => "list",
        Some(Command::Scan { .. }) => "scan",
        Some(Command::Status) => "status",
        Some(Command::Check) => "check",
        Some(Command::Report { .. }) => "report",
    }
}

/// Emit one failure envelope for startup and dispatch errors, then return its exit code.
fn emit_failure(command: Option<&Command>, code: i32, message: &str, json: bool) -> i32 {
    eprintln!("{message}");
    if json {
        output::json::print(&output::json::failure::<()>(
            command_label(command),
            "startup_failed",
            message.to_owned(),
            code,
            Vec::new(),
        ));
    }
    code
}

fn run(cli: Cli) -> i32 {
    signal::exit_if_interrupted(command_label(cli.command.as_ref()), cli.json);
    let overrides = dirscope_core::service::RunOverrides {
        config: cli.config.clone(),
        data_dir: cli.data_dir.clone(),
        jobs: cli.jobs_value(),
    };
    let paths = match dirscope_core::service::AppPaths::resolve(&overrides) {
        Ok(paths) => paths,
        Err(message) => {
            return emit_failure(
                cli.command.as_ref(),
                exit::USAGE,
                &message.to_string(),
                cli.json,
            );
        }
    };
    logging::init(&paths.data_dir, cli.verbose);
    tracing::info!("cli started");
    tracing::debug!(verbose = cli.verbose, "cli invocation");

    let Some(command) = cli.command.as_ref() else {
        return start_tui(&cli, paths);
    };

    // Only the explicit `check` command runs the whole-file integrity check at open.
    let deferred_check = !matches!(cli.command.as_ref(), Some(Command::Check));
    let (service, warnings) =
        match open_service(&paths, &overrides, cli.recover_cache, deferred_check) {
            Ok(result) => result,
            Err(failure) => {
                return emit_failure(
                    cli.command.as_ref(),
                    failure.code,
                    &failure.message,
                    cli.json,
                );
            }
        };
    if !cli.quiet {
        for warning in &warnings {
            eprintln!("warning: {warning}");
        }
    }

    let ctx = commands::Context {
        service,
        json: cli.json,
        quiet: cli.quiet,
    };
    let code = commands::dispatch(command, &ctx);
    // Safe point after long commands (check/report/list) that have no progress callback.
    signal::exit_if_interrupted(command_label(Some(command)), cli.json);
    code
}

impl Cli {
    fn jobs_value(&self) -> Option<usize> {
        match &self.command {
            Some(Command::Scan { jobs, .. }) => *jobs,
            _ => None,
        }
    }
}

/// Prints the TUI exit code after the terminal has been restored, then returns it.
fn tui_exit(code: i32) -> i32 {
    eprintln!("dirscope: exit code {code}");
    code
}

fn start_tui(cli: &Cli, paths: dirscope_core::service::AppPaths) -> i32 {
    if !std::io::stdout().is_terminal() {
        eprintln!("no subcommand given and stdout is not a terminal; use a subcommand");
        return tui_exit(exit::USAGE);
    }
    match std::env::var("TERM") {
        Ok(term) if !term.is_empty() && term != "dumb" => {}
        _ => {
            eprintln!("TERM is not set or is dumb; cannot start the TUI");
            return tui_exit(exit::USAGE);
        }
    }
    let overrides = dirscope_core::service::RunOverrides::default();
    dirscope_tui::install_panic_hook();
    let mut recover = cli.recover_cache;
    loop {
        let (service, warnings) = match open_service(&paths, &overrides, recover, true) {
            Ok(result) => result,
            Err(failure) => {
                match dirscope_tui::run_fatal_screen(&failure.message, failure.recoverable) {
                    Ok(dirscope_tui::FatalAction::Recover) => {
                        recover = true;
                        continue;
                    }
                    Ok(dirscope_tui::FatalAction::Quit) | Err(_) => return tui_exit(failure.code),
                }
            }
        };
        for warning in &warnings {
            eprintln!("warning: {warning}");
        }
        match dirscope_tui::run(service, !cli.no_color) {
            Ok(dirscope_tui::RunOutcome::Quit) => return tui_exit(exit::OK),
            Ok(dirscope_tui::RunOutcome::Recover) => {
                // A runtime corruption offered the same reset entry as a startup failure;
                // rebuild the service through the existing recovery loop.
                recover = true;
                continue;
            }
            Err(error) => {
                eprintln!("{error}");
                return tui_exit(exit::RUNTIME);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used)]

    use super::*;

    #[test]
    fn command_labels_cover_every_invocation() {
        assert_eq!(command_label(None), "tui");
        assert_eq!(command_label(Some(&Command::Add { paths: vec![] })), "add");
        assert_eq!(
            command_label(Some(&Command::Remove {
                path: PathBuf::new(),
                keep_data: false
            })),
            "remove"
        );
        assert_eq!(
            command_label(Some(&Command::List {
                sort: None,
                ascending: false
            })),
            "list"
        );
        assert_eq!(
            command_label(Some(&Command::Scan {
                paths: vec![],
                all: true,
                jobs: None
            })),
            "scan"
        );
        assert_eq!(command_label(Some(&Command::Status)), "status");
        assert_eq!(command_label(Some(&Command::Check)), "check");
        assert_eq!(
            command_label(Some(&Command::Report {
                path: None,
                depth: 1,
                top: None
            })),
            "report"
        );
    }

    #[test]
    fn interrupt_envelope_reports_the_agreed_exit_code() {
        let text = serde_json::to_string(&output::interrupt_envelope("scan")).expect("json");
        assert!(text.contains("\"command\":\"scan\""), "{text}");
        assert!(text.contains("\"ok\":false"), "{text}");
        assert!(text.contains("\"exit_code\":130"), "{text}");
        assert!(text.contains(output::messages::INTERRUPTED), "{text}");
    }
}
