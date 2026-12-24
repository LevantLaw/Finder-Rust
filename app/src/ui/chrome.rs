use super::*;

/// 返回当前路径所在的最具体位置项（侧栏项的值）；根目录只做精确匹配。
fn location_highlight<'a>(path: &str, locations: &'a [(String, String)]) -> Option<&'a str> {
    locations
        .iter()
        .filter(|(root, _)| {
            let root = root.trim_end_matches('/');
            !root.is_empty()
                && root != "/"
                && (path == root
                    || path
                        .strip_prefix(root)
                        .is_some_and(|rest| rest.starts_with('/')))
        })
        .max_by_key(|(root, _)| root.trim_end_matches('/').len())
        .map(|(_, value)| value.as_str())
}

impl FinderApp {
    // ---------- 键盘命令 ----------

    pub(super) fn handle_commands(&mut self, ui: &mut Ui<'_>) {
        if self.modal_open {
            return;
        }
        let pool = self.window.active_pool;
        let pane = &self.window.panes[pool];
        let can_back = can_go_back(&pane.history);
        let can_forward = can_go_forward(&pane.history);
        let can_up = pane.path != TRASH_PATH && pane.path != "/";
        let loading = pane.loading;
        let scale = pane.view_scale_index;
        ui.set_action_enabled(Command::Back, can_back);
        ui.set_action_enabled(Command::Forward, can_forward);
        ui.set_action_enabled(Command::Up, can_up);
        ui.set_action_enabled(Command::Home, true);
        ui.set_action_enabled(Command::Refresh, !loading);
        ui.set_action_enabled(Command::FocusPath, true);
        ui.set_action_enabled(Command::ViewGrid, true);
        ui.set_action_enabled(Command::ViewList, true);
        ui.set_action_enabled(Command::ViewTree, true);
        ui.set_action_enabled(Command::ViewColumns, true);
        ui.set_action_enabled(Command::ViewGallery, true);
        ui.set_action_enabled(Command::SortName, true);
        ui.set_action_enabled(Command::SortSize, true);
        ui.set_action_enabled(Command::SortModified, true);
        ui.set_action_enabled(Command::ToggleSortDirection, true);
        ui.set_action_enabled(Command::ToggleHidden, true);
        ui.set_action_enabled(Command::ZoomIn, scale < 4);
        ui.set_action_enabled(Command::ZoomOut, scale > 0);
        ui.set_action_enabled(Command::Settings, true);
        ui.set_action_enabled(Command::ToggleTheme, true);
        ui.set_action_enabled(Command::ToggleLanguage, true);
        ui.set_action_enabled(Command::TogglePreview, true);
        // ToggleInfo 与 GetInfo 共用 "file.info" 动作名，get 一次禁用会同时
        // 禁掉另一个；信息面板无选区时回退到当前目录，因此始终可用。
        ui.set_action_enabled(Command::ToggleInfo, true);
        ui.set_action_enabled(Command::GetInfo, true);
        let has_selection = !pane.selected_paths.is_empty();
        let single_selection = pane.selected_paths.len() == 1;
        ui.set_action_enabled(Command::QuickLook, single_selection && self.quicklook_ok());
        let in_trash = pane.path == TRASH_PATH;
        let clipboard_has = !self.clipboard.is_empty();
        ui.set_action_enabled(Command::Copy, has_selection);
        ui.set_action_enabled(Command::Cut, has_selection);
        ui.set_action_enabled(Command::Paste, clipboard_has && !in_trash);
        ui.set_action_enabled(Command::SelectAll, !pane.entries.is_empty());
        ui.set_action_enabled(Command::Open, has_selection);
        ui.set_action_enabled(Command::NewFile, !in_trash);
        ui.set_action_enabled(Command::CopyPath, true);
        ui.set_action_enabled(Command::NewFolder, !in_trash);
        ui.set_action_enabled(Command::NewWindow, true);
        ui.set_action_enabled(Command::CloseWindow, true);
        ui.set_action_enabled(Command::ToggleFullscreen, true);
        ui.set_action_enabled(Command::Delete, has_selection);
        ui.set_action_enabled(Command::DeletePermanent, has_selection);
        ui.set_action_enabled(Command::Rename, has_selection);
        ui.set_action_enabled(Command::BatchRename, has_selection);
        ui.set_action_enabled(Command::Undo, true);
        ui.set_action_enabled(Command::Redo, true);

        if ui.action(Command::Back) {
            self.go_back(pool);
        }
        if ui.action(Command::Forward) {
            self.go_forward(pool);
        }
        if ui.action(Command::Up) {
            self.go_up(pool);
        }
        if ui.action(Command::Home) {
            self.navigate(pool, HOME_PATH.to_owned());
        }
        if ui.action(Command::RevealInFinder) {
            let selected = self.selected_in_order(pool);
            let paths = if selected.is_empty() {
                vec![self.window.panes[pool].path.clone()]
            } else {
                selected
            };
            self.handle_system_action(SystemAction::Reveal(paths));
        }
        if ui.action(Command::OpenInTerminal) {
            let target = self
                .selected_in_order(pool)
                .into_iter()
                .next()
                .unwrap_or_else(|| self.window.panes[pool].path.clone());
            self.handle_system_action(SystemAction::Terminal(target));
        }
        if ui.action(Command::ContextQuickLook) {
            let target = self
                .selected_in_order(pool)
                .into_iter()
                .next()
                .unwrap_or_else(|| self.window.panes[pool].path.clone());
            self.handle_system_action(SystemAction::QuickLook(target));
        }
        if ui.action(Command::Refresh) {
            self.reload_pane(pool);
        }
        if ui.action(Command::FocusPath) {
            self.open_omnibox(pool);
        }
        if ui.action(Command::ViewGrid) {
            self.set_view_mode(pool, ViewMode::Grid);
        }
        if ui.action(Command::ViewList) {
            self.set_view_mode(pool, ViewMode::List);
        }
        if ui.action(Command::ViewTree) {
            self.set_view_mode(pool, ViewMode::Tree);
        }
        if ui.action(Command::ViewColumns) {
            self.set_view_mode(pool, ViewMode::Columns);
        }
        if ui.action(Command::ViewGallery) {
            self.set_view_mode(pool, ViewMode::Gallery);
        }
        if ui.action(Command::SortName) {
            self.set_sort_field(pool, SortField::Name);
        }
        if ui.action(Command::SortSize) {
            self.set_sort_field(pool, SortField::Size);
        }
        if ui.action(Command::SortModified) {
            self.set_sort_field(pool, SortField::Modified);
        }
        if ui.action(Command::ToggleSortDirection) {
            self.toggle_sort_direction(pool);
        }
        if ui.action(Command::ToggleHidden) {
            self.toggle_hidden(pool);
        }
        if ui.action(Command::ZoomIn) {
            self.adjust_scale(pool, 1);
        }
        if ui.action(Command::ZoomOut) {
            self.adjust_scale(pool, -1);
        }
        if ui.action(Command::ToggleTheme) {
            self.toggle_theme(ui);
        }
        if ui.action(Command::ToggleLanguage) {
            self.cycle_language(ui);
        }
        if ui.action(Command::Copy) {
            self.apply_file_action(pool, FileAction::Copy);
        }
        if ui.action(Command::Cut) {
            self.apply_file_action(pool, FileAction::Cut);
        }
        if ui.action(Command::Paste) {
            self.apply_file_action(pool, FileAction::Paste);
        }
        if ui.action(Command::SelectAll) {
            self.window.panes[pool].select_all();
            self.schedule_session_save();
        }
        if ui.action(Command::Open) {
            self.open_selection(pool);
        }
        if ui.action(Command::NewFile) {
            let parent = self.window.panes[pool].path.clone();
            if parent != TRASH_PATH {
                let name = default_new_file_name(".txt");
                self.spawn_op(OpKind::CreateFile, move |services| {
                    services.create_file(parent, name).map(|path| OpReport {
                        completed: vec![path],
                        ..OpReport::default()
                    })
                });
            }
        }
        if ui.action(Command::CopyPath) {
            let paths = {
                let pane = &self.window.panes[pool];
                let selected: Vec<String> = pane
                    .entries
                    .iter()
                    .filter(|entry| pane.selected_paths.contains(&entry.logic.path))
                    .map(|entry| entry.logic.path.clone())
                    .collect();
                if selected.is_empty() {
                    vec![pane.path.clone()]
                } else {
                    selected
                }
            };
            let home = Some(self.home_dir.as_str());
            let text = paths
                .iter()
                .map(|path| real_path(path, home))
                .collect::<Vec<_>>()
                .join("\n");
            self.pending_copy_text = Some(text);
            self.push_copy_path_toast();
        }
        if ui.action(Command::NewWindow) {
            self.open_new_window(ui);
        }
        if ui.action(Command::CloseWindow) {
            ui.request_close();
        }
        if ui.action(Command::ToggleFullscreen) {
            self.fullscreen = !self.fullscreen;
            ui.set_fullscreen(self.fullscreen);
        }
        if ui.action(Command::NewFolder) {
            self.apply_file_action(pool, FileAction::NewFolder);
        }
        if ui.action(Command::Delete) {
            self.apply_file_action(pool, FileAction::Delete);
        }
        if ui.action(Command::DeletePermanent) {
            self.apply_file_action(pool, FileAction::DeletePermanent);
        }
        if ui.action(Command::Rename) {
            self.apply_file_action(pool, FileAction::Rename(None));
        }
        if ui.action(Command::Undo) {
            self.apply_file_action(pool, FileAction::Undo);
        }
        if ui.action(Command::Redo) {
            self.apply_file_action(pool, FileAction::Redo);
        }
        if ui.action(Command::BatchRename) {
            self.apply_file_action(pool, FileAction::BatchRename);
        }
        if ui.action(Command::TogglePreview) {
            self.toggle_side_panel(PanelMode::Preview);
        }
        // GetInfo 与 ToggleInfo 同为 file.info，同一按键会先后触发；
        // 两变体都映射到同一个「切换信息面板」分支，只处理一次。
        if ui.action(Command::ToggleInfo) || ui.action(Command::GetInfo) {
            self.toggle_side_panel(PanelMode::Info);
        }
        if ui.action(Command::QuickLook) && single_selection {
            self.toggle_side_panel(PanelMode::Preview);
        }
        if ui.action(Command::Settings) {
            self.open_settings(ui);
        }
        if ui.action(Command::Search) {
            self.open_search();
        }
    }

