//! 应用状态与事件处理。界面状态只在主线程修改。

use std::collections::HashMap;

use crossterm::event::KeyEvent;
use dirscope_core::domain::{ProgressSnapshot, Timestamp, WatchId};
use dirscope_core::service::{
    AppService, DirViewModel, DisplayPreferences, OverviewModel, ScanEvent, SortKey, WatchDetails,
};

use crate::event::UiEvent;
use crate::keys;
use crate::strings;
use crate::theme::Theme;
use crate::widgets::list_view::ListView;
use crate::widgets::text_input::TextInput;

/// 当前屏幕。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    /// 总览。
    Overview,
    /// 目录浏览器。
    Explorer,
}

/// 排序菜单的目标。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortTarget {
    /// 总览列表。
    Overview,
    /// 浏览器列表。
    Explorer,
}

/// 排序菜单的可选项。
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

/// 添加目录弹层的状态。
#[derive(Clone, Debug, Default)]
pub struct AddForm {
    /// 文本输入。
    pub input: TextInput,
    /// 校验结果说明。
    pub validation: String,
    /// 是否可以添加。
    pub can_add: bool,
}

/// 错误列表弹层状态。
#[derive(Clone, Debug, Default)]
pub struct ErrorListState {
    /// 当前页。
    pub page: u32,
    /// 每页条数。
    pub page_size: u32,
    /// 错误所属的监控目录。
    pub watch_id: Option<WatchId>,
}

/// 排序菜单状态。
#[derive(Clone, Copy, Debug)]
pub struct SortMenuState {
    /// 排序目标。
    pub target: SortTarget,
    /// 菜单光标在 [`sort_keys`] 中的位置。
    pub selected: usize,
    /// 当前生效的排序键。
    pub current: SortKey,
}

