use super::*;

impl FinderApp {
    // ---------- 主页（工作台）与系统菜单入口 ----------

    /// 主页窗格：工具栏 + 主页内容（存储、常用目录、收件箱、收藏）。
    pub(super) fn render_home_pane(&mut self, ui: &mut Ui<'_>, pool: usize) {
        let active = self.window.active_pool == pool;
        let compact = self.window.order.len() > 1;
        let home_dir = self.home_dir.clone();
        let recent = self.window.recent.clone();
        let recent_files = self.window.recent_files.clone();
        let theme = ui.theme();
        let mut actions: Vec<PaneAction> = Vec::new();
        let mut home_actions: Vec<HomeAction> = Vec::new();
        let mut popup = false;
        let keymap = self.keymap_cache.clone();
        let (_, root) = {
            let pane = &mut self.window.panes[pool];
            // 与普通窗格一致：整体圆角，多窗格时每个窗格画轮廓、仅活动窗格高亮，单窗格不参与高亮。
            let multi = compact;
            let highlighted = active && multi;
            ui.column()
                .fill()
                .bg(theme.background)
                .rounded_lg()
                .overflow_hidden()
                .when(highlighted, |column| column.border(2, theme.accent))
                .when(!highlighted, |column| column.border(1, theme.border))
                .children_with_response(|ui| {
                    pane_toolbar(
                        ui,
                        pane,
                        &mut actions,
                        &mut popup,
                        super::pane::ToolbarPath {
                            home_dir: &home_dir,
                            tag_name: None,
                            keymap: &keymap,
                        },
                        active,
                        compact,
                    );
                    let view = HomeView {
                        home_dir: &home_dir,
                        recent: &recent,
                        recent_files: &recent_files,
                    };
                    home_ui::render(ui, &mut self.home, &view, &mut home_actions);
                })
        };
        if root.clicked() {
            self.window.active_pool = pool;
        }
        for action in actions {
            self.apply_pane_action(pool, action);
        }
        for action in home_actions {
            self.handle_home_action(pool, action);
        }
    }

    /// 主页数据首次进入时读一次（磁盘、收藏、标签、脚本命令、区块开关）。
    pub(super) fn maybe_load_home(&mut self) {
        if self.window.active().path == HOME_PATH && !self.home_loaded && !self.home.loading {
            self.spawn_home_load();
        }
    }

    pub(super) fn spawn_home_load(&mut self) {
        let op_id = self.next_op();
        self.latest_op.insert(OpSlot::Home, op_id);
        self.home.loading = true;
        self.home_prefs_local = false;
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-home".into())
            .spawn(move || {
                let result = load_home_data(&services);
                sink.send(AppEvent::HomeDataLoaded { op_id, result });
            });
    }

    /// 主页搜索框防抖：到期且非空时后台调用 `search_files`。
    pub(super) fn maybe_run_home_search(&mut self, ui: &mut Ui<'_>) {
        let Some(due) = self.next_home_search_at else {
            return;
        };
        if self.last_elapsed < due {
            ui.request_repaint_after(due - self.last_elapsed);
            return;
        }
        self.next_home_search_at = None;
        let query = self.home.query.trim().to_owned();
        if query.is_empty() {
            self.home.search_hits.clear();
            return;
        }
        let op_id = self.next_op();
        self.latest_op.insert(OpSlot::HomeSearch, op_id);
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let root = self.home_dir.clone();
        let request_query = query.clone();
        let _ = thread::Builder::new()
            .name("finder-home-search".into())
            .spawn(move || {
                let request = SearchRequest {
                    query: request_query.clone(),
                    root: Some(root),
                    limit: Some(8),
                    options: None,
                };
                // 首次搜索会触发后台建索引：结果为空时短暂重试，避免刚进主页总是空结果。
                let mut result = services.search_files(request.clone());
                for _ in 0..4 {
                    match &result {
                        Ok(hits) if hits.is_empty() => {
                            thread::sleep(Duration::from_millis(100));
                            result = services.search_files(request.clone());
                        }
                        _ => break,
                    }
                }
                sink.send(AppEvent::HomeSearchDone {
                    op_id,
                    query: request_query,
                    result,
                });
            });
    }

