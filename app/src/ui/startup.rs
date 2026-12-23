use super::*;

impl FinderApp {
    /// 读取「设置-显示」的全局默认视图与排序（对应原前端 loadGlobalDefaults）。
    pub(super) fn global_defaults(&self) -> (ViewMode, SortSettings) {
        let read = |key: &str| self.shared.services.get_setting(key.into()).ok().flatten();
        let sort = crate::logic::sort::parse_global_settings(read).sort;
        let view = read("ViewMode")
            .and_then(|raw| {
                crate::logic::session::parse_view_mode(&crate::logic::sort::SettingValue::String(
                    &raw,
                ))
            })
            .unwrap_or(ViewMode::List);
        (view, sort)
    }

    /// 「设置-显示」里的默认起始路径；空值用 ~/Downloads，目录不存在时回退 home。
    pub(super) fn default_start_path(&self) -> String {
        let raw = self
            .shared
            .services
            .get_setting("DefaultStartPath".into())
            .ok()
            .flatten();
        crate::logic::tabs::resolve_default_start_path(raw.as_deref(), &self.home_dir, |dir| {
            Ok::<bool, std::io::Error>(std::path::Path::new(dir).is_dir())
        })
    }

    /// 新建窗口的初始状态：与新增窗格一致，走「设置-显示」的默认布局、起始路径、
    /// 视图与排序，不读取任何目录偏好。
    pub(super) fn fresh_window_context(&self) -> WindowContext {
        let mut ctx = WindowContext::new(&self.home_dir);
        let layout = self
            .shared
            .services
            .get_setting("DefaultPaneLayout".into())
            .ok()
            .flatten()
            .as_deref()
            .and_then(PaneLayout::from_str)
            .unwrap_or(PaneLayout::Single);
        let count = pane_layout_def(layout).slots.len();
        let start = self.default_start_path();
        let (view_mode, sort) = self.global_defaults();
        ctx.state.layout = layout;
        ctx.state.order = (0..count).collect();
        ctx.state.active_pool = 0;
        for pane in &mut ctx.state.panes[..count] {
            pane.path = start.clone();
            pane.history = push_history(&EMPTY_HISTORY, &start);
            pane.view_mode = view_mode;
            pane.sort = sort;
        }
        ctx
    }

    /// 侧栏「磁盘」与网络挂载共用的原生图标缓存：按路径只后台读取一次。
    /// 新出现的路径先登记占位再批量读取，已登记（含读取中或失败）的路径不再重复发起；
    /// 失败保持 None，渲染时回退通用图标。
    pub(super) fn sync_volume_icons(&mut self) {
        let paths: Vec<String> = self
            .network
            .mounts
            .iter()
            .map(|mount| mount.mount_point.clone())
            .chain(
                self.home
                    .disks
                    .iter()
                    .chain(self.tools.disks.iter())
                    .filter(|disk| !disk.is_disk_image)
                    .map(|disk| disk.path.clone()),
            )
            .filter(|path| !path.is_empty() && path != "/")
            .collect();
        let mut pending: Vec<String> = Vec::new();
        for path in paths {
            if !self.mount_icons.contains_key(&path) {
                self.mount_icons.insert(path.clone(), None);
                pending.push(path);
            }
        }
        if pending.is_empty() {
            return;
        }
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-volume-icons".into())
            .spawn(move || {
                let icons = pending
                    .into_iter()
                    .map(|point| {
                        let icon = services.icon_for_path(point.clone());
                        (point, icon)
                    })
                    .collect();
                sink.send(AppEvent::MountIconsLoaded { icons });
            });
    }