    pub(super) fn handle_keys(&mut self, ui: &mut Ui<'_>) {
        if self.modal_open
            || self.window.popup_open
            || self.window.workspace.is_some()
            || ui.text_input_focused()
            || ui.input().command
            || self.window.panes.iter().any(|pane| pane.omnibox.is_some())
        {
            return;
        }
        // ESC 取消剪切状态并清空当前窗格的选择（不关闭其他东西——对话框/设置打开时上面的闸门已挡住）。
        if take_plain_key(ui, Key::Escape) {
            if self.clipboard.mode == ClipMode::Cut {
                self.clipboard.clear();
            }
            let pool = self.window.active_pool;
            let pane = &mut self.window.panes[pool];
            if !pane.selected_paths.is_empty() {
                pane.selected_paths.clear();
                self.schedule_session_save();
            }
            return;
        }
        // 英文快速检索：累积字母、忽略前导点按前缀匹配，命中则选中并滚动到该行。
        self.apply_type_search(ui);
        let down = take_plain_key(ui, Key::Down);
        let up = take_plain_key(ui, Key::Up);
        let left = take_plain_key(ui, Key::Left);
        let right = take_plain_key(ui, Key::Right);
        let home = take_plain_key(ui, Key::Home);
        let end = take_plain_key(ui, Key::End);
        let page_up = take_plain_key(ui, Key::PageUp);
        let page_down = take_plain_key(ui, Key::PageDown);
        let enter = take_plain_key(ui, Key::Enter);
        if !(down || up || left || right || home || end || page_up || page_down || enter) {
            return;
        }
        let shift = ui.input().shift;
        let pool = self.window.active_pool;
        let pane = &mut self.window.panes[pool];
        let count = pane.flat_indices.len();
        if count == 0 {
            return;
        }
        let count_i = count as i32;
        if enter {
            self.apply_file_action(pool, FileAction::Rename(None));
            return;
        }
        let scale = view_scale_at(pane.view_scale_index) as f32;
        let row_h = 30.0 * scale;
        let columns = if pane.view_mode == ViewMode::Grid {
            pane.grid_columns.max(1) as f64
        } else {
            1.0
        };
        let page = page_step(pane.viewport_height as f64, row_h as f64, columns);
        let current = pane.focus_flat().map(|index| index as i32).unwrap_or(-1);
        let grid_step = if pane.view_mode == ViewMode::Grid {
            columns as i32
        } else {
            1
        };
        let target = if home {
            0
        } else if end {
            count_i - 1
        } else if down {
            move_selection_index(current, count_i, grid_step)
        } else if up {
            move_selection_index(current, count_i, -grid_step)
        } else if right {
            move_selection_index(current, count_i, 1)
        } else if left {
            move_selection_index(current, count_i, -1)
        } else if page_down {
            move_selection_index(current, count_i, page)
        } else if page_up {
            move_selection_index(current, count_i, -page)
        } else {
            current
        };
        if target < 0 {
            return;
        }
        let target = (target as usize).min(count - 1);
        if let Some(path) = pane.flat_path(target).map(str::to_owned) {
            let mode = if shift {
                SelectMode::Range
            } else {
                SelectMode::Replace
            };
            pane.apply_select(&path, Some(target), mode);
            pane.pending_scroll = Some(target);
            self.schedule_session_save();
        }
    }

    /// 英文快速检索：把本帧敲入的英文字母累积进活动窗格的查询，按前缀匹配并选中、滚动。
    fn apply_type_search(&mut self, ui: &mut Ui<'_>) {
        let typed: String = ui
            .input()
            .text
            .chars()
            .filter(|ch| ch.is_ascii_alphabetic())
            .collect();
        let pool = self.window.active_pool;
        let now = ui.elapsed();
        let pane = &mut self.window.panes[pool];
        if typed.is_empty() {
            pane.type_search.expire(now);
            return;
        }
        let query = pane.type_search.push(&typed, now).to_owned();
        if query.is_empty() {
            return;
        }
        let start = pane
            .focus_flat()
            .or_else(|| pane.anchor_flat())
            .map_or(0, |index| index + 1);
        let names: Vec<String> = (0..pane.flat_indices.len())
            .map(|flat| {
                pane.flat_entry(flat)
                    .map(|entry| entry.logic.name.clone())
                    .unwrap_or_default()
            })
            .collect();
        if let Some(flat) = crate::logic::type_search::find_match(&names, &query, start) {
            if let Some(path) = pane.flat_path(flat).map(str::to_owned) {
                pane.apply_select(&path, Some(flat), SelectMode::Replace);
                pane.pending_scroll = Some(flat);
                self.schedule_session_save();
            }
        }
    }

    // ---------- 界面 ----------