    pub(super) fn save_home_sections(&self) {
        let json = serialize_home_prefs(&self.home.prefs);
        if let Err(error) = self
            .shared
            .services
            .set_setting(HOME_SECTIONS_KEY.into(), json)
        {
            let _ = error;
        }
    }

    /// 处理主页交互请求：服务调用放后台线程，状态变化集中在这里。
    pub(super) fn handle_home_action(&mut self, pool: usize, action: HomeAction) {
        self.window.active_pool = pool;
        match action {
            HomeAction::Navigate(path) => self.navigate(pool, path),
            HomeAction::OpenFile(path) => self.open_entry(pool, path, false),
            HomeAction::ToggleModule(id) => {
                self.home.prefs = toggle_home_module(&self.home.prefs, id);
                self.home_prefs_local = true;
                self.save_home_sections();
            }
            HomeAction::SetCollectionView(mode) => {
                self.home.prefs = with_collection_view_mode(&self.home.prefs, mode);
                self.home_prefs_local = true;
                self.save_home_sections();
            }
            HomeAction::SetInboxFilter(filter) => self.home.inbox_filter = filter,
            HomeAction::SelectCollection(key) => self.home.collection_key = key,
            HomeAction::OpenNewTag => {
                self.home.new_tag_open = true;
                self.home.new_tag_name.clear();
            }
            HomeAction::CancelNewTag => {
                self.home.new_tag_open = false;
                self.home.new_tag_name.clear();
            }
            HomeAction::CreateTag(name) => {
                let name = name.trim().to_owned();
                if name.is_empty() {
                    return;
                }
                self.home.new_tag_open = false;
                self.home.new_tag_name.clear();
                let op_id = self.next_op();
                self.latest_op.insert(OpSlot::Home, op_id);
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-home-tag".into())
                    .spawn(move || {
                        let result = match services.create_tag(name, None) {
                            Ok(_) => load_home_data(&services),
                            Err(error) => Err(error),
                        };
                        sink.send(AppEvent::HomeDataLoaded { op_id, result });
                    });
            }
            HomeAction::SearchChanged => {
                if self.home.query.trim().is_empty() {
                    self.home.search_hits.clear();
                    self.next_home_search_at = None;
                } else {
                    self.next_home_search_at = Some(self.last_elapsed + HOME_SEARCH_DEBOUNCE);
                }
            }
            HomeAction::ClearSearch => {
                self.home.query.clear();
                self.home.search_hits.clear();
                self.next_home_search_at = None;
            }
            HomeAction::OpenSearchHit(hit) => {
                let parent = crate::logic::home::parent_directory(&hit.path).to_owned();
                if self.window.panes[pool].path == parent {
                    let pane = &mut self.window.panes[pool];
                    let flat = (0..pane.flat_indices.len())
                        .find(|&flat| pane.flat_path(flat) == Some(hit.path.as_str()));
                    if let Some(flat) = flat {
                        pane.apply_select(&hit.path, Some(flat), SelectMode::Replace);
                    }
                } else {
                    self.pending_select = Some(hit.path.clone());
                    self.navigate(pool, parent);
                }
            }
            HomeAction::EjectDisk(path) => {
                let op_id = self.next_op();
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let target = path.clone();
                let _ = thread::Builder::new()
                    .name("finder-disk-eject".into())
                    .spawn(move || {
                        let result = services.disk_eject(target.clone());
                        sink.send(AppEvent::DiskEjected {
                            op_id,
                            path: target,
                            result,
                        });
                    });
            }
            HomeAction::EditScriptCommands(path) => {
                self.home.script_error = None;
                let existing = commands_for_path(&self.home.script_map, &path);
                self.home.script_draft = if existing.is_empty() {
                    vec![new_script_command(&path)]
                } else {
                    existing
                };
                self.home.script_dialog_path = Some(path);
                self.script_dialog_open = false;
            }
            HomeAction::RunScript { path, command } => {
                let op_id = self.next_op();
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let name = command.name.clone();
                let _ = thread::Builder::new()
                    .name("finder-home-script".into())
                    .spawn(move || {
                        let result = services.run_home_script(
                            path,
                            command.name,
                            command.command,
                            command.shell,
                            command.working_directory,
                        );
                        sink.send(AppEvent::ScriptStarted {
                            op_id,
                            name,
                            result,
                        });
                    });
            }
            HomeAction::ScriptAdd => {
                if let Some(path) = self.home.script_dialog_path.clone() {
                    let count = self.home.script_draft.len() + 1;
                    let name = tr("home.script.default_name", &[count.to_string()]);
                    self.home
                        .script_draft
                        .push(new_script_command_with_name(&path, &name));
                }
            }
            HomeAction::ScriptRemove(index) => {
                if index < self.home.script_draft.len() {
                    self.home.script_draft.remove(index);
                }
            }
            HomeAction::ScriptSave => {
                let Some(path) = self.home.script_dialog_path.clone() else {
                    return;
                };
                let result =
                    save_script_commands(&self.home.script_map, &path, &self.home.script_draft);
                if let Some(error) = result.error {
                    let suffix = match error {
                        ScriptCommandError::InvalidName => "name",
                        ScriptCommandError::InvalidCommand => "command",
                        ScriptCommandError::InvalidShell => "shell",
                        ScriptCommandError::TooMany => "too_many",
                        ScriptCommandError::DuplicateName => "duplicate_name",
                        ScriptCommandError::DuplicateId => "duplicate_id",
                    };
                    self.home.script_error = Some(format!("home.script.error.{suffix}"));
                    return;
                }
                let json = serialize_script_commands(&result.map);
                match self
                    .shared
                    .services
                    .set_setting(HOME_SCRIPT_COMMANDS_KEY.into(), json)
                {
                    Ok(()) => {
                        self.home.script_map = result.map;
                        self.home.script_dialog_path = None;
                        self.home.script_error = None;
                        self.push_toast(
                            tr0("home.script.saved"),
                            format!("script-save-{}", self.last_elapsed.as_millis()),
                            false,
                            false,
                        );
                    }
                    Err(error) => {
                        self.push_toast(
                            error.message,
                            format!("script-save-{}", self.last_elapsed.as_millis()),
                            false,
                            true,
                        );
                    }
                }
            }
            HomeAction::ScriptCancel => {
                self.home.script_dialog_path = None;
                self.home.script_error = None;
            }
            HomeAction::Reveal(path) => {
                self.handle_system_action(SystemAction::Reveal(vec![path]));
            }
            HomeAction::QuickLook(path) => {
                self.handle_system_action(SystemAction::QuickLook(path));
            }
            HomeAction::Refresh => {
                self.home_loaded = false;
                self.spawn_home_load();
            }
        }
    }

