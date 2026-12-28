use super::*;

impl FinderApp {
    /// 普通设置写入失败：把当前页值恢复为写入前保存的旧值。
    pub(super) fn rollback_setting(&mut self, key: &str, _value: &str) {
        let Some(previous) = self.settings.pending_previous.remove(key) else {
            return;
        };
        self.settings.apply_setting(key, &previous);
        if let Some(SettingsPageData::Appearance(d)) = self.settings.data.as_mut() {
            let size = previous.trim().parse::<u32>().ok();
            match key {
                crate::logic::settings_model::FONT_UI_SIZE_KEY => {
                    if let Some(size) = size {
                        self.ui_font_size = crate::logic::settings_model::clamp_ui_font_size(size);
                        self.themes_dirty = true;
                    }
                }
                crate::logic::settings_model::FONT_ICON_LABEL_SIZE_KEY => {
                    if let Some(size) = size {
                        self.icon_label_size =
                            crate::logic::settings_model::clamp_icon_label_size(size);
                    }
                }
                crate::logic::settings_model::FONT_PANE_SIZE_KEY => {
                    if let Some(size) = size {
                        self.pane_font_size =
                            crate::logic::settings_model::clamp_ui_font_size(size);
                    }
                }
                _ => {}
            }
            if key == crate::logic::settings_model::FONT_FAMILY_KEY {
                d.restart_hint = false;
            }
        }
    }

    /// 主题保存成功：把外观字符串（`system`/`light`/`dark`）应用到窗口。
    pub(super) fn apply_appearance_setting(&mut self, appearance: &str) {
        let scheme = match appearance {
            "light" => ColorScheme::Light,
            "dark" => ColorScheme::Dark,
            _ => ColorScheme::System,
        };
        self.appearance = appearance_from(scheme);
        self.pending_appearance = Some(self.appearance);
    }

    /// 快捷键列表更新后重建 `Keymap`：覆盖值由绑定不同于默认值的条目组成。
    pub(super) fn apply_shortcut_list(&mut self, list: Vec<contracts::Shortcut>) {
        let mut overrides = BTreeMap::new();
        for item in &list {
            if item.binding != item.default_binding {
                overrides.insert(item.id.clone(), item.binding.clone());
            }
        }
        self.keymap_cache = build_keymap_with(&overrides);
        self.keymap_dirty = true;
        if let Some(SettingsPageData::Shortcuts(page)) = self.settings.data.as_mut() {
            page.shortcuts = list.clone();
        }
        self.settings.shortcuts = list;
    }
}

impl FinderApp {
    // ---------- 设置窗口测试访问器 ----------

    pub fn settings_is_open(&self) -> bool {
        self.settings.open
    }

    pub fn settings_page(&self) -> SettingsPage {
        self.settings.page
    }

    pub fn settings_is_recording(&self) -> bool {
        self.settings.recording.is_some()
    }

    pub fn settings_draft(&self) -> Option<&str> {
        self.settings.draft.as_deref()
    }

    pub fn settings_error(&self) -> Option<&str> {
        self.settings.error.as_deref()
    }

    pub fn settings_conflict_open(&self) -> bool {
        self.settings.conflict.is_some()
    }

    pub fn settings_last_default_app(&self) -> Option<(String, String)> {
        self.settings.last_default_app.clone()
    }

    /// 最近一次点权限开关请求打开的系统权限项。
    pub fn last_opened_permission(&self) -> Option<crate::permissions::PermissionKind> {
        self.settings.last_opened_permission
    }

    pub fn settings_last_shortcut_attempt(&self) -> Option<(String, String)> {
        self.settings.last_shortcut_attempt.clone()
    }

    pub fn settings_alert(&self) -> Option<SettingsAlert> {
        self.settings.alert
    }

    pub fn ui_font_size(&self) -> u32 {
        self.ui_font_size
    }

    pub fn pane_font_size(&self) -> u32 {
        self.pane_font_size
    }

    pub fn icon_label_size(&self) -> u32 {
        self.icon_label_size
    }

    /// 测试访问器：是否在图标下方展示文件大小。
    pub fn show_icon_file_size(&self) -> bool {
        self.show_icon_file_size
    }

    pub fn setting_value(&self, key: &str) -> Option<String> {
        self.shared
            .services
            .get_setting(key.to_owned())
            .ok()
            .flatten()
    }

    pub fn shortcut_binding(&self, id: &str) -> Option<String> {
        self.shared
            .services
            .list_shortcuts()
            .ok()?
            .into_iter()
            .find(|item| item.id == id)
            .map(|item| item.binding)
    }

    /// 测试用：直接塞一页已读数据，绕过后台服务（打开方式等依赖系统权限）。
    pub fn debug_inject_settings_data(&mut self, data: SettingsPageData) {
        self.settings.open = true;
        self.settings.loading = false;
        self.settings.page = data.page();
        self.settings.data = Some(data);
    }
}

impl FinderApp {
    // ---------- 设置窗口 ----------

    pub(super) fn settings_escape_guarded(&self) -> bool {
        self.settings.recording.is_some()
            || self.settings.conflict.is_some()
            || self.settings.alert.is_some()
    }

    /// 当前帧输入里是否按下了打开/关闭设置窗口的快捷键（默认 cmd-,）。
    pub(super) fn settings_shortcut_pressed(&self, ui: &Ui<'_>) -> bool {
        let wanted: Vec<cpui::Shortcut> = self.keymap_cache.keys(Command::Settings).collect();
        ui.input()
            .shortcuts
            .iter()
            .any(|pressed| wanted.iter().any(|want| want == pressed))
    }

    pub(super) fn open_settings(&mut self, ui: &mut Ui<'_>) {
        self.begin_open_settings();
        ui.open_dialog(crate::settings_ui::SETTINGS_DIALOG_KEY);
        self.settings_dialog_open = true;
    }

    /// 打开设置的数据准备；对话框本身由 `render_settings` 在下一帧补开，
    /// 因此地址栏命令也能直接调用。
    pub(super) fn begin_open_settings(&mut self) {
        self.settings.open = true;
        self.settings.loading = true;
        self.settings.data = None;
        self.settings.error = None;
        self.settings.reset_transient();
        self.window.popup_open = true;
        let page = self.settings.page;
        self.load_settings_page(page);
    }

    pub(super) fn close_settings(&mut self, ui: &mut Ui<'_>) {
        self.settings.open = false;
        self.settings.loading = false;
        self.settings.data = None;
        self.settings.reset_transient();
        ui.close_dialog(crate::settings_ui::SETTINGS_DIALOG_KEY);
        self.settings_dialog_open = false;
    }

