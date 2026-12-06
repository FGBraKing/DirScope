//! Rendering: draws the App view model into a Ratatui buffer.

use std::path::Path;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, Paragraph};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use dirscope_core::domain::{DisplayStatus, EntryErrorKind};
use dirscope_core::service::{
    Delta, DeltaUnavailable, DisplayPreferences, SizeBasis, delta, format_absolute_time,
    format_relative_time, is_known_privacy_protected_path,
};

use crate::app::{App, Overlay, Screen, sort_keys};
use crate::strings;
use crate::theme::Role;
use crate::widgets::progress::progress_line;

/// Renders one frame.
pub fn render(frame: &mut Frame<'_>, app: &App) {
    let area = frame.area();
    let prefs = app.preferences;
    if app.too_small() {
        render_too_small(frame, area, app);
        return;
    }
    match app.screen {
        Screen::Overview => render_overview(frame, area, app, prefs),
        Screen::Explorer => render_explorer(frame, area, app, prefs),
    }
    if let Some(overlay) = &app.overlay {
        render_overlay(frame, area, app, overlay);
    }
}

/// Truncates text to the given display width, replacing the excess with an ellipsis.
fn fit(text: &str, width: usize) -> String {
    let width = width.max(1);
    if text.width() <= width {
        return text.to_owned();
    }
    let budget = width.saturating_sub(1);
    let mut out = String::new();
    let mut used = 0;
    for ch in text.chars() {
        let char_width = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + char_width > budget {
            break;
        }
        out.push(ch);
        used += char_width;
    }
    out.push_str(strings::ELLIPSIS);
    out
}

fn render_too_small(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let text = strings::TOO_SMALL;
    let x = area.x + area.width.saturating_sub(text.len() as u16) / 2;
    let y = area.y + area.height / 2;
    let paragraph = Paragraph::new(text).style(app.theme.style(Role::Warning));
    frame.render_widget(
        paragraph,
        Rect::new(x, y, area.width.min(text.len() as u16), 1),
    );
}