    /// 系统菜单入口的统一后台入口：打开链接、访达显示、终端、快速查看。
    pub(super) fn handle_system_action(&mut self, action: SystemAction) {
        let op_id = self.next_op();
        self.latest_op.insert(OpSlot::SystemOpen, op_id);
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        type SystemOpenJob = Box<dyn FnOnce(&FinderServices) -> Result<(), AppError> + Send>;
        let (kind, job): (SystemOpenKind, SystemOpenJob) = match action {
            SystemAction::OpenUrl(url) => {
                if !is_allowed_url(&url) {
                    self.push_toast(
                        tr0("settings.review.open_failed"),
                        format!("system-open-{op_id}"),
                        false,
                        true,
                    );
                    return;
                }
                (
                    SystemOpenKind::OpenUrl,
                    Box::new(move |services: &FinderServices| services.open_url(url)),
                )
            }
            SystemAction::Reveal(paths) => (
                SystemOpenKind::Reveal,
                Box::new(move |services: &FinderServices| services.reveal_in_finder(paths)),
            ),
            SystemAction::Terminal(path) => (
                SystemOpenKind::Terminal,
                Box::new(move |services: &FinderServices| services.open_in_terminal(path)),
            ),
            SystemAction::QuickLook(path) => (
                SystemOpenKind::QuickLook,
                Box::new(move |services: &FinderServices| services.quicklook_open(path)),
            ),
        };
        let _ = thread::Builder::new()
            .name("finder-system-open".into())
            .spawn(move || {
                let result = job(&services);
                sink.send(AppEvent::SystemOpenDone {
                    op_id,
                    kind,
                    result,
                });
            });
    }