    /// 启动恢复：会话快照里的布局、各窗格路径、活动窗格与排序；没有快照时用
    /// 「设置-显示」的默认窗格布局与起始路径。失效目录回退 `home_dir`。
    pub(super) fn apply_session_snapshot(
        &mut self,
        snapshot: Option<SessionSnapshot>,
        setting_layout: PaneLayout,
        start_path: String,
    ) {
        let home = self.home_dir.clone();
        let (view_mode, sort) = self.global_defaults();
        for pane in &mut self.window.panes {
            pane.view_mode = view_mode;
            pane.sort = sort;
        }
        let Some(snapshot) = snapshot else {
            let count = pane_layout_def(setting_layout).slots.len();
            self.window.layout = setting_layout;
            self.window.order = (0..count).collect();
            self.window.active_pool = 0;
            for pane in &mut self.window.panes[..count] {
                pane.path = start_path.clone();
                pane.history = push_history(&EMPTY_HISTORY, &start_path);
            }
            return;
        };
        let layout = snapshot
            .layout
            .as_deref()
            .and_then(PaneLayout::from_str)
            .unwrap_or(setting_layout);
        let count = pane_layout_def(layout).slots.len();
        let mut paths: Vec<String> = match snapshot.panes.as_ref().filter(|p| !p.is_empty()) {
            Some(panes) => panes.clone(),
            None => vec![snapshot.path.clone()],
        };
        while paths.len() < count {
            paths.push(start_path.clone());
        }
        paths.truncate(count);
        self.window.layout = layout;
        if let Some(sizes) = snapshot.pane_sizes {
            self.window.pane_sizes = sizes;
        }
        self.window.order = (0..count).collect();
        self.window.active_pool = snapshot.active_pane.unwrap_or(0).min(count - 1);
        if !snapshot.recent.is_empty() {
            self.window.recent = snapshot.recent.clone();
        }
        for (slot, path) in paths.iter().enumerate() {
            let resolved = resolve_session_path(path, &home);
            let pane = &mut self.window.panes[slot];
            pane.path = resolved.clone();
            pane.history = push_history(&EMPTY_HISTORY, &resolved);
        }
        // 会话里的历史与视图跟随快照记录的目录；排序只恢复到活动窗格。
        let snapshot_path = resolve_session_path(&snapshot.path, &home);
        let fell_back = snapshot_path != snapshot.path;
        let matching = paths
            .iter()
            .map(|path| resolve_session_path(path, &home))
            .position(|path| path == snapshot_path);
        if let Some(slot) = matching {
            let pane = &mut self.window.panes[slot];
            let mut history = snapshot.history;
            if history.entries.is_empty() {
                history.entries.push(snapshot_path);
                history.index = 0;
            } else if fell_back {
                // 失效目录回退 home 时同步替换历史末项，避免后退又跳回失效路径。
                if let Some(last) = history.entries.last_mut() {
                    *last = snapshot_path;
                }
            }
            history.index = history.index.clamp(0, history.entries.len() as i32 - 1);
            pane.history = history;
            pane.view_mode = snapshot.view_mode;
        }
        if let Some(sort) = snapshot.sort {
            let active = self.window.active_pool;
            self.window.panes[active].sort = sort;
        }
    }

    /// 组装当前活动窗格的会话快照（写回用）。
    pub(super) fn session_snapshot(&self) -> SessionSnapshot {
        let pane = self.window.active();
        SessionSnapshot {
            path: pane.path.clone(),
            history: pane.history.clone(),
            recent: self.window.recent.clone(),
            view_mode: pane.view_mode,
            layout: Some(self.window.layout.as_str().to_owned()),
            panes: Some(
                self.window
                    .order
                    .iter()
                    .filter_map(|pool| self.window.panes.get(*pool))
                    .map(|pane| pane.path.clone())
                    .collect(),
            ),
            active_pane: Some(
                self.window
                    .order
                    .iter()
                    .position(|pool| *pool == self.window.active_pool)
                    .unwrap_or(0),
            ),
            sort: Some(pane.sort),
            pane_sizes: Some(self.window.pane_sizes.clone()),
        }
    }

    /// 安排一次 500ms 防抖后的会话写回（导航/视图/排序/布局/选择变化后调用）。
    pub(super) fn schedule_session_save(&mut self) {
        self.next_session_save_at = Some(self.last_elapsed + SESSION_SAVE_DEBOUNCE);
        self.session_save_spawned = false;
    }