impl SortMenuState {
    /// 构造排序菜单，菜单光标落在当前生效项上。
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

/// 弹层。
#[derive(Clone, Debug)]
pub enum Overlay {
    /// 帮助。
    Help,
    /// 添加目录。
    AddPath(Box<AddForm>),
    /// 移除确认。
    ConfirmRemove(WatchId),
    /// 退出确认。
    ConfirmQuit,
    /// 排序菜单。
    SortMenu(SortMenuState),
    /// 错误列表。
    ErrorList(ErrorListState),
    /// 目录详情。
    Details(Box<WatchDetails>),
    /// 阻断错误。
    Fatal(String),
}

/// 应用状态。
pub struct App {
    /// 应用服务。
    pub service: AppService,
    /// 当前屏幕。
    pub screen: Screen,
    /// 当前弹层。
    pub overlay: Option<Overlay>,
    /// 总览模型。
    pub overview: OverviewModel,
    /// 总览排序。
    pub overview_sort: SortKey,
    /// 总览列表状态。
    pub overview_list: ListView,
    /// 浏览器状态：监控目录与当前路径。
    pub explorer: Option<(WatchId, String)>,
    /// 浏览器视图缓存。
    pub explorer_cache: HashMap<String, DirViewModel>,
    /// 浏览器排序。
    pub explorer_sort: SortKey,
    /// 浏览器列表状态。
    pub explorer_list: ListView,
    /// 最近一次进度事件，按监控目录保存。
    pub scan_progress: HashMap<WatchId, ProgressSnapshot>,
    /// 当前时间。
    pub now: Timestamp,
    /// 是否需要重绘。
    pub dirty: bool,
    /// 是否退出。
    pub quit: bool,
    /// 终端尺寸。
    pub size: (u16, u16),
    /// 最近一次提示。
    pub notice: Option<String>,
    /// 当前生效的展示偏好。
    pub preferences: DisplayPreferences,
    /// 渲染使用的主题。
    pub theme: Theme,
}

impl App {
    /// 构造应用状态并加载总览。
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
            scan_progress: HashMap::new(),
            now: clock_now,
            dirty: true,
            quit: false,
            size,
            notice: None,
        }
    }

    /// 终端是否过小。
    pub fn too_small(&self) -> bool {
        self.size.0 < 40 || self.size.1 < 10
    }

    /// 当前屏幕列表区域的高度，与 `render` 的固定行布局一致。
    pub fn list_height(&self) -> usize {
        let chrome = match self.screen {
            Screen::Overview => 4, // title + list + status + help
            Screen::Explorer => 6, // 4 headers + list + status + help
        };
        self.size.1.saturating_sub(chrome) as usize
    }

    /// 当前屏幕将构造的列表行数，供虚拟化测试断言上界。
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

    /// 刷新总览。
    pub fn refresh_overview(&mut self) {
        self.overview = self.service.overview(self.overview_sort);
        self.dirty = true;
    }

    /// 处理一个界面事件。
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
                self.now = self.service.now_for_ui();
                self.dirty = true;
            }
            UiEvent::Scan(ScanEvent::Progress { watch_id, progress }) => {
                self.scan_progress.insert(watch_id, progress);
                self.refresh_overview();
            }
            UiEvent::Scan(ScanEvent::Finished { watch_id, result }) => {
                self.scan_progress.remove(&watch_id);
                if let Err(reason) = result {
                    self.notice = Some(format!("{}: {}", strings::SCAN_FAILED, reason));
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
            if let Some(watch) = self.selected_watch_id()
                && let Ok(details) = self.service.watch_details(&watch)
            {
                self.overlay = Some(Overlay::Details(Box::new(details)));
            }
        } else if key.code == crossterm::event::KeyCode::Char('e') {
            self.overlay = Some(Overlay::ErrorList(self.error_list_state()));
        } else if key.code == crossterm::event::KeyCode::Char('c') {
            if let Some(watch) = self.selected_watch_id() {
                self.cancel_scan(&watch);
            }
        } else if key.code == crossterm::event::KeyCode::Char('r') {
            if let Some(watch) = self.selected_watch_id() {
                let _ = self
                    .service
                    .enqueue_scan(&watch, dirscope_core::domain::ScanScope::Full);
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
            if let Some((watch, _)) = &self.explorer
                && let Ok(details) = self.service.watch_details(watch)
            {
                self.overlay = Some(Overlay::Details(Box::new(details)));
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
            if let Some((watch, _)) = &self.explorer {
                let _ = self
                    .service
                    .enqueue_scan(watch, dirscope_core::domain::ScanScope::Full);
            }
        } else if key.code == crossterm::event::KeyCode::Esc || keys::is_quit(key) {
            self.screen = Screen::Overview;
            self.explorer = None;
        }
        self.dirty = true;
    }

    fn handle_overlay_key(&mut self, overlay: Overlay, key: &KeyEvent) {
        match overlay {
            Overlay::Help | Overlay::Details(_) | Overlay::Fatal(_) => {
                if keys::is_quit(key) {
                    self.request_quit();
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
                    let _ = self.service.remove_watch(&watch, false);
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
                    state.page += 1;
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
        self.notice = Some(if cancelled {
            strings::SCAN_CANCEL_REQUESTED.to_owned()
        } else {
            strings::NO_ACTIVE_SCAN.to_owned()
        });
        self.dirty = true;
    }

    fn error_list_state(&self) -> ErrorListState {
        let watch_id = match self.screen {
            Screen::Overview => self.selected_watch_id(),
            Screen::Explorer => self.explorer.as_ref().map(|(watch, _)| watch.clone()),
        };
        ErrorListState {
            page: 0,
            page_size: 10,
            watch_id,
        }
    }

    fn selected_watch_id(&self) -> Option<WatchId> {
        self.overview
            .watches
            .get(self.overview_list.cursor())
            .map(|view| view.watch.id.clone())
    }

    fn enter_explorer(&mut self) {
        let Some(watch) = self.selected_watch_id() else {
            return;
        };
        self.explorer = Some((watch, String::new()));
        self.explorer_list = ListView::default();
        self.reload_explorer();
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
        self.explorer = Some((watch, next_path));
        self.explorer_list = ListView::default();
        self.reload_explorer();
    }

    fn go_parent(&mut self) {
        let Some((watch, path)) = self.explorer.clone() else {
            return;
        };
        if path.is_empty() {
            self.screen = Screen::Overview;
            self.explorer = None;
            return;
        }
        let parent = match path.rsplit_once('/') {
            Some((parent, _)) => parent.to_owned(),
            None => String::new(),
        };
        self.explorer = Some((watch, parent));
        self.explorer_list = ListView::default();
        self.reload_explorer();
    }

    fn refresh_subtree(&mut self) {
        let Some((watch, path)) = self.explorer.clone() else {
            return;
        };
        let _ = self
            .service
            .enqueue_scan(&watch, Self::refresh_scope(&path));
    }

    /// 浏览器 `r` 按当前路径刷新；根路径保持全量扫描。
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
                self.notice = Some(strings::PATH_NOT_IN_SNAPSHOT.to_owned());
                self.screen = Screen::Overview;
                self.explorer = None;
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

    use super::{App, Screen, SortMenuState, sort_keys};
    use dirscope_core::domain::ScanScope;
    use dirscope_core::service::{AppPaths, AppService, RunOverrides, SortKey};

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
    fn sort_menu_state_starts_on_current_key() {
        for (index, key) in sort_keys().into_iter().enumerate() {
            let state = SortMenuState::new(super::SortTarget::Overview, key);
            assert_eq!(state.selected, index);
            assert_eq!(state.current, key);
        }
        assert_eq!(sort_keys()[2], SortKey::NameAsc);
    }
}