    pub(super) fn top_bar(&mut self, ui: &mut Ui<'_>) {
        let insets = ui.title_bar_insets();
        let theme = ui.theme();
        let height = insets.height.max(50.0);
        let left = if insets.left > 0.0 {
            insets.left + 8.0
        } else {
            104.0
        };
        let right = insets.right.max(16.0);
        let pool = self.window.active_pool;
        let pane = &self.window.panes[pool];
        let pane_path = pane.path.clone();
        let pane_view_mode = pane.view_mode;
        let pane_sort = pane.sort;
        let pane_show_hidden = pane.show_hidden;
        let pane_loading = pane.loading;
        let panel_mode = self.side_panel.visible.then_some(self.side_panel.mode);
        let mut chosen_layout: Option<PaneLayout> = None;
        let mut requests: Vec<(String, TaskActionKind)> = Vec::new();
        let mut actions: Vec<PaneAction> = Vec::new();
        let mut popup = false;
        let mut open_permissions = false;
        let (_, top_bar_response) = ui
            .row()
            .w_fill()
            .h(height)
            .pl(left)
            .pr(right)
            .gap(2)
            .items_center()
            .bg(theme.background)
            .drag_window()
            .children_with_response(|ui| {
                // 右侧按钮组放进横向滚动区：窗口很窄时不换行、不溢出窗口，
                // 按钮仍然可点（可横向滚动）。空余空间仍归拖动窗口。
                ui.scroll()
                    .w_fill()
                    .h_fill()
                    .flex_row()
                    .scrollbar(cpui::Scrollbar::Never)
                    .items_center()
                    .justify_end()
                    .gap(if self.window.order.len() > 1 { 4 } else { 6 })
                    .children(|ui| {
                        // 顶栏按钮比原来的窗格第二行稍大一号（默认 Medium：高 32、图标槽 15）。
                        let icon_size = theme.font_size + 2.0;
                        if ui.window_size().0 >= 760.0
                            && self.permissions.iter().any(|state| !state.granted)
                            && ui
                                .button(tr0("permissions.topbar_button"))
                                .small()
                                .tooltip(tr0("permissions.topbar_tip"))
                                .clicked()
                        {
                            open_permissions = true;
                        }
                        if pane_path == TRASH_PATH {
                            let trash_icon = glyph_for(ui, "trash", icon_size);
                            if ui
                                .button(tr0("ui.362"))
                                .icon(trash_icon)
                                .danger()
                                .small()
                                .clicked()
                            {
                                actions.push(PaneAction::FileAction(FileAction::EmptyTrash));
                            }
                        }
                        // 视图切换：与原版一致用分段控件，顺序为网格、列表、树形、分栏、画廊。
                        let view_items: Vec<(ViewMode, &str, cpui::IconSource)> = [
                            (ViewMode::Grid, "toolbar.gridView", "grid"),
                            (ViewMode::List, "toolbar.listView", "list"),
                            (ViewMode::Tree, "toolbar.treeView", "tree"),
                            (ViewMode::Columns, "toolbar.columnsView", "columns"),
                            (ViewMode::Gallery, "toolbar.galleryView", "gallery"),
                        ]
                        .into_iter()
                        .map(|(mode, key, icon_name)| {
                            (mode, key, glyph_for(ui, icon_name, icon_size))
                        })
                        .collect();
                        let mut view_mode = pane_view_mode;
                        let changed = ui
                            .segmented(&mut view_mode)
                            .aria_label(tr0("toolbar.more.view"))
                            .children(|group| {
                                for (mode, key, icon) in view_items {
                                    group
                                        .item(mode, tr0(key))
                                        .icon(icon)
                                        .icon_only()
                                        .tooltip(tr0(key));
                                }
                            });
                        if changed && view_mode != pane_view_mode {
                            actions.push(PaneAction::SetViewMode(view_mode));
                        }
                        let sort_icon = glyph_for(ui, "sort-updown", icon_size);
                        let sort_button = ui
                            .button(tr0("ui.017"))
                            .icon(sort_icon)
                            .ghost()
                            .icon_only()
                            .tooltip(tr0("ui.017"))
                            .response();
                        ui.popover(&sort_button)
                            .w(300)
                            .align(Align::End)
                            .children(|ui| {
                                popup = true;
                                let sort = pane_sort;
                                ui.column().gap(4).children(|ui| {
                                    ui.text(tr0("ui.018")).text_sm().muted();
                                    ui.row().gap(4).children(|ui| {
                                        for (field, key) in [
                                            (SortField::Name, "ui.010"),
                                            (SortField::Modified, "ui.003"),
                                            (SortField::Size, "ui.013"),
                                            (SortField::Type, "ui.025"),
                                        ] {
                                            let active = sort.sort_field == field;
                                            if ui
                                                .button(tr0(key))
                                                .small()
                                                .aria_label(format_args!("Sort by {}", tr0(key)))
                                                .when(active, |button| button.primary())
                                                .when(!active, |button| button.ghost())
                                                .clicked()
                                            {
                                                actions.push(PaneAction::SetSortField(field));
                                            }
                                        }
                                    });
                                });
                                ui.column().gap(4).children(|ui| {
                                    ui.text(tr0("ui.016")).text_sm().muted();
                                    ui.row().gap(4).children(|ui| {
                                        for (priority, key) in [
                                            (SortPriority::Folders, "ui.020"),
                                            (SortPriority::Files, "ui.019"),
                                            (SortPriority::None, "ui.001"),
                                        ] {
                                            let active = sort.sort_priority == priority;
                                            if ui
                                                .button(tr0(key))
                                                .small()
                                                .aria_label(format_args!("Prioritize {}", tr0(key)))
                                                .when(active, |button| button.primary())
                                                .when(!active, |button| button.ghost())
                                                .clicked()
                                            {
                                                actions.push(PaneAction::SetSortPriority(priority));
                                            }
                                        }
                                    });
                                });
                                ui.column().gap(4).children(|ui| {
                                    ui.text(tr0("ui.004")).text_sm().muted();
                                    ui.row().gap(4).children(|ui| {
                                        for (field, key) in [
                                            (GroupField::None, "ui.000"),
                                            (GroupField::Type, "ui.025"),
                                            (GroupField::Modified, "ui.003"),
                                            (GroupField::Size, "ui.013"),
                                        ] {
                                            let active = sort.group_field == field;
                                            if ui
                                                .button(tr0(key))
                                                .small()
                                                .aria_label(format_args!("Group by {}", tr0(key)))
                                                .when(active, |button| button.primary())
                                                .when(!active, |button| button.ghost())
                                                .clicked()
                                            {
                                                actions.push(PaneAction::SetGroupField(field));
                                            }
                                        }
                                    });
                                });
                                ui.row().gap(4).children(|ui| {
                                    for (ascending, key) in
                                        [(true, "sort.ascending"), (false, "sort.descending")]
                                    {
                                        let active = sort.sort_ascending == ascending;
                                        if ui
                                            .button(tr0(key))
                                            .small()
                                            .when(active, |button| button.primary())
                                            .when(!active, |button| button.ghost())
                                            .clicked()
                                            && !active
                                        {
                                            actions.push(PaneAction::ToggleSortDirection);
                                        }
                                    }
                                });
                                if pane_path != HOME_PATH
                                    && pane_path != TRASH_PATH
                                    && !is_tag_path(&pane_path)
                                    && ui.button(tr0("directory.reset")).small().ghost().clicked()
                                {
                                    actions.push(PaneAction::ResetDirectoryPrefs);
                                    ui.close_popover();
                                }
                            });
                        let preview_active = panel_mode == Some(PanelMode::Preview);
                        let preview_color = if preview_active {
                            theme.accent_foreground
                        } else {
                            theme.foreground
                        };
                        // 预览按钮用右侧面板图标（圆角矩形内右侧一列带横线），不再和隐藏文件共用眼睛图标。
                        let preview_icon =
                            glyph_for_color(ui, "panel-right", preview_color, icon_size);
                        if ui
                            .button(tr0("preview-title"))
                            .icon(preview_icon)
                            .icon_only()
                            .tooltip(command_tooltip(
                                &self.keymap_cache,
                                &tr0("preview-title"),
                                Command::TogglePreview,
                            ))
                            .when(preview_active, |button| button.primary())
                            .when(!preview_active, |button| button.ghost())
                            .clicked()
                        {
                            actions.push(PaneAction::TogglePreviewPanel);
                        }
                        // 隐藏文件开关放在「简介」左边：显示隐藏文件时用睁眼图标并高亮，隐藏时用斜线眼睛（eye-off）。
                        let hidden_active = pane_show_hidden;
                        let hidden_color = if hidden_active {
                            theme.accent_foreground
                        } else {
                            theme.foreground
                        };
                        let hidden_icon = glyph_for_color(
                            ui,
                            if hidden_active { "eye" } else { "eye-off" },
                            hidden_color,
                            icon_size,
                        );
                        if ui
                            .button(tr0("shortcut.view.toggleHidden"))
                            .icon(hidden_icon)
                            .icon_only()
                            .tooltip(command_tooltip(
                                &self.keymap_cache,
                                &tr0("shortcut.view.toggleHidden"),
                                Command::ToggleHidden,
                            ))
                            .when(hidden_active, |button| button.primary())
                            .when(!hidden_active, |button| button.ghost())
                            .clicked()
                        {
                            actions.push(PaneAction::ToggleHidden);
                        }
                        let info_active = panel_mode == Some(PanelMode::Info);
                        let info_color = if info_active {
                            theme.accent_foreground
                        } else {
                            theme.foreground
                        };
                        let info_icon = glyph_for_color(ui, "info", info_color, icon_size);
                        if ui
                            .button(tr0("toolbar-infoPanel"))
                            .icon(info_icon)
                            .icon_only()
                            .tooltip(command_tooltip(
                                &self.keymap_cache,
                                &tr0("toolbar-infoPanel"),
                                Command::ToggleInfo,
                            ))
                            .when(info_active, |button| button.primary())
                            .when(!info_active, |button| button.ghost())
                            .clicked()
                        {
                            actions.push(PaneAction::ToggleInfoPanel);
                        }
                        if pane_loading {
                            ui.spinner();
                        }
                        // 任务入口：与原版标题栏一致放在右侧，活动任务数用徽标显示。
                        let task_icon = glyph_for(ui, "list", icon_size);
                        let active_tasks = self
                            .task_snapshots
                            .iter()
                            .filter(|task| is_active_status(task.status))
                            .count();
                        let task_button = ui
                            .button(tr0("tasks.literal.000"))
                            .icon(task_icon)
                            .ghost()
                            .icon_only()
                            .tooltip(tr0("tasks.literal.000"))
                            .response();
                        if task_button.clicked() {
                            self.task_panel_open = !self.task_panel_open;
                            if self.task_panel_open {
                                self.next_poll_at = Some(Duration::ZERO);
                            }
                        }
                        if active_tasks > 0 {
                            ui.badge(active_tasks).primary();
                        }
                        if self.task_panel_open {
                            self.task_panel(ui, &task_button, &mut requests);
                        }
                        let layout_icon = glyph_for(ui, self.window.layout.icon_name(), icon_size);
                        let layout_button = ui
                            .button(tr0("ui.071"))
                            .icon(layout_icon)
                            .ghost()
                            .icon_only()
                            .tooltip(tr0("ui.071"))
                            .response();
                        ui.popover(&layout_button)
                            .w(320)
                            .align(Align::End)
                            .children(|ui| {
                                popup = true;
                                // 对照原版 `PaneLayoutGrid`：一行四个图标，标签在图标下方。
                                ui.text(tr0("ui.071")).text_sm().font_semibold();
                                ui.grid_cols(4).w_fill().gap(2).children(|ui| {
                                    for layout in PaneLayout::ALL {
                                        let active = self.window.layout == layout;
                                        let label = tr0(layout.label_key());
                                        let color = if active {
                                            theme.accent
                                        } else {
                                            theme.muted_foreground
                                        };
                                        let icon =
                                            glyph_for_color(ui, layout.icon_name(), color, 34.0);
                                        if ui
                                            .add(LayoutChoice {
                                                icon,
                                                label: label.clone(),
                                                selected: active,
                                            })
                                            .aria_role(cpui::accesskit::Role::Button)
                                            .aria_label(label)
                                            .clicked()
                                        {
                                            chosen_layout = Some(layout);
                                            ui.close_popover();
                                        }
                                    }
                                });
                            });
                    });
            });
        if popup {
            self.window.popup_open = true;
        }
        if open_permissions {
            self.settings.page = SettingsPage::General;
            self.open_settings(ui);
        }
        if top_bar_response.double_clicked() {
            ui.set_window_maximized(!ui.window_maximized());
        }
        if let Some(layout) = chosen_layout {
            self.change_layout(layout);
        }
        for (task_id, kind) in requests {
            self.run_task_action(task_id, kind);
        }
        for action in actions {
            self.apply_pane_action(pool, action);
        }
    }

    /// 探测四个常见云盘目录（iCloud、Dropbox、OneDrive、Google Drive）是否存在。
    /// 不在渲染路径上每帧调用：启动时算一次，之后随磁盘低频刷新一起更新。
    pub(super) fn probe_sidebar_clouds(&mut self) {
        let home = self.home_dir.clone();
        let mut clouds: Vec<(String, String)> = Vec::new();
        let mut aliases: Vec<(String, String)> = Vec::new();
        let storage = Path::new(&home).join("Library/CloudStorage");
        let mut push = |path: String, label: String| {
            if !Path::new(&path).is_dir() {
                return;
            }
            let resolved = super::navigate::resolve_dir_path(path);
            if clouds.iter().any(|(existing, _)| *existing == resolved) {
                return;
            }
            // File Provider 的云盘根目录可能把「我的云端硬盘」等目录做成指向家目录的符号链接；
            // 记下这些目标，进入它们时仍归到对应云盘项高亮。
            if Path::new(&resolved).starts_with(&storage) {
                if let Ok(entries) = std::fs::read_dir(&resolved) {
                    for entry in entries.flatten() {
                        let Ok(kind) = entry.file_type() else {
                            continue;
                        };
                        if !kind.is_symlink() {
                            continue;
                        }
                        let target = super::navigate::resolve_dir_path(
                            entry.path().to_string_lossy().into_owned(),
                        );
                        if target == resolved || !Path::new(&target).is_dir() {
                            continue;
                        }
                        if !aliases.iter().any(|(existing, _)| *existing == target) {
                            aliases.push((target, resolved.clone()));
                        }
                    }
                }
            }
            clouds.push((resolved, label));
        };
        push(
            Path::new(&home)
                .join("Library/Mobile Documents/com~apple~CloudDocs")
                .to_string_lossy()
                .into_owned(),
            tr0("ui.760"),
        );
        for name in ["Dropbox", "OneDrive", "Google Drive"] {
            push(
                Path::new(&home).join(name).to_string_lossy().into_owned(),
                name.to_owned(),
            );
        }
        self.sidebar_clouds = clouds;
        self.sidebar_cloud_aliases = aliases;
    }