    /// 防抖到期后把快照写回设置库；成功/失败都经 `SessionSaved` 回到界面线程。
    pub(super) fn flush_session_save_if_due(&mut self, ui: &mut Ui<'_>) {
        let Some(due) = self.next_session_save_at else {
            return;
        };
        if self.last_elapsed < due {
            ui.request_repaint_after(due - self.last_elapsed);
            return;
        }
        if self.session_save_spawned {
            return;
        }
        self.session_save_spawned = true;
        let json = serialize_session(&self.session_snapshot());
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-session-save".into())
            .spawn(move || {
                let result = services.set_setting(SESSION_KEY.into(), json);
                sink.send(AppEvent::SessionSaved { result });
            });
    }

    /// 目录是否为普通目录（会话恢复、目录偏好只对这些目录生效）。
    pub(super) fn is_plain_dir(&self, path: &str) -> bool {
        path != HOME_PATH && path != TRASH_PATH && !is_tag_path(path)
    }

    /// 把目录偏好应用到指定窗格（只覆盖偏好里出现的字段）。
    pub(super) fn apply_directory_prefs(&mut self, pool: usize, raw: Option<&str>) {
        let prefs = parse_directory_prefs(raw);
        let Some(pane) = self.window.panes.get_mut(pool) else {
            return;
        };
        if let Some(mode) = prefs.view_mode {
            pane.view_mode = mode;
            if mode == ViewMode::Columns {
                pane.reset_columns();
            }
        }
        if let Some(field) = prefs.sort_field {
            pane.sort.sort_field = field;
        }
        if let Some(ascending) = prefs.sort_ascending {
            pane.sort.sort_ascending = ascending;
        }
        if let Some(priority) = prefs.sort_priority {
            pane.sort.sort_priority = priority;
        }
        if let Some(group) = prefs.group_field {
            pane.sort.group_field = group;
        }
        pane.sort_entries();
    }

    /// 导航进入普通目录后读取目录偏好（主页与废纸篓跳过）。
    pub(super) fn load_directory_prefs(&mut self, pool: usize) {
        let path = self.window.panes[pool].path.clone();
        if !self.is_plain_dir(&path) {
            return;
        }
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let thread_path = path.clone();
        let _ = thread::Builder::new()
            .name("finder-dir-prefs-load".into())
            .spawn(move || {
                let raw = services
                    .get_directory_preferences(thread_path.clone())
                    .ok()
                    .flatten();
                sink.send(AppEvent::DirectoryPrefsLoaded {
                    pool,
                    path: thread_path,
                    raw,
                });
            });
    }

    /// 用户在同一目录改视图或排序后，合并保存目录偏好补丁。
    pub(super) fn save_directory_prefs(&mut self, pool: usize, patch: DirectoryPrefs) {
        let path = self.window.panes[pool].path.clone();
        if !self.is_plain_dir(&path) {
            return;
        }
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let thread_path = path.clone();
        let _ = thread::Builder::new()
            .name("finder-dir-prefs-save".into())
            .spawn(move || {
                let raw = services
                    .get_directory_preferences(thread_path.clone())
                    .ok()
                    .flatten();
                let merged = merge_directory_prefs(raw.as_deref(), &patch);
                let result = services.save_directory_preferences(thread_path.clone(), merged);
                sink.send(AppEvent::DirectoryPrefsSaved {
                    pool,
                    path: thread_path,
                    reset: false,
                    result,
                });
            });
    }

    /// 工具条「重置目录偏好」：写回空对象，然后重载当前窗格（恢复到全局默认）。
    pub(super) fn reset_directory_prefs(&mut self, pool: usize) {
        let path = self.window.panes[pool].path.clone();
        if !self.is_plain_dir(&path) {
            return;
        }
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let thread_path = path.clone();
        let _ = thread::Builder::new()
            .name("finder-dir-prefs-reset".into())
            .spawn(move || {
                let result =
                    services.save_directory_preferences(thread_path.clone(), "{}".to_owned());
                sink.send(AppEvent::DirectoryPrefsSaved {
                    pool,
                    path: thread_path,
                    reset: true,
                    result,
                });
            });
    }
}

impl FinderApp {
    // ---------- 工作区页面：投送与网络 ----------