    pub(super) fn load_settings_page(&mut self, page: SettingsPage) {
        let op_id = self.next_op();
        self.ui_latest_op.insert(UiSlot::Settings, op_id);
        self.settings.loading = true;
        self.settings.error = None;
        self.settings.data = None;
        if page == SettingsPage::About {
            crate::migration_ui::handle_migration_action(self, MigrationAction::Load);
            self.maybe_auto_check_update();
        }
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-settings".into())
            .spawn(move || {
                if page == SettingsPage::Shortcuts {
                    let data = build_page_data(&services, page);
                    let list = match &data {
                        SettingsPageData::Shortcuts(d) => d.shortcuts.clone(),
                        _ => Vec::new(),
                    };
                    sink.send(AppEvent::SettingsLoaded { op_id, page, data });
                    sink.send(AppEvent::ShortcutsLoaded {
                        op_id,
                        action: ShortcutOp::Load,
                        id: None,
                        result: Ok(list),
                    });
                    return;
                }
                let data = build_page_data(&services, page);
                sink.send(AppEvent::SettingsLoaded { op_id, page, data });
            });
    }

    /// 在后台执行一次服务调用，完成后重建指定页并推回界面。
    pub(super) fn reload_after<F>(&mut self, page: SettingsPage, task: F)
    where
        F: FnOnce(&FinderServices) -> Result<(), AppError> + Send + 'static,
    {
        let op_id = self.next_op();
        self.ui_latest_op.insert(UiSlot::Settings, op_id);
        self.settings.loading = true;
        self.settings.data = None;
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-settings".into())
            .spawn(move || {
                if let Err(error) = task(&services) {
                    sink.send(AppEvent::SettingSaved {
                        key: "__action__".into(),
                        value: String::new(),
                        result: Err(error),
                    });
                }
                let data = build_page_data(&services, page);
                sink.send(AppEvent::SettingsLoaded { op_id, page, data });
            });
    }

    /// 普通设置写入：记下旧值、乐观更新界面，再后台落库。
    pub(super) fn write_setting(&mut self, key: &str, value: &str) {
        if let Ok(Some(previous)) = self.shared.services.get_setting(key.to_owned()) {
            self.settings
                .pending_previous
                .insert(key.to_owned(), previous);
        }
        self.settings.apply_setting(key, value);
        self.settings.saving.insert(key.to_owned(), true);
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let key = key.to_owned();
        let value = value.to_owned();
        let _ = thread::Builder::new()
            .name("finder-settings".into())
            .spawn(move || {
                let result = services.set_setting(key.clone(), value.clone());
                sink.send(AppEvent::SettingSaved { key, value, result });
            });
    }

    pub(super) fn sync_search_option(&mut self, key: &str, value: bool) {
        match key {
            "SearchPinyinEnabled" => self.search.options.use_pinyin = value,
            "SearchIncludeContent" => self.search.options.search_content = value,
            "HideSystemFiles" => self.search.options.hide_system_files = value,
            "HideDotFiles" => self.search.options.hide_dot_files = value,
            "HideDotFolders" => self.search.options.hide_dot_folders = value,
            _ => {}
        }
    }

    /// 录制模式下捕获按键：Esc 取消，组合转绑定串，冲突时弹确认框。
    pub(super) fn handle_recording_input(&mut self, ui: &mut Ui<'_>) {
        let Some(id) = self.settings.recording.clone() else {
            return;
        };
        if self.settings.conflict.is_some() || self.settings.alert.is_some() {
            return;
        }
        if ui.take_key(Key::Escape) {
            self.settings.recording = None;
            self.settings.recording_error = None;
            self.settings.draft = None;
            self.settings.draft_id = None;
            return;
        }
        let event = {
            let input = ui.input();
            if let Some(shortcut) = input.shortcuts.last() {
                Some(crate::logic::shortcuts::ShortcutEvent {
                    meta_key: shortcut.mods.cmd || (input.command && !shortcut.mods.ctrl),
                    ctrl_key: shortcut.mods.ctrl,
                    alt_key: shortcut.mods.alt,
                    shift_key: shortcut.mods.shift,
                    key: key_code_text(shortcut.key),
                    code: None,
                })
            } else {
                input
                    .keys
                    .last()
                    .map(|key| crate::logic::shortcuts::ShortcutEvent {
                        meta_key: input.command,
                        ctrl_key: false,
                        alt_key: false,
                        shift_key: input.shift,
                        key: key_text(*key),
                        code: None,
                    })
            }
        };
        let Some(event) = event else {
            return;
        };
        let Some(raw) = crate::logic::shortcuts::binding_from_key_event(&event) else {
            return;
        };
        match crate::logic::shortcuts::normalize_binding(&raw) {
            Err(message) => {
                if raw != "escape" {
                    self.settings.recording_error = Some(message);
                }
            }
            Ok(normalized) => {
                if crate::logic::shortcuts::is_system_reserved(&normalized) {
                    self.settings.recording_error = Some(tr0("ui.runtime.288"));
                } else if let Some(other) = {
                    let local: Vec<crate::logic::shortcuts::Shortcut> = self
                        .settings
                        .shortcuts
                        .iter()
                        .map(|s| crate::logic::shortcuts::Shortcut {
                            id: s.id.clone(),
                            label: s.label.clone(),
                            group: s.group.clone(),
                            default_binding: s.default_binding.clone(),
                            binding: s.binding.clone(),
                            aliases: s.aliases.clone(),
                            editable: s.editable,
                        })
                        .collect();
                    crate::logic::shortcuts::find_conflict(&local, &id, &normalized)
                        .map(|s| (s.id.clone(), s.label.clone()))
                } {
                    self.settings.conflict = Some(ShortcutConflict {
                        id: id.clone(),
                        binding: normalized,
                        other_id: other.0,
                        other_label: other.1,
                    });
                    self.settings.recording = None;
                    self.settings.recording_error = None;
                    self.settings.draft = None;
                    self.settings.draft_id = Some(id);
                } else {
                    self.settings.draft = Some(normalized);
                    self.settings.draft_id = Some(id);
                    self.settings.recording = None;
                    self.settings.recording_error = None;
                }
            }
        }
    }

    pub(super) fn render_settings(&mut self, ui: &mut Ui<'_>) {
        if !self.settings.open {
            if self.settings_dialog_open {
                ui.close_dialog(crate::settings_ui::SETTINGS_DIALOG_KEY);
                self.settings_dialog_open = false;
            }
            return;
        }
        self.modal_open = true;
        self.window.popup_open = true;
        if !self.settings_dialog_open {
            ui.open_dialog(crate::settings_ui::SETTINGS_DIALOG_KEY);
            self.settings_dialog_open = true;
        }
        let mut settings = std::mem::take(&mut self.settings);
        let mut focus_pending = self.settings_focus_pending.take();
        let mut migration = std::mem::take(&mut self.migration);
        let actions = crate::settings_ui::render(
            ui,
            crate::settings_ui::SETTINGS_DIALOG_KEY,
            &mut settings,
            &mut focus_pending,
            &mut migration,
        );
        self.settings_focus_pending = focus_pending;
        self.settings = settings;
        self.migration = migration;
        for action in actions {
            self.handle_settings_action(ui, action);
        }
    }