fn render_overview(frame: &mut Frame<'_>, area: Rect, app: &App, prefs: DisplayPreferences) {
    let [header, list_area, status, help] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(area);

    let aggregate = &app.overview.aggregate;
    let total = aggregate
        .totals
        .map(|totals| format_size(totals.allocated_size, prefs))
        .unwrap_or_else(|| strings::NO_SNAPSHOT.to_owned());
    let estimated = if aggregate.estimated.estimated {
        strings::ESTIMATED
    } else {
        ""
    };
    let errors = aggregate.totals.map(|t| t.subtree_errors).unwrap_or(0);
    let title = fit(
        &format!(
            "{}  {} {}  {} {}{}  {} {}  {} {}  {} {}  {} {}",
            strings::TITLE,
            strings::LABEL_WATCHES,
            app.overview.watches.len(),
            strings::LABEL_TOTAL,
            total,
            estimated,
            strings::LABEL_FILES,
            aggregate.totals.map(|t| t.total_files).unwrap_or(0),
            strings::LABEL_DIRS,
            aggregate.totals.map(|t| t.total_dirs).unwrap_or(0),
            strings::LABEL_ERRORS,
            errors,
            strings::LABEL_OVERLAPS,
            aggregate.overlap_groups.len(),
        ),
        area.width as usize,
    );
    frame.render_widget(
        Paragraph::new(title).style(app.theme.style(Role::Title)),
        header,
    );

    if app.overview.watches.is_empty() {
        frame.render_widget(
            Paragraph::new(strings::EMPTY_WATCHES).style(app.theme.style(Role::Warning)),
            list_area,
        );
    } else {
        let height = list_area.height as usize;
        let (start, end) = app
            .overview_list
            .visible_range(app.overview.watches.len(), height);
        let size_width = (area.width / 6).clamp(6, 12) as usize;
        let rows: Vec<(String, String, Role)> = app.overview.watches[start..end]
            .iter()
            .map(|view| {
                let path = view.watch.path.display().to_string();
                let size = view
                    .totals
                    .map(|t| format_size(t.allocated_size, prefs))
                    .unwrap_or_else(|| strings::NO_SNAPSHOT.to_owned());
                let estimate = if view.estimated.estimated {
                    strings::ESTIMATED
                } else {
                    ""
                };
                // A missing directory keeps its last snapshot so historical numbers are not read as current usage.
                let historical = if view.status.display == DisplayStatus::Missing {
                    strings::LAST_SNAPSHOT
                } else {
                    ""
                };
                let overlap = if view.covered_by.is_empty() {
                    ""
                } else {
                    strings::OVERLAP
                };
                let warning = if is_warning(view.status.display) {
                    strings::WARNING
                } else {
                    ""
                };
                let suffix = format!(
                    "{:>size_width$}{}{}  {}{}{}  {} {}  {} {}{}",
                    size,
                    estimate,
                    historical,
                    status_label(view.status.display),
                    warning,
                    overlap,
                    strings::LABEL_FILES,
                    view.totals.map(|t| t.total_files).unwrap_or(0),
                    strings::LABEL_ERRORS_SHORT,
                    view.errors_total,
                    progress_summary(app, &view.watch.id),
                );
                let role = if view.estimated.estimated {
                    Role::Estimated
                } else if is_warning(view.status.display) {
                    Role::Warning
                } else {
                    Role::Normal
                };
                (path, suffix, role)
            })
            .collect();
        // One shared path width keeps the size/status columns aligned across rows.
        let widest_path = rows
            .iter()
            .map(|(path, _, _)| path.width())
            .max()
            .unwrap_or(0);
        let widest_suffix = rows
            .iter()
            .map(|(_, suffix, _)| suffix.width())
            .max()
            .unwrap_or(0);
        let path_width = widest_path
            .min((area.width as usize).saturating_sub(widest_suffix + 2))
            .max(8);
        let items: Vec<ListItem> = rows
            .into_iter()
            .enumerate()
            .map(|(row, (path, suffix, role))| {
                let line = fit(
                    &format!("{:<path_width$}  {}", fit(&path, path_width), suffix),
                    area.width as usize,
                );
                ListItem::new(line).style(row_style_for(app, start + row, role))
            })
            .collect();
        let widget = List::new(items)
            .block(Block::default().borders(Borders::NONE))
            .highlight_style(app.theme.style(Role::Selected));
        let mut state = app.overview_list.state_for_slice(start, end);
        frame.render_stateful_widget(widget, list_area, &mut state);
    }

    let status_text = app
        .overview
        .watches
        .get(app.overview_list.cursor())
        .map(|view| {
            let progress = view
                .progress
                .as_ref()
                .or_else(|| app.scan_progress.get(&view.watch.id));
            match progress {
                Some(progress) => format!(
                    "{}  {}",
                    view.watch.path.display(),
                    progress_line(&view.watch.path.display().to_string(), progress)
                ),
                None => view.watch.path.display().to_string(),
            }
        })
        .unwrap_or_default();
    frame.render_widget(
        Paragraph::new(fit(&status_line(app, &status_text), area.width as usize)),
        status,
    );
    frame.render_widget(Paragraph::new(strings::HELP_HINT), help);
}

