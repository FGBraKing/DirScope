//! Application state and event handling. UI state is modified only on the main thread.

use std::collections::HashMap;
use std::path::PathBuf;

use crossterm::event::KeyEvent;
use dirscope_core::domain::{EntryErrorKind, ProgressSnapshot, Timestamp, Watch, WatchId};
use dirscope_core::service::{
    AppService, DirViewModel, DisplayPreferences, OverviewModel, ScanEvent, SortKey, WatchDetails,
    is_known_privacy_protected_path,
};

use crate::event::UiEvent;
use crate::keys;
use crate::strings;
use crate::theme::Theme;
use crate::widgets::list_view::ListView;
use crate::widgets::text_input::TextInput;

/// The input thread sends one tick per second; relative time refresh every 30 seconds (ADR-0017).
pub const RELATIVE_TIME_REFRESH_TICKS: u32 = 30;

/// How long a transient notice stays on the status line, in seconds.
const NOTICE_TTL_SECS: i128 = 8;

/// Current screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    /// Overview.
    Overview,
    /// Directory browser.
    Explorer,
}

/// Target of the sort menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortTarget {
    /// Overview list.
    Overview,
    /// Browser list.
    Explorer,
}

/// Options in the sort menu.
pub fn sort_keys() -> [SortKey; 6] {
    [
        SortKey::SizeDesc,
        SortKey::SizeAsc,
        SortKey::NameAsc,
        SortKey::NameDesc,
        SortKey::FilesDesc,
        SortKey::FilesAsc,
    ]
}

/// State of the add-directory overlay.
#[derive(Clone, Debug, Default)]
pub struct AddForm {
    /// Text input.
    pub input: TextInput,
    /// Validation result message.
    pub validation: String,
    /// Whether the watch can be added.
    pub can_add: bool,
}

/// State of the error-list overlay.
#[derive(Clone, Debug, Default)]
pub struct ErrorListState {
    /// Current page.
    pub page: u32,
    /// Entries per page.
    pub page_size: u32,
    /// Watch directory to which the errors belong.
    pub watch_id: Option<WatchId>,
    /// Absolute watch root used for privacy-hint detection.
    pub watch_path: Option<PathBuf>,
}

/// State of the sort menu.
#[derive(Clone, Copy, Debug)]
pub struct SortMenuState {
    /// Sort target.
    pub target: SortTarget,
    /// Menu cursor position in [`sort_keys`].
    pub selected: usize,
    /// Currently active sort key.
    pub current: SortKey,
}

impl SortMenuState {
    /// Builds a sort menu with the cursor on the currently active item.
    pub fn new(target: SortTarget, current: SortKey) -> Self {
        let selected = sort_keys()
            .iter()
            .position(|key| *key == current)
            .unwrap_or(0);
        Self {
            target,
            selected,
            current,
        }
    }
}

/// How a status-line notice should be treated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    /// Transient informational feedback, e.g. a cancel request.
    Info,
    /// A user action succeeded.
    Success,
    /// A non-fatal problem worth showing, e.g. a failed scan.
    Warning,
    /// A problem the user must act on; it stays until the condition clears.
    Error,
}

/// A status-line message with an optional expiry. `expires_at: None` makes it sticky.
#[derive(Clone, Debug)]
pub struct Notice {
    /// Category of the message.
    pub kind: NoticeKind,
    /// Text shown on the status line.
    pub text: String,
    /// Timestamp after which a transient notice is cleared; `None` keeps it until replaced.
    pub expires_at: Option<Timestamp>,
}

impl std::ops::Deref for Notice {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        &self.text
    }
}

/// Overlay.
#[derive(Clone, Debug)]
pub enum Overlay {
    /// Help.
    Help,
    /// Add directory.
    AddPath(Box<AddForm>),
    /// Remove confirmation.
    ConfirmRemove(WatchId),
    /// Quit confirmation.
    ConfirmQuit,
    /// Sort menu.
    SortMenu(SortMenuState),
    /// Error list.
    ErrorList(ErrorListState),
    /// Directory details.
    Details(Box<WatchDetails>),
    /// Blocking error, with a recovery hint only when the cache can be reset.
    Fatal {
        /// Human-readable failure detail.
        message: String,
        /// Whether `--recover-cache` can fix it.
        recoverable: bool,
    },
}

