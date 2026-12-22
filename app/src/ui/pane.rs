use super::*;

impl FinderApp {
    pub(super) fn pane_area(&mut self, ui: &mut Ui<'_>) {
        self.sync_side_panel();
        let show_panel = self.side_panel.visible;
        let panel_width = clamp_side_panel_width(self.side_panel.width);
        let def = pane_layout_def(self.window.layout);
        let col_weights = def.column_weights.clone();
        let order = self.window.order.clone();
        let slots = def.slots.clone();
        let theme = ui.theme();
        // 原版 `.pane-layout.multi`：多窗格时四周留边、窗格间 8 像素间隙，单窗格用 1 像素间隙。
        // 外层底色用窗口背景：单窗格圆角外不再露出灰色边框色块。
        let multi = slots.len() > 1;
        let gap = if multi { 8.0 } else { 1.0 };
        // 窗格与左侧栏分割线、窗口另外三边留同样的间距。
        const OUTER_MARGIN: f32 = 8.0;
        let frame_bg = theme.background;
        if show_panel {
            let mode = self.side_panel.mode;
            let mut width_slot = panel_width;
            // 拖拽分隔符是顶层布局：第一栏为窗格，第二栏（右侧）为面板。
            ui.resizable(&mut width_slot)
                .size_second()
                .min(240.0)
                .max(560.0)
                .first(|ui| {
                    ui.column().fill().bg(frame_bg).children(|ui| {
                        ui.row()
                            .fill()
                            .overflow_hidden()
                            .gap(gap)
                            .ml(1.0)
                            .mr(OUTER_MARGIN)
                            .my(OUTER_MARGIN)
                            .children(|ui| {
                                for col in 0..def.columns {
                                    let weight = col_weights
                                        .as_ref()
                                        .and_then(|weights| weights.get(col as usize).copied())
                                        .unwrap_or(1)
                                        as f32;
                                    let mut column_slots: Vec<(usize, PaneSlot)> = slots
                                        .iter()
                                        .enumerate()
                                        .filter(|(_, slot)| slot.col == col)
                                        .map(|(index, slot)| (index, *slot))
                                        .collect();
                                    column_slots.sort_by_key(|(_, slot)| slot.row);
                                    let single = column_slots.len() == 1;
                                    ui.column()
                                        .h_fill()
                                        .w(Sizing::Grow(weight))
                                        .gap(gap)
                                        .children(|ui| {
                                            for (slot_index, slot) in column_slots {
                                                let pool = pane_pool_index(&order, slot_index);
                                                let height = if single {
                                                    Sizing::FILL
                                                } else {
                                                    Sizing::Grow(slot.row_span as f32)
                                                };
                                                // 外层用可裁剪的行包住：多窗格时窗格列才能按权重收窄，
                                                // 窗格内过宽的列像原版一样被裁掉，而不是把后面的窗格挤出窗口。
                                                ui.row()
                                                    .w_fill()
                                                    .h(height)
                                                    .overflow_hidden()
                                                    .when(multi, |row| row.rounded_lg())
                                                    .children(|ui| {
                                                        ui.column().w_fill().h_fill().children(
                                                            |ui| {
                                                                self.render_pane(ui, pool);
                                                            },
                                                        );
                                                    });
                                            }
                                        });
                                }
                            });
                    });
                })
                .second(|ui| match mode {
                    PanelMode::Preview => self.render_preview_panel(ui),
                    PanelMode::Info => self.render_info_panel(ui),
                });
            // 拖拽后的宽度钳制到范围内（resizable 内部已限制，这里兜底）。
            self.side_panel.width = clamp_side_panel_width(width_slot);
        } else {
            ui.column().fill().bg(frame_bg).children(|ui| {
                ui.row()
                    .fill()
                    .overflow_hidden()
                    .gap(gap)
                    .ml(1.0)
                    .mr(OUTER_MARGIN)
                    .my(OUTER_MARGIN)
                    .children(|ui| {
                        for col in 0..def.columns {
                            let weight = col_weights
                                .as_ref()
                                .and_then(|weights| weights.get(col as usize).copied())
                                .unwrap_or(1) as f32;
                            let mut column_slots: Vec<(usize, PaneSlot)> = slots
                                .iter()
                                .enumerate()
                                .filter(|(_, slot)| slot.col == col)
                                .map(|(index, slot)| (index, *slot))
                                .collect();
                            column_slots.sort_by_key(|(_, slot)| slot.row);
                            let single = column_slots.len() == 1;
                            ui.column()
                                .h_fill()
                                .w(Sizing::Grow(weight))
                                .gap(gap)
                                .children(|ui| {
                                    for (slot_index, slot) in column_slots {
                                        let pool = pane_pool_index(&order, slot_index);
                                        let height = if single {
                                            Sizing::FILL
                                        } else {
                                            Sizing::Grow(slot.row_span as f32)
                                        };
                                        ui.row()
                                            .w_fill()
                                            .h(height)
                                            .overflow_hidden()
                                            .when(multi, |row| row.rounded_lg())
                                            .children(|ui| {
                                                ui.column().w_fill().h_fill().children(|ui| {
                                                    self.render_pane(ui, pool);
                                                });
                                            });
                                    }
                                });
                        }
                    });
            });
        }
    }
}