    pub(super) fn refresh_sidebar_cache(&mut self) {
        let version = self.shared.services.settings_version();
        if self.sidebar_cache_version == Some(version) {
            return;
        }
        self.sidebar_cache_version = Some(version);
        let services = Arc::clone(&self.shared.services);
        let read = |key: &str| services.get_setting(key.to_owned()).ok().flatten();
        let mut prefs = load_prefs(read(SIDEBAR_PREFS_KEY).as_deref());
        if self.sidebar_width_pending.is_some() || self.sidebar_width_due.is_some() {
            prefs.width = self.sidebar_prefs.width;
        }
        self.sidebar_prefs = prefs;
        self.sidebar_groups = parse_sidebar_groups(read(SIDEBAR_GROUPS_KEY).as_deref());
        self.sidebar_favorites_order = parse_favorite_order(read(FAVORITES_ORDER_KEY).as_deref());
        let mut hidden = HashMap::new();
        for item in SIDEBAR_VISIBILITY_ITEMS {
            let shown = crate::logic::thumbnail::parse_bool_setting(
                read(item.setting_key).as_deref(),
                true,
            );
            hidden.insert(item.id.to_owned(), !shown);
        }
        self.sidebar_hidden = hidden;
    }

    pub(super) fn flush_sidebar_width(&mut self, ui: &mut Ui<'_>) {
        let Some(due) = self.sidebar_width_due else {
            return;
        };
        if self.last_elapsed < due {
            ui.request_repaint_after(due - self.last_elapsed);
            return;
        }
        self.sidebar_width_due = None;
        let Some(width) = self.sidebar_width_pending.take() else {
            return;
        };
        let mut prefs = self.sidebar_prefs.clone();
        prefs.width = width;
        self.write_setting(SIDEBAR_PREFS_KEY, &serialize_prefs(&prefs));
    }