/// Application state.
pub struct App {
    /// Application service.
    pub service: AppService,
    /// Current screen.
    pub screen: Screen,
    /// Current overlay.
    pub overlay: Option<Overlay>,
    /// Overview model.
    pub overview: OverviewModel,
    /// Overview sort.
    pub overview_sort: SortKey,
    /// Overview list state.
    pub overview_list: ListView,
    /// Browser state: watched directory and current path.
    pub explorer: Option<(WatchId, String)>,
    /// Browser view cache.
    pub explorer_cache: HashMap<String, DirViewModel>,
    /// Browser sort.
    pub explorer_sort: SortKey,
    /// Browser list state.
    pub explorer_list: ListView,
    /// Selected breadcrumb level in the browser.
    pub breadcrumb: Option<usize>,
    /// Latest progress event, stored per watched directory.
    pub scan_progress: HashMap<WatchId, ProgressSnapshot>,
    /// Current time.
    pub now: Timestamp,
    /// One-second ticks since the last relative-time refresh.
    pub tick_count: u32,
    /// Whether a redraw is needed.
    pub dirty: bool,
    /// Whether to quit.
    pub quit: bool,
    /// Whether the user asked to reset the cache and re-enter the UI after a runtime fatal error.
    pub recover_requested: bool,
    /// Terminal size.
    pub size: (u16, u16),
    /// Latest message; transient notices expire on a tick.
    pub notice: Option<Notice>,
    /// Currently active display preferences.
    pub preferences: DisplayPreferences,
    /// Theme used for rendering.
    pub theme: Theme,
}

impl App {
    /// Constructs the application state and loads the overview.
    pub fn new(
        service: AppService,
        size: (u16, u16),
        preferences: DisplayPreferences,
        theme: Theme,
    ) -> Self {
        let overview = service.overview(SortKey::default());
        let clock_now = service.now_for_ui();
        Self {
            service,
            preferences,
            theme,
            screen: Screen::Overview,
            overlay: None,
            overview,
            overview_sort: SortKey::default(),
            overview_list: ListView::default(),
            explorer: None,
            explorer_cache: HashMap::new(),
            explorer_sort: SortKey::default(),
            explorer_list: ListView::default(),
            breadcrumb: None,
            scan_progress: HashMap::new(),
            now: clock_now,
            tick_count: 0,
            dirty: true,
            quit: false,
            recover_requested: false,
            size,
            notice: None,
        }
    }

    /// Relative paths from the watch root to `path`, inclusive.
    pub fn explorer_ancestor_paths(path: &str) -> Vec<String> {
        let mut paths = vec![String::new()];
        let mut current = String::new();
        for part in path.split('/').filter(|part| !part.is_empty()) {
            if current.is_empty() {
                current = part.to_owned();
            } else {
                current.push('/');
                current.push_str(part);
            }
            paths.push(current.clone());
        }
        paths
    }

    /// Set a transient notice that expires on a later tick.
    pub fn set_notice(&mut self, text: String, kind: NoticeKind) {
        let expires_at = Timestamp::from_nanoseconds(
            self.service
                .now_for_ui()
                .as_nanoseconds()
                .saturating_add(NOTICE_TTL_SECS * 1_000_000_000),
        )
        .ok();
        self.notice = Some(Notice {
            kind,
            text,
            expires_at,
        });
        self.dirty = true;
    }

    /// Set a sticky notice that stays until replaced or cleared.
    pub fn set_sticky_notice(&mut self, text: String, kind: NoticeKind) {
        self.notice = Some(Notice {
            kind,
            text,
            expires_at: None,
        });
        self.dirty = true;
    }

    /// Clear expired transient notices, marking the UI dirty when one disappears.
    fn expire_notice(&mut self) {
        let expired = self
            .notice
            .as_ref()
            .and_then(|n| n.expires_at)
            .is_some_and(|at| self.service.now_for_ui().as_nanoseconds() >= at.as_nanoseconds());
        if expired {
            self.notice = None;
            self.dirty = true;
        }
    }

    /// Whether the terminal is too small.
    pub fn too_small(&self) -> bool {
        self.size.0 < 40 || self.size.1 < 10
    }

    /// Height of the list area on the current screen, matching the fixed row layout in `render`.
    pub fn list_height(&self) -> usize {
        let chrome = match self.screen {
            Screen::Overview => 4, // title + list + status + help
            Screen::Explorer => 6, // 4 headers + list + status + help
        };
        self.size.1.saturating_sub(chrome) as usize
    }

    /// Number of list rows the current screen will build, used by virtualization tests to assert an upper bound.
    pub fn rendered_row_count(&self) -> usize {
        match self.screen {
            Screen::Overview => self
                .overview_list
                .visible_range(self.overview.watches.len(), self.list_height()),
            Screen::Explorer => self
                .explorer_list
                .visible_range(self.current_children_count(), self.list_height()),
        }
        .1
    }

    /// Refreshes the overview.
    pub fn refresh_overview(&mut self) {
        self.overview = self.service.overview(self.overview_sort);
        self.dirty = true;
    }