    /// 重新探测系统权限，结果直接写回通用页数据（不重建整页，避免闪一下）。
    pub(super) fn refresh_permission_rows(&mut self) {
        let previous = std::mem::replace(&mut self.permissions, crate::permissions::probe_all());
        // 刚拿到新权限时重试一次默认管理器接管（之前可能因权限不足失败）。
        let newly_granted = self.permissions.iter().any(|state| {
            state.granted
                && !previous
                    .iter()
                    .any(|old| old.kind == state.kind && old.granted)
        });
        if let Some(SettingsPageData::General(d)) = self.settings.data.as_mut() {
            d.permissions = self.permissions.clone();
        }
        if newly_granted {
            self.ensure_default_manager();
        }
    }

    /// 首次启动时列出未授权项，用户可直接打开系统设置或稍后处理。
    pub(super) fn render_permission_prompt(&mut self, ui: &mut Ui<'_>) {
        if !self.permissions_prompt_open {
            return;
        }
        const KEY: &str = "finder-permissions-prompt";
        self.modal_open = true;
        self.window.popup_open = true;
        if !self.permissions_dialog_open {
            ui.open_dialog(KEY);
            self.permissions_dialog_open = true;
        }
        let missing: Vec<String> = self
            .permissions
            .iter()
            .filter(|state| !state.granted)
            .map(|state| tr0(state.kind.label_key()))
            .collect();
        let mut open_settings = false;
        let mut later = false;
        ui.dialog(KEY)
            .title(tr0("permissions.prompt_title"))
            .children(|ui| {
                ui.text(tr0("permissions.prompt_description"))
                    .text_sm()
                    .muted();
                for label in &missing {
                    ui.text(label);
                }
                ui.text(tr0("permissions.restart_hint")).text_sm().muted();
                ui.row().w_fill().gap(8).justify_end().children(|ui| {
                    if ui
                        .button(tr0("permissions.prompt_later"))
                        .small()
                        .ghost()
                        .clicked()
                    {
                        later = true;
                    }
                    if ui
                        .button(tr0("permissions.prompt_open"))
                        .small()
                        .primary()
                        .clicked()
                    {
                        open_settings = true;
                    }
                });
            });
        if ui.dialog_dismissed(KEY) {
            later = true;
        }
        if later || open_settings {
            ui.close_dialog(KEY);
            self.permissions_dialog_open = false;
            self.permissions_prompt_open = false;
            self.permissions_prompt_done = true;
        }
        if open_settings {
            self.settings.page = SettingsPage::General;
            self.open_settings(ui);
        }
    }

    /// 拉取最新版本信息；`settings.update.phase` 同步切到「检查中 / 已有新版本 / 已是最新 / 失败」。
    pub(super) fn spawn_update_check(&mut self, manual: bool) {
        if matches!(
            self.settings.update.phase,
            UpdatePhase::Checking | UpdatePhase::Downloading
        ) {
            return;
        }
        self.settings.update_check_manual = manual;
        self.settings.update = crate::state::UpdateView {
            phase: UpdatePhase::Checking,
            ..Default::default()
        };
        let op_id = self.next_op();
        self.latest_op.insert(OpSlot::Update, op_id);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-update-check".into())
            .spawn(move || {
                let result = crate::updater::fetch_latest();
                sink.send(AppEvent::UpdateChecked { op_id, result });
            });
    }

    /// 版本检查结果到达：比当前版本新才进入「可下载」，否则保持「已是最新」。
    pub(super) fn apply_update_checked(
        &mut self,
        result: Result<crate::logic::update::ReleaseInfo, AppError>,
    ) {
        match result {
            Ok(release) => {
                let current = env!("CARGO_PKG_VERSION");
                if crate::logic::update::is_newer(current, &release.version) {
                    self.settings.update = crate::state::UpdateView {
                        phase: UpdatePhase::Available,
                        version: release.version,
                        notes: release.notes,
                        release_url: release.url,
                        asset_url: release.asset_url,
                        download_path: None,
                        error: None,
                        progress: None,
                    };
                } else {
                    self.settings.update = crate::state::UpdateView {
                        phase: UpdatePhase::UpToDate,
                        ..Default::default()
                    };
                }
            }
            Err(error) => {
                // 失败静默回到「空闲」，错误只在关于页显示，不打断其他操作。
                self.settings.update = crate::state::UpdateView {
                    phase: UpdatePhase::Failed,
                    error: Some(error.message),
                    ..Default::default()
                };
            }
        }
        // 无论成功还是失败都记下检查时间，离线时不会每次启动都重试。
        let now = unix_now();
        let _ = self
            .shared
            .services
            .set_setting("update_last_checked_at".into(), now.to_string());
        // 手动检查发现新版本时直接下载；自动检查则按「更新时自动下载」开关决定。
        if self.settings.update.phase == UpdatePhase::Available
            && self.settings.update.asset_url.is_some()
            && (self.settings.update_check_manual || self.update_auto_download_enabled())
        {
            self.spawn_update_download();
        }
    }

    /// 读取「更新时自动下载」开关（缺省关闭）。
    fn update_auto_download_enabled(&self) -> bool {
        if let Some(SettingsPageData::About(d)) = self.settings.data.as_ref() {
            return d.auto_download;
        }
        let value = self
            .shared
            .services
            .get_setting("update_auto_download".into())
            .ok()
            .flatten();
        crate::logic::thumbnail::parse_bool_setting(value.as_deref(), false)
    }

    /// 下载发现的新版本安装包；没有可用下载地址时直接标记失败。
    pub(super) fn spawn_update_download(&mut self) {
        if self.settings.update.phase == UpdatePhase::Downloading {
            return;
        }
        let Some(url) = self.settings.update.asset_url.clone() else {
            self.settings.update.phase = UpdatePhase::Failed;
            self.settings.update.error = Some(tr0("settings.update.no_asset"));
            return;
        };
        let version = self.settings.update.version.clone();
        self.settings.update.phase = UpdatePhase::Downloading;
        self.settings.update.error = None;
        self.settings.update.progress = None;
        let op_id = self.next_op();
        self.latest_op.insert(OpSlot::Update, op_id);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-update-download".into())
            .spawn(move || {
                let progress_sink = Arc::clone(&sink);
                let result = crate::updater::download(&url, &version, &move |progress| {
                    progress_sink.send(AppEvent::UpdateProgress { op_id, progress });
                });
                sink.send(AppEvent::UpdateDownloaded { op_id, result });
            });
    }