impl FinderApp {
    pub(super) fn render_pane(&mut self, ui: &mut Ui<'_>, pool: usize) {
        if self.window.panes[pool].path == HOME_PATH {
            self.render_home_pane(ui, pool);
            return;
        }
        let active = self.window.active_pool == pool;
        // 多窗格时工具栏收紧间距，与原版 `.pane-layout.multi` 一致。
        let compact = self.window.order.len() > 1;
        let home_dir = self.home_dir.clone();
        let theme = ui.theme();
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis() as i64)
            .unwrap_or(0);
        let mut actions: Vec<PaneAction> = Vec::new();
        let mut pending: Vec<(String, ImageKind)> = Vec::new();
        let mut popup = false;
        let thumbnail_settings = self.thumbnail_settings.clone();
        let ctx_target = self
            .window
            .context_target
            .clone()
            .filter(|target| target.pool == pool);
        let cut_paths: HashSet<String> = if self.clipboard.mode == ClipMode::Cut {
            self.clipboard.paths.iter().cloned().collect()
        } else {
            HashSet::new()
        };
        let clipboard_has = !self.clipboard.is_empty();
        let selected_snapshot = self.selected_in_order(pool);
        let tags_cache = self.tags_cache.clone();
        let path_tags = self.path_tags.clone();
        let ratings = self.ratings.clone();
        let script_map = self.home.script_map.clone();
        // 右键菜单数据在进入 `pane` 可变借用前先拷出，供菜单闭包按快照渲染。
        let pinned_paths = self.pinned_paths.clone();
        let move_targets = self.context_move_targets.clone();
        let open_with_candidates = self.context_open_with.clone();
        let open_with_apps = self.context_open_with_apps.clone();
        let airdrop_available = self.airdrop_available;
        let localsend_available = self.localsend_available;
        let quicklook_ok = self.quicklook_ok();
        let panel_mode = self.side_panel.visible.then_some(self.side_panel.mode);
        // 「移动到…」的固定目标：侧栏固定的路径加三个常用目录，去掉当前父目录与自身/子目录。
        let move_destinations: Vec<(String, String)> = {
            let mut candidates: Vec<(String, String)> = Vec::with_capacity(move_targets.len() + 3);
            for pin in &move_targets {
                let label = pin
                    .rsplit('/')
                    .find(|part| !part.is_empty())
                    .unwrap_or(pin.as_str())
                    .to_owned();
                candidates.push((pin.clone(), label));
            }
            let home = home_dir.trim_end_matches('/');
            for (sub, key) in [
                ("Desktop", "sidebar.desktop"),
                ("Documents", "sidebar.documents"),
                ("Downloads", "sidebar.downloads"),
            ] {
                candidates.push((format!("{home}/{sub}"), tr0(key)));
            }
            let mut seen = HashSet::new();
            candidates.retain(|(dest, _)| seen.insert(dest.clone()));
            candidates.retain(|(dest, _)| can_move_to(&selected_snapshot, dest));
            candidates
        };
        let mut extras = ViewExtras {
            target_path: ctx_target.as_ref().and_then(|target| target.path.clone()),
            cut_paths,
            ..Default::default()
        };