    /// Handles one UI event.
    pub fn handle(&mut self, event: UiEvent) {
        match event {
            UiEvent::Key(key) => self.handle_key(&key),
            UiEvent::Paste(text) => {
                if let Some(Overlay::AddPath(form)) = &mut self.overlay {
                    form.input.paste(&text);
                    self.validate_add_form();
                    self.dirty = true;
                }
            }
            UiEvent::Resize(width, height) => {
                self.size = (width, height);
                self.dirty = true;
            }
            UiEvent::Tick => {
                self.tick_count = self.tick_count.wrapping_add(1);
                self.expire_notice();
                if self.tick_count.is_multiple_of(RELATIVE_TIME_REFRESH_TICKS) {
                    self.now = self.service.now_for_ui();
                    self.dirty = true;
                }
            }
            UiEvent::Integrity(Ok(())) => {}
            UiEvent::Integrity(Err(failure)) => {
                // A runtime corruption is blocking, just like a startup one: use the same screen
                // with the same advice, and offer `r` only when a cache reset can repair it.
                self.overlay = Some(Overlay::Fatal {
                    message: failure.message,
                    recoverable: failure.recoverable,
                });
                self.dirty = true;
            }
            UiEvent::InputFailed(reason) => {
                self.set_sticky_notice(
                    format!("{}: {}", strings::INPUT_FAILED, reason),
                    NoticeKind::Error,
                );
                self.quit = true;
            }
            UiEvent::Scan(ScanEvent::Progress { watch_id, progress }) => {
                self.scan_progress.insert(watch_id, progress);
                // Progress is the live state; a stale transient notice must not keep covering it.
                if self
                    .notice
                    .as_ref()
                    .is_some_and(|n| n.kind != NoticeKind::Error)
                {
                    self.notice = None;
                }
                self.refresh_overview();
            }
            UiEvent::Scan(ScanEvent::Finished { watch_id, result }) => {
                self.scan_progress.remove(&watch_id);
                if let Err(reason) = result {
                    let mut text = format!("{}: {}", strings::SCAN_FAILED, reason);
                    if Self::privacy_hint_for_failure(&self.service, &watch_id, &reason) {
                        text.push_str(" — ");
                        text.push_str(strings::PRIVACY_HINT);
                    }
                    self.set_notice(text, NoticeKind::Warning);
                }
                self.explorer_cache.clear();
                self.refresh_overview();
                self.reload_explorer();
            }
        }
    }

    fn handle_key(&mut self, key: &KeyEvent) {
        if self.too_small() {
            if keys::is_quit(key) {
                self.request_quit();
            }
            return;
        }
        if let Some(overlay) = self.overlay.take() {
            self.handle_overlay_key(overlay, key);
            // Overlay handlers may close the overlay and return early; repaint here so
            // the underlying view reflects the applied change on the same key press.
            self.dirty = true;
            return;
        }
        if key.code == crossterm::event::KeyCode::Char('?') {
            self.overlay = Some(Overlay::Help);
            self.dirty = true;
            return;
        }
        if keys::is_ctrl_c(key) {
            self.request_quit();
            return;
        }
        match self.screen {
            Screen::Overview => self.handle_overview_key(key),
            Screen::Explorer => self.handle_explorer_key(key),
        }
    }

    fn handle_overview_key(&mut self, key: &KeyEvent) {
        let len = self.overview.watches.len();
        let height = self.list_height();
        if keys::is_up(key) {
            self.overview_list.move_by(-1, len, height);
        } else if keys::is_down(key) {
            self.overview_list.move_by(1, len, height);
        } else if keys::is_home(key) {
            self.overview_list.move_to(0, len, height);
        } else if keys::is_end(key) {
            self.overview_list
                .move_to(len.saturating_sub(1), len, height);
        } else if key.code == crossterm::event::KeyCode::PageUp {
            self.overview_list.move_page(false, len, height);
        } else if key.code == crossterm::event::KeyCode::PageDown {
            self.overview_list.move_page(true, len, height);
        } else if keys::is_enter(key) {
            self.enter_explorer();
        } else if key.code == crossterm::event::KeyCode::Char('a') {
            self.overlay = Some(Overlay::AddPath(Box::default()));
        } else if key.code == crossterm::event::KeyCode::Char('d') {
            if let Some(watch) = self.selected_watch_id() {
                self.overlay = Some(Overlay::ConfirmRemove(watch));
            }
        } else if key.code == crossterm::event::KeyCode::Char('s') {
            self.overlay = Some(Overlay::SortMenu(SortMenuState::new(
                SortTarget::Overview,
                self.overview_sort,
            )));
        } else if key.code == crossterm::event::KeyCode::Char('i') {
            if let Some(watch) = self.selected_watch_id() {
                match self.service.watch_details(&watch, "") {
                    Ok(details) => self.overlay = Some(Overlay::Details(Box::new(details))),
                    Err(error) => self.set_notice(
                        format!("{}: {}", strings::DETAILS_UNAVAILABLE, error),
                        NoticeKind::Warning,
                    ),
                }
            }
        } else if key.code == crossterm::event::KeyCode::Char('e') {
            self.overlay = Some(Overlay::ErrorList(self.error_list_state()));
        } else if key.code == crossterm::event::KeyCode::Char('c') {
            if let Some(watch) = self.selected_watch_id() {
                self.cancel_scan(&watch);
            }
        } else if key.code == crossterm::event::KeyCode::Char('r') {
            if let Some(watch) = self.selected_watch_id()
                && let Err(error) = self
                    .service
                    .enqueue_scan(&watch, dirscope_core::domain::ScanScope::Full)
            {
                self.set_notice(
                    format!("{}: {}", strings::SCAN_REQUEST_FAILED, error),
                    NoticeKind::Error,
                );
            }
        } else if key.code == crossterm::event::KeyCode::Char('R') {
            self.service.enqueue_all();
        } else if keys::is_quit(key) {
            self.request_quit();
            return;
        }
        self.dirty = true;
    }