    /// 关于页打开或启动时触发一次自动检查；已有结果或正在下载时不重复发起。
    ///
    /// 只在打包后的 `.app` 里自动检查：开发环境运行的裸二进制没有可替换的 bundle，
    /// 也没必要走网络。是否开启由设置项 `update_auto_check` 控制（缺省开启），
    /// 距上次检查（`update_last_checked_at`）不足 24 小时时跳过。
    pub(super) fn maybe_auto_check_update(&mut self) {
        if self.settings.update_checked_once || !crate::updater::running_in_bundle() {
            return;
        }
        let read = |key: &str| {
            self.shared
                .services
                .get_setting(key.to_owned())
                .ok()
                .flatten()
        };
        let enabled =
            crate::logic::thumbnail::parse_bool_setting(read("update_auto_check").as_deref(), true);
        if !enabled {
            return;
        }
        let last_checked =
            read("update_last_checked_at").and_then(|raw| raw.trim().parse::<i64>().ok());
        if !crate::logic::update::auto_check_due(last_checked, unix_now()) {
            return;
        }
        if matches!(
            self.settings.update.phase,
            UpdatePhase::Idle | UpdatePhase::Failed
        ) {
            self.settings.update_checked_once = true;
            self.spawn_update_check(false);
        }
    }

    /// 测试访问器：关于页当前更新阶段。
    pub fn update_phase(&self) -> UpdatePhase {
        self.settings.update.phase
    }

    /// 测试访问器：关于页当前发现的版本号。
    pub fn update_version(&self) -> Option<&str> {
        (!self.settings.update.version.is_empty()).then_some(self.settings.update.version.as_str())
    }

    /// 测试访问器：把更新检查当作正在等待这个 op_id 的结果。
    pub fn debug_set_update_op_id(&mut self, op_id: u64) {
        self.latest_op.insert(OpSlot::Update, op_id);
    }

    pub(super) fn spawn_set_shortcut(&mut self, id: String, binding: String) {
        self.settings.last_shortcut_attempt = Some((id.clone(), binding.clone()));
        self.settings.saving.insert("__shortcuts__".into(), true);
        let op_id = self.next_op();
        self.ui_latest_op.insert(UiSlot::Settings, op_id);
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-settings".into())
            .spawn(move || {
                let result = services.set_shortcut(id.clone(), binding);
                sink.send(AppEvent::ShortcutsLoaded {
                    op_id,
                    action: ShortcutOp::Set,
                    id: Some(id),
                    result,
                });
            });
    }

    /// 冲突确认后的替换：先恢复对方命令的默认绑定，再写入本方绑定。
    /// 对方是默认绑定时 reset 不会解除它，set 仍会失败并把错误显示在设置页。
    pub(super) fn spawn_replace_shortcut(&mut self, conflict: ShortcutConflict) {
        self.settings.last_shortcut_attempt = Some((conflict.id.clone(), conflict.binding.clone()));
        self.settings.saving.insert("__shortcuts__".into(), true);
        let op_id = self.next_op();
        self.ui_latest_op.insert(UiSlot::Settings, op_id);
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let ShortcutConflict {
            id,
            binding,
            other_id,
            ..
        } = conflict;
        let _ = thread::Builder::new()
            .name("finder-settings".into())
            .spawn(move || {
                let result = services
                    .reset_shortcut(other_id)
                    .and_then(|_| services.set_shortcut(id.clone(), binding));
                sink.send(AppEvent::ShortcutsLoaded {
                    op_id,
                    action: ShortcutOp::Set,
                    id: Some(id),
                    result,
                });
            });
    }

    pub(super) fn spawn_shortcut_op(&mut self, action: ShortcutOp, id: Option<String>) {
        self.settings.saving.insert("__shortcuts__".into(), true);
        let op_id = self.next_op();
        self.ui_latest_op.insert(UiSlot::Settings, op_id);
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-settings".into())
            .spawn(move || {
                let result = match action {
                    ShortcutOp::Reset => services.reset_shortcut(id.clone().unwrap_or_default()),
                    ShortcutOp::ResetAll => services.reset_all_shortcuts(),
                    _ => services.list_shortcuts(),
                };
                sink.send(AppEvent::ShortcutsLoaded {
                    op_id,
                    action,
                    id,
                    result,
                });
            });
    }