fn render_explorer(frame: &mut Frame<'_>, area: Rect, app: &App, prefs: DisplayPreferences) {
    let [head1, head2, head3, head4, list_area, status, help] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(area);
    let Some((watch_id, path)) = &app.explorer else {
        return;
    };
    let Some(view) = app.explorer_cache.get(path) else {
        return;
    };
    let title = match app.breadcrumb {
        Some(selected) => {
            let names = std::iter::once(view.watch.path.display().to_string())
                .chain(
                    path.split('/')
                        .filter(|part| !part.is_empty())
                        .map(str::to_owned),
                )
                .collect::<Vec<_>>();
            let selected = selected.min(names.len().saturating_sub(1));
            names
                .iter()
                .enumerate()
                .map(|(index, name)| {
                    if index == selected {
                        format!("[{name}]")
                    } else {
                        name.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join(" / ")
        }
        None => format!("{}  /{}", view.watch.path.display(), path),
    };
    let title_style = if app.breadcrumb.is_some() {
        app.theme.style(Role::Selected)
    } else {
        app.theme.style(Role::Title)
    };
    frame.render_widget(
        Paragraph::new(fit(&title, area.width as usize)).style(title_style),
        head1,
    );
    let partial = view.dir.flags & dirscope_core::domain::dir_flags::TOTALS_PARTIAL != 0;
    let estimate = if view.dir.totals.total_files > 0 && partial {
        strings::ESTIMATED
    } else {
        ""
    };
    let partial_hint = if partial { strings::PARTIAL_HINT } else { "" };
    frame.render_widget(
        Paragraph::new(fit(
            &format!(
                "{} {}{}{}  {} {}",
                strings::LABEL_TOTAL,
                format_size(view.dir.totals.allocated_size, prefs),
                estimate,
                partial_hint,
                strings::LABEL_LOGICAL,
                format_size(view.dir.totals.logical_size, prefs)
            ),
            area.width as usize,
        )),
        head2,
    );
    frame.render_widget(
        Paragraph::new(fit(
            &format!(
                "{} {}  {} {}  {} {}",
                strings::LABEL_FILES,
                view.dir.totals.total_files,
                strings::LABEL_DIRS,
                view.dir.totals.total_dirs,
                strings::LABEL_ERRORS,
                view.dir.totals.subtree_errors
            ),
            area.width as usize,
        )),
        head3,
    );
    let scan_time = if prefs.relative_time {
        format_relative_time(view.snapshot.finished_at, app.now)
    } else {
        format_absolute_time(view.snapshot.finished_at)
    };
    frame.render_widget(
        Paragraph::new(fit(
            &format!(
                "{} {}  {} {}",
                strings::LABEL_OWN,
                format_size(view.own_bytes, prefs),
                strings::LABEL_SCAN,
                scan_time
            ),
            area.width as usize,
        )),
        head4,
    );

    if view.children.is_empty() {
        frame.render_widget(Paragraph::new(strings::EMPTY_CHILDREN), list_area);
    } else {
        let height = list_area.height as usize;
        let (start, end) = app.explorer_list.visible_range(view.children.len(), height);
        let name_width = (area.width / 3).clamp(8, 30) as usize;
        let size_width = (area.width / 6).clamp(6, 12) as usize;
        let items: Vec<ListItem> = view.children[start..end]
            .iter()
            .enumerate()
            .map(|(row, child)| {
                let estimate = if child.estimated {
                    strings::ESTIMATED
                } else {
                    ""
                };
                let inaccessible =
                    child.record.flags & dirscope_core::domain::dir_flags::INACCESSIBLE != 0;
                let warning = if inaccessible || child.record.totals.subtree_errors > 0 {
                    strings::WARNING
                } else {
                    ""
                };
                // FR-E-08: empty directories and inaccessible directories are shown separately and no longer share one error count.
                let kind = if inaccessible {
                    strings::NO_ACCESS
                } else if child.record.totals.total_files == 0
                    && child.record.totals.total_dirs == 1
                {
                    strings::EMPTY_DIR
                } else {
                    ""
                };
                let errors = if child.record.totals.subtree_errors > 0 {
                    format!(
                        "  {} {}",
                        strings::LABEL_ERRORS_SHORT,
                        child.record.totals.subtree_errors
                    )
                } else {
                    String::new()
                };
                let line = fit(
                    &format!(
                        "{:<name_width$}  {:>size_width$}{}  {} {}{} {}{}",
                        fit(&child.record.name, name_width),
                        format_size(child.record.totals.allocated_size, prefs),
                        estimate,
                        strings::LABEL_FILES,
                        child.record.totals.total_files,
                        kind,
                        warning,
                        errors,
                    ),
                    area.width as usize,
                );
                let role = if child.estimated {
                    Role::Estimated
                } else if inaccessible || child.record.totals.subtree_errors > 0 {
                    Role::Warning
                } else {
                    Role::Normal
                };
                ListItem::new(line).style(row_style_for(app, start + row, role))
            })
            .collect();
        let widget = List::new(items).highlight_style(app.theme.style(Role::Selected));
        let mut state = app.explorer_list.state_for_slice(start, end);
        frame.render_stateful_widget(widget, list_area, &mut state);
    }
    let status_text = format!("{}  {}", watch_id, path);
    frame.render_widget(
        Paragraph::new(fit(&status_line(app, &status_text), area.width as usize)),
        status,
    );
    frame.render_widget(Paragraph::new(strings::EXPLORER_HELP_HINT), help);
}

fn row_style_for(app: &App, index: usize, role: Role) -> ratatui::style::Style {
    let selected = match app.screen {
        Screen::Overview => app.overview_list.cursor() == index,
        Screen::Explorer => app.explorer_list.cursor() == index,
    };
    if selected {
        app.theme.style(Role::Selected)
    } else {
        app.theme.style(role)
    }
}

fn progress_summary(app: &App, id: &dirscope_core::domain::WatchId) -> String {
    let progress = app.scan_progress.get(id);
    progress
        .map(|p| format!("  {} {}", strings::LABEL_ENTRIES, p.entries))
        .unwrap_or_default()
}

fn status_line(app: &App, fallback: &str) -> String {
    match &app.notice {
        Some(notice) => notice.text.clone(),
        None => fallback.to_owned(),
    }
}

fn status_label(status: DisplayStatus) -> &'static str {
    match status {
        DisplayStatus::Queued => strings::QUEUED,
        DisplayStatus::Running => strings::SCANNING,
        DisplayStatus::Missing => strings::MISSING,
        DisplayStatus::NeverScanned => strings::NO_SNAPSHOT,
        DisplayStatus::Stale => strings::STALE,
        DisplayStatus::Incomplete => strings::INCOMPLETE,
        DisplayStatus::Complete => strings::COMPLETE,
    }
}

fn is_warning(status: DisplayStatus) -> bool {
    matches!(
        status,
        DisplayStatus::Missing | DisplayStatus::Incomplete | DisplayStatus::Stale
    )
}

fn error_kind_label(kind: EntryErrorKind) -> &'static str {
    match kind {
        EntryErrorKind::PermissionDenied => strings::ERROR_PERMISSION,
        EntryErrorKind::Io => strings::ERROR_IO,
        EntryErrorKind::ResourceExhausted => strings::ERROR_RESOURCE,
        EntryErrorKind::Other => strings::ERROR_OTHER,
    }
}

fn render_overlay(frame: &mut Frame<'_>, area: Rect, app: &App, overlay: &Overlay) {
    let width = area.width.clamp(30, 80);
    let height = area.height.clamp(6, 20);
    let rect = crate::widgets::overlay::centered(area, width, height);
    frame.render_widget(Clear, rect);
    let block = Block::default().borders(Borders::ALL);
    frame.render_widget(block.clone(), rect);
    let inner = block.inner(rect);
    let (title, body) = match overlay {
        Overlay::Help => (strings::HELP_TITLE, strings::HELP_BODY.to_owned()),
        Overlay::AddPath(form) => (
            strings::ADD_TITLE,
            format!("> {}\n{}", form.input.value, form.validation),
        ),
        Overlay::ConfirmRemove(_) => (strings::REMOVE_TITLE, strings::REMOVE_BODY.to_owned()),
        Overlay::ConfirmQuit => (strings::QUIT_TITLE, strings::QUIT_BODY.to_owned()),
        Overlay::SortMenu(state) => {
            let mut lines = Vec::new();
            for (index, key) in sort_keys().into_iter().enumerate() {
                let pointer = if index == state.selected { ">" } else { " " };
                let current = if key == state.current {
                    format!("  {}", strings::CURRENT_MARK)
                } else {
                    String::new()
                };
                lines.push(format!("{pointer} {}{current}", key.label()));
            }
            lines.push(strings::SORT_HINT.to_owned());
            (strings::SORT_TITLE, lines.join("\n"))
        }
        Overlay::ErrorList(state) => {
            let mut lines = Vec::new();
            let offset = state.page.saturating_mul(state.page_size);
            let page = state
                .watch_id
                .as_ref()
                .and_then(|id| app.service.errors(id, offset, state.page_size).ok());
            let has_privacy_hint = page.as_ref().is_some_and(|page| {
                let root = state.watch_path.as_deref().unwrap_or_else(|| Path::new(""));
                page.entries.iter().any(|entry| {
                    is_known_privacy_protected_path(entry.kind, &root.join(Path::new(&entry.path)))
                })
            });
            match page {
                Some(page) if !page.entries.is_empty() => {
                    lines.push(format!(
                        "{}  {} {}  {} {}",
                        page.total,
                        strings::LABEL_PAGE,
                        state.page + 1,
                        strings::LABEL_KINDS,
                        page.by_kind
                            .iter()
                            .map(|(kind, count)| format!("{}={}", error_kind_label(*kind), count))
                            .collect::<Vec<_>>()
                            .join("  ")
                    ));
                    for entry in &page.entries {
                        lines.push(fit(
                            &format!(
                                "{}  {}: {}",
                                entry.path,
                                error_kind_label(entry.kind),
                                entry.message
                            ),
                            inner.width as usize,
                        ));
                    }
                }
                _ => lines.push(strings::NO_ERRORS.to_owned()),
            }
            if has_privacy_hint {
                lines.push(strings::PRIVACY_HINT.to_owned());
            }
            lines.push(strings::ERRORS_HINT.to_owned());
            (strings::ERRORS_TITLE, lines.join("\n"))
        }
        Overlay::Details(details) => {
            let mut lines = vec![
                format!("{} {}", strings::LABEL_PATH, details.watch.path.display()),
                format!(
                    "{} {}",
                    strings::LABEL_STATUS,
                    status_label(details.status.display)
                ),
            ];
            // Wider overlays reveal more of the stored metadata; narrow ones keep the core facts.
            let detailed = inner.width >= 58;
            let full = inner.width >= 70;
            if detailed {
                lines.push(format!(
                    "{} {}",
                    strings::LABEL_CANONICAL,
                    details.watch.canonical_path.display()
                ));
                if full && !details.watch.overrides.is_default() {
                    let o = &details.watch.overrides;
                    lines.push(format!(
                        "{} exclude={} same_fs={} hidden={} dedupe={}",
                        strings::LABEL_OVERRIDES,
                        o.exclude.join(","),
                        opt_bool_text(o.same_filesystem),
                        opt_bool_text(o.include_hidden),
                        opt_bool_text(o.dedupe_hardlinks),
                    ));
                }
            }
            if let Some(attempt) = &details.status.last_attempt {
                lines.push(format!(
                    "{} {:?} {}",
                    strings::LABEL_LAST_ATTEMPT,
                    attempt.status,
                    attempt
                        .message
                        .as_deref()
                        .unwrap_or(strings::DELTA_UNAVAILABLE)
                ));
            }
            append_snapshot_lines(&mut lines, strings::LABEL_CURRENT, details.current.as_ref());
            if detailed {
                append_snapshot_timing(&mut lines, details.current.as_ref());
            }
            append_snapshot_lines(
                &mut lines,
                strings::LABEL_PREVIOUS,
                details.previous.as_ref(),
            );
            append_trend_line(&mut lines, &details.history, app.preferences);
            let top_path = if details.top_files_path.is_empty() {
                strings::TOP_FILES_ROOT
            } else {
                &details.top_files_path
            };
            lines.push(format!("{} {}", strings::LABEL_TOP_FILES, top_path));
            if details.top_files.is_empty() {
                lines.push(strings::NO_TOP_FILES.to_owned());
            }
            for (index, file) in details.top_files.iter().enumerate() {
                lines.push(fit(
                    &format!(
                        "  {}. {}  {} {}  {} {}",
                        index + 1,
                        file.name,
                        strings::LABEL_ALLOCATED_SHORT,
                        format_size(file.allocated_size, app.preferences),
                        strings::LABEL_LOGICAL,
                        format_size(file.logical_size, app.preferences),
                    ),
                    inner.width as usize,
                ));
            }
            lines.push(strings::CLOSE_HINT.to_owned());
            (strings::DETAILS_TITLE, lines.join("\n"))
        }
        Overlay::Fatal {
            message,
            recoverable,
        } => (
            strings::FATAL_TITLE,
            strings::fatal_body(message, *recoverable),
        ),
    };
    frame.render_widget(
        Paragraph::new(title).style(app.theme.style(Role::Title)),
        Rect::new(inner.x, inner.y, inner.width, 1),
    );
    let body_rect = Rect::new(
        inner.x,
        inner.y + 1,
        inner.width,
        inner.height.saturating_sub(1),
    );
    if let Overlay::SortMenu(state) = overlay {
        // Highlight the focused row and the `(current)` marker with distinct theme roles.
        let mut styled = Vec::new();
        for (index, line) in body.lines().enumerate() {
            let style = if index == state.selected {
                app.theme.style(Role::Selected)
            } else if line.contains(strings::CURRENT_MARK) {
                app.theme.style(Role::Estimated)
            } else {
                app.theme.style(Role::Normal)
            };
            styled.push(ratatui::text::Line::from(line.to_owned()).style(style));
        }
        frame.render_widget(Paragraph::new(styled), body_rect);
    } else {
        frame.render_widget(Paragraph::new(body), body_rect);
    }
    if let Overlay::AddPath(form) = overlay {
        // The input line is "> {value}"; place the terminal caret at the Unicode scalar cursor.
        let prefix_width = form.input.value[..form.input.cursor_byte()].width();
        let offset = u16::try_from(prefix_width).unwrap_or(u16::MAX);
        let x = inner
            .x
            .saturating_add(2)
            .saturating_add(offset)
            .min(inner.x.saturating_add(inner.width).saturating_sub(1));
        frame.set_cursor_position((x, inner.y + 1));
    }
}

fn opt_bool_text(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "on",
        Some(false) => "off",
        None => strings::DELTA_UNAVAILABLE,
    }
}

