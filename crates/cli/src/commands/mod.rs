//! Implementations of the seven non-interactive subcommands.

use std::io::{BufWriter, IsTerminal, Write as _};
use std::path::{Path, PathBuf};

use dirscope_core::domain::{
    DisplayStatus, EntryErrorKind, MAX_STORED_ERRORS, ScanFatalError, ScanScope, Watch,
};
use dirscope_core::service::{
    AppService, MAX_TOP_FILES, ServiceError, SortKey, TopFile, is_known_privacy_protected_path,
};
use serde::Serialize;

use crate::Command;
use crate::exit;
use crate::output;

/// Context shared by all subcommands.
pub struct Context {
    /// Application service.
    pub service: AppService,
    /// Whether to emit JSON.
    pub json: bool,
    /// Whether to suppress warnings and progress output.
    pub quiet: bool,
}

/// Dispatch one subcommand.
pub fn dispatch(command: &Command, ctx: &Context) -> i32 {
    match command {
        Command::Add { paths } => add(paths, ctx),
        Command::Remove { path, keep_data } => remove(path, *keep_data, ctx),
        Command::List { sort, ascending } => list("list", sort.as_deref(), *ascending, ctx),
        Command::Scan { paths, all, .. } => scan(paths, *all, ctx),
        Command::Status => list("status", None, false, ctx),
        Command::Check => check(ctx),
        Command::Report { path, depth, top } => report(path.as_deref(), *depth, *top, ctx),
    }
}

#[derive(Serialize)]
struct Added {
    id: String,
    path: String,
}

#[derive(Serialize)]
struct Failed {
    path: String,
    reason: String,
}

#[derive(Serialize)]
struct AddData {
    added: Vec<Added>,
    failed: Vec<Failed>,
}

fn add(paths: &[PathBuf], ctx: &Context) -> i32 {
    let mut data = AddData {
        added: Vec::new(),
        failed: Vec::new(),
    };
    let mut partial = false;
    for path in paths {
        let input = path.to_string_lossy();
        match ctx.service.add_watch(&input) {
            Ok(watch) => data.added.push(Added {
                id: watch.id.to_string(),
                path: input.into_owned(),
            }),
            Err(error) => {
                partial = true;
                data.failed.push(Failed {
                    path: input.into_owned(),
                    reason: error.to_string(),
                });
            }
        }
    }
    let code = if data.added.is_empty() && !data.failed.is_empty() {
        exit::USAGE
    } else if partial {
        exit::PARTIAL
    } else {
        exit::OK
    };
    if ctx.json {
        if code == exit::OK {
            output::json::print(&output::json::success("add", &data, Vec::new()));
        } else {
            output::json::print(&output::json::partial_failure(
                "add",
                "partial_failure",
                format!("{} of {} paths failed", data.failed.len(), paths.len()),
                code,
                &data,
                Vec::new(),
            ));
        }
    } else {
        for item in &data.added {
            safe_println!("{}", output::messages::added(&item.id, &item.path));
        }
        for item in &data.failed {
            eprintln!("{}", output::messages::failed(&item.path, &item.reason));
        }
    }
    code
}

#[derive(Serialize)]
struct Removed {
    id: String,
}

#[derive(Serialize)]
struct RemoveData {
    removed: Removed,
    data_deleted: bool,
}

fn remove(path: &std::path::Path, keep_data: bool, ctx: &Context) -> i32 {
    let input = path.to_string_lossy();
    let normalized = dirscope_core::service::normalize_for_cli(&input);
    let matches: Vec<_> = ctx
        .service
        .watches()
        .into_iter()
        .filter(|w| w.canonical_path == normalized || w.path.as_path() == path)
        .collect();
    let Some(watch) = matches.first() else {
        let message = output::messages::watch_not_found(&input);
        emit_error("remove", &message, exit::USAGE, ctx.json);
        return exit::USAGE;
    };
    let id = watch.id.clone();
    if let Err(error) = ctx.service.remove_watch(&id, keep_data) {
        emit_error(
            "remove",
            &error.to_string(),
            exit::code_for(&error),
            ctx.json,
        );
        return exit::code_for(&error);
    }
    let data = RemoveData {
        removed: Removed { id: id.to_string() },
        data_deleted: !keep_data,
    };
    if ctx.json {
        output::json::print(&output::json::success("remove", &data, Vec::new()));
    } else {
        safe_println!("{}", output::messages::removed(&id.to_string()));
    }
    exit::OK
}