    pub(super) fn handle_settings_action(&mut self, ui: &mut Ui<'_>, action: SettingsAction) {
        use SettingsAction as A;
        match action {
            A::Close => self.close_settings(ui),
            A::SelectPage(page) => {
                if page == SettingsPage::About && self.settings.page != SettingsPage::About {
                    self.settings.previous_page = self.settings.page;
                }
                self.settings.page = page;
                self.load_settings_page(page);
            }
            A::AboutBack => {
                let previous = match self.settings.previous_page {
                    SettingsPage::About => SettingsPage::General,
                    page => page,
                };
                self.settings.page = previous;
                self.load_settings_page(previous);
            }
            A::Reload => self.load_settings_page(self.settings.page),
            A::BoolChanged { key, value } => {
                self.sync_search_option(&key, value);
                self.write_setting(&key, if value { "true" } else { "false" });
                match (key.as_str(), value) {
                    ("update_auto_check", true) => self.maybe_auto_check_update(),
                    ("update_auto_download", true)
                        if self.settings.update.phase == UpdatePhase::Available
                            && self.settings.update.asset_url.is_some() =>
                    {
                        self.spawn_update_download();
                    }
                    _ => {}
                }
            }
            A::StringChanged { key, value } => self.write_setting(&key, &value),
            A::OpenPermission(kind) => {
                self.settings.last_opened_permission = Some(kind);
                let _ = crate::permissions::open_settings(kind);
            }
            A::LanguageChanged(value) => {
                let previous = self
                    .shared
                    .services
                    .get_setting("app_language".to_owned())
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| "system".into());
                self.settings
                    .pending_previous
                    .insert("app_language".into(), previous.clone());
                self.settings.apply_setting("app_language", &value);
                self.settings.saving.insert("app_language".into(), true);
                let resolved = i18n::install_for(&value);
                ui.set_language(&resolved);
                self.language = resolved.clone();
                self.mark_all_panes_dirty();
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-settings".into())
                    .spawn(move || {
                        let result = services.set_setting("app_language".into(), value);
                        sink.send(AppEvent::AppSettingsSaveDone {
                            key: "app_language".into(),
                            previous: Some(previous),
                            result,
                            language: Some(resolved),
                            manager: None,
                            appearance: None,
                        });
                    });
            }
            A::PhotoLocationToggle(on) => {
                if on {
                    self.settings.alert = Some(SettingsAlert::PhotoLocationConfirm);
                } else {
                    self.write_setting("privacy.photo-location-network", "false");
                }
            }
            A::PhotoLocationConfirmed => {
                self.settings.alert = None;
                self.write_setting("privacy.photo-location-network", "true");
            }
            A::PhotoLocationCancelled => {
                self.settings.alert = None;
                self.settings
                    .apply_setting("privacy.photo-location-network", "false");
            }
            A::DefaultManagerToggle(on) => {
                if let Some(SettingsPageData::General(d)) = self.settings.data.as_mut() {
                    d.busy = true;
                }
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-settings".into())
                    .spawn(move || {
                        let outcome = services.set_default_folder_handler(!on);
                        // 用户手动改过开关后就不再自动接管（即使手动关掉）。
                        let _ = services.set_setting(
                            DEFAULT_MANAGER_INITIALIZED_KEY.to_owned(),
                            "true".to_owned(),
                        );
                        let message = outcome
                            .as_ref()
                            .err()
                            .map(|e| e.message.clone())
                            .unwrap_or_default();
                        let status = services.default_folder_handler_status();
                        sink.send(AppEvent::AppSettingsSaveDone {
                            key: "default_manager".into(),
                            previous: None,
                            result: outcome.map(|_| ()),
                            language: None,
                            manager: Some(ManagerOutcome { status, message }),
                            appearance: None,
                        });
                    });
            }
            A::OptimizeDatabase => {
                if let Some(SettingsPageData::General(d)) = self.settings.data.as_mut() {
                    d.busy = true;
                }
                let op_id = self.next_op();
                self.ui_latest_op.insert(UiSlot::Settings, op_id);
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-settings".into())
                    .spawn(move || {
                        if let Err(error) = services.optimize_database() {
                            sink.send(AppEvent::SettingSaved {
                                key: "__optimize__".into(),
                                value: String::new(),
                                result: Err(error),
                            });
                        }
                        let data = build_page_data(&services, SettingsPage::General);
                        sink.send(AppEvent::SettingsLoaded {
                            op_id,
                            page: SettingsPage::General,
                            data,
                        });
                    });
            }
            A::ColorSchemeChanged(value) => {
                if let Some(SettingsPageData::Appearance(d)) = self.settings.data.as_mut() {
                    d.color_scheme = value;
                }
            }
            A::SaveTheme => {
                let scheme = match self.settings.data.as_ref() {
                    Some(SettingsPageData::Appearance(d)) => d.color_scheme.clone(),
                    _ => "system".into(),
                };
                let color_scheme = match scheme.as_str() {
                    "light" => ColorScheme::Light,
                    "dark" => ColorScheme::Dark,
                    _ => ColorScheme::System,
                };
                self.settings.saving.insert("theme".into(), true);
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-settings".into())
                    .spawn(move || {
                        let result = services.save_theme(ThemeSettings { color_scheme });
                        let event = match result {
                            Ok(saved) => AppEvent::AppSettingsSaveDone {
                                key: "theme".into(),
                                previous: None,
                                result: Ok(()),
                                language: None,
                                manager: None,
                                appearance: Some(color_scheme_str(saved.color_scheme).into()),
                            },
                            Err(error) => AppEvent::SettingSaved {
                                key: "theme".into(),
                                value: String::new(),
                                result: Err(error),
                            },
                        };
                        sink.send(event);
                    });
            }
            A::FontFamilyChanged(value) => {
                self.font_family = value.clone();
                if let Some(SettingsPageData::Appearance(d)) = self.settings.data.as_mut() {
                    d.restart_hint = true;
                }
                self.write_setting("font_family", &value);
            }
            A::UiFontSizeChanged(value) => {
                self.ui_font_size = crate::logic::settings_model::clamp_ui_font_size(value);
                let (light, dark) = theme::themes(self.ui_font_size);
                ui.set_themes(light, dark);
                self.write_setting(
                    crate::logic::settings_model::FONT_UI_SIZE_KEY,
                    &self.ui_font_size.to_string(),
                );
            }
            A::PaneFontSizeChanged(value) => {
                self.pane_font_size = crate::logic::settings_model::clamp_ui_font_size(value);
                self.write_setting(
                    crate::logic::settings_model::FONT_PANE_SIZE_KEY,
                    &self.pane_font_size.to_string(),
                );
            }
            A::IconLabelSizeChanged(value) => {
                self.icon_label_size = crate::logic::settings_model::clamp_icon_label_size(value);
                self.write_setting(
                    crate::logic::settings_model::FONT_ICON_LABEL_SIZE_KEY,
                    &self.icon_label_size.to_string(),
                );
            }
            A::ChooseStartPath => {
                self.reload_after(SettingsPage::Display, |services| {
                    if let Some(path) = services.choose_folder()? {
                        services.set_setting("DefaultStartPath".into(), path)?;
                    }
                    Ok(())
                });
            }
            A::GroupDraftChanged(value) => self.settings.group_draft = value,
            A::AddGroup => {
                let draft = self.settings.group_draft.clone();
                let groups = match self.settings.data.as_ref() {
                    Some(SettingsPageData::Sidebar(d)) => d.groups.clone(),
                    _ => return,
                };
                let mutation = crate::logic::sidebar::add_sidebar_group(&groups, &draft, None);
                match mutation.error {
                    Some(error) => {
                        let message = sidebar_group_error_text(error);
                        if let Some(SettingsPageData::Sidebar(d)) = self.settings.data.as_mut() {
                            d.group_error = Some(message);
                        }
                    }
                    None => {
                        if let Some(SettingsPageData::Sidebar(d)) = self.settings.data.as_mut() {
                            d.groups = mutation.groups.clone();
                            d.group_error = None;
                        }
                        self.settings.group_draft.clear();
                        let serialized =
                            crate::logic::sidebar::serialize_sidebar_groups(&mutation.groups);
                        self.write_setting(crate::logic::sidebar::SIDEBAR_GROUPS_KEY, &serialized);
                    }
                }
            }
            A::DeleteGroup(id) => {
                let groups = match self.settings.data.as_ref() {
                    Some(SettingsPageData::Sidebar(d)) => d.groups.clone(),
                    _ => return,
                };
                let mutation = crate::logic::sidebar::delete_sidebar_group(&groups, &id);
                if let Some(SettingsPageData::Sidebar(d)) = self.settings.data.as_mut() {
                    d.groups = mutation.groups.clone();
                    d.group_error = None;
                }
                let serialized = crate::logic::sidebar::serialize_sidebar_groups(&mutation.groups);
                self.write_setting(crate::logic::sidebar::SIDEBAR_GROUPS_KEY, &serialized);
            }
            A::AddGroupPath(id) => {
                let groups = match self.settings.data.as_ref() {
                    Some(SettingsPageData::Sidebar(d)) => d.groups.clone(),
                    _ => return,
                };
                self.reload_after(SettingsPage::Sidebar, move |services| {
                    if let Some(path) = services.choose_folder()? {
                        let mutation =
                            crate::logic::sidebar::add_group_paths(&groups, &id, &[path]);
                        let serialized =
                            crate::logic::sidebar::serialize_sidebar_groups(&mutation.groups);
                        services.set_setting(
                            crate::logic::sidebar::SIDEBAR_GROUPS_KEY.into(),
                            serialized,
                        )?;
                    }
                    Ok(())
                });
            }
            A::RemoveGroupPath { id, path } => {
                let groups = match self.settings.data.as_ref() {
                    Some(SettingsPageData::Sidebar(d)) => d.groups.clone(),
                    _ => return,
                };
                let mutation = crate::logic::sidebar::remove_group_path(&groups, &id, &path);
                if let Some(SettingsPageData::Sidebar(d)) = self.settings.data.as_mut() {
                    d.groups = mutation.groups.clone();
                    d.group_error = None;
                }
                let serialized = crate::logic::sidebar::serialize_sidebar_groups(&mutation.groups);
                self.write_setting(crate::logic::sidebar::SIDEBAR_GROUPS_KEY, &serialized);
            }
            A::ConcurrencyChanged(value) => {
                let workers = value.clamp(1, 8);
                self.shared.services.set_ops_concurrency(workers as usize);
                self.write_setting("FileTaskConcurrency", &workers.to_string());
            }
            A::OpenWithAppTopLevel { id, on } => {
                self.reload_after(SettingsPage::Files, move |services| {
                    services.update_open_with_app(id, None, Some(on))?;
                    Ok(())
                });
            }
            A::OpenWithAppRemove(id) => {
                self.reload_after(SettingsPage::Files, move |services| {
                    services.remove_open_with_app(id)?;
                    Ok(())
                });
            }
            A::OpenWithLabelChanged { id, label } => {
                if let Some(SettingsPageData::Files(d)) = self.settings.data.as_mut() {
                    if let Some(app) = d.open_with_apps.iter_mut().find(|app| app.id == id) {
                        app.label = label;
                    }
                }
            }
            A::OpenWithLabelCommit(id) => {
                let label = self.settings.data.as_ref().and_then(|data| match data {
                    SettingsPageData::Files(d) => d
                        .open_with_apps
                        .iter()
                        .find(|app| app.id == id)
                        .map(|a| a.label.clone()),
                    _ => None,
                });
                if let Some(label) = label {
                    self.reload_after(SettingsPage::Files, move |services| {
                        services.update_open_with_app(id, Some(label), None)?;
                        Ok(())
                    });
                }
            }
            A::NewAppLabelChanged(value) => {
                if let Some(SettingsPageData::Files(d)) = self.settings.data.as_mut() {
                    d.new_app_label = value;
                }
            }
            A::AddOpenWithApp => {
                let label = match self.settings.data.as_ref() {
                    Some(SettingsPageData::Files(d)) => d.new_app_label.trim().to_owned(),
                    _ => String::new(),
                };
                self.reload_after(SettingsPage::Files, move |services| {
                    if let Some(raw) = services.choose_application()? {
                        if let Some(choice) = crate::info::parse_app_choice(&raw) {
                            let text = if label.is_empty() { choice.name } else { label };
                            services.add_open_with_app(choice.bundle_id, text, false)?;
                        }
                    }
                    Ok(())
                });
            }
            A::SetDefaultApp {
                extension,
                bundle_id,
            } => {
                self.settings.last_default_app = Some((extension.clone(), bundle_id.clone()));
                if let Some(SettingsPageData::OpenWith(d)) = self.settings.data.as_mut() {
                    d.default_apps.insert(extension.clone(), bundle_id.clone());
                }
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let key = format!("default_app:{extension}");
                let _ = thread::Builder::new()
                    .name("finder-settings".into())
                    .spawn(move || {
                        let result = services
                            .set_default_application_for_extension(extension, bundle_id)
                            .map(|_| ());
                        sink.send(AppEvent::SettingSaved {
                            key,
                            value: String::new(),
                            result,
                        });
                    });
            }
            A::CustomExtensionChanged(value) => {
                if let Some(SettingsPageData::OpenWith(d)) = self.settings.data.as_mut() {
                    d.custom_extension = value;
                }
            }
            A::ShowOtherApps(ext) => {
                if let Some(SettingsPageData::OpenWith(d)) = self.settings.data.as_mut() {
                    d.other_extension = Some(ext);
                    d.other_query.clear();
                }
            }
            A::OtherQueryChanged(value) => {
                if let Some(SettingsPageData::OpenWith(d)) = self.settings.data.as_mut() {
                    d.other_query = value;
                }
            }
            A::ChooseOtherApp(bundle_id) => {
                let ext = match self.settings.data.as_ref() {
                    Some(SettingsPageData::OpenWith(d)) => d.other_extension.clone(),
                    _ => None,
                };
                if let Some(ext) = ext {
                    self.settings.last_default_app = Some((ext.clone(), bundle_id.clone()));
                    if let Some(SettingsPageData::OpenWith(d)) = self.settings.data.as_mut() {
                        d.other_extension = None;
                        d.other_query.clear();
                    }
                    let services = Arc::clone(&self.shared.services);
                    let sink = Arc::clone(&self.shared.sink);
                    let key = format!("default_app:{ext}");
                    let _ =
                        thread::Builder::new()
                            .name("finder-settings".into())
                            .spawn(move || {
                                let result = services
                                    .set_default_application_for_extension(ext, bundle_id)
                                    .map(|_| ());
                                sink.send(AppEvent::SettingSaved {
                                    key,
                                    value: String::new(),
                                    result,
                                });
                            });
                }
            }
            A::CloseOtherApps => {
                if let Some(SettingsPageData::OpenWith(d)) = self.settings.data.as_mut() {
                    d.other_extension = None;
                    d.other_query.clear();
                }
            }
            A::LocalSendToggle(on) => {
                if let Some(SettingsPageData::Integrations(d)) = self.settings.data.as_mut() {
                    d.localsend.enabled = on;
                    d.busy = true;
                }
                self.reload_after(SettingsPage::Integrations, move |services| {
                    services.localsend_set_enabled(on)?;
                    Ok(())
                });
            }
            A::LocalSendAliasChanged(value) => {
                if let Some(SettingsPageData::Integrations(d)) = self.settings.data.as_mut() {
                    d.alias = value;
                }
            }
            A::LocalSendAliasCommit => {
                let alias = match self.settings.data.as_ref() {
                    Some(SettingsPageData::Integrations(d)) => d.alias.clone(),
                    _ => return,
                };
                self.reload_after(SettingsPage::Integrations, move |services| {
                    services.localsend_set_alias(alias)?;
                    Ok(())
                });
            }
            A::ChooseReceiveDir => {
                self.reload_after(SettingsPage::Integrations, |services| {
                    if let Some(path) = services.choose_folder()? {
                        services.localsend_set_receive_directory(path)?;
                    }
                    Ok(())
                });
            }
            A::LocalSendStart => {
                self.reload_after(SettingsPage::Integrations, |services| {
                    services.localsend_start()?;
                    Ok(())
                });
            }
            A::LocalSendStop => {
                self.reload_after(SettingsPage::Integrations, |services| {
                    services.localsend_stop()?;
                    Ok(())
                });
            }
            A::OpenGithub => {
                self.handle_system_action(SystemAction::OpenUrl(
                    "https://github.com/LevantLaw/Finder-Rust".to_owned(),
                ));
            }
            A::OpenDataDir => {
                if let Some(SettingsPageData::About(d)) = self.settings.data.as_ref() {
                    if let Some(dir) = std::path::Path::new(&d.info.db_path)
                        .parent()
                        .map(|path| path.to_string_lossy().into_owned())
                    {
                        self.handle_system_action(SystemAction::Reveal(vec![dir]));
                    }
                }
            }
            A::ToggleAboutNotes => {
                self.settings.about_notes_open = !self.settings.about_notes_open;
            }
            A::OpenWorkspace(page) => {
                self.close_settings(ui);
                self.open_workspace(page);
            }
            A::OpenToolsTab(tab) => {
                self.close_settings(ui);
                self.tools.tab = tab;
                self.tools.selected_disk = None;
                self.open_workspace(WorkspacePage::Tools);
            }
            A::CheckUpdate | A::RetryUpdate => self.spawn_update_check(true),
            A::StartUpdateDownload => self.spawn_update_download(),
            A::RestartToUpdateRequested => {
                self.settings.alert = Some(SettingsAlert::RestartToUpdate);
            }
            A::RestartToUpdateConfirmed => {
                self.settings.alert = None;
                let path = self.settings.update.download_path.clone();
                if let Some(path) = path {
                    if let Err(error) = crate::updater::install_and_relaunch(&path) {
                        self.settings.update.phase = UpdatePhase::Failed;
                        self.settings.update.error = Some(error.message);
                    } else {
                        ui.quit();
                    }
                }
            }
            A::RestartToUpdateCancelled => {
                self.settings.alert = None;
            }
            A::Migration(action) => crate::migration_ui::handle_migration_action(self, action),
            A::HintsToggle(on) => self.write_setting("shortcut_hints_enabled", &on.to_string()),
            A::StartRecording(id) => {
                self.settings.recording = Some(id.clone());
                self.settings.draft = None;
                self.settings.conflict = None;
                self.settings.recording_error = None;
                self.settings.draft_id = Some(id.clone());
                self.settings_focus_pending = Some(id);
            }
            A::CancelRecording => {
                self.settings.recording = None;
                self.settings.recording_error = None;
                self.settings.draft = None;
                self.settings.draft_id = None;
                self.settings.conflict = None;
            }
            A::SaveShortcut(id) => {
                let binding = self.settings.draft.clone().or_else(|| {
                    self.settings
                        .shortcuts
                        .iter()
                        .find(|item| item.id == id)
                        .map(|item| item.binding.clone())
                });
                if let Some(binding) = binding {
                    self.spawn_set_shortcut(id, binding);
                }
            }
            A::ResetShortcut(id) => {
                self.spawn_shortcut_op(ShortcutOp::Reset, Some(id));
            }
            A::ResetAllShortcuts => {
                self.settings.alert = Some(SettingsAlert::ResetAllShortcuts);
            }
            A::ResetAllConfirmed => {
                self.settings.alert = None;
                self.spawn_shortcut_op(ShortcutOp::ResetAll, None);
            }
            A::ResetAllCancelled => self.settings.alert = None,
            A::ConflictReplace => {
                if let Some(conflict) = self.settings.conflict.take() {
                    self.spawn_replace_shortcut(conflict);
                }
            }
            A::ConflictCancel => {
                self.settings.conflict = None;
                self.settings.draft = None;
                self.settings.draft_id = None;
                self.settings.recording = None;
                self.settings.recording_error = None;
            }
        }
    }
}