/// Append scan timing and configuration details for a snapshot when present.
fn append_snapshot_timing(
    lines: &mut Vec<String>,
    snapshot: Option<&dirscope_core::domain::SnapshotMeta>,
) {
    let Some(snapshot) = snapshot else {
        return;
    };
    let elapsed = snapshot
        .finished_at
        .as_nanoseconds()
        .saturating_sub(snapshot.started_at.as_nanoseconds());
    let duration = if elapsed >= 1_000_000_000 {
        format!("{}s", elapsed / 1_000_000_000)
    } else if elapsed >= 1_000_000 {
        format!("{}ms", elapsed / 1_000_000)
    } else {
        format!("{elapsed}ns")
    };
    lines.push(format!(
        "{} {}  {} {}  {} {}",
        strings::LABEL_STARTED,
        snapshot.started_at,
        strings::LABEL_DURATION,
        duration,
        strings::LABEL_CONFIG,
        snapshot.config_digest
    ));
}

fn append_snapshot_lines(
    lines: &mut Vec<String>,
    label: &str,
    snapshot: Option<&dirscope_core::domain::SnapshotMeta>,
) {
    match snapshot {
        Some(snapshot) => lines.push(format!(
            "{label}: {} {}  {} {}  {} {}  {} {}  {} {}",
            strings::LABEL_SCAN_ID,
            snapshot.scan_id,
            strings::LABEL_FILES,
            snapshot.totals.total_files,
            strings::LABEL_DIRS,
            snapshot.totals.total_dirs,
            strings::LABEL_ERRORS,
            snapshot.errors_total,
            strings::LABEL_FINISHED,
            snapshot.finished_at
        )),
        None => lines.push(format!("{label}: {}", strings::NO_SNAPSHOT)),
    }
}