#[derive(Serialize)]
struct DeltaJson {
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    allocated: Option<i128>,
    #[serde(skip_serializing_if = "Option::is_none")]
    logical: Option<i128>,
}

#[derive(Serialize)]
struct WatchRow {
    id: String,
    path: String,
    state: String,
    stale: bool,
    missing: bool,
    allocated_size: u64,
    allocated_size_human: String,
    logical_size: u64,
    logical_size_human: String,
    total_files: u64,
    total_dirs: u64,
    scanned_at: Option<String>,
    delta: DeltaJson,
    overlap: Vec<String>,
    estimated: bool,
    error_count: u32,
}

#[derive(Serialize)]
struct AggregateJson {
    allocated_size: u64,
    logical_size: u64,
    total_files: u64,
    total_dirs: u64,
    estimated: bool,
}

#[derive(Serialize)]
struct ListData {
    watches: Vec<WatchRow>,
    aggregate: Option<AggregateJson>,
}

fn parse_sort(sort: &str, ascending: bool) -> Result<SortKey, String> {
    match (sort, ascending) {
        ("size", false) => Ok(SortKey::SizeDesc),
        ("size", true) => Ok(SortKey::SizeAsc),
        ("name", false) => Ok(SortKey::NameAsc),
        ("name", true) => Ok(SortKey::NameAsc),
        ("files", false) => Ok(SortKey::FilesDesc),
        ("files", true) => Ok(SortKey::FilesAsc),
        _ => Err(output::messages::invalid_sort_key(sort)),
    }
}

fn list(command: &str, sort: Option<&str>, ascending: bool, ctx: &Context) -> i32 {
    let sort_key = match parse_sort(sort.unwrap_or("size"), ascending) {
        Ok(key) => key,
        Err(message) => {
            emit_error(command, &message, exit::USAGE, ctx.json);
            return exit::USAGE;
        }
    };
    let model = ctx.service.overview(sort_key);
    let prefs = ctx.service.display_preferences();
    let rows: Vec<WatchRow> = model
        .watches
        .iter()
        .map(|view| {
            let totals = view.totals.unwrap_or_default();
            WatchRow {
                id: view.watch.id.to_string(),
                path: view.watch.path.display().to_string(),
                state: output::messages::state_label(view.status.display),
                stale: view.status.display == DisplayStatus::Stale,
                missing: view.status.display == DisplayStatus::Missing,
                allocated_size: totals.allocated_size,
                allocated_size_human: dirscope_core::service::format_size(
                    totals.allocated_size,
                    prefs.units,
                    prefs.precision,
                ),
                logical_size: totals.logical_size,
                logical_size_human: dirscope_core::service::format_size(
                    totals.logical_size,
                    prefs.units,
                    prefs.precision,
                ),
                total_files: u64::from(totals.total_files),
                total_dirs: u64::from(totals.total_dirs),
                scanned_at: view.scanned_at.map(|t| t.to_string()),
                delta: match view.delta {
                    Ok(delta) => DeltaJson {
                        state: "ok",
                        reason: None,
                        allocated: Some(delta.allocated),
                        logical: Some(delta.logical),
                    },
                    Err(dirscope_core::service::DeltaUnavailable::NoPrevious) => DeltaJson {
                        state: "unavailable",
                        reason: Some(output::messages::NO_PREVIOUS_SNAPSHOT),
                        allocated: None,
                        logical: None,
                    },
                    Err(dirscope_core::service::DeltaUnavailable::ConfigChanged) => DeltaJson {
                        state: "unavailable",
                        reason: Some(output::messages::CONFIG_CHANGED),
                        allocated: None,
                        logical: None,
                    },
                },
                overlap: view.covered_by.iter().map(|id| id.to_string()).collect(),
                estimated: view.estimated.estimated,
                error_count: view.errors_total,
            }
        })
        .collect();
    let aggregate = model.aggregate.totals.map(|totals| AggregateJson {
        allocated_size: totals.allocated_size,
        logical_size: totals.logical_size,
        total_files: u64::from(totals.total_files),
        total_dirs: u64::from(totals.total_dirs),
        estimated: model.aggregate.estimated.estimated,
    });
    if ctx.json {
        output::json::print(&output::json::success(
            command,
            &ListData {
                watches: rows,
                aggregate,
            },
            Vec::new(),
        ));
    } else {
        let lines: Vec<(String, String, u64, String)> = rows
            .iter()
            .map(|row| {
                (
                    row.path.clone(),
                    row.allocated_size_human.clone(),
                    row.allocated_size,
                    row.state.clone(),
                )
            })
            .collect();
        safe_println!("{}", output::text::watch_table(&lines));
        if let Some(total) = &aggregate {
            safe_println!(
                "{}",
                output::messages::total(
                    &dirscope_core::service::format_size(
                        total.allocated_size,
                        prefs.units,
                        prefs.precision
                    ),
                    &dirscope_core::service::format_size(
                        total.logical_size,
                        prefs.units,
                        prefs.precision
                    ),
                    total.total_files,
                    total.total_dirs
                )
            );
        }
    }
    exit::OK
}