    pub(super) fn sidebar(&mut self, ui: &mut Ui<'_>) {
        let theme = ui.theme();
        let home = self.home_dir.clone();
        let active_pool = self.window.active_pool;
        let prefs = self.sidebar_prefs.clone();
        let hidden = self.sidebar_hidden.clone();
        let groups = self.sidebar_groups.clone();
        // 常用位置顺序随 `settings_version` 刷新到缓存，这里每帧直接读，不再查 SQLite。
        let order = self.sidebar_favorites_order.clone();
        let mut pins = prefs.pins.clone();
        let home_label = Path::new(&home)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| tr0("sidebar.home"));
        for token in &order {
            if is_pin_token(token) {
                let path = pin_path_from_token(token).to_owned();
                if !pins.iter().any(|existing| existing == &path) {
                    pins.push(path);
                }
            }
        }
        let favorite_order = merge_favorite_order(&order, &pins);
        let mut favorite_items: Vec<(String, String, String, &'static str)> = vec![(
            "workbench".to_owned(),
            HOME_PATH.to_owned(),
            tr0("sidebar.workbench"),
            "stopwatch",
        )];
        for token in &favorite_order {
            if is_pin_token(token) {
                let path = pin_path_from_token(token).to_owned();
                let label = crate::logic::sidebar::folder_name(&path);
                favorite_items.push((token.clone(), path, label, "folder"));
                continue;
            }
            let (path, label, icon, always) = match token.as_str() {
                "trash" => (TRASH_PATH.to_owned(), tr0("sidebar.trash"), "trash", true),
                "home" => (home.clone(), home_label.clone(), "home", true),
                "applications" => (
                    APPLICATIONS_PATH.to_owned(),
                    tr0("sidebar.applications"),
                    "layout-dashboard",
                    true,
                ),
                "desktop" => (
                    Path::new(&home)
                        .join("Desktop")
                        .to_string_lossy()
                        .into_owned(),
                    tr0("sidebar.desktop"),
                    "monitor",
                    true,
                ),
                "documents" => (
                    Path::new(&home)
                        .join("Documents")
                        .to_string_lossy()
                        .into_owned(),
                    tr0("sidebar.documents"),
                    "file-text",
                    true,
                ),
                "downloads" => (
                    Path::new(&home)
                        .join("Downloads")
                        .to_string_lossy()
                        .into_owned(),
                    tr0("sidebar.downloads"),
                    "download",
                    true,
                ),
                "pictures" => (
                    Path::new(&home)
                        .join("Pictures")
                        .to_string_lossy()
                        .into_owned(),
                    tr0("sidebar.pictures"),
                    "picture",
                    false,
                ),
                "music" => (
                    Path::new(&home)
                        .join("Music")
                        .to_string_lossy()
                        .into_owned(),
                    tr0("sidebar.music"),
                    "music",
                    false,
                ),
                "movies" => (
                    Path::new(&home)
                        .join("Movies")
                        .to_string_lossy()
                        .into_owned(),
                    tr0("sidebar.movies"),
                    "film",
                    false,
                ),
                _ => continue,
            };
            if hidden.get(token).copied().unwrap_or(false) {
                continue;
            }
            if !always && !Path::new(&path).exists() {
                continue;
            }
            favorite_items.push((token.clone(), path, label, icon));
        }
        let mut disks: Vec<contracts::DiskInfo> = Vec::new();
        for disk in self.home.disks.iter().chain(self.tools.disks.iter()) {
            if disk.path.is_empty() || disk.path == "/" {
                continue;
            }
            if disks.iter().any(|existing| existing.path == disk.path) {
                continue;
            }
            disks.push(disk.clone());
        }
        let mounts = self.network.mounts.clone();
        // 网络挂载只在「磁盘」组的挂载小节显示，磁盘列表不再重复列出同一个卷。
        disks.retain(|disk| !mounts.iter().any(|mount| mount.mount_point == disk.path));
        // 挂载的磁盘映像（dmg、iso 等）单独放进「挂载」分组，磁盘分组只留真实卷。
        let disk_images: Vec<contracts::DiskInfo> = disks
            .iter()
            .filter(|disk| disk.is_disk_image)
            .cloned()
            .collect();
        disks.retain(|disk| !disk.is_disk_image);
        let container_mounts = self.container_mounts.clone();
        // 容器挂载的虚拟卷只在「挂载」组显示，不在「磁盘」组重复出现。
        let disks =
            crate::logic::sidebar::drop_container_mount_disks(disks, &container_mounts, |disk| {
                disk.path.as_str()
            });
        let mut container_ejects: Vec<String> = Vec::new();
        // 云盘目录探测结果在首帧缓存一次（`probe_sidebar_clouds`），这里每帧直接读。
        let clouds = self.sidebar_clouds.clone();
        let cloud_aliases = self.sidebar_cloud_aliases.clone();
        let tags: Vec<contracts::Tag> = if self.home.tags.is_empty() {
            self.tags_cache.clone()
        } else {
            self.home.tags.clone()
        };
        let current_path = self.window.panes[active_pool].path.clone();
        let current_tag = if self.window.workspace.is_none() {
            if let Some(id) = tag_id_from_path(&current_path) {
                Some(id.to_owned())
            } else if current_path == HOME_PATH {
                Some(self.home.collection_key.clone()).filter(|key| !key.is_empty())
            } else {
                None
            }
        } else {
            None
        };
        let mut current = current_path.clone();
        let mut location_matches: Vec<(String, String)> = Vec::new();
        for disk in disks.iter().chain(disk_images.iter()) {
            location_matches.push((disk.path.clone(), disk.path.clone()));
        }
        for (path, _) in &clouds {
            location_matches.push((path.clone(), path.clone()));
        }
        for (target, root) in &cloud_aliases {
            location_matches.push((target.clone(), root.clone()));
        }
        for mount in &mounts {
            location_matches.push((mount.mount_point.clone(), mount.mount_point.clone()));
        }
        for mount in &container_mounts {
            if let Some(path) = &mount.path {
                location_matches.push((path.clone(), path.clone()));
            }
        }
        let exact_path_item = favorite_items
            .iter()
            .any(|(_, path, _, _)| super::navigate::resolve_dir_path(path.clone()) == current_path)
            || groups.iter().any(|group| {
                group
                    .paths
                    .iter()
                    .any(|path| super::navigate::resolve_dir_path(path.clone()) == current_path)
            });
        // 工作台页面打开时路径项不参与选中，避免页面项和上次目录同时高亮。
        let mut selected_path = if self.window.workspace.is_some() {
            String::new()
        } else if exact_path_item {
            current.clone()
        } else {
            location_highlight(&current_path, &location_matches)
                .map(str::to_owned)
                .unwrap_or_else(|| current.clone())
        };
        let initial_selected_path = selected_path.clone();
        let mut force_navigate = false;
        let mut tag_clicked = false;
        let mut selected_tag = current_tag.clone();
        let mut favorite_drops: Vec<(String, bool, DragPaths)> = Vec::new();
        let mut favorite_reorders: Vec<(String, String, bool)> = Vec::new();
        let mut unpin_requests: Vec<String> = Vec::new();
        let mut eject_requests: Vec<String> = Vec::new();
        let mut workspace_current = self.window.workspace;
        let mount_icons = self.mount_icons.clone();
        let mut unmount_request: Option<MountInfo> = None;
        let mut leave_for_favorite = false;
        let mut open_settings_requested = false;
        let mut collapse_updates: Vec<(String, bool)> = Vec::new();
        let collapsed = prefs.collapsed.clone();
        let mut sidebar_theme = theme;
        sidebar_theme.row_height = (theme.font_size + 13.0).max(26.0);
        // 选中/悬停底色用强调色与背景混合，避免与侧栏卡片底色相同导致看不见。
        sidebar_theme.muted = theme.accent.mix(theme.background, 0.78);
        ui.with_theme(sidebar_theme, |ui| {
            ui.column()
                .w_fill()
                .h_fill()
                .p(8)
                .ml(8)
                .my(8)
                .mr(2)
                .rounded_lg()
                .gap(2)
                .bg(theme.muted.alpha(0.45))
                .children(|ui| {
                    ui.scroll().fill().children(|ui| {
                        ui.column().w_fill().gap(2).children(|ui| {
                            let initial = !collapsed.get("favorites").copied().unwrap_or(false);
                            let mut open = initial;
                            sidebar_section(ui, tr0("sidebar.favorites"), &mut open, |ui| {
                                for (token, path, label, icon) in &favorite_items {
                                    let pinned = is_pin_token(token);
                                    let draggable = token != "workbench";
                                    let value = super::navigate::resolve_dir_path(path.clone());
                                    ui.stack().w_fill().children(|ui| {
                                        let mut unpin_clicked = false;
                                        let glyph = glyph_for(ui, icon, theme.font_size + 3.0);
                                        let response = if pinned {
                                            let unpin_icon = glyph_for_color(
                                                ui,
                                                "pin-off",
                                                theme.muted_foreground,
                                                14.0,
                                            );
                                            let item = ui
                                                .sidebar_item(
                                                    &mut selected_path,
                                                    value,
                                                    label.as_str(),
                                                )
                                                .icon(glyph)
                                                .action(
                                                    unpin_icon,
                                                    tr0("sidebar.unpin"),
                                                    &mut unpin_clicked,
                                                )
                                                .response();
                                            if item.clicked() {
                                                force_navigate = true;
                                                leave_for_favorite = true;
                                            }
                                            item
                                        } else {
                                            let item = ui
                                                .sidebar_item(
                                                    &mut selected_path,
                                                    value,
                                                    label.as_str(),
                                                )
                                                .icon(glyph)
                                                .response();
                                            if item.clicked() {
                                                force_navigate = true;
                                                leave_for_favorite = true;
                                            }
                                            item
                                        };
                                        if unpin_clicked {
                                            unpin_requests.push(path.clone());
                                        }
                                        if draggable {
                                            ui.drag_source(&response, || FavoriteDrag {
                                                token: token.clone(),
                                                label: label.clone(),
                                                icon: if pinned { "folder" } else { icon }
                                                    .to_owned(),
                                            });
                                        }
                                        // 每一行（包括工作台）都可作为拖动目标，首尾行也画插入线。
                                        let mut after_opt = None;
                                        let reorder_payload = {
                                            let mut reorder =
                                                ui.drop_target::<FavoriteDrag>(&response);
                                            if let Some((_, ry)) = reorder.pointer_relative() {
                                                after_opt = Some(ry >= 0.5);
                                            }
                                            reorder.drop()
                                        };
                                        let pin_payload = {
                                            let mut pin_target =
                                                ui.drop_target::<DragPaths>(&response);
                                            if after_opt.is_none() {
                                                if let Some((_, ry)) = pin_target.pointer_relative()
                                                {
                                                    after_opt = Some(ry >= 0.5);
                                                }
                                            }
                                            pin_target.drop()
                                        };
                                        let Some(after) = after_opt else {
                                            return;
                                        };
                                        // 拖到自己所在行时不画插入线（原前端同样忽略）。
                                        if reorder_payload
                                            .as_ref()
                                            .is_some_and(|payload| &payload.token == token)
                                        {
                                            return;
                                        }
                                        // 落在行的上半段插到该行之前，下半段插到之后；首行上半段与末行下半段
                                        // 自然覆盖列表最上方、最下方两个边界。
                                        let bar = ui
                                            .row()
                                            .absolute()
                                            .left(8.0)
                                            .right(8.0)
                                            .h(2.0)
                                            .rounded(1.0)
                                            .bg(theme.accent);
                                        if after {
                                            bar.bottom(-2.0).children(|_| {});
                                        } else {
                                            bar.top(-2.0).children(|_| {});
                                        }
                                        if let Some(payload) = reorder_payload {
                                            favorite_reorders.push((
                                                payload.token.clone(),
                                                token.clone(),
                                                after,
                                            ));
                                        } else if let Some(payload) = pin_payload {
                                            favorite_drops.push((token.clone(), after, payload));
                                        }
                                    });
                                }
                            });
                            if open != initial {
                                collapse_updates.push(("favorites".to_owned(), open));
                            }

                            let initial = !collapsed.get("locations").copied().unwrap_or(false);
                            let mut open = initial;
                            sidebar_section(ui, tr0("sidebar.locations"), &mut open, |ui| {
                                // Macintosh HD 是必选项，固定显示，不受开关控制。
                                let icon = glyph_for(ui, "hard-drive", theme.font_size + 3.0);
                                let response = ui
                                    .sidebar_item(
                                        &mut selected_path,
                                        "/".to_owned(),
                                        tr0("sidebar.rootVolume"),
                                    )
                                    .icon(icon)
                                    .response();
                                if response.clicked() {
                                    force_navigate = true;
                                    leave_for_favorite = true;
                                }
                                for disk in &disks {
                                    // 侧栏「磁盘」里的卷（含外置卷/网络卷）统一走按路径缓存的原生图标，
                                    // 未命中或读取失败时回退通用硬盘图标。
                                    let icon = mount_icons
                                        .get(&disk.path)
                                        .cloned()
                                        .flatten()
                                        .map(cpui::IconSource::Bitmap)
                                        .unwrap_or_else(|| {
                                            glyph_for(ui, "hard-drive", theme.font_size + 3.0)
                                        });
                                    let eject_icon =
                                        glyph_for_color(ui, "eject", theme.muted_foreground, 14.0);
                                    let mut eject_clicked = false;
                                    let item = ui
                                        .sidebar_item(
                                            &mut selected_path,
                                            disk.path.clone(),
                                            disk.name.clone(),
                                        )
                                        .icon(icon);
                                    let item = if disk.can_eject {
                                        item.action(
                                            eject_icon,
                                            tr0("disk-eject"),
                                            &mut eject_clicked,
                                        )
                                    } else {
                                        item
                                    };
                                    let response = item.response();
                                    if eject_clicked {
                                        eject_requests.push(disk.path.clone());
                                    }
                                    if response.clicked() {
                                        force_navigate = true;
                                        leave_for_favorite = true;
                                    }
                                }
                                for (path, label) in &clouds {
                                    let icon = glyph_for(ui, "cloud", theme.font_size + 3.0);
                                    let response = ui
                                        .sidebar_item(
                                            &mut selected_path,
                                            path.clone(),
                                            label.as_str(),
                                        )
                                        .icon(icon)
                                        .response();
                                    if response.clicked() {
                                        force_navigate = true;
                                        leave_for_favorite = true;
                                    }
                                }
                                if !mounts.is_empty() {
                                    ui.row().w_fill().px(8).pt(4).children(|ui| {
                                        ui.text(tr0("network.mounts"))
                                            .text_sm()
                                            .font_semibold()
                                            .muted();
                                    });
                                    for mount in &mounts {
                                        let mount_icon = mount_icons
                                            .get(&mount.mount_point)
                                            .cloned()
                                            .flatten()
                                            .map(cpui::IconSource::Bitmap)
                                            .unwrap_or_else(|| {
                                                glyph_for(ui, "cloud", theme.font_size + 3.0)
                                            });
                                        let eject_icon = glyph_for_color(
                                            ui,
                                            "eject",
                                            theme.muted_foreground,
                                            14.0,
                                        );
                                        let mut disconnect_clicked = false;
                                        let response = ui
                                            .sidebar_item(
                                                &mut selected_path,
                                                mount.mount_point.clone(),
                                                mount.mount_point.clone(),
                                            )
                                            .icon(mount_icon)
                                            .action(
                                                eject_icon,
                                                tr0("network.disconnect"),
                                                &mut disconnect_clicked,
                                            )
                                            .response();
                                        if disconnect_clicked {
                                            unmount_request = Some(mount.clone());
                                        }
                                        if response.clicked() {
                                            force_navigate = true;
                                            leave_for_favorite = true;
                                        }
                                    }
                                }
                                // 网络页归在「磁盘」组底部：它管理的是系统挂载的卷，不是工作台功能。
                                let network = glyph_for(ui, "network", theme.font_size + 3.0);
                                ui.sidebar_item(
                                    &mut workspace_current,
                                    Some(WorkspacePage::Network),
                                    tr0("sidebar.network"),
                                )
                                .icon(network);
                            });
                            if open != initial {
                                collapse_updates.push(("locations".to_owned(), open));
                            }

                            // 没有挂载项时整组不显示；有镜像或容器运行时挂载时才出现。
                            if !disk_images.is_empty() || !container_mounts.is_empty() {
                                let initial = !collapsed.get("mounts").copied().unwrap_or(false);
                                let mut open = initial;
                                sidebar_section(ui, tr0("sidebar.mounts"), &mut open, |ui| {
                                    for disk in &disk_images {
                                        let icon = glyph_for(ui, "disc", theme.font_size + 3.0);
                                        let eject_icon = glyph_for_color(
                                            ui,
                                            "eject",
                                            theme.muted_foreground,
                                            14.0,
                                        );
                                        let mut eject_clicked = false;
                                        let response = ui
                                            .sidebar_item(
                                                &mut selected_path,
                                                disk.path.clone(),
                                                disk.name.clone(),
                                            )
                                            .icon(icon)
                                            .action(
                                                eject_icon,
                                                tr0("disk-eject"),
                                                &mut eject_clicked,
                                            )
                                            .response();
                                        if eject_clicked {
                                            eject_requests.push(disk.path.clone());
                                        }
                                        if response.clicked() {
                                            force_navigate = true;
                                            leave_for_favorite = true;
                                        }
                                    }
                                    for mount in &container_mounts {
                                        let icon = glyph_for(ui, "monitor", theme.font_size + 3.0);
                                        let eject_icon = glyph_for_color(
                                            ui,
                                            "eject",
                                            theme.muted_foreground,
                                            14.0,
                                        );
                                        let mut eject_clicked = false;
                                        let value = mount
                                            .path
                                            .clone()
                                            .unwrap_or_else(|| format!("container:{}", mount.app));
                                        let response = ui
                                            .sidebar_item(
                                                &mut selected_path,
                                                value,
                                                mount.name.as_str(),
                                            )
                                            .icon(icon)
                                            .action(
                                                eject_icon,
                                                tr0("disk-eject"),
                                                &mut eject_clicked,
                                            )
                                            .response();
                                        if eject_clicked {
                                            container_ejects.push(mount.app.clone());
                                        }
                                        if response.clicked() {
                                            force_navigate = true;
                                            leave_for_favorite = true;
                                        }
                                    }
                                });
                                if open != initial {
                                    collapse_updates.push(("mounts".to_owned(), open));
                                }
                            }

                            let initial = !collapsed.get("workspaces").copied().unwrap_or(false);
                            let mut open = initial;
                            sidebar_section(ui, tr0("sidebar.workspaces"), &mut open, |ui| {
                                let inbox = glyph_for(ui, "inbox", theme.font_size + 3.0);
                                ui.sidebar_item(
                                    &mut workspace_current,
                                    Some(WorkspacePage::Delivery),
                                    tr0("ui.552"),
                                )
                                .icon(inbox);
                                let tools = glyph_for(ui, "grid", theme.font_size + 3.0);
                                ui.sidebar_item(
                                    &mut workspace_current,
                                    Some(WorkspacePage::Tools),
                                    tr0("toolbar.more.tools"),
                                )
                                .icon(tools);
                            });
                            if open != initial {
                                collapse_updates.push(("workspaces".to_owned(), open));
                            }

                            let initial = !collapsed.get("tags").copied().unwrap_or(false);
                            let mut open = initial;
                            sidebar_section(ui, tr0("sidebar.tags"), &mut open, |ui| {
                                if tags.is_empty() {
                                    ui.row().w_fill().px(8).py(4).children(|ui| {
                                        ui.text(tr0("sidebar.emptyTags")).text_sm().muted();
                                    });
                                } else {
                                    for tag in &tags {
                                        let icon = glyph_for(ui, "tag", theme.font_size + 3.0);
                                        let response = ui
                                            .sidebar_item(
                                                &mut selected_tag,
                                                Some(tag.id.clone()),
                                                tag.name.clone(),
                                            )
                                            .icon(icon)
                                            .response();
                                        if response.clicked() {
                                            current = tag_path(&tag.id);
                                            tag_clicked = true;
                                            leave_for_favorite = true;
                                        }
                                    }
                                }
                            });
                            if open != initial {
                                collapse_updates.push(("tags".to_owned(), open));
                            }

                            for group in &groups {
                                let section_id = format!("group:{}", group.id);
                                let initial = !collapsed.get(&section_id).copied().unwrap_or(false);
                                let mut open = initial;
                                sidebar_section(ui, group.name.clone(), &mut open, |ui| {
                                    for path in &group.paths {
                                        let label = crate::logic::sidebar::folder_name(path);
                                        let icon = glyph_for(ui, "folder", theme.font_size + 3.0);
                                        let value = super::navigate::resolve_dir_path(path.clone());
                                        let response = ui
                                            .sidebar_item(&mut selected_path, value, label)
                                            .icon(icon)
                                            .response();
                                        if response.clicked() {
                                            force_navigate = true;
                                            leave_for_favorite = true;
                                        }
                                    }
                                });
                                if open != initial {
                                    collapse_updates.push((section_id, open));
                                }
                            }
                        });
                    });
                    ui.separator();
                    ui.column().w_fill().pt(4).gap(2).children(|ui| {
                        let mut settings_current: Option<&str> = None;
                        let settings_icon = glyph_for(ui, "settings", theme.font_size + 3.0);
                        if ui
                            .sidebar_item(
                                &mut settings_current,
                                Some("settings"),
                                tr0("sidebar.settings"),
                            )
                            .icon(settings_icon)
                            .response()
                            .clicked()
                        {
                            open_settings_requested = true;
                        }
                    });
                });
        });
        if (force_navigate && !tag_clicked) || selected_path != initial_selected_path {
            current = selected_path;
        }
        for (source, target, after) in favorite_reorders {
            self.apply_favorite_reorder(&source, &target, after);
        }
        for (token, after, payload) in favorite_drops {
            self.apply_favorite_drop(&token, after, payload);
        }
        for path in unpin_requests {
            self.toggle_pin(&path);
        }
        for path in eject_requests {
            self.spawn_disk_eject(path);
        }
        for app in container_ejects {
            std::thread::spawn(move || crate::logic::sidebar::quit_container_runtime(&app));
        }
        if let Some(mount) = unmount_request {
            self.network.unmount_confirm = Some(mount);
        }
        if workspace_current != self.window.workspace {
            self.window.workspace = workspace_current;
        }
        if selected_tag != current_tag {
            self.home.collection_key = selected_tag.clone().unwrap_or_default();
        }
        if !collapse_updates.is_empty() {
            for (id, open) in collapse_updates {
                self.sidebar_prefs.collapsed.insert(id, !open);
            }
            let serialized = serialize_prefs(&self.sidebar_prefs);
            self.write_setting(SIDEBAR_PREFS_KEY, &serialized);
        }
        if current != self.window.panes[active_pool].path {
            self.leave_workspace();
            self.navigate(active_pool, current);
        } else if leave_for_favorite {
            self.leave_workspace();
        }
        if open_settings_requested {
            self.open_settings(ui);
        }
    }
}