    fn handle_explorer_key(&mut self, key: &KeyEvent) {
        if self.breadcrumb.is_some() {
            self.handle_breadcrumb_key(key);
            return;
        }
        let len = self.current_children_count();
        let height = self.list_height();
        if keys::is_up(key) {
            self.explorer_list.move_by(-1, len, height);
        } else if keys::is_down(key) {
            self.explorer_list.move_by(1, len, height);
        } else if keys::is_home(key) {
            self.explorer_list.move_to(0, len, height);
        } else if keys::is_end(key) {
            self.explorer_list
                .move_to(len.saturating_sub(1), len, height);
        } else if keys::is_enter(key) {
            self.enter_child();
        } else if keys::is_back(key) {
            self.go_parent();
        } else if keys::is_breadcrumb(key) {
            if let Some((_, path)) = &self.explorer {
                self.breadcrumb = Some(Self::explorer_ancestor_paths(path).len() - 1);
            }
        } else if key.code == crossterm::event::KeyCode::Char('a') {
            self.overlay = Some(Overlay::AddPath(Box::default()));
        } else if key.code == crossterm::event::KeyCode::Char('d') {
            if let Some((watch, _)) = &self.explorer {
                self.overlay = Some(Overlay::ConfirmRemove(watch.clone()));
            }
        } else if key.code == crossterm::event::KeyCode::Char('s') {
            self.overlay = Some(Overlay::SortMenu(SortMenuState::new(
                SortTarget::Explorer,
                self.explorer_sort,
            )));
        } else if key.code == crossterm::event::KeyCode::Char('i') {
            if let Some((watch, path)) = self.explorer.clone() {
                match self.service.watch_details(&watch, &path) {
                    Ok(details) => self.overlay = Some(Overlay::Details(Box::new(details))),
                    Err(error) => self.set_notice(
                        format!("{}: {}", strings::DETAILS_UNAVAILABLE, error),
                        NoticeKind::Warning,
                    ),
                }
            }
        } else if key.code == crossterm::event::KeyCode::Char('e') {
            self.overlay = Some(Overlay::ErrorList(self.error_list_state()));
        } else if key.code == crossterm::event::KeyCode::Char('c') {
            if let Some(watch) = self.explorer.as_ref().map(|(watch, _)| watch.clone()) {
                self.cancel_scan(&watch);
            }
        } else if key.code == crossterm::event::KeyCode::Char('r') {
            self.refresh_subtree();
        } else if key.code == crossterm::event::KeyCode::Char('R') {
            if let Some((watch, _)) = &self.explorer
                && let Err(error) = self
                    .service
                    .enqueue_scan(watch, dirscope_core::domain::ScanScope::Full)
            {
                self.set_notice(
                    format!("{}: {}", strings::SCAN_REQUEST_FAILED, error),
                    NoticeKind::Error,
                );
            }
        } else if key.code == crossterm::event::KeyCode::Esc || keys::is_quit(key) {
            self.screen = Screen::Overview;
            self.explorer = None;
            self.breadcrumb = None;
        }
        self.dirty = true;
    }