#[derive(Serialize)]
struct ScanResult {
    id: String,
    path: String,
    state: String,
    scope: String,
    allocated_size: u64,
    logical_size: u64,
    error_count: u32,
    duration_ms: u64,
    /// Failure reason; null for a successful scan.
    reason: Option<String>,
}

#[derive(Serialize)]
struct ScanData {
    results: Vec<ScanResult>,
    incomplete: u32,
    failed: u32,
}

fn privacy_hint_for_watch(service: &AppService, watch: &Watch) -> bool {
    let root = if watch.canonical_path.as_os_str().is_empty() {
        &watch.path
    } else {
        &watch.canonical_path
    };
    if is_known_privacy_protected_path(EntryErrorKind::PermissionDenied, root) {
        return true;
    }
    let limit = u32::try_from(MAX_STORED_ERRORS).unwrap_or(u32::MAX);
    let Ok(page) = service.errors(&watch.id, 0, limit) else {
        return false;
    };
    page.entries.iter().any(|entry| {
        entry.kind == EntryErrorKind::PermissionDenied
            && is_known_privacy_protected_path(
                EntryErrorKind::PermissionDenied,
                &root.join(Path::new(&entry.path)),
            )
    })
}

fn scan(paths: &[PathBuf], all: bool, ctx: &Context) -> i32 {
    if paths.is_empty() != all {
        emit_error(
            "scan",
            output::messages::PROVIDE_PATHS_OR_ALL,
            exit::USAGE,
            ctx.json,
        );
        return exit::USAGE;
    }
    let watches = ctx.service.watches();
    let selected: Vec<_> = if all {
        watches
    } else {
        let normalized: Vec<_> = paths
            .iter()
            .map(|path| dirscope_core::service::normalize_for_cli(&path.to_string_lossy()))
            .collect();
        watches
            .into_iter()
            .filter(|watch| {
                normalized.iter().any(|path| {
                    path == &watch.canonical_path || path.as_path() == watch.path.as_path()
                })
            })
            .collect()
    };
    if selected.is_empty() {
        emit_error(
            "scan",
            output::messages::NO_MATCHING_WATCH,
            exit::USAGE,
            ctx.json,
        );
        return exit::USAGE;
    }
    let show_progress = !ctx.quiet && std::io::stderr().is_terminal();
    let mut results = Vec::new();
    let mut incomplete = 0;
    let mut failed = 0;
    for watch in selected {
        let mut last_progress = 0_u64;
        let mut progress_cb = |snapshot: dirscope_core::domain::ProgressSnapshot| {
            last_progress = snapshot.entries;
            crate::signal::exit_if_interrupted("scan", ctx.json);
            if show_progress {
                eprint!(
                    "{}",
                    output::messages::scan_progress(&watch.path, snapshot.entries)
                );
            }
        };
        match ctx
            .service
            .scan_blocking(&watch.id, ScanScope::Full, &mut progress_cb)
        {
            Ok(summary) => {
                if show_progress {
                    eprintln!();
                }
                let display = if summary.status == dirscope_core::domain::ScanState::Incomplete {
                    incomplete += 1;
                    dirscope_core::domain::DisplayStatus::Incomplete
                } else {
                    dirscope_core::domain::DisplayStatus::Complete
                };
                let reason = if display == DisplayStatus::Incomplete
                    && privacy_hint_for_watch(&ctx.service, &watch)
                {
                    Some(output::messages::PRIVACY_HINT.to_owned())
                } else {
                    None
                };
                results.push(ScanResult {
                    id: watch.id.to_string(),
                    path: watch.path.display().to_string(),
                    state: output::messages::state_label(display),
                    scope: "full".to_owned(),
                    allocated_size: summary.totals.allocated_size,
                    logical_size: summary.totals.logical_size,
                    error_count: summary.errors_total,
                    duration_ms: summary.duration.as_millis() as u64,
                    reason,
                });
            }
            Err(error) => {
                failed += 1;
                if show_progress {
                    eprintln!();
                }
                let _ = last_progress;
                let root_hint = matches!(
                    &error,
                    ServiceError::Scan(ScanFatalError::RootInaccessible(_))
                ) && privacy_hint_for_watch(&ctx.service, &watch);
                let reason = if root_hint {
                    format!("{}; {}", error, output::messages::PRIVACY_HINT)
                } else {
                    error.to_string()
                };
                results.push(ScanResult {
                    id: watch.id.to_string(),
                    path: watch.path.display().to_string(),
                    state: "failed".to_owned(),
                    scope: "full".to_owned(),
                    allocated_size: 0,
                    logical_size: 0,
                    error_count: 0,
                    duration_ms: 0,
                    reason: Some(reason),
                });
            }
        }
    }
    let data = ScanData {
        results,
        incomplete,
        failed,
    };
    let code = if incomplete > 0 || failed > 0 {
        exit::PARTIAL
    } else {
        exit::OK
    };
    if ctx.json {
        if code == exit::OK {
            output::json::print(&output::json::success("scan", &data, Vec::new()));
        } else {
            output::json::print(&output::json::partial_failure(
                "scan",
                "partial_failure",
                format!("{incomplete} incomplete, {failed} failed"),
                code,
                &data,
                Vec::new(),
            ));
        }
    } else {
        for result in &data.results {
            let reason = result
                .reason
                .as_ref()
                .map(|text| output::messages::scan_reason(text))
                .unwrap_or_default();
            safe_println!(
                "{}",
                output::messages::scan_result(
                    &result.path,
                    &result.state,
                    result.allocated_size,
                    result.error_count,
                    &reason
                )
            );
        }
    }
    code
}