impl FinderApp {
    pub(super) fn render_batch_rename_dialog(&mut self, ui: &mut Ui<'_>) {
        self.modal_open = true;
        self.window.popup_open = true;
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let key = dialog.key();
        if !self.dialog_open {
            ui.open_dialog(key);
            self.dialog_open = true;
        }
        let outcome = crate::batch_rename_ui::render(ui, key, &mut dialog);
        if outcome.cancel {
            self.dialog_open = false;
            self.dialog_op = None;
            ui.close_dialog(key);
            return;
        }
        self.dialog = Some(dialog);
        if outcome.changed {
            let delay = Duration::from_millis(150);
            if let Some(ActiveDialog::BatchRename { preview_due, .. }) = self.dialog.as_mut() {
                *preview_due = Some(ui.elapsed() + delay);
            }
            ui.request_repaint_after(delay);
        }
        if outcome.save_preset {
            self.save_batch_preset();
        }
        if let Some(name) = outcome.load_preset {
            self.load_batch_preset(&name);
        }
        if let Some(name) = outcome.delete_preset {
            self.delete_batch_preset(name);
        }
        if outcome.execute {
            self.execute_batch_rename_dialog();
        }
    }

    pub(super) fn render_tag_dialogs(&mut self, ui: &mut Ui<'_>) {
        self.modal_open = true;
        self.window.popup_open = true;
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let key = dialog.key();
        if !self.dialog_open {
            ui.open_dialog(key);
            self.dialog_open = true;
        }
        let mut cancel = false;
        let mut submit = false;
        let mut toggles: Vec<(Vec<String>, String)> = Vec::new();
        match &mut dialog {
            ActiveDialog::NewTag { name } => {
                ui.dialog(key).title(tr0("ui.321")).children(|ui| {
                    let resp = ui
                        .text_input(name)
                        .autofocus()
                        .placeholder(tr0("ui.321"))
                        .response();
                    if resp.submitted() {
                        submit = true;
                    }
                    ui.row().w_fill().gap(8).justify_end().children(|ui| {
                        if ui.button(tr0("dialog.cancel")).small().ghost().clicked() {
                            cancel = true;
                        }
                        if ui
                            .button(tr0("collections.create"))
                            .small()
                            .primary()
                            .clicked()
                        {
                            submit = true;
                        }
                    });
                });
            }
            ActiveDialog::TagEditor { paths } => {
                let tags = self.tags_cache.clone();
                let path_tags = self.path_tags.clone();
                ui.dialog(key).title(tr0("ui.322")).children(|ui| {
                    if tags.is_empty() {
                        ui.text(tr0("tags.empty")).text_sm().muted();
                    }
                    for tag in &tags {
                        let checked = paths.iter().all(|path| {
                            path_tags
                                .get(path)
                                .map(|list| list.iter().any(|item| item.id == tag.id))
                                .unwrap_or(false)
                        });
                        let mut flag = checked;
                        if ui.checkbox(&mut flag, &tag.name).changed() {
                            toggles.push((paths.clone(), tag.id.clone()));
                        }
                    }
                    ui.row().w_fill().gap(8).justify_end().children(|ui| {
                        if ui.button(tr0("dialog.cancel")).small().ghost().clicked() {
                            cancel = true;
                        }
                    });
                });
            }
            _ => {}
        }
        if ui.dialog_dismissed(key) {
            cancel = true;
        }
        if cancel {
            self.dialog_open = false;
            self.dialog_op = None;
            ui.close_dialog(key);
            return;
        }
        if submit {
            if let ActiveDialog::NewTag { name } = &dialog {
                let trimmed = name.trim().to_owned();
                if !trimmed.is_empty() {
                    let pool = self.window.active_pool;
                    let paths = self.selected_in_order(pool);
                    self.dialog = Some(dialog);
                    self.spawn_create_tag(trimmed, paths);
                    return;
                }
            }
        }
        self.dialog = Some(dialog);
        for (paths, tag_id) in toggles {
            self.spawn_toggle_tag(paths, tag_id);
        }
    }
}

impl FinderApp {
    /// 退出应用的确认框：确认后调用 `ui.quit()`，取消或按 Esc 关闭。
    pub(super) fn render_quit_confirm(&mut self, ui: &mut Ui<'_>) {
        if !self.quit_confirm_open {
            return;
        }
        const KEY: &str = "finder-quit-confirm";
        self.modal_open = true;
        self.window.popup_open = true;
        if !self.quit_dialog_open {
            ui.open_dialog(KEY);
            self.quit_dialog_open = true;
        }
        let confirmed = ui
            .alert_dialog(KEY, tr0("dialog.quit-title"))
            .description(tr0("dialog.quit-description"))
            .cancel(tr0("dialog.cancel"))
            .confirm(tr0("dialog.quit-confirm"))
            .confirmed();
        let dismissed = ui.dialog_dismissed(KEY);
        if confirmed || dismissed {
            ui.close_dialog(KEY);
            self.quit_confirm_open = false;
            self.quit_dialog_open = false;
        }
        if confirmed {
            ui.quit();
        }
    }