    /// 把活动窗口的上下文存回窗口表；关闭过的窗口直接丢弃。
    pub(super) fn park_window_scratch(&mut self) {
        let Some(owner) = self.scratch_owner.take() else {
            return;
        };
        let ctx = WindowContext {
            state: std::mem::replace(&mut self.window, WindowState::new(&self.home_dir)),
            dialog: self.dialog.take(),
            dialog_open: self.dialog_open,
            dialog_op: self.dialog_op.take(),
            modal_open: self.modal_open,
            input_buffers: std::mem::take(&mut self.input_buffers),
            pending_select: self.pending_select.take(),
            side_panel: std::mem::take(&mut self.side_panel),
            preview: std::mem::take(&mut self.preview),
            info: std::mem::take(&mut self.info),
            search: std::mem::take(&mut self.search),
            fullscreen: self.fullscreen,
            search_dialog_open: self.search_dialog_open,
            search_debounce_deadline: self.search_debounce_deadline.take(),
            search_request_seq: self.search_request_seq,
            search_focus_pending: self.search_focus_pending,
            cancelled_search_ids: std::mem::take(&mut self.cancelled_search_ids),
        };
        if self.window_order.contains(&owner) {
            self.windows.insert(owner, ctx);
        }
    }

    /// 把窗口上下文装进同名字段，供绘制与动作处理直接使用。
    pub(super) fn load_window_scratch(&mut self, ctx: WindowContext) {
        self.window = ctx.state;
        self.dialog = ctx.dialog;
        self.dialog_open = ctx.dialog_open;
        self.dialog_op = ctx.dialog_op;
        self.modal_open = ctx.modal_open;
        self.input_buffers = ctx.input_buffers;
        self.pending_select = ctx.pending_select;
        self.side_panel = ctx.side_panel;
        self.preview = ctx.preview;
        self.info = ctx.info;
        self.search = ctx.search;
        self.fullscreen = ctx.fullscreen;
        self.search_dialog_open = ctx.search_dialog_open;
        self.search_debounce_deadline = ctx.search_debounce_deadline;
        self.search_request_seq = ctx.search_request_seq;
        self.search_focus_pending = ctx.search_focus_pending;
        self.cancelled_search_ids = ctx.cancelled_search_ids;
    }

    /// 绘制某个窗口前切到它的上下文；同一个窗口连续绘制时不搬动。
    pub(super) fn activate_window(&mut self, window: Window) {
        if self.scratch_owner == Some(window) {
            self.active_window = window;
            return;
        }
        self.park_window_scratch();
        if !self.window_order.contains(&window) {
            self.window_order.push(window);
        }
        let (ctx, fresh) = match self.windows.remove(&window) {
            Some(ctx) => (ctx, false),
            None => (self.fresh_window_context(), true),
        };
        self.load_window_scratch(ctx);
        self.scratch_owner = Some(window);
        self.active_window = window;
        // 新窗口的首帧还没发起过目录加载：按初始窗格补一次，避免停在空白列表。
        if fresh {
            let order = self.window.order.clone();
            for pool in order {
                let path = self.window.panes[pool].path.clone();
                self.start_load(pool, path, false);
            }
        }
    }

    /// 消费某窗口后台事件前切到它的上下文。与 `activate_window` 不同：不改写
    /// `active_window`，不为已关闭的窗口新建上下文，也不触发新窗口首帧加载。
    /// 返回 false 表示目标窗口已关闭，调用方应丢弃这个事件。
    pub(super) fn switch_scratch_for_event(&mut self, window: Window) -> bool {
        if self.scratch_owner == Some(window) {
            return true;
        }
        if !self.window_order.contains(&window) {
            return false;
        }
        // 还在打开列表里却没有保存的上下文：窗口尚未绘制过，不凭空新建也不触发首帧加载。
        let Some(ctx) = self.windows.remove(&window) else {
            return false;
        };
        self.park_window_scratch();
        self.load_window_scratch(ctx);
        self.scratch_owner = Some(window);
        true
    }