        let storage_warning = {
            let degraded = self.shared.services.degraded_storages();
            if degraded.is_empty() {
                None
            } else {
                let names: Vec<&str> = degraded.iter().map(|item| item.storage).collect();
                Some(tr("storage-degraded", &[names.join(", ")]))
            }
        };
        let home_disks = &self.home.disks;
        let tools_disks = &self.tools.disks;
        let mounts = &self.network.mounts;
        let (_, root) = {
            let pane = &mut self.window.panes[pool];
            let images = &mut self.images;
            // 窗格整体圆角并裁剪：轮廓画在内容之上，活动窗格的高亮边缘连续不断。
            // 多窗格时每个窗格都画轮廓，仅活动窗格高亮；单窗格保持中性轮廓，不参与高亮。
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
                        &home_dir,
                        active,
                        panel_mode,
                        compact,
                    );
                    // 内容区套一层可横向裁剪的行：窗格列的最小宽度不被列表表头等固定宽度内容撑大，
                    // 多窗格时才能按权重收窄（过宽的列像原版一样被裁掉）。
                    ui.row().w_fill().h_fill().overflow_hidden().children(|ui| {
                        ui.column().w_fill().h_fill().children(|ui| {
                            if let Some(error) = &pane.error {
                                ui.row().w_fill().p(16).children(|ui| {
                                    ui.text(error).muted();
                                });
                                return;
                            }
                            if pane.entries.is_empty() {
                                if pane.loading {
                                    ui.column().fill().items_center().justify_center().children(
                                        |ui| {
                                            ui.spinner();
                                        },
                                    );
                                } else {
                                    let empty_icon = glyph_for(ui, "folder", 22.0);
                                    ui.empty(tr0("ui.084")).icon(empty_icon);
                                }
                                return;
                            }
                            let mut ctx = ViewCtx {
                                images,
                                pending: &mut pending,
                                actions: &mut actions,
                                now_ms,
                                thumbnail_settings: &thumbnail_settings,
                                device_pixel_ratio: ui.scale_factor() as f64,
                                icon_label_size: self.icon_label_size as f32,
                            };
                            if let Some(flat) = pane.pending_scroll {
                                if flat >= pane.flat_indices.len() {
                                    pane.pending_scroll = None;
                                }
                            }
                            views::render_with(ui, pane, &mut ctx, &mut extras);
                            let clicked = extras.clicked_target.take();
                            let menu_target = clicked
                                .as_ref()
                                .map(|(path, is_dir, _)| ContextTarget {
                                    pool,
                                    path: path.clone(),
                                    is_dir: *is_dir,
                                })
                                .or_else(|| ctx_target.clone());
                            let menu_resp =
                                clicked.as_ref().map(|(_, _, resp)| *resp).or_else(|| {
                                    ctx_target.as_ref().and_then(|target| {
                                        if target.path.is_some() {
                                            extras.response
                                        } else {
                                            extras.background_response
                                        }
                                    })
                                });
                            if let (Some(target), Some(resp)) = (menu_target, menu_resp) {
                                let in_trash = pane.path == TRASH_PATH;
                                let has_selection = !pane.selected_paths.is_empty();
                                let selected = &selected_snapshot;
                                ui.context_menu(&resp).children(|ui| {
                                    match &target.path {
                                        Some(path) => {
                                            let parent_is_current = parent_path(path) == pane.path;
                                            if in_trash {
                                                if ui.menu_item(tr0("trash.put_back")).clicked() {
                                                    actions.push(PaneAction::FileAction(
                                                        FileAction::PutBack,
                                                    ));
                                                }
                                                ui.menu_separator();
                                                if ui.menu_item(tr0("ui.358")).danger().clicked() {
                                                    actions.push(PaneAction::FileAction(
                                                        FileAction::DeletePermanent,
                                                    ));
                                                }
                                            } else {
                                                let is_bundle = target.is_dir
                                                    && path.to_lowercase().ends_with(".app");
                                                // 快捷行：重命名 / 复制 / 剪切 / 删除（对应旧前端 quickAction）。
                                                let rename_label = if selected.len() > 1 {
                                                    tr("ui.349", &[selected.len().to_string()])
                                                } else {
                                                    tr0("ui.325")
                                                };
                                                let ic_rename = glyph_for_color(
                                                    ui,
                                                    "rename",
                                                    theme.foreground,
                                                    14.0,
                                                );
                                                if ui
                                                    .menu_item(rename_label)
                                                    .icon(ic_rename)
                                                    .shortcut(Shortcut::parse("enter").unwrap())
                                                    .disabled(!has_selection)
                                                    .clicked()
                                                {
                                                    let action = if selected.len() > 1 {
                                                        FileAction::BatchRename
                                                    } else {
                                                        FileAction::Rename(Some(path.clone()))
                                                    };
                                                    actions.push(PaneAction::FileAction(action));
                                                }
                                                let ic_copy = glyph_for_color(
                                                    ui,
                                                    "copy",
                                                    theme.foreground,
                                                    14.0,
                                                );
                                                if ui
                                                    .menu_item(tr0("ui.348"))
                                                    .icon(ic_copy)
                                                    .shortcut(Shortcut::parse("cmd-c").unwrap())
                                                    .disabled(!has_selection)
                                                    .clicked()
                                                {
                                                    actions.push(PaneAction::FileAction(
                                                        FileAction::Copy,
                                                    ));
                                                }
                                                let ic_cut = glyph_for_color(
                                                    ui,
                                                    "cut",
                                                    theme.foreground,
                                                    14.0,
                                                );
                                                if ui
                                                    .menu_item(tr0("ui.007"))
                                                    .icon(ic_cut)
                                                    .shortcut(Shortcut::parse("cmd-x").unwrap())
                                                    .disabled(!has_selection)
                                                    .clicked()
                                                {
                                                    actions.push(PaneAction::FileAction(
                                                        FileAction::Cut,
                                                    ));
                                                }
                                                let ic_delete = glyph_for_color(
                                                    ui,
                                                    "delete",
                                                    theme.foreground,
                                                    14.0,
                                                );
                                                if ui
                                                    .menu_item(tr0("ui.024"))
                                                    .icon(ic_delete)
                                                    .shortcut(
                                                        Shortcut::parse("cmd-backspace").unwrap(),
                                                    )
                                                    .clicked()
                                                {
                                                    actions.push(PaneAction::FileAction(
                                                        FileAction::Delete,
                                                    ));
                                                }
                                                ui.menu_separator();
                                                let ic_open = glyph_for_color(
                                                    ui,
                                                    "open",
                                                    theme.foreground,
                                                    14.0,
                                                );
                                                if ui
                                                    .menu_item(tr0("p2.contextOpen"))
                                                    .icon(ic_open)
                                                    .clicked()
                                                {
                                                    actions.push(PaneAction::Open {
                                                        path: path.clone(),
                                                        is_dir: target.is_dir,
                                                    });
                                                }
                                                let ic_quicklook = glyph_for_color(
                                                    ui,
                                                    "preview",
                                                    theme.foreground,
                                                    14.0,
                                                );
                                                if !target.is_dir
                                                    && ui
                                                        .menu_item(tr0("p2.contextQuicklook"))
                                                        .icon(ic_quicklook)
                                                        .disabled(!quicklook_ok)
                                                        .clicked()
                                                {
                                                    actions.push(PaneAction::QuickLook {
                                                        path: path.clone(),
                                                    });
                                                }
                                                let ic_open_with = glyph_for_color(
                                                    ui,
                                                    "app-window",
                                                    theme.foreground,
                                                    14.0,
                                                );
                                                ui.submenu(tr0("ui.180"))
                                                    .icon(ic_open_with)
                                                    .children(|ui| {
                                                        let mut shown = HashSet::new();
                                                        // 已配置但未置顶的普通应用。
                                                        for app in &open_with_apps {
                                                            if app.is_top_level
                                                                || is_builtin_open_with(
                                                                    &app.bundle_id,
                                                                )
                                                            {
                                                                continue;
                                                            }
                                                            shown.insert(app.bundle_id.clone());
                                                            if ui.menu_item(&app.label).clicked() {
                                                                actions.push(
                                                                    PaneAction::OpenWith {
                                                                        paths: selected.clone(),
                                                                        bundle_id: app
                                                                            .bundle_id
                                                                            .clone(),
                                                                    },
                                                                );
                                                            }
                                                        }
                                                        // 置顶的内置动作（在 Finder 中显示 / 在终端中打开）。
                                                        for app in &open_with_apps {
                                                            if !app.is_top_level
                                                                || !is_builtin_open_with(
                                                                    &app.bundle_id,
                                                                )
                                                            {
                                                                continue;
                                                            }
                                                            shown.insert(app.bundle_id.clone());
                                                            if app.bundle_id
                                                                == BUILTIN_REVEAL_IN_FINDER
                                                            {
                                                                if ui
                                                                    .menu_item(tr0(
                                                                        "ui.runtime.086",
                                                                    ))
                                                                    .clicked()
                                                                {
                                                                    actions.push(
                                                                        PaneAction::RevealInFinder {
                                                                            paths: selected.clone(),
                                                                        },
                                                                    );
                                                                }
                                                            } else if app.bundle_id
                                                                == BUILTIN_OPEN_IN_TERMINAL
                                                                && ui
                                                                    .menu_item(tr0("ui.584"))
                                                                    .clicked()
                                                            {
                                                                actions.push(
                                                                    PaneAction::OpenInTerminal {
                                                                        path: path.clone(),
                                                                    },
                                                                );
                                                            }
                                                        }
                                                        // 系统候选应用（去重，跳过内置动作）。
                                                        for app in &open_with_candidates {
                                                            if shown.contains(&app.bundle_id)
                                                                || is_builtin_open_with(
                                                                    &app.bundle_id,
                                                                )
                                                            {
                                                                continue;
                                                            }
                                                            shown.insert(app.bundle_id.clone());
                                                            if ui.menu_item(&app.name).clicked() {
                                                                actions.push(
                                                                    PaneAction::OpenWith {
                                                                        paths: selected.clone(),
                                                                        bundle_id: app
                                                                            .bundle_id
                                                                            .clone(),
                                                                    },
                                                                );
                                                            }
                                                        }
                                                        if !shown.is_empty() {
                                                            ui.menu_separator();
                                                        }
                                                        if ui.menu_item(tr0("ui.755")).clicked() {
                                                            actions.push(
                                                                PaneAction::OpenWithOther {
                                                                    paths: selected.clone(),
                                                                },
                                                            );
                                                        }
                                                    });
                                                let ic_folder = glyph_for(ui, "folder", 14.0);
                                                if is_bundle
                                                    && ui
                                                        .menu_item(tr0("ui.347"))
                                                        .icon(ic_folder)
                                                        .clicked()
                                                {
                                                    actions.push(PaneAction::Open {
                                                        path: path.clone(),
                                                        is_dir: true,
                                                    });
                                                }
                                                // 脚本文件：运行已保存的命令（子菜单项来自脚本命令表），或打开编辑对话框。
                                                let script_commands =
                                                    commands_for_path(&script_map, path);
                                                if !target.is_dir
                                                    && (is_script_path(path)
                                                        || !script_commands.is_empty())
                                                {
                                                    ui.menu_separator();
                                                    ui.submenu(tr0("home.script.run_commands"))
                                                        .children(|ui| {
                                                            for command in &script_commands {
                                                                if ui
                                                                    .menu_item(&command.name)
                                                                    .clicked()
                                                                {
                                                                    actions.push(
                                                                        PaneAction::RunScript {
                                                                            path: path.clone(),
                                                                            command: command
                                                                                .clone(),
                                                                        },
                                                                    );
                                                                }
                                                            }
                                                        });
                                                    if ui
                                                        .menu_item(tr0("home.script.edit"))
                                                        .clicked()
                                                    {
                                                        actions.push(
                                                            PaneAction::EditScriptCommands {
                                                                path: path.clone(),
                                                            },
                                                        );
                                                    }
                                                }
                                                ui.menu_separator();
                                                let ic_move = glyph_for(ui, "folder", 14.0);
                                                ui.submenu(tr0("ui.359")).icon(ic_move).children(
                                                    |ui| {
                                                        for (dest, label) in &move_destinations {
                                                            if ui.menu_item(label).clicked() {
                                                                actions.push(PaneAction::MoveTo {
                                                                    paths: selected.clone(),
                                                                    dest_dir: dest.clone(),
                                                                });
                                                            }
                                                        }
                                                        if !move_destinations.is_empty() {
                                                            ui.menu_separator();
                                                        }
                                                        if ui.menu_item(tr0("ui.361")).clicked() {
                                                            actions.push(
                                                                PaneAction::MoveToChoose {
                                                                    paths: selected.clone(),
                                                                },
                                                            );
                                                        }
                                                    },
                                                );
                                                if airdrop_available || localsend_available {
                                                    let ic_send = glyph_for(ui, "send", 14.0);
                                                    ui.submenu(tr0("context.send"))
                                                        .icon(ic_send)
                                                        .children(|ui| {
                                                            if airdrop_available
                                                                && ui
                                                                    .menu_item(tr0("airdrop.send"))
                                                                    .disabled(!quicklook_ok)
                                                                    .clicked()
                                                            {
                                                                actions.push(
                                                                    PaneAction::AirdropSend {
                                                                        paths: selected.clone(),
                                                                    },
                                                                );
                                                            }
                                                            if localsend_available
                                                                && ui
                                                                    .menu_item(tr0(
                                                                        "localsend.send_by_ip",
                                                                    ))
                                                                    .clicked()
                                                            {
                                                                actions.push(
                                                                    PaneAction::LocalSendSend {
                                                                        paths: selected.clone(),
                                                                    },
                                                                );
                                                            }
                                                        });
                                                }
                                                // 投送：把选中路径交给投送暂存（动作层由 S7b 提供）。
                                                if ui.menu_item(tr0("p2.contextStage")).clicked() {
                                                    let paths = if selected.is_empty() {
                                                        vec![path.clone()]
                                                    } else {
                                                        selected.clone()
                                                    };
                                                    actions
                                                        .push(PaneAction::SendToDelivery { paths });
                                                }
                                                ui.menu_separator();
                                                let ic_copy_path = glyph_for_color(
                                                    ui,
                                                    "copy-path",
                                                    theme.foreground,
                                                    14.0,
                                                );
                                                if ui
                                                    .menu_item(tr0("ui.355"))
                                                    .icon(ic_copy_path)
                                                    .shortcut(
                                                        Shortcut::parse("cmd-shift-c").unwrap(),
                                                    )
                                                    .clicked()
                                                {
                                                    let home = Some(home_dir.as_str());
                                                    let text = if selected.is_empty() {
                                                        real_path(path, home)
                                                    } else {
                                                        selected
                                                            .iter()
                                                            .map(|p| real_path(p, home))
                                                            .collect::<Vec<_>>()
                                                            .join("\n")
                                                    };
                                                    ui.copy_text(text);
                                                }
                                                if !parent_is_current
                                                    && ui
                                                        .menu_item(tr0(
                                                            "breadcrumb.open-containing",
                                                        ))
                                                        .clicked()
                                                {
                                                    actions.push(PaneAction::OpenContaining {
                                                        path: path.clone(),
                                                    });
                                                }
                                                let ic_promise = glyph_for_color(
                                                    ui,
                                                    "copy",
                                                    theme.foreground,
                                                    14.0,
                                                );
                                                if !target.is_dir
                                                    && ui
                                                        .menu_item(tr0("p2.contextPromise"))
                                                        .icon(ic_promise)
                                                        .clicked()
                                                {
                                                    actions.push(PaneAction::CopyFilePromises {
                                                        paths: selected.clone(),
                                                    });
                                                }
                                                // 首层直接显示的打开方式：配置里置顶的内置动作在前，其后是置顶的普通应用。
                                                ui.menu_separator();
                                                for app in &open_with_apps {
                                                    if !app.is_top_level {
                                                        continue;
                                                    }
                                                    if app.bundle_id == BUILTIN_REVEAL_IN_FINDER {
                                                        let ic = glyph_for(ui, "folder", 14.0);
                                                        if ui
                                                            .menu_item(tr0("ui.runtime.086"))
                                                            .icon(ic)
                                                            .clicked()
                                                        {
                                                            actions.push(
                                                                PaneAction::RevealInFinder {
                                                                    paths: selected.clone(),
                                                                },
                                                            );
                                                        }
                                                    } else if app.bundle_id
                                                        == BUILTIN_OPEN_IN_TERMINAL
                                                    {
                                                        let ic = glyph_for_color(
                                                            ui,
                                                            "app-window",
                                                            theme.foreground,
                                                            14.0,
                                                        );
                                                        if ui
                                                            .menu_item(tr0("ui.584"))
                                                            .icon(ic)
                                                            .clicked()
                                                        {
                                                            actions.push(
                                                                PaneAction::OpenInTerminal {
                                                                    path: path.clone(),
                                                                },
                                                            );
                                                        }
                                                    } else {
                                                        let ic = glyph_for_color(
                                                            ui,
                                                            "app-window",
                                                            theme.foreground,
                                                            14.0,
                                                        );
                                                        let label = tr(
                                                            "breadcrumb.open-app",
                                                            std::slice::from_ref(&app.label),
                                                        );
                                                        if ui.menu_item(label).icon(ic).clicked() {
                                                            actions.push(PaneAction::OpenWith {
                                                                paths: selected.clone(),
                                                                bundle_id: app.bundle_id.clone(),
                                                            });
                                                        }
                                                    }
                                                }
                                                if target.is_dir {
                                                    if open_with_apps.iter().any(|a| a.is_top_level)
                                                    {
                                                        ui.menu_separator();
                                                    }
                                                    let pinned =
                                                        pinned_paths.iter().any(|p| p == path);
                                                    let pin_label = if pinned {
                                                        tr0("sidebar.unpin")
                                                    } else {
                                                        tr0("ui.356")
                                                    };
                                                    let ic_pin = glyph_for(ui, "pin", 14.0);
                                                    if ui
                                                        .menu_item(pin_label)
                                                        .icon(ic_pin)
                                                        .clicked()
                                                    {
                                                        actions.push(PaneAction::TogglePin {
                                                            path: path.clone(),
                                                        });
                                                    }
                                                }
                                                let ic_tag = glyph_for(ui, "tag", 14.0);
                                                ui.submenu(tr0("ui.322")).icon(ic_tag).children(
                                                    |ui| {
                                                        for tag in &tags_cache {
                                                            // 勾选按右键目标条目显示，动作仍作用于整个选区（与旧前端一致）。
                                                            let checked = path_tags
                                                                .get(path)
                                                                .is_some_and(|list| {
                                                                    list.iter().any(|entry| {
                                                                        entry.id == tag.id
                                                                    })
                                                                });
                                                            if ui
                                                                .menu_item(&tag.name)
                                                                .checked(checked)
                                                                .clicked()
                                                            {
                                                                actions.push(
                                                                    PaneAction::FileAction(
                                                                        FileAction::ToggleTag {
                                                                            paths: selected.clone(),
                                                                            tag_id: tag.id.clone(),
                                                                        },
                                                                    ),
                                                                );
                                                            }
                                                        }
                                                        if !tags_cache.is_empty() {
                                                            ui.menu_separator();
                                                        }
                                                        if ui.menu_item(tr0("ui.366")).clicked() {
                                                            actions.push(PaneAction::FileAction(
                                                                FileAction::NewTag,
                                                            ));
                                                        }
                                                        if !selected.is_empty()
                                                            && ui
                                                                .menu_item(tr0("tags.manage"))
                                                                .clicked()
                                                        {
                                                            actions.push(PaneAction::FileAction(
                                                                FileAction::EditTags {
                                                                    paths: selected.clone(),
                                                                },
                                                            ));
                                                        }
                                                    },
                                                );
                                                ui.submenu(tr0("context.rating")).children(|ui| {
                                                    for stars in 1..=5u8 {
                                                        let checked =
                                                            ratings.get(path).copied().unwrap_or(0)
                                                                == stars;
                                                        let key = format!("context.rating.{stars}");
                                                        if ui
                                                            .menu_item(tr0(&key))
                                                            .checked(checked)
                                                            .clicked()
                                                        {
                                                            actions.push(PaneAction::FileAction(
                                                                FileAction::SetRating {
                                                                    paths: selected.clone(),
                                                                    stars,
                                                                },
                                                            ));
                                                        }
                                                    }
                                                    ui.menu_separator();
                                                    if ui.menu_item(tr0("rating.clear")).clicked() {
                                                        actions.push(PaneAction::FileAction(
                                                            FileAction::SetRating {
                                                                paths: selected.clone(),
                                                                stars: 0,
                                                            },
                                                        ));
                                                    }
                                                });
                                                ui.menu_separator();
                                                let ic_info = glyph_for_color(
                                                    ui,
                                                    "info",
                                                    theme.foreground,
                                                    14.0,
                                                );
                                                if ui
                                                    .menu_item(tr0("ui.357"))
                                                    .icon(ic_info)
                                                    .shortcut(Shortcut::parse("cmd-i").unwrap())
                                                    .clicked()
                                                {
                                                    actions.push(PaneAction::GetInfo {
                                                        path: path.clone(),
                                                    });
                                                }
                                            }
                                        }
                                        None => {
                                            if in_trash {
                                                if ui.menu_item(tr0("ui.362")).danger().clicked() {
                                                    actions.push(PaneAction::FileAction(
                                                        FileAction::EmptyTrash,
                                                    ));
                                                }
                                            } else {
                                                let current = pane.path.clone();
                                                ui.submenu(tr0("ui.021")).children(|ui| {
                                                    if ui
                                                        .menu_item(tr0("tasks.literal.032"))
                                                        .clicked()
                                                    {
                                                        actions.push(PaneAction::FileAction(
                                                            FileAction::NewFolder,
                                                        ));
                                                    }
                                                    if ui.menu_item(tr0("ui.runtime.167")).clicked()
                                                    {
                                                        actions.push(PaneAction::NewFile {
                                                            parent: current.clone(),
                                                            name: default_new_file_name(".txt"),
                                                        });
                                                    }
                                                    if ui
                                                        .menu_item(tr0("menu.new.markdown"))
                                                        .clicked()
                                                    {
                                                        actions.push(PaneAction::NewFile {
                                                            parent: current.clone(),
                                                            name: default_new_file_name(".md"),
                                                        });
                                                    }
                                                    if ui.menu_item(tr0("menu.new.json")).clicked()
                                                    {
                                                        actions.push(PaneAction::NewFile {
                                                            parent: current.clone(),
                                                            name: default_new_file_name(".json"),
                                                        });
                                                    }
                                                });
                                                ui.menu_separator();
                                                if ui
                                                    .menu_item(tr0("ui.026"))
                                                    .disabled(!clipboard_has)
                                                    .clicked()
                                                {
                                                    actions.push(PaneAction::FileAction(
                                                        FileAction::Paste,
                                                    ));
                                                }
                                                ui.menu_separator();
                                                if ui.menu_item(tr0("ui.344")).clicked() {
                                                    actions.push(PaneAction::Refresh);
                                                }
                                                ui.menu_separator();
                                                ui.submenu(tr0("ui.180")).children(|ui| {
                                                    let mut shown = HashSet::new();
                                                    for app in &open_with_candidates {
                                                        if !shown.insert(app.bundle_id.clone()) {
                                                            continue;
                                                        }
                                                        if ui.menu_item(&app.name).clicked() {
                                                            actions.push(PaneAction::OpenWith {
                                                                paths: vec![current.clone()],
                                                                bundle_id: app.bundle_id.clone(),
                                                            });
                                                        }
                                                    }
                                                    if ui.menu_item(tr0("ui.584")).clicked() {
                                                        actions.push(PaneAction::OpenInTerminal {
                                                            path: current.clone(),
                                                        });
                                                    }
                                                    if !shown.is_empty() {
                                                        ui.menu_separator();
                                                    }
                                                    if ui.menu_item(tr0("ui.755")).clicked() {
                                                        actions.push(PaneAction::OpenWithOther {
                                                            paths: vec![current.clone()],
                                                        });
                                                    }
                                                });
                                                ui.menu_separator();
                                                if ui.menu_item(tr0("ui.355")).clicked() {
                                                    ui.copy_text(current.clone());
                                                }
                                            }
                                        }
                                    }
                                });
                            }
                            if pane.view_mode == ViewMode::Gallery {
                                if let Some(flat) = pane.pending_scroll.take() {
                                    let count = pane.flat_indices.len();
                                    if count > 0 {
                                        pane.gallery_index = flat.min(count - 1);
                                    }
                                }
                            } else if pane.view_mode == ViewMode::Columns {
                                pane.pending_scroll = None;
                            }
                        });
                    });
                    Self::status_bar(
                        ui,
                        pane,
                        mounts,
                        home_disks,
                        tools_disks,
                        storage_warning.as_deref(),
                        highlighted,
                    );
                })
        };
        if root.clicked() {
            self.window.active_pool = pool;
        }
        if popup {
            self.window.popup_open = true;
        }
        for (key, kind) in pending {
            images::spawn_image_load(&self.shared, key, kind);
        }
        for action in actions {
            self.apply_pane_action(pool, action);
        }
    }
}