    pub(super) fn render_dialogs(&mut self, ui: &mut Ui<'_>) {
        if self.home.script_dialog_path.is_some() {
            self.render_script_dialog(ui);
            return;
        }
        self.render_delivery_dialogs(ui);
        self.render_network_dialogs(ui);
        if matches!(self.dialog, Some(ActiveDialog::BatchRename { .. })) {
            self.render_batch_rename_dialog(ui);
            return;
        }
        if matches!(
            self.dialog,
            Some(ActiveDialog::NewTag { .. }) | Some(ActiveDialog::TagEditor { .. })
        ) {
            self.render_tag_dialogs(ui);
            return;
        }
        let Some(dialog) = self.dialog.clone() else {
            return;
        };
        self.modal_open = true;
        self.window.popup_open = true;
        let key = dialog.key();
        if !self.dialog_open {
            ui.open_dialog(key);
            self.dialog_open = true;
        }
        match dialog {
            ActiveDialog::NewFolder { parent } => {
                let mut submit = false;
                let mut cancel = false;
                ui.dialog(key)
                    .title(tr0("tasks.literal.032"))
                    .children(|ui| {
                        let resp = ui
                            .text_input(&mut self.input_buffers.new_folder)
                            .autofocus()
                            .placeholder(tr0("archive.new_folder_name"))
                            .response();
                        if resp.submitted() {
                            submit = true;
                        }
                        if let Some(error) = &self.input_buffers.error {
                            ui.alert(error.clone());
                        }
                        ui.row().w_fill().gap(8).justify_end().children(|ui| {
                            if ui.button(tr0("dialog.cancel")).small().ghost().clicked() {
                                cancel = true;
                            }
                            if ui
                                .button(tr0("collections.create"))
                                .small()
                                .primary()
                                .clicked()
                            {
                                submit = true;
                            }
                        });
                    });
                if ui.dialog_dismissed(key) {
                    cancel = true;
                }
                if cancel {
                    self.close_dialog_state();
                    ui.close_dialog(key);
                } else if submit {
                    let name = self.input_buffers.new_folder.trim().to_owned();
                    if name.is_empty() {
                        self.input_buffers.error = Some(tr0("archive.new_folder_name"));
                        return;
                    }
                    self.input_buffers.error = None;
                    let op_id = self.spawn_op(OpKind::CreateFolder, move |services| {
                        services.create_folder(parent, name).map(|path| OpReport {
                            completed: vec![path],
                            ..OpReport::default()
                        })
                    });
                    self.dialog_op = Some(op_id);
                }
            }
            ActiveDialog::Rename { pool, paths } => {
                let multi = paths.len() > 1;
                let title = if multi {
                    tr("ui.349", &[paths.len().to_string()])
                } else {
                    tr0("ui.325")
                };
                let mut submit = false;
                let mut cancel = false;
                ui.dialog(key).title(title).children(|ui| {
                    let resp = ui
                        .text_input(&mut self.input_buffers.rename)
                        .autofocus()
                        .response();
                    if self.input_buffers.focus_pending {
                        ui.focus(&resp);
                        let len = if multi {
                            self.input_buffers.rename.len()
                        } else {
                            stem_len(&self.input_buffers.rename)
                        };
                        ui.select_text(&resp, 0..len);
                        if resp.focused() {
                            self.input_buffers.focus_pending = false;
                        }
                    }
                    if resp.submitted() {
                        submit = true;
                    }
                    if let Some(error) = &self.input_buffers.error {
                        ui.alert(error.clone());
                    }
                    ui.row().w_fill().gap(8).justify_end().children(|ui| {
                        if ui.button(tr0("dialog.cancel")).small().ghost().clicked() {
                            cancel = true;
                        }
                        if ui.button(tr0("ui.325")).small().primary().clicked() {
                            submit = true;
                        }
                    });
                });
                if ui.dialog_dismissed(key) {
                    cancel = true;
                }
                if cancel {
                    self.close_dialog_state();
                    ui.close_dialog(key);
                } else if submit {
                    let new_name = self.input_buffers.rename.trim().to_owned();
                    if new_name.is_empty() {
                        self.input_buffers.error = Some(tr0("ui.325"));
                        return;
                    }
                    self.input_buffers.error = None;
                    if multi {
                        let Some(request) = self.multi_rename_request(pool, &paths, &new_name)
                        else {
                            self.close_dialog_state();
                            ui.close_dialog(key);
                            return;
                        };
                        let op_id = self.spawn_op(OpKind::Rename, move |services| {
                            let plan = services.preview_batch_rename(request.clone())?;
                            if !plan.can_execute {
                                let reason = plan
                                    .items
                                    .iter()
                                    .find(|item| item.has_error || item.has_conflict)
                                    .map(|item| item.error_reason.clone())
                                    .filter(|reason| !reason.is_empty())
                                    .unwrap_or_else(|| tr0("batchRename.error"));
                                return Err(AppError::new(ErrorCode::InvalidPath, reason));
                            }
                            let mut report = services.execute_batch_rename(request)?;
                            report.completed = report
                                .pairs
                                .iter()
                                .map(|pair| pair.target.clone())
                                .collect();
                            Ok(report)
                        });
                        self.dialog_op = Some(op_id);
                    } else {
                        let Some(path) = paths.first().cloned() else {
                            self.close_dialog_state();
                            return;
                        };
                        let op_id = self.spawn_op(OpKind::Rename, move |services| {
                            services.rename_entry(path, new_name).map(|path| OpReport {
                                completed: vec![path],
                                ..OpReport::default()
                            })
                        });
                        self.dialog_op = Some(op_id);
                    }
                }
            }
            ActiveDialog::Confirm {
                title_key,
                body,
                confirm_key,
                danger,
                action,
            } => {
                let alert = ui
                    .alert_dialog(key, tr0(&title_key))
                    .description(body)
                    .cancel(tr0("dialog.cancel"))
                    .confirm(tr0(&confirm_key));
                let alert = if danger { alert.danger() } else { alert };
                let confirmed = alert.confirmed();
                let dismissed = ui.dialog_dismissed(key);
                if confirmed {
                    self.close_dialog_state();
                    ui.close_dialog(key);
                    let pool = self.window.active_pool;
                    let paths = self.selected_in_order(pool);
                    self.execute_file_action(action, paths);
                } else if dismissed {
                    self.close_dialog_state();
                }
            }
            ActiveDialog::Conflict {
                dest_dir,
                sources,
                conflicts,
                choices: initial_choices,
                apply_to_remaining: initial_apply,
                mode,
            } => {
                let mut choices = initial_choices.clone();
                let mut apply_to_remaining = initial_apply;
                let mut changed = false;
                let mut confirm = false;
                let mut cancel = false;
                let options: Vec<(ConflictChoice, String)> = ConflictChoice::ALL
                    .iter()
                    .map(|choice| (*choice, tr0(choice.label_key())))
                    .collect();
                ui.dialog(key).title(tr0("conflict.title")).children(|ui| {
                    for (index, conflict) in conflicts.iter().enumerate() {
                        ui.row().gap(6).items_center().children(|ui| {
                            let name = trash::entry_display_name(conflict);
                            ui.text(name);
                            let picked = choices[index];
                            let mut next = picked;
                            if ui
                                .select(&mut next, &options)
                                .aria_label(conflict)
                                .changed()
                            {
                                choices[index] = next;
                                changed = true;
                            }
                        });
                    }
                    if ui
                        .checkbox(
                            &mut apply_to_remaining,
                            tr0("dialog.conflict.applyRemaining"),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                    ui.row().w_fill().gap(8).justify_end().children(|ui| {
                        if ui.button(tr0("dialog.cancel")).small().ghost().clicked() {
                            cancel = true;
                        }
                        if ui.button(tr0("ui.026")).small().primary().clicked() {
                            confirm = true;
                        }
                    });
                });
                if ui.dialog_dismissed(key) {
                    cancel = true;
                }
                if cancel {
                    self.close_dialog_state();
                    ui.close_dialog(key);
                } else if confirm {
                    self.close_dialog_state();
                    ui.close_dialog(key);
                    let overrides = conflict_overrides(&conflicts, &choices);
                    self.run_paste_with_overrides(
                        mode,
                        sources,
                        dest_dir,
                        ConflictAction::KeepBoth,
                        overrides,
                    );
                } else if changed {
                    if let Some(ActiveDialog::Conflict {
                        choices: slot_choices,
                        apply_to_remaining: slot_apply,
                        ..
                    }) = self.dialog.as_mut()
                    {
                        *slot_apply = apply_to_remaining;
                        // 勾了「应用到剩余项」时，用户最后一次改动的那项往后统一。
                        if apply_to_remaining {
                            let changed_index = choices
                                .iter()
                                .zip(slot_choices.iter())
                                .position(|(new, old)| new != old);
                            if let Some(index) = changed_index {
                                let chosen = choices[index];
                                apply_choice_to_rest(&mut choices, index, true);
                                choices[index] = chosen;
                            }
                        }
                        *slot_choices = choices;
                    }
                }
            }
            ActiveDialog::FolderAccess {
                paths,
                dest_dir,
                denied,
                force,
            } => {
                let path = denied.first().cloned().unwrap_or_else(|| dest_dir.clone());
                let alert = ui
                    .alert_dialog(key, tr0("drop.folder_access_title"))
                    .description(tr("drop.folder_access_message", &[path]))
                    .cancel(tr0("dialog.cancel"))
                    .confirm(tr0("drop.folder_access_continue"));
                let confirmed = alert.confirmed();
                let dismissed = ui.dialog_dismissed(key);
                if confirmed {
                    let op_id = self.next_op();
                    self.latest_op.insert(OpSlot::ExternalDrop, op_id);
                    let services = Arc::clone(&self.shared.services);
                    let sink = self.window_sink();
                    let retry_paths = paths.clone();
                    let _ = thread::Builder::new()
                        .name("finder-drop-access".into())
                        .spawn(move || {
                            let chosen = services.choose_folder().ok().flatten();
                            let needs_access = if chosen.is_some() {
                                Vec::new()
                            } else {
                                retry_paths.clone()
                            };
                            sink.send(AppEvent::ExternalDropChecked {
                                op_id,
                                paths: retry_paths,
                                dest_dir,
                                needs_access,
                                force,
                            });
                        });
                    self.dialog_op = Some(op_id);
                } else if dismissed {
                    self.close_dialog_state();
                    ui.close_dialog(key);
                }
            }
            ActiveDialog::LocalSend {
                paths,
                address,
                port,
                error,
            } => {
                let mut address = address.clone();
                let mut port = port.clone();
                let mut field_error = error.clone();
                let mut submit = false;
                let mut cancel = false;
                ui.dialog(key)
                    .title(tr0("localsend.send_by_ip"))
                    .children(|ui| {
                        let addr = ui
                            .text_input(&mut address)
                            .autofocus()
                            .placeholder("192.168.1.10")
                            .response();
                        if addr.submitted() {
                            submit = true;
                        }
                        ui.row().gap(8).items_center().children(|ui| {
                            ui.text(tr0("ui.497"));
                            let port_resp = ui.text_input(&mut port).response();
                            if port_resp.submitted() {
                                submit = true;
                            }
                        });
                        if let Some(message) = &field_error {
                            ui.alert(message.clone());
                        }
                        ui.row().w_fill().gap(8).justify_end().children(|ui| {
                            if ui.button(tr0("dialog.cancel")).small().ghost().clicked() {
                                cancel = true;
                            }
                            if ui.button(tr0("ui.026")).small().primary().clicked() {
                                submit = true;
                            }
                        });
                    });
                if ui.dialog_dismissed(key) {
                    cancel = true;
                }
                if cancel {
                    self.close_dialog_state();
                    ui.close_dialog(key);
                } else if submit {
                    let address = address.trim().to_owned();
                    let port_value: u16 = port.trim().parse().unwrap_or(0);
                    if address.is_empty() {
                        field_error = Some(tr0("localsend.invalid_ip"));
                    } else if port_value == 0 {
                        field_error = Some(tr0("ui.runtime.239"));
                    } else {
                        self.close_dialog_state();
                        ui.close_dialog(key);
                        let op_id = self.next_op();
                        let services = Arc::clone(&self.shared.services);
                        let sink = self.window_sink();
                        let _ = thread::Builder::new()
                            .name("finder-localsend".into())
                            .spawn(move || {
                                let result = services
                                    .localsend_connect(address, port_value)
                                    .and_then(|device| services.localsend_send(device, paths, None))
                                    .map(|_| OpReport::default());
                                sink.send(AppEvent::OpFinished {
                                    op_id,
                                    kind: OpKind::ShellAction,
                                    result,
                                });
                            });
                        return;
                    }
                    if let Some(ActiveDialog::LocalSend { error, .. }) = self.dialog.as_mut() {
                        *error = field_error.clone();
                    }
                    self.dialog = Some(ActiveDialog::LocalSend {
                        paths,
                        address,
                        port,
                        error: field_error,
                    });
                } else {
                    self.dialog = Some(ActiveDialog::LocalSend {
                        paths,
                        address,
                        port,
                        error: field_error,
                    });
                }
            }
            ActiveDialog::BatchRename { .. }
            | ActiveDialog::TagEditor { .. }
            | ActiveDialog::NewTag { .. } => {}
        }
    }

    /// 每个窗格底部的状态栏（原前端 `Pane.tsx` 的 `StatusBar`）：选中统计、详情与位置。
    pub(super) fn status_bar(
        ui: &mut Ui<'_>,
        pane: &PaneState,
        mounts: &[contracts::MountInfo],
        home_disks: &[contracts::DiskInfo],
        tools_disks: &[contracts::DiskInfo],
        storage_warning: Option<&str>,
        highlighted: bool,
    ) {
        let theme = ui.theme();
        // 底部状态栏与顶部工具条同底色：普通灰色，多窗格活动窗格用强调色淡底高亮，并带轮廓边框。
        let bar_bg = if highlighted {
            theme.accent.mix(theme.background, 0.86)
        } else {
            theme.muted
        };
        let total = pane.entries.len();
        let selected: Vec<SelectionEntry> = pane
            .selected_paths
            .iter()
            .filter_map(|path| pane.find_entry(path))
            .map(|entry| SelectionEntry {
                kind: entry.kind_str().to_owned(),
                size: entry.logic.size,
            })
            .collect();
        let text = match summarize_selection(total, &selected) {
            SelectionSummary::Total { count } => tr("ui.102", &[count.to_string()]),
            SelectionSummary::Selected { count, bytes } => {
                let mut text = tr("ui.103", &[count.to_string()]);
                let bytes = bytes.or_else(|| pane.selection_bytes.map(|bytes| bytes as f64));
                if let Some(bytes) = bytes {
                    text.push_str(" · ");
                    text.push_str(&crate::logic::format::format_size(bytes));
                }
                text
            }
        };
        // 详情：错误优先，其次加载中（与原版状态栏一致）。
        let detail: Option<(String, bool)> = if let Some(error) = pane.error.clone() {
            Some((error, true))
        } else if pane.loading {
            Some((tr0("status.loading"), false))
        } else {
            None
        };
        // 位置：网络挂载优先显示「远端 · 已连接」，否则显示所在卷的可用容量。
        struct MountRoot<'a>(&'a contracts::MountInfo);
        impl crate::logic::status::Root for MountRoot<'_> {
            fn root(&self) -> &str {
                &self.0.mount_point
            }
        }
        struct DiskRoot<'a>(&'a contracts::DiskInfo);
        impl crate::logic::status::Root for DiskRoot<'_> {
            fn root(&self) -> &str {
                &self.0.path
            }
        }
        let path = pane.path.clone();
        let mount_roots: Vec<MountRoot<'_>> = mounts.iter().map(MountRoot).collect();
        let location: Option<(String, Option<String>, bool)> = if let Some(mount) =
            crate::logic::status::match_root(&path, &mount_roots)
        {
            Some((
                format!("{} · {}", mount.0.remote, tr0("ui.106")),
                None,
                true,
            ))
        } else {
            let mut disk_roots: Vec<DiskRoot<'_>> = Vec::new();
            for disk in home_disks.iter().chain(tools_disks.iter()) {
                if !disk_roots
                    .iter()
                    .any(|existing| existing.0.path == disk.path)
                {
                    disk_roots.push(DiskRoot(disk));
                }
            }
            crate::logic::status::match_root(&path, &disk_roots).map(|disk| {
                let available = crate::logic::status::format_drive_size(disk.0.free_bytes as f64);
                let total = crate::logic::status::format_drive_size(disk.0.total_bytes as f64);
                (
                    tr("ui.104", std::slice::from_ref(&available)),
                    Some(tr("ui.105", &[available, total])),
                    false,
                )
            })
        };
        ui.row()
            .w_fill()
            .h(24)
            .px(14)
            .gap(10)
            .items_center()
            .bg(bar_bg)
            .border(1, theme.border)
            .children(|ui| {
                ui.text(text).text_size(theme.font_size_sm).muted();
                if let Some((message, is_error)) = detail {
                    if is_error {
                        ui.text(message)
                            .text_size(theme.font_size_sm)
                            .text_color(theme.danger);
                    } else {
                        ui.text(message).text_size(theme.font_size_sm).muted();
                    }
                }
                if let Some(warning) = storage_warning {
                    ui.text(warning)
                        .text_size(theme.font_size_sm)
                        .text_color(theme.warning);
                }
                ui.spacer();
                if let Some((label, tooltip, remote)) = location {
                    if remote {
                        ui.text("●")
                            .text_size(theme.font_size_sm)
                            .text_color(theme.accent);
                    }
                    let location_text = ui.text(label).text_size(theme.font_size_sm).muted();
                    if let Some(tooltip) = tooltip {
                        location_text.tooltip(tooltip);
                    }
                }
            });
    }
}