impl FinderApp {
    // ---------- 主题与语言 ----------

    pub(super) fn toggle_theme(&mut self, ui: &mut Ui<'_>) {
        let next = match self.appearance {
            Appearance::Dark => Appearance::Light,
            _ => Appearance::Dark,
        };
        self.appearance = next;
        ui.set_appearance(next);
        let _ = self.shared.services.save_theme(ThemeSettings {
            color_scheme: scheme_from(next),
        });
    }

    pub(super) fn cycle_language(&mut self, ui: &mut Ui<'_>) {
        let next = next_language(&self.language);
        self.language = next.to_owned();
        ui.set_language(next);
        self.mark_all_panes_dirty();
        let _ = self
            .shared
            .services
            .set_setting("app_language".into(), next.to_owned());
    }
}

/// 当前 Unix 时间戳（秒）；用于记录上次自动检查更新的时间。
fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

pub(super) fn color_scheme_str(scheme: ColorScheme) -> &'static str {
    match scheme {
        ColorScheme::Light => "light",
        ColorScheme::Dark => "dark",
        ColorScheme::System => "system",
    }
}

pub(super) fn sidebar_group_error_text(error: crate::logic::sidebar::GroupError) -> String {
    tr0(&format!("sidebar.groups.{}", error.as_str()))
}

