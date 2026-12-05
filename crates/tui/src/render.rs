//! 渲染：把 App 的视图模型绘制到 Ratatui 缓冲区。

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, Paragraph};

use dirscope_core::service::{DisplayPreferences, format_absolute_time, format_relative_time};

use crate::app::{App, Overlay, Screen, SortTarget};
use crate::strings;
use crate::theme::Role;

/// 渲染一帧。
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

    let total = app
        .overview
        .aggregate
        .totals
        .map(|totals| format_size(totals.allocated_size, prefs))
        .unwrap_or_else(|| "-".to_owned());
    let title = format!(
        "{}  watches: {}  total: {}  files: {}  dirs: {}",
        strings::TITLE,
        app.overview.watches.len(),
        total,
        app.overview
            .aggregate
            .totals
            .map(|t| t.total_files)
            .unwrap_or(0),
        app.overview
            .aggregate
            .totals
            .map(|t| t.total_dirs)
            .unwrap_or(0),
    );
    frame.render_widget(
        Paragraph::new(title).style(app.theme.style(Role::Title)),
        header,
    );

    let items: Vec<ListItem> = app
        .overview
        .watches
        .iter()
        .enumerate()
        .map(|(index, view)| {
            let name = view
                .watch
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| view.watch.path.display().to_string());
            let size = view
                .totals
                .map(|t| format_size(t.allocated_size, prefs))
                .unwrap_or_else(|| strings::NO_SNAPSHOT.to_owned());
            let state = display_label(view);
            let line = Line::from(vec![
                Span::styled(format!("{name:<20}"), app.theme.style(Role::Normal)),
                Span::styled(format!("{size:>10}"), app.theme.style(Role::Normal)),
                Span::styled(format!("  {state}"), app.theme.style(display_role(view))),
            ]);
            let item = ListItem::new(line);
            if index == app.overview_list.cursor {
                item.style(app.theme.style(Role::Selected))
            } else {
                item
            }
        })
        .collect();
    let widget = List::new(items).block(Block::default().borders(Borders::NONE));
    frame.render_widget(widget, list_area);

    let status_text = app
        .overview
        .watches
        .get(app.overview_list.cursor)
        .map(|view| view.watch.path.display().to_string())
        .unwrap_or_default();
    frame.render_widget(Paragraph::new(status_text), status);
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
    frame.render_widget(
        Paragraph::new(format!("{}  /{path}", view.watch.path.display()))
            .style(app.theme.style(Role::Title)),
        head1,
    );
    frame.render_widget(
        Paragraph::new(format!(
            "total: {}  logical: {}",
            format_size(view.dir.totals.allocated_size, prefs),
            format_size(view.dir.totals.logical_size, prefs)
        )),
        head2,
    );
    frame.render_widget(
        Paragraph::new(format!(
            "files: {}  dirs: {}  errors: {}",
            view.dir.totals.total_files, view.dir.totals.total_dirs, view.dir.totals.subtree_errors
        )),
        head3,
    );
    let scan_time = if prefs.relative_time {
        format_relative_time(view.snapshot.finished_at, app.now)
    } else {
        format_absolute_time(view.snapshot.finished_at)
    };
    frame.render_widget(
        Paragraph::new(format!(
            "own: {}  scan: {}",
            format_size(view.own_bytes, prefs),
            scan_time
        )),
        head4,
    );

    let items: Vec<ListItem> = view
        .children
        .iter()
        .enumerate()
        .map(|(index, child)| {
            let line = Line::from(vec![
                Span::styled(
                    format!("{:<30}", child.record.name),
                    app.theme.style(Role::Normal),
                ),
                Span::styled(
                    format!(
                        "{:>10}",
                        format_size(child.record.totals.allocated_size, prefs)
                    ),
                    app.theme.style(Role::Normal),
                ),
                Span::styled(
                    format!("  files: {}", child.record.totals.total_files),
                    app.theme.style(Role::Normal),
                ),
            ]);
            let item = ListItem::new(line);
            if index == app.explorer_list.cursor {
                item.style(app.theme.style(Role::Selected))
            } else {
                item
            }
        })
        .collect();
    frame.render_widget(List::new(items), list_area);
    let status_text = format!("{}  {}", watch_id, path);
    frame.render_widget(Paragraph::new(status_text), status);
    frame.render_widget(Paragraph::new(strings::HELP_HINT), help);
}