/// 侧栏可折叠分组：标题用比条目更小一号的半粗弱化文字，点击标题展开或收起内容。
pub(super) fn sidebar_section<R>(
    ui: &mut Ui<'_>,
    title: impl std::fmt::Display,
    open: &mut bool,
    children: impl FnOnce(&mut Ui<'_>) -> R,
) -> Option<R> {
    let theme = ui.theme();
    let chevron = if *open {
        "chevron-down"
    } else {
        "chevron-right"
    };
    // 分组标题做成小号弱化的「分组标签」，箭头比条目图标小一号。
    let arrow = (theme.font_size_sm - 2.0).max(8.0);
    let icon = glyph_for_color(ui, chevron, theme.muted_foreground, arrow);
    let ((), response) = ui
        .row()
        .w_fill()
        .items_center()
        .gap(4)
        .px(8)
        .pt(8)
        .pb(2)
        .children_with_response(|ui| {
            show_icon_decorative(ui, &icon, arrow);
            ui.text(title).text_sm().font_semibold().muted();
        });
    if response.clicked() {
        *open = !*open;
    }
    if *open {
        // 条目图标与分组标题文字左对齐（缩进箭头宽度加间距）。
        Some(ui.column().w_fill().pl(arrow + 4.0).children(children))
    } else {
        None
    }
}

pub(super) fn key_text(key: Key) -> String {
    match key {
        Key::Up => "ArrowUp".into(),
        Key::Down => "ArrowDown".into(),
        Key::Left => "ArrowLeft".into(),
        Key::Right => "ArrowRight".into(),
        Key::Enter => "Enter".into(),
        Key::Tab => "Tab".into(),
        Key::Space => " ".into(),
        Key::Backspace => "Backspace".into(),
        Key::Delete => "Delete".into(),
        Key::Home => "Home".into(),
        Key::End => "End".into(),
        Key::PageUp => "PageUp".into(),
        Key::PageDown => "PageDown".into(),
        Key::F1 => "F1".into(),
        Key::F2 => "F2".into(),
        Key::F3 => "F3".into(),
        Key::F4 => "F4".into(),
        Key::F5 => "F5".into(),
        Key::F6 => "F6".into(),
        Key::F7 => "F7".into(),
        Key::F8 => "F8".into(),
        Key::F9 => "F9".into(),
        Key::F10 => "F10".into(),
        Key::F11 => "F11".into(),
        Key::F12 => "F12".into(),
        Key::Escape => "Escape".into(),
        _ => String::new(),
    }
}

pub(super) fn key_code_text(code: KeyCode) -> String {
    match code {
        KeyCode::Char(ch) => ch.to_string(),
        KeyCode::Named(key) => key_text(key),
    }
}

/// 取走一个不带 Command/Control/Alt 组合的裸按键；被聚焦控件或弹层消费时不算。
pub(super) fn take_plain_key(ui: &mut Ui<'_>, key: Key) -> bool {
    let key_code = KeyCode::from(key);
    let modified = ui.input().shortcuts.iter().any(|shortcut| {
        shortcut.key == key_code && (shortcut.mods.cmd || shortcut.mods.ctrl || shortcut.mods.alt)
    });
    if modified || !ui.key_pressed(key) {
        return false;
    }
    ui.take_key(key)
}
