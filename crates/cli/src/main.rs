//! DirScope 命令行入口。

mod commands;
mod exit;
mod logging;
mod output;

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
    let code = run(cli);
    std::process::exit(code);
}

fn open_service(
    paths: &dirscope_core::service::AppPaths,
    overrides: &dirscope_core::service::RunOverrides,
    recover: bool,
) -> Result<(dirscope_core::service::AppService, Vec<String>), i32> {
    match dirscope_core::service::AppService::open(paths.clone(), overrides) {
        Ok(result) => Ok((result.0, result.1.into_iter().map(|w| w.message).collect())),
        Err(dirscope_core::service::ServiceError::Storage(error)) if recover => {
            match dirscope_core::service::recover_corrupt_database(&paths.data_dir) {
                Ok(renamed) => {
                    eprintln!("saved corrupt database as {}", renamed.display());
                    match dirscope_core::service::AppService::open(paths.clone(), overrides) {
                        Ok(result) => {
                            Ok((result.0, result.1.into_iter().map(|w| w.message).collect()))
                        }
                        Err(retry) => {
                            eprintln!("{retry}");
                            Err(exit::code_for(&retry))
                        }
                    }
                }
                Err(recovery_error) => {
                    eprintln!("cannot recover database: {recovery_error} ({error})");
                    Err(exit::RUNTIME)
                }
            }
        }
        Err(error) => {
            eprintln!("{error}");
            Err(exit::code_for(&error))
        }
    }
}

fn run(cli: Cli) -> i32 {
    let overrides = dirscope_core::service::RunOverrides {
        data_dir: cli.data_dir.clone(),
        jobs: cli.jobs_value(),
    };
    let paths = match resolve_paths(&cli, &overrides) {
        Ok(paths) => paths,
        Err(message) => {
            eprintln!("{message}");
            return exit::USAGE;
        }
    };
    logging::init(&paths.data_dir, cli.verbose);

    let Some(command) = cli.command.as_ref() else {
        return start_tui(&cli, paths);
    };

    let (service, warnings) = match open_service(&paths, &overrides, cli.recover_cache) {
        Ok(result) => result,
        Err(code) => return code,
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

fn resolve_paths(
    cli: &Cli,
    overrides: &dirscope_core::service::RunOverrides,
) -> Result<dirscope_core::service::AppPaths, String> {
    let mut paths =
        dirscope_core::service::AppPaths::resolve(overrides).map_err(|error| error.to_string())?;
    if let Some(config) = &cli.config {
        paths.config_file = config.clone();
        let dir = config
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .to_path_buf();
        paths.watchlist_file = dir.join("watchlist.toml");
    }
    Ok(paths)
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
    let (service, warnings) = match open_service(&paths, &overrides, cli.recover_cache) {
        Ok(result) => result,
        Err(code) => return code,
    };
    for warning in &warnings {
        eprintln!("warning: {warning}");
    }
    dirscope_tui::install_panic_hook();
    match dirscope_tui::run(service, !cli.no_color) {
        Ok(()) => exit::OK,
        Err(error) => {
            eprintln!("{error}");
            exit::RUNTIME
        }
    }
}