    fn handle_breadcrumb_key(&mut self, key: &KeyEvent) {
        let Some((watch, path)) = self.explorer.clone() else {
            self.breadcrumb = None;
            self.dirty = true;
            return;
        };
        let paths = Self::explorer_ancestor_paths(&path);
        let Some(selected) = self.breadcrumb else {
            self.dirty = true;
            return;
        };
        if keys::is_breadcrumb(key) || key.code == KeyCode::Esc {
            self.breadcrumb = None;
        } else if keys::is_back(key) {
            self.breadcrumb = Some(selected.saturating_sub(1));
        } else if key.code == KeyCode::Char('l') || key.code == KeyCode::Right {
            self.breadcrumb = Some((selected + 1).min(paths.len() - 1));
        } else if key.code == KeyCode::Enter {
            let target = paths.get(selected).cloned().unwrap_or_else(|| path.clone());
            self.breadcrumb = None;
            if target != path {
                self.set_explorer_path(watch, target);
            }
        } else if keys::is_quit(key) {
            self.screen = Screen::Overview;
            self.explorer = None;
            self.breadcrumb = None;
        }
        self.dirty = true;
    }

    fn handle_overlay_key(&mut self, overlay: Overlay, key: &KeyEvent) {
        match overlay {
            Overlay::Help | Overlay::Details(_) => {
                if keys::is_quit(key) {
                    self.request_quit();
                }
            }
            Overlay::Fatal { recoverable, .. } => {
                match crate::fatal_action_for_key(*key, recoverable) {
                    Some(crate::FatalAction::Recover) => {
                        self.recover_requested = true;
                        self.quit = true;
                    }
                    Some(crate::FatalAction::Quit) => self.request_quit(),
                    None => {}
                }
            }
            Overlay::AddPath(mut form) => {
                if key.code == crossterm::event::KeyCode::Enter {
                    if form.can_add {
                        match self.service.add_watch(&form.input.value) {
                            Ok(_) => {
                                self.refresh_overview();
                                self.notice = None;
                                self.overlay = None;
                                self.dirty = true;
                                return;
                            }
                            Err(error) => {
                                form.validation = format!("{}: {}", strings::ADD_FAILED, error);
                                form.can_add = false;
                            }
                        }
                    }
                    self.overlay = Some(Overlay::AddPath(form));
                } else if key.code == crossterm::event::KeyCode::Esc {
                    self.overlay = None;
                } else {
                    form.input.handle_key(key);
                    Self::validate_form(&self.service, &mut form);
                    self.overlay = Some(Overlay::AddPath(form));
                }
            }
            Overlay::ConfirmRemove(watch) => {
                if key.code == crossterm::event::KeyCode::Char('y') {
                    if let Err(error) = self.service.remove_watch(&watch, false) {
                        self.set_notice(error.to_string(), NoticeKind::Error);
                    }
                    self.explorer_cache.clear();
                    self.refresh_overview();
                    self.overlay = None;
                } else if matches!(key.code, KeyCode::Char('n') | KeyCode::Esc) {
                    self.overlay = None;
                }
            }
            Overlay::ConfirmQuit => {
                if key.code == KeyCode::Char('y') {
                    self.quit = true;
                } else if matches!(key.code, KeyCode::Char('n') | KeyCode::Esc) {
                    self.overlay = None;
                }
            }
            Overlay::SortMenu(mut state) => {
                if key.code == KeyCode::Enter {
                    let keys = sort_keys();
                    let selected = keys[state.selected];
                    self.apply_sort(state.target, selected);
                    self.overlay = None;
                    return;
                } else if key.code == KeyCode::Esc {
                    self.overlay = None;
                    return;
                } else if keys::is_up(key) {
                    state.selected = state.selected.saturating_sub(1);
                } else if keys::is_down(key) {
                    state.selected = (state.selected + 1).min(sort_keys().len() - 1);
                }
                self.overlay = Some(Overlay::SortMenu(state));
            }
            Overlay::ErrorList(mut state) => {
                if key.code == KeyCode::PageDown {
                    state.page = state.page.saturating_add(1);
                } else if key.code == KeyCode::PageUp {
                    state.page = state.page.saturating_sub(1);
                } else if key.code == KeyCode::Esc {
                    self.overlay = None;
                    return;
                }
                self.overlay = Some(Overlay::ErrorList(state));
            }
        }
        self.dirty = true;
    }

    fn validate_add_form(&mut self) {
        let service = self.service.clone();
        if let Some(Overlay::AddPath(form)) = &mut self.overlay {
            Self::validate_form(&service, form);
        }
    }

    fn validate_form(service: &AppService, form: &mut AddForm) {
        if form.input.value.is_empty() {
            form.validation.clear();
            form.can_add = false;
            return;
        }
        let check = service.check_path(&form.input.value);
        if !check.exists {
            form.validation = strings::PATH_NOT_FOUND.to_owned();
            form.can_add = false;
        } else if !check.is_dir {
            form.validation = strings::PATH_NOT_DIRECTORY.to_owned();
            form.can_add = false;
        } else if !check.readable {
            form.validation = strings::PATH_NOT_READABLE.to_owned();
            form.can_add = false;
        } else if check.duplicate_of.is_some() {
            form.validation = strings::PATH_ALREADY_WATCHED.to_owned();
            form.can_add = false;
        } else if !check.covered_by.is_empty() {
            form.validation = strings::PATH_OVERLAPS.to_owned();
            form.can_add = true;
        } else {
            form.validation = strings::READY_TO_ADD.to_owned();
            form.can_add = true;
        }
    }