    /// 脚本命令编辑对话框：草稿在 `home.script_draft`，校验失败保持打开并显示错误。
    pub(super) fn render_script_dialog(&mut self, ui: &mut Ui<'_>) {
        self.modal_open = true;
        self.window.popup_open = true;
        if !self.script_dialog_open {
            ui.open_dialog(SCRIPT_DIALOG_KEY);
            self.script_dialog_open = true;
        }
        let path = self.home.script_dialog_path.clone().unwrap_or_default();
        let title = tr("home.script.title", &[crate::logic::home::basename(&path)]);
        let mut actions: Vec<HomeAction> = Vec::new();
        let home = &mut self.home;
        let actions_ref = &mut actions;
        ui.dialog(SCRIPT_DIALOG_KEY).title(title).children(|ui| {
            ui.text(tr0("home.script.hint")).text_sm().muted();
            let shell_options: Vec<(String, String)> = SCRIPT_SHELLS
                .iter()
                .map(|shell| ((*shell).to_owned(), (*shell).to_owned()))
                .collect();
            let icon_options = [
                (0usize, tr0("home.script.menu_icon.none")),
                (1usize, tr0("home.script.menu_icon.start")),
                (2usize, tr0("home.script.menu_icon.stop")),
            ];
            for index in 0..home.script_draft.len() {
                let draft = &mut home.script_draft[index];
                ui.row().w_fill().gap(4).items_center().children(|ui| {
                    let _ = ui
                        .text_input(&mut draft.name)
                        .placeholder(tr0("home.script.name"))
                        .response();
                    let _ = ui
                        .text_input(&mut draft.command)
                        .placeholder(tr0("home.script.command"))
                        .response();
                    if ui.select(&mut draft.shell, &shell_options).changed() {
                        // 选择即写回草稿。
                    }
                    let mut icon_index = draft.menu_icon.index();
                    if ui.select(&mut icon_index, &icon_options).changed() {
                        draft.menu_icon = match icon_index {
                            1 => HomeScriptMenuIcon::Start,
                            2 => HomeScriptMenuIcon::Stop,
                            _ => HomeScriptMenuIcon::None,
                        };
                    }
                    let _ = ui
                        .text_input(&mut draft.working_directory)
                        .placeholder(tr0("home.script.working_dir"))
                        .response();
                    if ui
                        .button(tr0("home.script.remove"))
                        .small()
                        .ghost()
                        .clicked()
                    {
                        actions_ref.push(HomeAction::ScriptRemove(index));
                    }
                });
            }
            if let Some(error) = &home.script_error {
                ui.alert(tr0(error));
            }
            ui.row().w_fill().gap(8).justify_end().children(|ui| {
                if ui.button(tr0("home.script.add")).small().ghost().clicked() {
                    actions_ref.push(HomeAction::ScriptAdd);
                }
                if ui.button(tr0("dialog.cancel")).small().ghost().clicked() {
                    actions_ref.push(HomeAction::ScriptCancel);
                }
                if ui
                    .button(tr0("home.script.save"))
                    .small()
                    .primary()
                    .clicked()
                {
                    actions_ref.push(HomeAction::ScriptSave);
                }
            });
        });
        if ui.dialog_dismissed(SCRIPT_DIALOG_KEY) {
            actions.push(HomeAction::ScriptCancel);
        }
        let pool = self.window.active_pool;
        let mut close = false;
        for action in actions {
            let cancel = matches!(action, HomeAction::ScriptCancel);
            let save = matches!(action, HomeAction::ScriptSave);
            self.handle_home_action(pool, action);
            if cancel || (save && self.home.script_dialog_path.is_none()) {
                close = true;
            }
        }
        if close || self.home.script_dialog_path.is_none() {
            ui.close_dialog(SCRIPT_DIALOG_KEY);
            self.script_dialog_open = false;
        }
    }

