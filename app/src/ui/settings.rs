use super::*;

impl FinderApp {
    /// 普通设置写入失败：把当前页值恢复为写入前保存的旧值。
    pub(super) fn rollback_setting(&mut self, key: &str, _value: &str) {
        let Some(previous) = self.settings.pending_previous.remove(key) else {
            return;
        };
        self.settings.apply_setting(key, &previous);
        if let Some(SettingsPageData::Appearance(d)) = self.settings.data.as_mut() {
            if key == crate::logic::settings_model::FONT_UI_SIZE_KEY {
                if let Ok(size) = previous.trim().parse::<u32>() {
                    self.ui_font_size = crate::logic::settings_model::clamp_ui_font_size(size);
                    self.themes_dirty = true;
                }
            }
            if key == crate::logic::settings_model::FONT_ICON_LABEL_SIZE_KEY {
                if let Ok(size) = previous.trim().parse::<u32>() {
                    self.icon_label_size =
                        crate::logic::settings_model::clamp_icon_label_size(size);
                }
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

    pub fn settings_index_cleared(&self) -> bool {
        self.settings.index_cleared
    }

    pub fn settings_last_default_app(&self) -> Option<(String, String)> {
        self.settings.last_default_app.clone()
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

    pub fn icon_label_size(&self) -> u32 {
        self.icon_label_size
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
        let mut sandbox = std::mem::take(&mut self.sandbox);
        let mut sandbox_actions = Vec::new();
        let actions = crate::settings_ui::render(
            ui,
            crate::settings_ui::SETTINGS_DIALOG_KEY,
            &mut settings,
            &mut focus_pending,
            &mut migration,
            &mut sandbox,
            &mut sandbox_actions,
        );
        self.settings_focus_pending = focus_pending;
        self.settings = settings;
        self.migration = migration;
        self.sandbox = sandbox;
        for action in actions {
            self.handle_settings_action(ui, action);
        }
        for action in sandbox_actions {
            self.handle_sandbox_action(action);
        }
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
                self.settings.page = page;
                self.load_settings_page(page);
            }
            A::Reload => self.load_settings_page(self.settings.page),
            A::BoolChanged { key, value } => {
                self.sync_search_option(&key, value);
                self.write_setting(&key, if value { "true" } else { "false" });
            }
            A::StringChanged { key, value } => self.write_setting(&key, &value),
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
                self.write_setting("FileTaskConcurrency", &value.clamp(1, 4).to_string());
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
            A::SearchFolderDraftChanged(value) => {
                if let Some(SettingsPageData::Search(d)) = self.settings.data.as_mut() {
                    d.folder_draft = value;
                }
            }
            A::AddSearchFolder => {
                let draft = match self.settings.data.as_ref() {
                    Some(SettingsPageData::Search(d)) => d.folder_draft.trim().to_owned(),
                    _ => String::new(),
                };
                if draft.is_empty() {
                    return;
                }
                let mut folders = match self.settings.data.as_ref() {
                    Some(SettingsPageData::Search(d)) => d.custom_folders.clone(),
                    _ => Vec::new(),
                };
                if !folders.iter().any(|f| f == &draft) {
                    folders.push(draft);
                }
                self.persist_search_folders(&folders);
            }
            A::RemoveSearchFolder(path) => {
                let mut folders = match self.settings.data.as_ref() {
                    Some(SettingsPageData::Search(d)) => d.custom_folders.clone(),
                    _ => Vec::new(),
                };
                folders.retain(|folder| folder != &path);
                self.persist_search_folders(&folders);
            }
            A::ChooseSearchFolder => {
                let mut folders = match self.settings.data.as_ref() {
                    Some(SettingsPageData::Search(d)) => d.custom_folders.clone(),
                    _ => Vec::new(),
                };
                self.reload_after(SettingsPage::Search, move |services| {
                    if let Some(path) = services.choose_folder()? {
                        if !folders.iter().any(|f| f == &path) {
                            folders.push(path);
                        }
                        services.set_setting(
                            "global_search_custom_folders".into(),
                            folders.join("\n"),
                        )?;
                    }
                    Ok(())
                });
            }
            A::BuildIndex => {
                if let Some(SettingsPageData::Search(d)) = self.settings.data.as_mut() {
                    d.busy = true;
                }
                let mut folders = self.search.custom_folders.clone();
                if let Some(SettingsPageData::Search(d)) = self.settings.data.as_ref() {
                    if !d.custom_folders.is_empty() {
                        folders = d.custom_folders.clone();
                    }
                }
                let current = self.window.active().path.clone();
                let dirs = global_index_folders(&current, &folders);
                let op_id = self.next_op();
                self.ui_latest_op.insert(UiSlot::Settings, op_id);
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-settings".into())
                    .spawn(move || {
                        let mut last = None;
                        for folder in dirs {
                            match services.index_directory(folder) {
                                Ok(status) => last = Some(Ok(status)),
                                Err(error) => {
                                    last = Some(Err(error));
                                    break;
                                }
                            }
                        }
                        let result = last.unwrap_or_else(|| services.search_status());
                        sink.send(AppEvent::IndexUpdated { op_id, result });
                    });
            }
            A::ClearIndex => self.settings.alert = Some(SettingsAlert::ClearIndex),
            A::ClearIndexConfirmed => {
                self.settings.alert = None;
                if let Some(SettingsPageData::Search(d)) = self.settings.data.as_mut() {
                    d.busy = true;
                }
                let op_id = self.next_op();
                self.ui_latest_op.insert(UiSlot::Settings, op_id);
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-settings".into())
                    .spawn(move || {
                        let result = services.clear_search_index();
                        sink.send(AppEvent::SearchIndexCleared { op_id, result });
                    });
            }
            A::ClearIndexCancelled => self.settings.alert = None,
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
            A::ReportRedactToggle(on) => {
                self.settings.report_redact = on;
                self.refresh_report();
            }
            A::ReportIncludeLogsToggle(on) => {
                self.settings.report_include_logs = on;
                self.refresh_report();
            }
            A::RefreshReport => self.refresh_report(),
            A::CopyReport => {
                let report = self.settings.report.clone();
                self.pending_copy_text = Some(report);
                self.settings.notice = Some(tr0("settings.feedback.copied"));
            }
            A::OpenGithub => {
                self.handle_system_action(SystemAction::OpenUrl(
                    "https://github.com/LevantLaw/Finder-Rust".to_owned(),
                ));
            }
            A::OpenFeedback => {
                self.handle_system_action(SystemAction::OpenUrl(
                    "https://github.com/LevantLaw/Finder-Rust/issues/new".to_owned(),
                ));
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
    pub(super) fn refresh_report(&mut self) {
        if let Some(SettingsPageData::About(d)) = self.settings.data.as_mut() {
            d.redact = self.settings.report_redact;
            d.include_logs = self.settings.report_include_logs;
            d.report = build_report(&d.info, d.redact, d.include_logs);
            self.settings.report = d.report.clone();
        }
    }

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
        let _ = self
            .shared
            .services
            .set_setting("app_language".into(), next.to_owned());
    }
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
            if let Ok(raw) = services.database_storage_status() {
                d.db_status = storage_status_text(&raw);
            }
        }
        SettingsPageData::Files(d) => {
            if let Ok(raw) = services.list_open_with_apps() {
                d.open_with_apps = parse_open_with_apps(&raw);
            }
        }
        SettingsPageData::Search(d) => {
            if let Ok(status) = services.search_status() {
                d.scanning = status.scanning;
                d.index_status = tr("p2.searchIndexed", &[status.indexed.to_string()]);
            }
        }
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