    fn apply_sort(&mut self, target: SortTarget, key: SortKey) {
        match target {
            SortTarget::Overview => {
                self.overview_sort = key;
                self.overview = self.service.overview(key);
                self.overview_list
                    .move_to(0, self.overview.watches.len(), self.list_height());
            }
            SortTarget::Explorer => {
                self.explorer_sort = key;
                self.explorer_cache.clear();
                self.reload_explorer();
                self.explorer_list
                    .move_to(0, self.current_children_count(), self.list_height());
            }
        }
    }

    fn cancel_scan(&mut self, watch_id: &WatchId) {
        let cancelled = self.service.cancel(watch_id);
        self.set_notice(
            if cancelled {
                strings::SCAN_CANCEL_REQUESTED.to_owned()
            } else {
                strings::NO_ACTIVE_SCAN.to_owned()
            },
            NoticeKind::Info,
        );
    }

    fn error_list_state(&self) -> ErrorListState {
        let selected = match self.screen {
            Screen::Overview => self
                .overview
                .watches
                .get(self.overview_list.cursor())
                .map(|view| view.watch.clone()),
            Screen::Explorer => self.explorer.as_ref().and_then(|(watch, _)| {
                self.service
                    .watches()
                    .into_iter()
                    .find(|candidate| &candidate.id == watch)
            }),
        };
        ErrorListState {
            page: 0,
            page_size: 10,
            watch_id: selected.as_ref().map(|watch| watch.id.clone()),
            watch_path: selected.map(|watch| Self::watch_root(&watch)),
        }
    }

    fn watch_root(watch: &Watch) -> PathBuf {
        if watch.canonical_path.as_os_str().is_empty() {
            watch.path.clone()
        } else {
            watch.canonical_path.clone()
        }
    }

    fn privacy_hint_for_failure(service: &AppService, id: &WatchId, reason: &str) -> bool {
        let reason = reason.to_ascii_lowercase();
        if !reason.contains("permission denied") && !reason.contains("operation not permitted") {
            return false;
        }
        service
            .watches()
            .into_iter()
            .find(|watch| &watch.id == id)
            .is_some_and(|watch| {
                is_known_privacy_protected_path(
                    EntryErrorKind::PermissionDenied,
                    &Self::watch_root(&watch),
                )
            })
    }

    fn selected_watch_id(&self) -> Option<WatchId> {
        self.overview
            .watches
            .get(self.overview_list.cursor())
            .map(|view| view.watch.id.clone())
    }

    fn set_explorer_path(&mut self, watch: WatchId, path: String) {
        self.explorer = Some((watch, path));
        self.explorer_list = ListView::default();
        self.breadcrumb = None;
        self.reload_explorer();
    }

    fn enter_explorer(&mut self) {
        let Some(watch) = self.selected_watch_id() else {
            return;
        };
        self.set_explorer_path(watch, String::new());
        self.screen = Screen::Explorer;
    }

    fn enter_child(&mut self) {
        let Some((watch, path)) = self.explorer.clone() else {
            return;
        };
        let view = match self.explorer_cache.get(&path) {
            Some(view) => view.clone(),
            None => return,
        };
        let Some(child) = view.children.get(self.explorer_list.cursor()) else {
            return;
        };
        let next_path = if path.is_empty() {
            child.record.name.clone()
        } else {
            format!("{path}/{}", child.record.name)
        };
        self.set_explorer_path(watch, next_path);
    }

    fn go_parent(&mut self) {
        let Some((watch, path)) = self.explorer.clone() else {
            return;
        };
        if path.is_empty() {
            self.screen = Screen::Overview;
            self.explorer = None;
            self.breadcrumb = None;
            return;
        }
        let parent = match path.rsplit_once('/') {
            Some((parent, _)) => parent.to_owned(),
            None => String::new(),
        };
        self.set_explorer_path(watch, parent);
    }

    fn refresh_subtree(&mut self) {
        let Some((watch, path)) = self.explorer.clone() else {
            return;
        };
        if let Err(error) = self
            .service
            .enqueue_scan(&watch, Self::refresh_scope(&path))
        {
            self.set_notice(
                format!("{}: {}", strings::SCAN_REQUEST_FAILED, error),
                NoticeKind::Error,
            );
        }
    }