    /// 测试访问器：打开脚本命令编辑对话框（正常入口在脚本文件右键菜单）。
    pub fn debug_open_script_commands(&mut self, path: &str) {
        let pool = self.window.active_pool;
        self.handle_home_action(pool, HomeAction::EditScriptCommands(path.to_owned()));
    }

    /// 测试访问器：改脚本草稿第一项的字段。
    pub fn debug_set_script_draft(&mut self, name: &str, command: &str) {
        if let Some(draft) = self.home.script_draft.first_mut() {
            draft.name = name.to_owned();
            draft.command = command.to_owned();
        }
    }

    /// 测试访问器：当前脚本命令对话框是否打开。
    pub fn script_dialog_is_open(&self) -> bool {
        self.home.script_dialog_path.is_some()
    }

    /// 测试访问器：主页数据是否已加载完成。
    /// 网络挂载点的系统图标是否已进入缓存（读取一次后复用）。
    pub fn mount_icon_cached(&self, point: &str) -> bool {
        self.mount_icons.contains_key(point)
    }

    pub fn home_collection_key(&self) -> &str {
        &self.home.collection_key
    }

    pub fn home_is_loaded(&self) -> bool {
        self.home_loaded && !self.home.loading
    }

    /// 测试访问器：主页区块开关设置值。
    pub fn home_sections_raw(&self) -> Option<String> {
        self.shared
            .services
            .get_setting(HOME_SECTIONS_KEY.into())
            .ok()
            .flatten()
    }

    /// 测试访问器：设置主页搜索词并触发防抖。
    pub fn debug_set_home_query(&mut self, query: &str) {
        self.home.query = query.to_owned();
        let pool = self.window.active_pool;
        self.handle_home_action(pool, HomeAction::SearchChanged);
    }

    /// 测试访问器：主页搜索结果条数。
    pub fn home_search_hit_count(&self) -> usize {
        self.home.search_hits.len()
    }

    /// 测试访问器：直接走系统菜单入口动作层。
    pub fn debug_system_action(&mut self, action: SystemAction) {
        self.handle_system_action(action);
    }

    /// 测试访问器：改脚本草稿第 index 项的字段。
    pub fn debug_set_script_draft_at(&mut self, index: usize, name: &str, command: &str) {
        if let Some(draft) = self.home.script_draft.get_mut(index) {
            draft.name = name.to_owned();
            draft.command = command.to_owned();
        }
    }

    /// 测试访问器：脚本命令草稿条数。
    pub fn script_draft_len(&self) -> usize {
        self.home.script_draft.len()
    }

    /// 测试访问器：脚本对话框当前错误 key。
    pub fn script_dialog_error(&self) -> Option<String> {
        self.home.script_error.clone()
    }
}

/// 主页一次加载：区块开关、脚本命令、磁盘、收藏、标签与每个标签的路径。
/// 单类数据读取失败时退化为空列表，保证主页仍能渲染。
pub(super) fn load_home_data(services: &FinderServices) -> Result<HomeData, AppError> {
    let prefs_raw = services
        .get_setting(HOME_SECTIONS_KEY.into())
        .ok()
        .flatten();
    let script_raw = services
        .get_setting(HOME_SCRIPT_COMMANDS_KEY.into())
        .ok()
        .flatten();
    let prefs = parse_home_prefs(prefs_raw.as_deref());
    let script_map = parse_script_commands(script_raw.as_deref());
    let disks = services.disk_list().unwrap_or_default();
    let favorites = services.list_favorite_folders().unwrap_or_default();
    let tags = services.list_tags().unwrap_or_default();
    let mut tag_paths = HashMap::new();
    for tag in &tags {
        let paths = services.paths_for_tag(tag.id.clone()).unwrap_or_default();
        tag_paths.insert(tag.id.clone(), paths);
    }
    Ok(HomeData {
        prefs,
        disks,
        favorites,
        tags,
        tag_paths,
        script_map,
    })
}