#[derive(Serialize)]
struct ReportWatch {
    path: String,
    scanned: bool,
    allocated_size: u64,
    logical_size: u64,
    children: Vec<ReportChild>,
}

#[derive(Serialize)]
struct ReportTopFile {
    name: String,
    allocated_size: u64,
    logical_size: u64,
}

#[derive(Serialize)]
struct ReportChild {
    path: String,
    depth: u32,
    allocated_size: u64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    top_files: Vec<ReportTopFile>,
}

#[derive(Serialize)]
struct ReportData {
    generated_at: String,
    watches: Vec<ReportWatch>,
}

fn report_top_files(
    ctx: &Context,
    watch: &dirscope_core::domain::Watch,
    path: &str,
    limit: usize,
) -> Result<Vec<TopFile>, ServiceError> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    ctx.service.top_files(&watch.id, path, limit)
}

fn report(path: Option<&std::path::Path>, depth: u32, top: Option<usize>, ctx: &Context) -> i32 {
    let id = match path {
        None => None,
        Some(path) => {
            let normalized = dirscope_core::service::normalize_for_cli(&path.to_string_lossy());
            let found = ctx
                .service
                .watches()
                .into_iter()
                .find(|w| w.canonical_path == normalized || w.path.as_path() == path);
            match found {
                Some(watch) => Some(watch.id),
                None => {
                    emit_error(
                        "report",
                        output::messages::WATCH_NOT_FOUND,
                        exit::USAGE,
                        ctx.json,
                    );
                    return exit::USAGE;
                }
            }
        }
    };
    let report = match ctx.service.report(id.as_ref(), depth) {
        Ok(report) => report,
        Err(error) => {
            emit_error(
                "report",
                &error.to_string(),
                exit::code_for(&error),
                ctx.json,
            );
            return exit::code_for(&error);
        }
    };
    let top_limit = top.unwrap_or(0).min(MAX_TOP_FILES);
    if ctx.json {
        let mut watches = Vec::new();
        for watch in &report.watches {
            let mut children = Vec::new();
            for dir in &watch.dirs {
                let top_files = match report_top_files(ctx, &watch.watch, &dir.path, top_limit) {
                    Ok(files) => files
                        .into_iter()
                        .map(|file| ReportTopFile {
                            name: file.name,
                            allocated_size: file.allocated_size,
                            logical_size: file.logical_size,
                        })
                        .collect(),
                    Err(error) => {
                        emit_error(
                            "report",
                            &error.to_string(),
                            exit::code_for(&error),
                            ctx.json,
                        );
                        return exit::code_for(&error);
                    }
                };
                children.push(ReportChild {
                    path: dir.path.clone(),
                    depth: dir.depth,
                    allocated_size: dir.totals.allocated_size,
                    top_files,
                });
            }
            watches.push(ReportWatch {
                path: watch.watch.path.display().to_string(),
                scanned: watch.snapshot.is_some(),
                allocated_size: watch
                    .snapshot
                    .as_ref()
                    .map(|s| s.totals.allocated_size)
                    .unwrap_or(0),
                logical_size: watch
                    .snapshot
                    .as_ref()
                    .map(|s| s.totals.logical_size)
                    .unwrap_or(0),
                children,
            });
        }
        let data = ReportData {
            generated_at: report.generated_at.to_string(),
            watches,
        };
        output::json::print(&output::json::success("report", &data, Vec::new()));
    } else {
        let prefs = ctx.service.display_preferences();
        // Write the text report line by line through a BufWriter: no ReportData,
        // full list of lines, or single large string.
        let stdout = std::io::stdout();
        let mut out = BufWriter::new(stdout.lock());
        for watch in &report.watches {
            let label = match &watch.snapshot {
                Some(_) => watch.watch.path.display().to_string(),
                None => output::messages::not_scanned(&watch.watch.path),
            };
            let allocated = watch
                .snapshot
                .as_ref()
                .map(|s| s.totals.allocated_size)
                .unwrap_or(0);
            let _ = writeln!(
                out,
                "{}",
                output::messages::report_watch(
                    &label,
                    &dirscope_core::service::format_size(allocated, prefs.units, prefs.precision)
                )
            );
            for dir in &watch.dirs {
                let indent = "  ".repeat(dir.depth as usize + 1);
                let _ = writeln!(
                    out,
                    "{}",
                    output::messages::report_dir(
                        &indent,
                        &dir.path,
                        &dirscope_core::service::format_size(
                            dir.totals.allocated_size,
                            prefs.units,
                            prefs.precision
                        )
                    )
                );
                let top_files = match report_top_files(ctx, &watch.watch, &dir.path, top_limit) {
                    Ok(files) => files,
                    Err(error) => {
                        let _ = out.flush();
                        emit_error(
                            "report",
                            &error.to_string(),
                            exit::code_for(&error),
                            ctx.json,
                        );
                        return exit::code_for(&error);
                    }
                };
                for file in top_files {
                    let allocated = dirscope_core::service::format_size(
                        file.allocated_size,
                        prefs.units,
                        prefs.precision,
                    );
                    let logical = dirscope_core::service::format_size(
                        file.logical_size,
                        prefs.units,
                        prefs.precision,
                    );
                    let _ = writeln!(
                        out,
                        "{}",
                        output::messages::report_top_file(
                            &format!("{indent}  "),
                            &file.name,
                            &allocated,
                            &logical
                        )
                    );
                }
            }
        }
        let _ = out.flush();
    }
    exit::OK
}

#[derive(Serialize)]
struct CheckData {
    ok: bool,
}

/// `check` opens the service with the synchronous integrity check (see `main.rs`),
/// so reaching this function means the whole database file passed verification.
fn check(ctx: &Context) -> i32 {
    let data = CheckData { ok: true };
    if ctx.json {
        output::json::print(&output::json::success("check", &data, Vec::new()));
    } else {
        safe_println!("{}", output::messages::CACHE_OK);
    }
    exit::OK
}

fn emit_error(command: &str, message: &str, code: i32, json: bool) {
    if json {
        output::json::print(&output::json::failure::<()>(
            command,
            output::messages::ERROR_KIND,
            message.to_owned(),
            code,
            Vec::new(),
        ));
    } else {
        eprintln!("{message}");
    }
}