fn render_overlay(frame: &mut Frame<'_>, area: Rect, app: &App, overlay: &Overlay) {
    let width = area.width.clamp(30, 80);
    let height = area.height.clamp(6, 20);
    let x = area.x + (area.width - width) / 2;
    let y = area.y + (area.height - height) / 2;
    let rect = Rect::new(x, y, width, height);
    frame.render_widget(Clear, rect);
    let block = Block::default().borders(Borders::ALL);
    frame.render_widget(block.clone(), rect);
    let inner = block.inner(rect);
    let (title, body) = match overlay {
        Overlay::Help => (
            strings::HELP_TITLE,
            "? help  q quit  a add  d remove  s sort  i details  e errors  r refresh  R refresh all".to_owned(),
        ),
        Overlay::AddPath(form) => (
            strings::ADD_TITLE,
            format!("> {}\n{}", form.input.value, form.validation),
        ),
        Overlay::ConfirmRemove(_) => (
            strings::REMOVE_TITLE,
            "Remove this watch and its scan data? [y/N]".to_owned(),
        ),
        Overlay::ConfirmQuit => (
            strings::QUIT_TITLE,
            "A scan is running. Quit and discard it? [y/N]".to_owned(),
        ),
        Overlay::SortMenu(target) => {
            let current = match target {
                SortTarget::Overview => app.overview_sort,
                SortTarget::Explorer => app.explorer_sort,
            };
            (
                strings::SORT_TITLE,
                format!("Current: {current:?}\n↑↓ select  Enter confirm  Esc cancel"),
            )
        }
        Overlay::ErrorList(_) => (strings::ERRORS_TITLE, "PgUp/PgDn pages  Esc close".to_owned()),
        Overlay::Details(_) => (strings::DETAILS_TITLE, "Esc close".to_owned()),
        Overlay::Fatal(message) => (strings::FATAL_TITLE, message.clone()),
    };
    frame.render_widget(
        Paragraph::new(title).style(app.theme.style(Role::Title)),
        Rect::new(inner.x, inner.y, inner.width, 1),
    );
    frame.render_widget(
        Paragraph::new(body),
        Rect::new(
            inner.x,
            inner.y + 1,
            inner.width,
            inner.height.saturating_sub(1),
        ),
    );
}

fn display_label(view: &dirscope_core::service::WatchView) -> &'static str {
    use dirscope_core::domain::DisplayStatus;
    match view.status.display {
        DisplayStatus::Queued => "queued",
        DisplayStatus::Running => strings::SCANNING,
        DisplayStatus::Missing => strings::MISSING,
        DisplayStatus::NeverScanned => strings::NO_SNAPSHOT,
        DisplayStatus::Stale => strings::STALE,
        DisplayStatus::Incomplete => strings::INCOMPLETE,
        DisplayStatus::Complete => "complete",
    }
}

fn display_role(view: &dirscope_core::service::WatchView) -> Role {
    use dirscope_core::domain::DisplayStatus;
    match view.status.display {
        DisplayStatus::Missing | DisplayStatus::Incomplete | DisplayStatus::Stale => Role::Warning,
        _ if view.estimated.estimated => Role::Estimated,
        _ => Role::Normal,
    }
}

fn format_size(bytes: u64, prefs: DisplayPreferences) -> String {
    dirscope_core::service::format_size(bytes, prefs.units, prefs.precision)
}