    /// In the browser, `r` refreshes the current path; the root path keeps a full scan.
    fn refresh_scope(path: &str) -> dirscope_core::domain::ScanScope {
        if path.is_empty() {
            dirscope_core::domain::ScanScope::Full
        } else {
            dirscope_core::domain::ScanScope::Subtree {
                path: path.to_owned(),
            }
        }
    }

    fn reload_explorer(&mut self) {
        let Some((watch, path)) = self.explorer.clone() else {
            return;
        };
        match self.service.explorer(&watch, &path, self.explorer_sort) {
            Ok(view) => {
                self.explorer_cache.insert(path, view);
            }
            Err(_) => {
                self.set_notice(
                    strings::PATH_NOT_IN_SNAPSHOT.to_owned(),
                    NoticeKind::Warning,
                );
                self.screen = Screen::Overview;
                self.explorer = None;
                self.breadcrumb = None;
            }
        }
    }

    fn current_children_count(&self) -> usize {
        let Some((_, path)) = &self.explorer else {
            return 0;
        };
        self.explorer_cache
            .get(path)
            .map(|view| view.children.len())
            .unwrap_or(0)
    }

    fn request_quit(&mut self) {
        if self.service.active_scans().is_empty() {
            self.quit = true;
        } else {
            self.overlay = Some(Overlay::ConfirmQuit);
        }
    }
}