/// 窗格布局网格里的一个选项：图标在上、标签在下，选中态用强调色描边。
pub(super) struct LayoutChoice {
    pub(super) icon: cpui::IconSource,
    pub(super) label: String,
    pub(super) selected: bool,
}

impl cpui::Widget for LayoutChoice {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let theme = ui.theme();
        let accent = self.selected;
        let label_color = if accent {
            theme.accent
        } else {
            theme.muted_foreground
        };
        let (_, response) = ui
            .column()
            .w_fill()
            .h(64.0)
            .items_center()
            .justify_center()
            .gap(4.0)
            .rounded_md()
            .border(
                1,
                if accent {
                    theme.accent
                } else {
                    theme.border.alpha(0.0)
                },
            )
            .when(accent, |column| column.bg(theme.accent.alpha(0.14)))
            .hover(move |style| {
                style.bg(if accent {
                    theme.accent.alpha(0.14)
                } else {
                    theme.muted
                })
            })
            .children_with_response(|ui| {
                show_icon_decorative(ui, &self.icon, 34.0);
                ui.text(&self.label).text_sm().text_color(label_color);
            });
        response
    }
}

/// 每个窗格自己的两行工具栏：导航/地址栏/子目录，视图/排序/缩放。
#[allow(clippy::too_many_arguments)]
pub(super) fn pane_toolbar(
    ui: &mut Ui<'_>,
    pane: &mut PaneState,
    actions: &mut Vec<PaneAction>,
    popup: &mut bool,
    home_dir: &str,
    active: bool,
    panel_mode: Option<PanelMode>,
    compact: bool,
) {
    let theme = ui.theme();
    // 顶部两行工具条与底部状态栏同底色：普通状态用灰色，多窗格活动窗格用强调色淡底高亮，
    // 非活动窗格图标文字弱化；单窗格没有活动/非活动之分，保持灰色（compact 即多窗格）。
    let multi = compact;
    let highlighted = active && multi;
    let bar_bg = if highlighted {
        theme.accent.mix(theme.background, 0.86)
    } else {
        theme.muted
    };
    let mut toolbar_theme = theme;
    if multi && !active {
        toolbar_theme.foreground = theme.muted_foreground;
        toolbar_theme.muted_foreground = theme.muted_foreground;
    }
    let can_back = can_go_back(&pane.history);
    let can_forward = can_go_forward(&pane.history);
    let can_up = pane.path != TRASH_PATH && pane.path != "/";

    ui.with_theme(toolbar_theme, |ui| {
        // 顶部工具条作为一个整体块：两行共用一个灰色（或高亮色）背景和轮廓边框，
        // 与内容区、底部状态栏平级。
        ui.column()
            .w_fill()
            .bg(bar_bg)
            .border(1, theme.border)
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .h(40)
                    .px(if compact { 8 } else { 12 })
                    .gap(if compact { 6 } else { 8 })
                    .items_center()
                    .children(|ui| {
                        let icon_size = theme.font_size + 3.0;
                        let back_icon = glyph_for(ui, "back", icon_size);
                        if ui
                            .button(tr0("toolbar.back"))
                            .icon(back_icon)
                            .ghost()
                            .small()
                            .icon_only()
                            .tooltip(tr0("toolbar.back"))
                            .disabled(!can_back)
                            .clicked()
                        {
                            actions.push(PaneAction::Back);
                        }
                        let forward_icon = glyph_for(ui, "forward", icon_size);
                        if ui
                            .button(tr0("toolbar.forward"))
                            .icon(forward_icon)
                            .ghost()
                            .small()
                            .icon_only()
                            .tooltip(tr0("toolbar.forward"))
                            .disabled(!can_forward)
                            .clicked()
                        {
                            actions.push(PaneAction::Forward);
                        }
                        let up_icon = glyph_for(ui, "up", icon_size);
                        if ui
                            .button(tr0("toolbar.up"))
                            .icon(up_icon)
                            .ghost()
                            .small()
                            .icon_only()
                            .tooltip(tr0("toolbar.up"))
                            .disabled(!can_up)
                            .clicked()
                        {
                            actions.push(PaneAction::Up);
                        }
                        let refresh_icon = glyph_for(ui, "refresh", icon_size);
                        if ui
                            .button(tr0("toolbar.refresh"))
                            .icon(refresh_icon)
                            .ghost()
                            .small()
                            .icon_only()
                            .tooltip(tr0("toolbar.refresh"))
                            .clicked()
                        {
                            actions.push(PaneAction::Refresh);
                        }

                        if let Some(om) = pane.omnibox.as_mut() {
                            if ui.take_key(Key::Escape) {
                                actions.push(PaneAction::CloseOmnibox);
                            }
                            let enter = ui.take_key(Key::Enter);
                            let response = ui
                                .text_input(&mut om.text)
                                .w_fill()
                                .aria_label(tr0("toolbar.editPath"))
                                .response();
                            if om.focus_pending {
                                ui.focus(&response);
                                let len = om.text.len();
                                ui.select_text(&response, 0..len);
                                if response.focused() {
                                    om.focus_pending = false;
                                }
                            }
                            let submitted = enter || response.submitted();
                            if submitted {
                                actions.push(PaneAction::SubmitOmnibox(om.text.clone()));
                            } else if !om.focus_pending && !response.focused() {
                                // 点到别处或空白处失去焦点就收起地址栏，不再只能按 Esc。
                                actions.push(PaneAction::CloseOmnibox);
                            }
                        } else {
                            let crumbs = if pane.path == TRASH_PATH {
                                vec![crate::logic::path::Crumb {
                                    name: tr0("ui.173"),
                                    path: TRASH_PATH.to_owned(),
                                }]
                            } else {
                                breadcrumb_segments(&pane.path, Some(home_dir))
                            };
                            let mut crumb_clicked = false;
                            let ((), path_response) = ui
                                .row()
                                .w_fill()
                                .h(30)
                                .px(if compact { 6 } else { 8 })
                                .rounded_md()
                                .bordered()
                                .overflow_hidden()
                                .items_center()
                                .children_with_response(|ui| {
                                    ui.breadcrumb().children(|path| {
                                        let last = crumbs.len().saturating_sub(1);
                                        for (index, crumb) in crumbs.iter().enumerate() {
                                            if index == last {
                                                path.current(&crumb.name);
                                            } else if path.item(&crumb.name).clicked() {
                                                crumb_clicked = true;
                                                actions
                                                    .push(PaneAction::Navigate(crumb.path.clone()));
                                            }
                                        }
                                    });
                                });
                            if path_response.clicked() && !crumb_clicked {
                                actions.push(PaneAction::OpenOmnibox);
                            }
                        }

                        let subfolders_icon = glyph_for(ui, "chevron-down", icon_size);
                        let subfolders_button = ui
                            .button(tr0("toolbar.subfolders"))
                            .icon(subfolders_icon)
                            .ghost()
                            .icon_only()
                            .tooltip(tr0("toolbar.subfolders"))
                            .response();
                        ui.popover(&subfolders_button).w(240).children(|ui| {
                            *popup = true;
                            let subdirs: Vec<(String, String)> = pane
                                .entries
                                .iter()
                                .filter(|entry| entry.is_dir())
                                .map(|entry| (entry.logic.path.clone(), entry.logic.name.clone()))
                                .collect();
                            if subdirs.is_empty() {
                                ui.text(tr0("ui.084")).text_sm().muted();
                            } else {
                                ui.scroll().h(240).children(|ui| {
                                    for (path, name) in subdirs {
                                        if ui.button(name).small().w_fill().ghost().clicked() {
                                            actions.push(PaneAction::Navigate(path.clone()));
                                            ui.close_popover();
                                        }
                                    }
                                });
                            }
                        });
                    });

                ui.row()
                    .w_fill()
                    .h(36)
                    .px(if compact { 8 } else { 10 })
                    .gap(if compact { 4 } else { 6 })
                    .items_center()
                    .children(|ui| {
                        let icon_size = theme.font_size_sm + 2.0;
                        if pane.path == TRASH_PATH {
                            let trash_icon = glyph_for(ui, "trash", icon_size);
                            if ui
                                .button(tr0("ui.362"))
                                .icon(trash_icon)
                                .small()
                                .danger()
                                .clicked()
                            {
                                actions.push(PaneAction::FileAction(FileAction::EmptyTrash));
                            }
                        }
                        ui.spacer();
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
                        let mut view_mode = pane.view_mode;
                        let changed = ui
                            .segmented(&mut view_mode)
                            .small()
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
                        if changed && view_mode != pane.view_mode {
                            actions.push(PaneAction::SetViewMode(view_mode));
                        }
                        let sort_icon = glyph_for(ui, "sort-updown", icon_size);
                        let sort_button = ui
                            .button(tr0("ui.017"))
                            .icon(sort_icon)
                            .small()
                            .ghost()
                            .icon_only()
                            .tooltip(tr0("ui.017"))
                            .response();
                        ui.popover(&sort_button).w(300).children(|ui| {
                            *popup = true;
                            let sort = pane.sort;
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
                            if pane.path != HOME_PATH
                                && pane.path != TRASH_PATH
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
                            .small()
                            .icon_only()
                            .tooltip(tr0("preview-title"))
                            .when(preview_active, |button| button.primary())
                            .when(!preview_active, |button| button.ghost())
                            .clicked()
                        {
                            actions.push(PaneAction::TogglePreviewPanel);
                        }
                        // 隐藏文件开关放在「简介」左边：显示隐藏文件时用睁眼图标并高亮，隐藏时用斜线眼睛（eye-off）。
                        let hidden_active = pane.show_hidden;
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
                            .small()
                            .icon_only()
                            .tooltip(tr0("shortcut.view.toggleHidden"))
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
                            .small()
                            .icon_only()
                            .tooltip(tr0("toolbar-infoPanel"))
                            .when(info_active, |button| button.primary())
                            .when(!info_active, |button| button.ghost())
                            .clicked()
                        {
                            actions.push(PaneAction::ToggleInfoPanel);
                        }
                        if pane.loading {
                            ui.spinner();
                        }
                    });
            });
    });
}