/// 挂载失败时按错误内容映射到对应文案 key。
pub(super) fn mount_error_text(error: &AppError) -> String {
    let message = error.message.to_lowercase();
    if message.contains("tls") || message.contains("certificate") || message.contains("证书") {
        tr0("network.webdav-tls-error")
    } else if message.contains("redirect") || message.contains("重定向") {
        tr0("network.webdav-redirect")
    } else if message.contains("timeout")
        || message.contains("timed out")
        || message.contains("超时")
    {
        tr0("network.mount-timeout")
    } else if message.contains("macos") || message.contains("unsupported") {
        tr0("network.macos-only")
    } else {
        tr("network.mount-error", std::slice::from_ref(&error.message))
    }
}

pub(super) fn build_report(
    info: &contracts::DiagnosticsInfo,
    redact: bool,
    include_logs: bool,
) -> String {
    let mut out = format!(
        "Finder-Rust {}\nOS: {} ({})\nSettings DB: {}\nSearch DB: {}\nTags DB: {}",
        info.app_version,
        info.os,
        info.arch,
        if redact {
            "<redacted>"
        } else {
            info.db_path.as_str()
        },
        if redact {
            "<redacted>"
        } else {
            info.search_db_path.as_str()
        },
        if redact {
            "<redacted>"
        } else {
            info.tags_db_path.as_str()
        },
    );
    if include_logs {
        out.push_str("\nRecent logs: (none)");
    }
    out
}