use crossterm::event::KeyCode;

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used)]

    use super::{App, NoticeKind, RELATIVE_TIME_REFRESH_TICKS, Screen, SortMenuState, sort_keys};
    use crate::event::UiEvent;
    use crossterm::event::{KeyCode, KeyEvent};
    use dirscope_core::domain::{ProgressSnapshot, ScanScope, Timestamp};
    use dirscope_core::service::{AppPaths, AppService, RunOverrides, ScanEvent, SortKey};

    #[test]
    fn explorer_refresh_uses_subtree_except_at_root() {
        assert_eq!(App::refresh_scope(""), ScanScope::Full);
        assert_eq!(
            App::refresh_scope("a/x"),
            ScanScope::Subtree {
                path: "a/x".to_owned()
            }
        );
    }

    #[test]
    fn explorer_ancestor_paths_cover_root_and_each_level() {
        assert_eq!(App::explorer_ancestor_paths(""), vec![String::new()]);
        assert_eq!(
            App::explorer_ancestor_paths("a/b"),
            vec![String::new(), "a".to_owned(), "a/b".to_owned()]
        );
    }

    fn app_fixture() -> App {
        let temp = tempfile::tempdir().expect("temp dir");
        let paths = AppPaths::new(
            temp.path().join("config.toml"),
            temp.path().join("watchlist.toml"),
            temp.path().to_path_buf(),
        );
        let (service, _) = AppService::open(paths, &RunOverrides::default()).expect("service");
        let preferences = service.display_preferences();
        let mut app = App::new(
            service,
            (100, 24),
            preferences,
            crate::theme::Theme::plain(),
        );
        app.notice = None;
        app
    }

    #[test]
    fn transient_notice_expires_on_a_tick() {
        let mut app = app_fixture();
        app.set_notice("temporary".to_owned(), NoticeKind::Info);
        // Force the expiry point into the past so the injected clock comparison is deterministic.
        if let Some(notice) = &mut app.notice {
            notice.expires_at = Some(Timestamp::UNIX_EPOCH);
        }
        app.dirty = false;
        app.handle(UiEvent::Tick);
        assert!(app.notice.is_none(), "expired notice must be cleared");
        assert!(app.dirty, "clearing a notice must repaint");
    }

    #[test]
    fn fatal_overlay_recovery_key_requests_recovery() {
        let mut app = app_fixture();
        app.overlay = Some(super::Overlay::Fatal {
            message: "database is corrupt".to_owned(),
            recoverable: true,
        });
        app.handle(UiEvent::Key(KeyEvent::new(
            KeyCode::Char('r'),
            crossterm::event::KeyModifiers::empty(),
        )));
        assert!(app.recover_requested, "r must request a cache reset");
        assert!(app.quit, "recovery must leave the current UI session");
    }

    #[test]
    fn fatal_overlay_hides_recovery_when_unrecoverable() {
        let mut app = app_fixture();
        app.overlay = Some(super::Overlay::Fatal {
            message: "schema too new".to_owned(),
            recoverable: false,
        });
        app.handle(UiEvent::Key(KeyEvent::new(
            KeyCode::Char('r'),
            crossterm::event::KeyModifiers::empty(),
        )));
        assert!(
            !app.recover_requested,
            "r must do nothing when the failure is not recoverable"
        );
    }

    #[test]
    fn sticky_notice_survives_ticks() {
        let mut app = app_fixture();
        app.set_sticky_notice("cache check failed".to_owned(), NoticeKind::Error);
        app.handle(UiEvent::Tick);
        assert!(
            app.notice.is_some(),
            "sticky notices must not expire on a tick"
        );
    }

    #[test]
    fn progress_clears_transient_notice_but_keeps_sticky_error() {
        let mut app = app_fixture();
        app.set_notice("cancel requested".to_owned(), NoticeKind::Info);
        let watch = dirscope_core::domain::WatchId::new();
        let progress = ProgressSnapshot {
            entries: 1,
            bytes: 1,
            errors: 0,
            started_at: Timestamp::UNIX_EPOCH,
            current_path: std::path::PathBuf::new(),
            estimate: None,
        };
        app.handle(UiEvent::Scan(ScanEvent::Progress {
            watch_id: watch.clone(),
            progress: progress.clone(),
        }));
        assert!(
            app.notice.is_none(),
            "live progress must not be covered by a stale transient notice"
        );

        app.set_sticky_notice("cache check failed".to_owned(), NoticeKind::Error);
        app.handle(UiEvent::Scan(ScanEvent::Progress {
            watch_id: watch,
            progress,
        }));
        assert!(
            app.notice.is_some(),
            "sticky errors must survive progress updates"
        );
    }

    #[test]
    fn list_height_matches_screen_layout_chrome() {
        let temp = tempfile::tempdir().expect("temp dir");
        let paths = AppPaths::new(
            temp.path().join("config.toml"),
            temp.path().join("watchlist.toml"),
            temp.path().to_path_buf(),
        );
        let (service, _) = AppService::open(paths, &RunOverrides::default()).expect("service");
        let preferences = service.display_preferences();
        let mut app = App::new(
            service,
            (100, 24),
            preferences,
            crate::theme::Theme::plain(),
        );
        assert_eq!(app.list_height(), 20);
        app.screen = Screen::Explorer;
        assert_eq!(app.list_height(), 18);
    }

    #[test]
    fn relative_time_refreshes_every_thirty_ticks() {
        let temp = tempfile::tempdir().expect("temp dir");
        let paths = AppPaths::new(
            temp.path().join("config.toml"),
            temp.path().join("watchlist.toml"),
            temp.path().to_path_buf(),
        );
        let (service, _) = AppService::open(paths, &RunOverrides::default()).expect("service");
        let preferences = service.display_preferences();
        let mut app = App::new(
            service,
            (100, 24),
            preferences,
            crate::theme::Theme::plain(),
        );
        app.dirty = false;
        for _ in 0..RELATIVE_TIME_REFRESH_TICKS - 1 {
            app.handle(UiEvent::Tick);
        }
        assert_eq!(app.tick_count, RELATIVE_TIME_REFRESH_TICKS - 1);
        assert!(!app.dirty, "one-second ticks must not repaint every second");
        app.handle(UiEvent::Tick);
        assert_eq!(app.tick_count, RELATIVE_TIME_REFRESH_TICKS);
        assert!(app.dirty, "the 30th tick refreshes relative time");
    }

    #[test]
    fn overlay_confirm_and_cancel_repaint_on_the_same_key() {
        let temp = tempfile::tempdir().expect("temp dir");
        let paths = AppPaths::new(
            temp.path().join("config.toml"),
            temp.path().join("watchlist.toml"),
            temp.path().to_path_buf(),
        );
        let (service, _) = AppService::open(paths, &RunOverrides::default()).expect("service");
        let preferences = service.display_preferences();
        let mut app = App::new(
            service,
            (100, 24),
            preferences,
            crate::theme::Theme::plain(),
        );
        let press = |code| {
            UiEvent::Key(crossterm::event::KeyEvent::new(
                code,
                crossterm::event::KeyModifiers::empty(),
            ))
        };

        app.handle(press(KeyCode::Char('s')));
        app.handle(press(KeyCode::Down));
        app.handle(press(KeyCode::Down));
        app.dirty = false;
        app.handle(press(KeyCode::Enter));
        assert_eq!(app.overview_sort, SortKey::NameAsc);
        assert!(app.overlay.is_none());
        assert!(app.dirty, "confirming a sort must repaint on the same key");

        app.handle(press(KeyCode::Char('s')));
        app.dirty = false;
        app.handle(press(KeyCode::Esc));
        assert!(app.overlay.is_none());
        assert!(
            app.dirty,
            "closing the overlay must repaint on the same key"
        );
    }

    #[test]
    fn sort_menu_state_starts_on_current_key() {
        for (index, key) in sort_keys().into_iter().enumerate() {
            let state = SortMenuState::new(super::SortTarget::Overview, key);
            assert_eq!(state.selected, index);
            assert_eq!(state.current, key);
        }
        assert_eq!(sort_keys()[2], SortKey::NameAsc);
    }
}