    /// 切到某个窗口后还原回进入前的窗口上下文（`pump` 处理事件、跨窗口广播收尾都用它）。
    pub(super) fn restore_scratch_owner(&mut self, prev: Option<Window>) {
        if self.scratch_owner == prev {
            return;
        }
        self.park_window_scratch();
        let restored = prev
            .filter(|owner| self.window_order.contains(owner))
            .and_then(|owner| self.windows.remove(&owner));
        match restored {
            Some(ctx) => {
                self.load_window_scratch(ctx);
                self.scratch_owner = prev;
            }
            None => {
                self.load_window_scratch(WindowContext::new(&self.home_dir));
                self.scratch_owner = None;
            }
        }
    }

    /// 依次在每个已打开（且已有上下文）的窗口里执行一段动作，结束后恢复到原窗口上下文。
    /// 用于 DirectoryChanged、文件操作完成等需要广播到所有窗口的刷新。
    pub(super) fn for_each_window_context(&mut self, mut action: impl FnMut(&mut Self)) {
        let prev = self.scratch_owner;
        let windows: Vec<Window> = self.window_order.clone();
        for window in windows {
            if !self.switch_scratch_for_event(window) {
                continue;
            }
            action(self);
        }
        self.restore_scratch_owner(prev);
    }

    /// 窗口标题：工作区或主页显示应用名，否则显示活动目录名。
    pub fn window_title(&self) -> String {
        if self.window.workspace.is_some() {
            return "Finder".to_owned();
        }
        let path = &self.window.active().path;
        if path == HOME_PATH || path == TRASH_PATH {
            "Finder".to_owned()
        } else if is_tag_path(path) {
            self.tag_name_for_path(path)
                .unwrap_or_else(|| "Finder".to_owned())
        } else {
            crate::logic::home::basename(path)
        }
    }

    /// 新建窗口：用 `Window::named(("main", n))` 与 `ui.open_window` 请求打开。
    /// 初始状态在窗口激活时按「设置-显示」默认值构造（见 `fresh_window_context`）。
    pub(super) fn open_new_window(&mut self, ui: &mut Ui<'_>) {
        let id = self.next_window_id;
        self.next_window_id += 1;
        let window = Window::named(("main", id));
        if !self.window_order.contains(&window) {
            self.window_order.push(window);
        }
        ui.open_window(window, Options::new("Finder").size(1200.0, 800.0));
    }

    /// 根据打开窗口列表与 Dock 重开标志决定隐藏、显示、聚焦与退出。
    pub(super) fn update_actions(
        &mut self,
        reopened: bool,
        open: &[Window],
    ) -> WindowUpdateActions {
        self.window_order.retain(|window| open.contains(window));
        self.windows.retain(|window, _| open.contains(window));
        if let Some(owner) = self.scratch_owner {
            if !open.contains(&owner) {
                self.scratch_owner = None;
                self.load_window_scratch(WindowContext::new(&self.home_dir));
            }
        }
        let hide = self
            .hide_on_close
            .iter()
            .copied()
            .find(|window| open.contains(window));
        if let Some(window) = hide {
            self.hide_on_close.remove(&window);
        }
        let reopen = reopened && open.contains(&Window::MAIN);
        WindowUpdateActions {
            hide,
            show: reopen.then_some(Window::MAIN),
            focus: reopen.then_some(Window::MAIN),
            quit: open.is_empty(),
        }
    }

    /// 测试访问器：模拟一次 `update` 的窗口操作决策。
    pub fn debug_update_actions(&mut self, reopened: bool, open: &[Window]) -> WindowUpdateActions {
        self.update_actions(reopened, open)
    }

    /// 测试访问器：当前活动窗口。
    pub fn active_window(&self) -> Window {
        self.active_window
    }

    /// 测试访问器：当前工作区页面。
    pub fn workspace_page(&self) -> Option<WorkspacePage> {
        self.window.workspace
    }
}

pub(super) fn child_request_id(pool: usize, seq: u64, tree: bool, path: &str) -> String {
    format!(
        "finder-child-{pool}-{seq}-{}-{path}",
        if tree { "tree" } else { "col" }
    )
}