/// Appends one text trend line: a sparkline over retained snapshots and the oldest-to-newest size change.
fn append_trend_line(
    lines: &mut Vec<String>,
    history: &[dirscope_core::domain::SnapshotMeta],
    prefs: DisplayPreferences,
) {
    let change = if history.len() >= 2
        && let (Some(newest), Some(oldest)) = (history.first(), history.last())
    {
        match delta(newest, Some(oldest)) {
            Ok(Delta { allocated, logical }) => {
                let value = match prefs.size_basis {
                    SizeBasis::Allocated => allocated,
                    SizeBasis::Logical => logical,
                };
                format_signed_size(value, prefs)
            }
            Err(DeltaUnavailable::NoPrevious) => strings::DELTA_NEW.to_owned(),
            Err(DeltaUnavailable::ConfigChanged) => strings::DELTA_UNAVAILABLE.to_owned(),
        }
    } else {
        strings::DELTA_NEW.to_owned()
    };
    lines.push(format!(
        "{} {}  {} {}",
        strings::LABEL_TREND,
        sparkline(history, prefs),
        strings::LABEL_CHANGE,
        change
    ));
}

fn sparkline(history: &[dirscope_core::domain::SnapshotMeta], prefs: DisplayPreferences) -> String {
    if history.len() < 2 {
        return strings::DELTA_UNAVAILABLE.to_owned();
    }
    let blocks: Vec<char> = strings::SPARKLINE_BLOCKS.chars().collect();
    let last = blocks.len().saturating_sub(1);
    // `history` is newest first; the sparkline reads left to right in chronological order.
    let sizes: Vec<u64> = history
        .iter()
        .rev()
        .map(|snapshot| basis_size(&snapshot.totals, prefs.size_basis))
        .collect();
    let min = sizes.iter().copied().min().unwrap_or(0);
    let max = sizes.iter().copied().max().unwrap_or(0);
    let span = max - min;
    sizes
        .iter()
        .map(|size| {
            let index = if span == 0 {
                0
            } else {
                (u128::from(size - min) * last as u128 / u128::from(span)) as usize
            };
            blocks[index.min(last)]
        })
        .collect()
}

fn basis_size(totals: &dirscope_core::domain::DirTotals, basis: SizeBasis) -> u64 {
    match basis {
        SizeBasis::Allocated => totals.allocated_size,
        SizeBasis::Logical => totals.logical_size,
    }
}

fn format_signed_size(value: i128, prefs: DisplayPreferences) -> String {
    let magnitude = format_size(
        u64::try_from(value.unsigned_abs()).unwrap_or(u64::MAX),
        prefs,
    );
    match value.cmp(&0) {
        std::cmp::Ordering::Greater => format!("+{magnitude}"),
        std::cmp::Ordering::Less => format!("-{magnitude}"),
        std::cmp::Ordering::Equal => magnitude,
    }
}

fn format_size(bytes: u64, prefs: DisplayPreferences) -> String {
    dirscope_core::service::format_size(bytes, prefs.units, prefs.precision)
}