pub(super) fn storage_status_text(raw: &str) -> String {
    let Some(value) = crate::logic::json::parse(raw) else {
        return String::new();
    };
    let total = value
        .as_object()
        .and_then(|o| o.get("totalBytes"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let incremental = value
        .as_object()
        .and_then(|o| o.get("incremental"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let _ = value.as_object().and_then(|o| o.get("freeBytes"));
    let size = crate::logic::format::format_size(total);
    if incremental {
        tr("storage.status.incremental", &[size])
    } else {
        tr("storage.status.legacy", &[size])
    }
}

/// 「移动到…」的目标是否合法：目标不能是被移动项自身、它的父目录，也不能在它内部。
///
/// 与旧前端 `canMoveTo` 同口径，作为纯函数便于单测。
pub(super) fn can_move_to(targets: &[String], destination: &str) -> bool {
    let dest = destination.trim_end_matches('/');
    let dest = if dest.is_empty() { "/" } else { dest };
    targets.iter().all(|target| {
        let normalized = target.trim_end_matches('/');
        let normalized = if normalized.is_empty() {
            "/"
        } else {
            normalized
        };
        let parent = parent_path(normalized);
        let parent = parent.trim_end_matches('/');
        let parent = if parent.is_empty() { "/" } else { parent };
        dest != parent && dest != normalized && !dest.starts_with(&format!("{normalized}/"))
    })
}

/// 背景「新建」子菜单的默认文件名，与旧前端 `defaultNewFileName` 同口径。
pub(super) fn default_new_file_name(extension: &str) -> String {
    let ext = extension.to_lowercase();
    if ext == ".docx" || ext == ".pages" {
        return format!("{}{ext}", tr0("menu.new.document"));
    }
    if ext == ".xlsx" || ext == ".numbers" {
        return format!("{}{ext}", tr0("menu.new.sheet"));
    }
    if ext == ".pptx" || ext == ".key" {
        return format!("{}{ext}", tr0("menu.new.slides"));
    }
    format!("{}{ext}", tr0("menu.new.untitled"))
}

pub(super) fn parse_installed_apps(raw: &str) -> Vec<crate::state::InstalledApp> {
    let Some(value) = crate::logic::json::parse(raw) else {
        return Vec::new();
    };
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let obj = item.as_object()?;
            let bundle_id = obj.get("bundleId")?.as_str()?.to_owned();
            let name = obj
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_owned();
            let path = obj
                .get("path")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_owned();
            let icon_base64 = obj
                .get("iconBase64")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            Some(crate::state::InstalledApp {
                bundle_id,
                name,
                path,
                icon_base64,
            })
        })
        .collect()
}

pub(super) fn parse_open_with_apps(raw: &str) -> Vec<crate::state::OpenWithApp> {
    let Some(value) = crate::logic::json::parse(raw) else {
        return Vec::new();
    };
    let Some(items) = value.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let obj = item.as_object()?;
            let id = obj.get("id")?.as_f64()? as i64;
            let bundle_id = obj.get("bundleId")?.as_str()?.to_owned();
            let label = obj
                .get("label")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_owned();
            let is_top_level = obj
                .get("isTopLevel")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let sort_order = obj.get("sortOrder").and_then(|v| v.as_f64()).unwrap_or(0.0) as i64;
            let icon_base64 = obj
                .get("iconBase64")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            Some(crate::state::OpenWithApp {
                id,
                bundle_id,
                label,
                is_top_level,
                sort_order,
                icon_base64,
            })
        })
        .collect()
}

pub(super) fn parse_default_rows(
    raw: &str,
    extensions: &[String],
) -> BTreeMap<String, Vec<info::AppCandidate>> {
    let mut rows = BTreeMap::new();
    let Some(value) = crate::logic::json::parse(raw) else {
        return rows;
    };
    let Some(outer) = value.as_array() else {
        return rows;
    };
    for (index, extension) in extensions.iter().enumerate() {
        let candidates: Vec<info::AppCandidate> = outer
            .get(index)
            .and_then(|inner| inner.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let obj = item.as_object()?;
                        let bundle_id = obj.get("bundleId")?.as_str()?.to_owned();
                        let name = obj
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or(&bundle_id)
                            .to_owned();
                        let icon_base64 = obj
                            .get("iconBase64")
                            .and_then(|v| v.as_str())
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned);
                        Some(info::AppCandidate {
                            bundle_id,
                            name,
                            icon_base64,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        rows.insert(extension.clone(), candidates);
    }
    rows
}

pub(super) fn build_page_data(services: &FinderServices, page: SettingsPage) -> SettingsPageData {
    let read = |key: &str| services.get_setting(key.to_owned()).ok().flatten();
    let mut data = SettingsPageData::from_settings(page, &read);
    match &mut data {
        SettingsPageData::General(d) => {
            let status = services.default_folder_handler_status();
            let view = default_manager_view(&status);
            d.manager_is_default = view.checked;
            d.manager_status_known = view.known;
            d.manager_message = crate::state::manager_status_text(&status, "");
            d.permissions = crate::permissions::probe_all();
            if let Ok(raw) = services.database_storage_status() {
                d.db_status = storage_status_text(&raw);
            }
        }
        SettingsPageData::Files(d) => {
            if let Ok(raw) = services.list_open_with_apps() {
                d.open_with_apps = parse_open_with_apps(&raw);
            }
        }
        SettingsPageData::Search(_) => {}
        SettingsPageData::OpenWith(d) => {
            let extensions: Vec<String> = crate::state::COMMON_DEFAULT_APP_EXTENSIONS
                .iter()
                .map(|ext| (*ext).to_owned())
                .collect();
            let raw = services.applications_for_extensions(extensions.clone());
            d.default_rows = parse_default_rows(&raw, &extensions);
            for (extension, candidates) in &d.default_rows {
                if let Some(first) = candidates.first() {
                    d.default_apps
                        .insert(extension.clone(), first.bundle_id.clone());
                }
            }
            d.installed = parse_installed_apps(&services.list_installed_apps(false));
            d.apps = services
                .list_open_with_apps()
                .map(|raw| parse_open_with_apps(&raw))
                .unwrap_or_default();
            d.loading = false;
        }
        SettingsPageData::Integrations(d) => {
            let status = services.localsend_status();
            d.alias = status.alias.clone();
            d.receive_dir = status.receive_directory.clone();
            d.localsend = status;
            if let Ok(stats) = services.photo_analysis_stats() {
                d.ai_stats = format!(
                    "{}: {} · {}: {} · {}: {} · {}: {} · {}: {}",
                    tr0("settings.ai_analysis.stats.analyzed"),
                    stats.analyzed_count,
                    tr0("settings.ai_analysis.stats.tagged"),
                    stats.tagged_count,
                    tr0("settings.ai_analysis.stats.ocr"),
                    stats.ocr_count,
                    tr0("settings.ai_analysis.stats.faces"),
                    stats.face_count,
                    tr0("settings.ai_analysis.stats.failed"),
                    stats.failed_count,
                );
            }
        }
        SettingsPageData::Shortcuts(d) => {
            d.shortcuts = services.list_shortcuts().unwrap_or_default();
        }
        SettingsPageData::About(d) => {
            d.info = services.diagnostics_info();
            d.report = build_report(&d.info, d.redact, d.include_logs);
        }
        _ => {}
    }
    data
}

/// 文件名主干长度：最后一个 `.` 之前的部分（与访达重命名选中范围一致）。
pub(super) fn stem_len(name: &str) -> usize {
    match name.rfind('.') {
        Some(index) if index > 0 => index,
        _ => name.len(),
    }
}
