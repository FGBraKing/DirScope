//! DirScope 命令行入口。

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
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,
    #[arg(long, global = true)]
    no_color: bool,
    #[arg(long, global = true)]
    json: bool,
    #[arg(long, global = true, short = 'q')]
    quiet: bool,
    #[arg(long, global = true, short = 'v')]
    verbose: bool,
    /// 数据库损坏时，把损坏文件改名保存后重建缓存。
    #[arg(long, global = true)]
    recover_cache: bool,
}

#[derive(Subcommand)]
enum Command {
    /// 添加一个监控目录。
    Add {
        /// 要添加的目录路径，可以多个。
        paths: Vec<PathBuf>,
    },
    /// 移除一个监控目录。
    Remove {
        /// 要移除的目录路径。
        path: PathBuf,
        /// 保留已缓存的扫描数据。
        #[arg(long)]
        keep_data: bool,
    },
    /// 列出监控目录。
    List {
        /// 排序字段。
        #[arg(long)]
        sort: Option<String>,
        /// 升序排列。
        #[arg(long)]
        ascending: bool,
    },
    /// 执行一次扫描。
    Scan {
        /// 要扫描的监控目录路径。
        paths: Vec<PathBuf>,
        /// 扫描全部监控目录。
        #[arg(long)]
        all: bool,
        /// 工作线程数。
        #[arg(long)]
        jobs: Option<usize>,
    },
    /// 显示监控目录状态。
    Status,
    /// 生成存储报告。
    Report {
        /// 监控目录路径，省略时报告全部。
        path: Option<PathBuf>,
        /// 最大深度。
        #[arg(long, default_value_t = 1)]
        depth: u32,
    },
}

fn main() {
    let cli = Cli::parse();
    // 界面模式由 crossterm 把 Ctrl-C 当按键处理；接管 SIGINT 会让它失去默认退出行为。
    if cli.command.is_some() {
        signal::install();
    }
    let code = run(cli);
    std::process::exit(code);
}

/// 打开失败的原因：退出码、展示文案，以及是否提供缓存恢复入口。
struct OpenFailure {
    code: i32,
    message: String,
    recoverable: bool,
}

fn open_service(
    paths: &dirscope_core::service::AppPaths,
    overrides: &dirscope_core::service::RunOverrides,
    recover: bool,
) -> Result<(dirscope_core::service::AppService, Vec<String>), OpenFailure> {
    match dirscope_core::service::AppService::open(paths.clone(), overrides) {
        Ok(result) => Ok((result.0, result.1.into_iter().map(|w| w.message).collect())),
        Err(error) if recover && dirscope_core::service::is_corrupt_storage_error(&error) => {
            match dirscope_core::service::recover_corrupt_database(
                &paths.data_dir,
                &dirscope_core::service::SystemClock,
            ) {
                Ok(renamed) => {
                    let note = format!("saved corrupt database as {}", renamed.display());
                    match dirscope_core::service::AppService::open(paths.clone(), overrides) {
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

fn run(cli: Cli) -> i32 {
    signal::exit_if_interrupted();
    let overrides = dirscope_core::service::RunOverrides {
        config: cli.config.clone(),
        data_dir: cli.data_dir.clone(),
        jobs: cli.jobs_value(),
    };
    let paths = match dirscope_core::service::AppPaths::resolve(&overrides) {
        Ok(paths) => paths,
        Err(message) => {
            eprintln!("{message}");
            return exit::USAGE;
        }
    };
    logging::init(&paths.data_dir, cli.verbose);
    tracing::info!("cli started");
    tracing::debug!(verbose = cli.verbose, "cli invocation");

    let Some(command) = cli.command.as_ref() else {
        return start_tui(&cli, paths);
    };

    let (service, warnings) = match open_service(&paths, &overrides, cli.recover_cache) {
        Ok(result) => result,
        Err(failure) => {
            eprintln!("{}", failure.message);
            return failure.code;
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
    commands::dispatch(command, &ctx)
}

impl Cli {
    fn jobs_value(&self) -> Option<usize> {
        match &self.command {
            Some(Command::Scan { jobs, .. }) => *jobs,
            _ => None,
        }
    }
}

fn start_tui(cli: &Cli, paths: dirscope_core::service::AppPaths) -> i32 {
    if !std::io::stdout().is_terminal() {
        eprintln!("no subcommand given and stdout is not a terminal; use a subcommand");
        return exit::USAGE;
    }
    match std::env::var("TERM") {
        Ok(term) if !term.is_empty() && term != "dumb" => {}
        _ => {
            eprintln!("TERM is not set or is dumb; cannot start the TUI");
            return exit::USAGE;
        }
    }
    let overrides = dirscope_core::service::RunOverrides::default();
    dirscope_tui::install_panic_hook();
    let mut recover = cli.recover_cache;
    loop {
        let (service, warnings) = match open_service(&paths, &overrides, recover) {
            Ok(result) => result,
            Err(failure) => {
                match dirscope_tui::run_fatal_screen(&failure.message, failure.recoverable) {
                    Ok(dirscope_tui::FatalAction::Recover) => {
                        recover = true;
                        continue;
                    }
                    Ok(dirscope_tui::FatalAction::Quit) | Err(_) => return failure.code,
                }
            }
        };
        for warning in &warnings {
            eprintln!("warning: {warning}");
        }
        return match dirscope_tui::run(service, !cli.no_color) {
            Ok(()) => exit::OK,
            Err(error) => {
                eprintln!("{error}");
                exit::RUNTIME
            }
        };
    }
}
