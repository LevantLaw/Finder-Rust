use super::*;
use cpui::IconName;

impl FinderApp {
    /// 面板打开时的目标同步：预览看单选文件，信息面板按选区回退到当前目录。
    /// 目标变化时重置对应状态并发起后台请求；每帧在渲染前调用。
    pub(super) fn sync_side_panel(&mut self) {
        if !self.side_panel.visible {
            self.preview.target = None;
            self.info.target = None;
            return;
        }
        // 固定后保持当前目标，不跟随窗格选区变化。
        if self.side_panel.pinned {
            return;
        }
        let pool = self.window.active_pool;
        self.sync_pane_selection_size(pool);
        let pane = &self.window.panes[pool];
        let selected: Vec<&ViewEntry> = pane
            .entries
            .iter()
            .filter(|entry| pane.selected_paths.contains(&entry.logic.path))
            .collect();
        match self.side_panel.mode {
            PanelMode::Preview => {
                let target = if selected.len() == 1 {
                    let entry = selected[0];
                    if entry.is_dir() {
                        None
                    } else {
                        Some(PreviewTarget {
                            path: entry.logic.path.clone(),
                            name: entry.logic.name.clone(),
                        })
                    }
                } else {
                    None
                };
                if target == self.preview.target {
                    return;
                }
                self.reset_preview(target);
            }
            PanelMode::Info => {
                // 无选区时目标回退到当前目录（显示目录路径，无条目字段）。
                let target = if selected.len() == 1 {
                    Some(selected[0].logic.path.clone())
                } else {
                    Some(pane.path.clone())
                };
                let count = selected.len();
                let bytes = if count > 1 {
                    if selected.iter().any(|entry| entry.is_dir()) {
                        pane.selection_bytes
                    } else {
                        Some(
                            selected
                                .iter()
                                .map(|entry| entry.logic.size.max(0.0) as u64)
                                .sum(),
                        )
                    }
                } else {
                    None
                };
                if target == self.info.target
                    && count == self.info.selection_count
                    && bytes == self.info.selection_bytes
                {
                    if count == 0 {
                        self.info.directory_count = pane.entries.len();
                    }
                    return;
                }
                let dir_changed = target != self.info.target;
                self.info.target = target.clone();
                self.info.selection_count = count;
                self.info.selection_bytes = bytes;
                self.info.open_error = None;
                self.info.hash_error = None;
                self.info.hashing = false;
                if dir_changed {
                    // 无选区回退到当前目录：目录本身不在条目列表里，`find_entry` 找不到，
                    // 因此单独记录目录标记与条目数，供信息面板显示目录摘要。
                    self.info.is_directory = selected.is_empty();
                    self.info.directory_count = pane.entries.len();
                    self.info.entry = target
                        .as_ref()
                        .and_then(|path| pane.find_entry(path))
                        .map(entry_from_view);
                    self.info.meta = None;
                    self.info.meta_loaded = false;
                    self.info.meta_error = None;
                    self.info.default_app = None;
                    self.info.candidates.clear();
                    self.info.selected_app.clear();
                    self.info.tags.clear();
                    self.info.all_tags.clear();
                    self.info.rating = 0;
                    self.info.volume = None;
                    self.info.folder_stats = None;
                    // 换目标后旧的哈希结果作废，避免复制到上一个文件的哈希。
                    self.ui_latest_op.insert(UiSlot::Hash, 0);
                    self.ui_latest_op.insert(UiSlot::FolderStats, 0);
                    if let Some(path) = &target {
                        self.spawn_info_meta(path);
                    } else {
                        self.ui_latest_op.insert(UiSlot::InfoMeta, 0);
                        self.ui_latest_op.insert(UiSlot::InfoTags, 0);
                        self.ui_latest_op.insert(UiSlot::Volume, 0);
                        self.ui_latest_op.insert(UiSlot::DefaultApp, 0);
                    }
                }
            }
        }
    }

    /// 同步窗格选区大小：纯文件立即求和；含文件夹时在后台逐个统计并回填。
    pub(super) fn sync_pane_selection_size(&mut self, pool: usize) {
        let Some(pane) = self.window.panes.get(pool) else {
            return;
        };
        if pane.selected_paths.is_empty() {
            let pane = &mut self.window.panes[pool];
            pane.selection_size_key = None;
            pane.selection_bytes = None;
            return;
        }
        let key = pane
            .selected_paths
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        if pane.selection_size_key.as_deref() == Some(key.as_str()) {
            return;
        }
        let mut items: Vec<(String, bool, u64)> = Vec::new();
        let mut total: u64 = 0;
        let mut has_dir = false;
        for path in &pane.selected_paths {
            let Some(entry) = pane.find_entry(path) else {
                continue;
            };
            if entry.is_dir() {
                has_dir = true;
                items.push((path.clone(), true, 0));
            } else {
                let size = entry.logic.size.max(0.0) as u64;
                total = total.saturating_add(size);
                items.push((path.clone(), false, size));
            }
        }
        {
            let pane = &mut self.window.panes[pool];
            pane.selection_size_key = Some(key.clone());
            pane.selection_bytes = if has_dir { None } else { Some(total) };
        }
        if !has_dir {
            return;
        }
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let _ = thread::Builder::new()
            .name("finder-selection-size".into())
            .spawn(move || {
                let mut bytes = total;
                for (path, is_dir, _size) in items {
                    if is_dir {
                        if let Ok(stats) = services.folder_stats(path) {
                            bytes = bytes.saturating_add(stats.bytes);
                        }
                    }
                }
                sink.send(AppEvent::SelectionSizeLoaded {
                    pane: pool,
                    key,
                    bytes,
                });
            });
    }

    pub(super) fn spawn_preview(&mut self, path: &str) {
        let op_id = self.next_op();
        self.preview.op_id = op_id;
        self.preview.loading = true;
        self.ui_latest_op.insert(UiSlot::Preview, op_id);
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let target = path.to_owned();
        let spawned = thread::Builder::new()
            .name("finder-preview".into())
            .spawn(move || {
                let result = services.preview_file(target.clone());
                sink.send(AppEvent::PreviewReady {
                    op_id,
                    path: target,
                    result,
                });
            });
        if spawned.is_err() {
            self.preview.loading = false;
            self.preview.error = Some("failed to start preview loader".to_owned());
        }
    }

    /// 图片条目的 EXIF（仅图片）与默认应用/候选、标签评分、卷信息。
    pub(super) fn spawn_info_meta(&mut self, path: &str) {
        let meta_op = self.next_op();
        let apps_op = self.next_op();
        let tags_op = self.next_op();
        let volume_op = self.next_op();
        self.ui_latest_op.insert(UiSlot::InfoMeta, meta_op);
        self.ui_latest_op.insert(UiSlot::DefaultApp, apps_op);
        self.ui_latest_op.insert(UiSlot::InfoTags, tags_op);
        self.ui_latest_op.insert(UiSlot::Volume, volume_op);
        // 目录条目才统计文件夹大小与类型，结果在后台线程算完后回到信息面板。
        let is_directory = self
            .info
            .entry
            .as_ref()
            .map(|entry| entry.kind == contracts::EntryKind::Directory)
            .unwrap_or(false);
        if is_directory {
            let stats_op = self.next_op();
            self.ui_latest_op.insert(UiSlot::FolderStats, stats_op);
            let services = Arc::clone(&self.shared.services);
            let sink = self.window_sink();
            let target = path.to_owned();
            let spawned = thread::Builder::new()
                .name("finder-folder-stats".into())
                .spawn(move || {
                    let result = services.folder_stats(target.clone());
                    sink.send(AppEvent::FolderStatsLoaded {
                        op_id: stats_op,
                        path: target,
                        result,
                    });
                });
            if spawned.is_err() {
                self.ui_latest_op.remove(&UiSlot::FolderStats);
            }
        }
        // 仅图片条目才请求 EXIF；非图片时清掉 InfoMeta 槽位，EXIF 结果不会晚到。
        let is_image = self
            .info
            .entry
            .as_ref()
            .map(|entry| {
                matches!(
                    &entry.icon,
                    contracts::IconDescriptor::FileType { key, .. } if key == "image"
                )
            })
            .unwrap_or(false);
        if is_image {
            let services = Arc::clone(&self.shared.services);
            let sink = self.window_sink();
            let target = path.to_owned();
            let spawned = thread::Builder::new()
                .name("finder-photo-meta".into())
                .spawn(move || {
                    let result = services.photo_metadata(target.clone());
                    sink.send(AppEvent::PhotoMetaLoaded {
                        op_id: meta_op,
                        path: target,
                        result,
                    });
                });
            if spawned.is_err() {
                self.info.meta_loaded = true;
                self.info.meta_error = Some("failed to start metadata loader".to_owned());
            }
        } else {
            self.ui_latest_op.remove(&UiSlot::InfoMeta);
        }
        // 默认应用与候选；读取失败写入 open_error，供信息面板显示。
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let target = path.to_owned();
        let spawned = thread::Builder::new()
            .name("finder-info-apps".into())
            .spawn(move || {
                let mut error = None;
                let default_app = match services.default_application(target.clone()) {
                    Ok(raw) => raw.and_then(|raw| info::parse_default_application(&raw)),
                    Err(err) => {
                        error = Some(err.message);
                        None
                    }
                };
                let candidates = match services.applications_for_path(target.clone()) {
                    Ok(raw) => info::parse_app_candidates(&raw),
                    Err(err) => {
                        if error.is_none() {
                            error = Some(err.message);
                        }
                        Vec::new()
                    }
                };
                sink.send(AppEvent::AppsLoaded {
                    op_id: apps_op,
                    path: target,
                    default_app,
                    candidates,
                    error,
                });
            });
        if spawned.is_err() {
            self.info.open_error = Some("failed to start default-app loader".to_owned());
        }
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let target = path.to_owned();
        let spawned = thread::Builder::new()
            .name("finder-info-tags".into())
            .spawn(move || {
                let (tags, all_tags, rating, error) = load_info_tags_snapshot(&services, &target);
                sink.send(AppEvent::InfoTagsLoaded {
                    op_id: tags_op,
                    path: target,
                    tags,
                    all_tags,
                    rating,
                    error,
                });
            });
        if spawned.is_err() {
            self.info.open_error = Some("failed to start tag loader".to_owned());
        }
        // 卷信息按活动窗格路径匹配：信息目标可能是文件，但卷应由其所在窗格的目录决定。
        let pane_path = self.window.active().path.clone();
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let spawned = thread::Builder::new()
            .name("finder-info-volume".into())
            .spawn(move || {
                let volume = services
                    .disk_list()
                    .ok()
                    .and_then(|disks| info::pick_volume_for_pane(disks, &pane_path));
                sink.send(AppEvent::VolumeLoaded {
                    op_id: volume_op,
                    path: pane_path,
                    volume,
                });
            });
        if spawned.is_err() {
            self.info.open_error = Some("failed to start volume loader".to_owned());
        }
    }
}

impl FinderApp {
    pub(super) fn spawn_set_info_rating(&mut self, path: String, stars: u8) {
        let op_id = self.next_op();
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let spawned = thread::Builder::new()
            .name("finder-info-rating".into())
            .spawn(move || {
                let result = services.set_rating(path.clone(), stars);
                sink.send(AppEvent::RatingSaved {
                    op_id,
                    path,
                    stars,
                    result,
                });
            });
        if spawned.is_err() {
            self.info.open_error = Some("failed to start rating writer".to_owned());
        }
    }
}

impl FinderApp {
    /// 标签写入成功后重新读取目标的标签与评分（写入的是最新标签列表）。
    pub(super) fn respawn_info_tags(&mut self, path: &str) {
        let op_id = self.next_op();
        self.ui_latest_op.insert(UiSlot::InfoTags, op_id);
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let target = path.to_owned();
        let spawned = thread::Builder::new()
            .name("finder-info-tags".into())
            .spawn(move || {
                let (tags, all_tags, rating, error) = load_info_tags_snapshot(&services, &target);
                sink.send(AppEvent::InfoTagsLoaded {
                    op_id,
                    path: target,
                    tags,
                    all_tags,
                    rating,
                    error,
                });
            });
        if spawned.is_err() {
            self.info.open_error = Some("failed to start tag loader".to_owned());
        }
    }

    /// 写入信息目标的完整标签列表（用于添加或删除单个标签）。
    pub(super) fn spawn_write_info_tags(&mut self, path: String, ids: Vec<String>) {
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let target = path.clone();
        let spawned = thread::Builder::new()
            .name("finder-info-tag-write".into())
            .spawn(move || {
                let result = services.set_file_tags(path, ids);
                match result {
                    Ok(()) => sink.send(AppEvent::InfoTagsWritten {
                        path: target,
                        result: Ok(()),
                    }),
                    Err(error) => sink.send(AppEvent::InfoTagsWritten {
                        path: target,
                        result: Err(error),
                    }),
                }
            });
        if spawned.is_err() {
            self.info.open_error = Some("failed to start tag writer".to_owned());
        }
    }

    /// 工具栏/快捷键/右键菜单共用的面板开关。
    pub(super) fn toggle_side_panel(&mut self, mode: PanelMode) {
        if self.side_panel.visible && self.side_panel.mode == mode {
            self.side_panel.visible = false;
            self.side_panel.pinned = false;
            return;
        }
        self.side_panel.visible = true;
        self.side_panel.mode = mode;
        self.side_panel.pinned = false;
    }

    // ---------- 搜索浮层 ----------
}

impl FinderApp {
    /// 预览面板：头部标题与关闭按钮，正文按 `PreviewTile` 分派。
    pub(super) fn render_preview_panel(&mut self, ui: &mut Ui<'_>) {
        let theme = ui.theme();
        let mut close = false;
        let quicklook_ok = self.quicklook_ok();
        let mut quicklook: Option<String> = None;
        ui.column()
            .w_fill()
            .h_fill()
            .bg(theme.background)
            .children(|ui| {
                // 头部对照原版 `.info-header`：40 高、标题字号、底部细分隔线，操作按钮靠右。
                ui.row()
                    .w_fill()
                    .h(40)
                    .pl(14)
                    .pr(8)
                    .items_center()
                    .children(|ui| {
                        ui.text(tr0("preview-title"))
                            .text_size(theme.font_size_title)
                            .font_medium();
                        ui.spacer();
                        ui.row().gap(2).items_center().children(|ui| {
                            let icon_size = theme.font_size_sm + 2.0;
                            let pin_icon = glyph_for(ui, "pin", icon_size);
                            ui.toggle(&mut self.side_panel.pinned, tr0("preview-pin"))
                                .icon(pin_icon)
                                .icon_only()
                                .tooltip(tr0("preview-pin"))
                                .small()
                                .outline();
                            let path = self
                                .preview
                                .target
                                .as_ref()
                                .map(|target| target.path.clone());
                            if let Some(path) = &path {
                                let quicklook_icon = glyph_for(ui, "preview", icon_size);
                                let button = ui
                                    .button(tr0("preview-quicklook-open"))
                                    .icon(quicklook_icon)
                                    .small()
                                    .ghost()
                                    .icon_only()
                                    .disabled(!quicklook_ok);
                                let button = if quicklook_ok {
                                    button.tooltip(tr0("preview-quicklook-open"))
                                } else {
                                    button.tooltip(tr0("p2.delivery.needsBridge"))
                                };
                                if button.clicked() {
                                    quicklook = Some(path.clone());
                                }
                            }
                            let close_icon = glyph_for(ui, "close", icon_size);
                            if ui
                                .button(tr0("info-close"))
                                .icon(close_icon)
                                .small()
                                .ghost()
                                .icon_only()
                                .tooltip(tr0("info-close"))
                                .clicked()
                            {
                                close = true;
                            }
                        });
                    });
                ui.separator();
                ui.column().fill().p(12).children(|ui| {
                    if !self.preview.loading && self.preview.target.is_none() {
                        ui.text(tr0("ui-572")).text_sm().muted();
                        return;
                    }
                    if self.preview.loading {
                        ui.row().gap(8).items_center().children(|ui| {
                            ui.spinner();
                            ui.text(tr0("preview-loading")).text_sm().muted();
                        });
                        return;
                    }
                    if let Some(error) = &self.preview.error {
                        ui.column().gap(4).children(|ui| {
                            ui.text(tr0("preview-failed")).font_medium();
                            ui.text(error).text_sm().text_color(theme.danger);
                        });
                        return;
                    }
                    let tile = self.preview.tile.clone();
                    let Some(tile) = tile else {
                        ui.spinner();
                        return;
                    };
                    let pending_bitmap_key = self.preview.bitmap_key.clone();
                    // 对照原版 `.preview-body`：浅底色圆角卡片，内容在卡片内完整滚动或等比适配。
                    ui.column()
                        .w_fill()
                        .h_fill()
                        .p(12)
                        .gap(8)
                        .rounded_lg()
                        .bg(theme.muted.alpha(0.4))
                        .children(|ui| match tile {
                            crate::preview::PreviewTile::Markdown(blocks) => {
                                ui.scroll().fill().children(|ui| {
                                    ui.column().w_fill().gap(6).children(|ui| {
                                        for block in blocks {
                                            match block {
                                                crate::logic::markdown::Block::Heading {
                                                    level,
                                                    content,
                                                } => {
                                                    let text = spans_plain(&content);
                                                    // 标题用 Heading 角色；级别越高字号越小。
                                                    let mut heading = ui.heading(&text);
                                                    if let Some(size) = match level {
                                                        1 => None,
                                                        2 => Some(20.0),
                                                        3 => Some(17.0),
                                                        4 => Some(15.0),
                                                        _ => Some(14.0),
                                                    } {
                                                        heading = heading.text_size(size);
                                                    }
                                                }
                                                crate::logic::markdown::Block::Paragraph(
                                                    content,
                                                ) => {
                                                    render_markdown_spans(ui, &content);
                                                }
                                                crate::logic::markdown::Block::Code {
                                                    code,
                                                    ..
                                                } => {
                                                    ui.column()
                                                        .w_fill()
                                                        .p(8)
                                                        .rounded_md()
                                                        .bg(theme.muted.alpha(0.5))
                                                        .children(|ui| {
                                                            ui.text(&code)
                                                                .mono()
                                                                .selectable()
                                                                .text_sm();
                                                        });
                                                }
                                                crate::logic::markdown::Block::List {
                                                    items,
                                                    ordered,
                                                    ..
                                                } => {
                                                    for (index, item) in items.iter().enumerate() {
                                                        let marker = if ordered {
                                                            format!("{}. ", index + 1)
                                                        } else {
                                                            "• ".to_owned()
                                                        };
                                                        ui.row().gap(4).children(|ui| {
                                                            ui.text(&marker).muted();
                                                            ui.rich_text::<()>(|t| {
                                                                render_rich_spans(t, &item.content);
                                                            });
                                                        });
                                                    }
                                                }
                                                crate::logic::markdown::Block::Quote(content) => {
                                                    ui.row().gap(6).children(|ui| {
                                                        ui.text("▎").muted();
                                                        ui.rich_text::<()>(|t| {
                                                            render_rich_spans(t, &content);
                                                        });
                                                    });
                                                }
                                                crate::logic::markdown::Block::HorizontalRule => {
                                                    ui.separator();
                                                }
                                            }
                                        }
                                    });
                                });
                            }
                            crate::preview::PreviewTile::Text(text) => {
                                ui.scroll().fill().children(|ui| {
                                    ui.column().w_fill().gap(8).children(|ui| {
                                        ui.text(&text).mono().selectable().text_sm();
                                        if self.preview.truncated {
                                            ui.text(tr0("preview-truncated")).text_sm().muted();
                                        }
                                    });
                                });
                            }
                            crate::preview::PreviewTile::Diff(lines) => {
                                ui.scroll().fill().children(|ui| {
                                    if lines.is_empty() {
                                        ui.text(tr0("preview-unsupported")).text_sm().muted();
                                        return;
                                    }
                                    ui.column().w_fill().gap(1).children(|ui| {
                                        for line in &lines {
                                            let (color, marker, row_bg) = match line.kind {
                                                crate::logic::diff::DiffLineKind::Add => (
                                                    theme.success,
                                                    "+",
                                                    Some(theme.success.alpha(0.18)),
                                                ),
                                                crate::logic::diff::DiffLineKind::Remove => (
                                                    theme.danger,
                                                    "-",
                                                    Some(theme.danger.alpha(0.18)),
                                                ),
                                                crate::logic::diff::DiffLineKind::Context => {
                                                    (theme.muted_foreground, " ", None)
                                                }
                                            };
                                            let old = line
                                                .old_no
                                                .map(|n| format!("{n:>3}"))
                                                .unwrap_or_else(|| "   ".to_owned());
                                            let new = line
                                                .new_no
                                                .map(|n| format!("{n:>3}"))
                                                .unwrap_or_else(|| "   ".to_owned());
                                            ui.column()
                                                .w_fill()
                                                .px(4)
                                                .rounded_sm()
                                                .when(row_bg.is_some(), |column| {
                                                    column.bg(row_bg.unwrap_or(theme.muted))
                                                })
                                                .children(|ui| {
                                                    ui.text(format!(
                                                        "{old} {new} {marker} {}",
                                                        line.text
                                                    ))
                                                    .mono()
                                                    .text_sm()
                                                    .text_color(color);
                                                });
                                        }
                                    });
                                });
                            }
                            crate::preview::PreviewTile::Mindmap(map) => {
                                self.render_mindmap(ui, &map);
                            }
                            crate::preview::PreviewTile::Image => {
                                let key = pending_bitmap_key.clone();
                                let bitmap = key.as_ref().and_then(|key| self.images.get(key));
                                let failed =
                                    key.as_ref().is_some_and(|key| self.images.is_failed(key));
                                match (bitmap, self.preview.image_path.as_deref()) {
                                    (Some(bitmap), _) => {
                                        let max_w = ui.available_width().max(1.0);
                                        let (_, window_h) = ui.window_size();
                                        let max_h = (window_h * 0.6).max(120.0);
                                        let (bw, bh) = bitmap.size();
                                        let (w, h) =
                                            crate::preview::fit_image_size(bw, bh, max_w, max_h);
                                        ui.column()
                                            .w_fill()
                                            .h_fill()
                                            .items_center()
                                            .justify_center()
                                            .children(|ui| {
                                                ui.image(&bitmap)
                                                    .size(w, h)
                                                    .alt(tr0("preview-title"));
                                            });
                                    }
                                    (None, Some(_)) if failed => {
                                        ui.text(tr0("preview-unreadable")).text_sm().muted();
                                    }
                                    (None, Some(_)) => {
                                        ui.row().gap(8).items_center().children(|ui| {
                                            ui.spinner();
                                            ui.text(tr0("preview-loading")).text_sm().muted();
                                        });
                                    }
                                    _ => {
                                        ui.text(tr0("preview-unreadable")).text_sm().muted();
                                    }
                                }
                            }
                            crate::preview::PreviewTile::Placeholder(kind) => {
                                let label = match kind {
                                    contracts::PreviewKind::Video
                                    | contracts::PreviewKind::Audio => {
                                        tr0("preview-video-unavailable")
                                    }
                                    _ => tr0("preview-unsupported"),
                                };
                                ui.column()
                                    .w_fill()
                                    .h_fill()
                                    .items_center()
                                    .justify_center()
                                    .gap(8)
                                    .children(|ui| {
                                        ui.text(label).text_sm().muted();
                                        if let Some(path) = &self.preview.target {
                                            if ui
                                                .button(tr0("preview-quicklook-open"))
                                                .small()
                                                .disabled(!quicklook_ok)
                                                .tooltip(tr0("p2.delivery.needsBridge"))
                                                .clicked()
                                            {
                                                quicklook = Some(path.path.clone());
                                            }
                                        }
                                    });
                            }
                            crate::preview::PreviewTile::Unsupported => {
                                ui.column()
                                    .w_fill()
                                    .h_fill()
                                    .items_center()
                                    .justify_center()
                                    .children(|ui| {
                                        ui.text(tr0("preview-unsupported")).text_sm().muted();
                                    });
                            }
                        });
                });
            });
        if close {
            self.side_panel.visible = false;
            self.side_panel.pinned = false;
        }
        if let Some(path) = quicklook {
            self.spawn_quicklook(path);
        }
    }

    /// 思维导图画布：用 `logic::mindmap_layout` 算布局后画节点与连线。
    pub(super) fn render_mindmap(&mut self, ui: &mut Ui<'_>, map: &contracts::Mindmap) {
        const ROOT_PATH: &str = "0";
        let layout_map = crate::preview::to_layout_mindmap(map);
        let zoom = mm_layout::clamp_zoom(self.preview.zoom);
        let mut zoom_delta = 0.0f32;
        let mut fit = false;
        let mut toggle_root = false;
        ui.row().gap(6).items_center().children(|ui| {
            // 图标按钮：文字作为 tooltip（无障碍描述），图标本身承载语义，避免工具条过宽溢出面板。
            let icon_size = ui.theme().font_size_sm + 2.0;
            let zoom_out_icon = glyph_for(ui, "zoom-out", icon_size);
            if ui
                .button(tr0("preview-mind-map-zoom-out"))
                .small()
                .icon(zoom_out_icon)
                .icon_only()
                .tooltip(tr0("preview-mind-map-zoom-out"))
                .clicked()
            {
                zoom_delta = -0.25;
            }
            let zoom_in_icon = glyph_for(ui, "zoom-in", icon_size);
            if ui
                .button(tr0("preview-action-zoom"))
                .small()
                .icon(zoom_in_icon)
                .icon_only()
                .tooltip(tr0("preview-action-zoom"))
                .clicked()
            {
                zoom_delta = 0.25;
            }
            let fit_icon = glyph_for(ui, "shrink", icon_size);
            if ui
                .button(tr0("preview-mind-map-fit"))
                .small()
                .icon(fit_icon)
                .icon_only()
                .tooltip(tr0("preview-mind-map-fit"))
                .clicked()
            {
                fit = true;
            }
            let root_collapsed = self.preview.collapsed.contains(ROOT_PATH);
            let toggle_label = if root_collapsed {
                tr0("preview-action-expand")
            } else {
                tr0("preview-action-collapse")
            };
            let toggle_icon = glyph_for(
                ui,
                if root_collapsed {
                    "expand"
                } else {
                    "collapse-all"
                },
                icon_size,
            );
            if ui
                .button(toggle_label)
                .small()
                .icon(toggle_icon)
                .icon_only()
                .tooltip(tr0(if root_collapsed {
                    "preview-action-expand"
                } else {
                    "preview-action-collapse"
                }))
                .clicked()
            {
                toggle_root = true;
            }
            ui.text(format!("{:.0}%", zoom * 100.0)).text_sm().muted();
        });
        if fit {
            self.preview.zoom = 1.0;
        } else if zoom_delta != 0.0 {
            self.preview.zoom = mm_layout::zoom_by(zoom, zoom_delta);
        }
        if toggle_root {
            mm_layout::toggle_collapsed(&mut self.preview.collapsed, ROOT_PATH);
        }
        let zoom = mm_layout::clamp_zoom(self.preview.zoom);
        let layout = mm_layout::layout_map(&layout_map, &self.preview.collapsed);
        let theme = ui.theme();
        let width = (layout.width * zoom).max(240.0);
        let height = (layout.height * zoom).max(160.0);
        ui.scroll().fill().children(|ui| {
            ui.canvas(width, height)
                .aria_label(tr0("preview-mind-map-canvas"))
                .paint(|p| {
                    for edge in &layout.edges {
                        // 贝塞尔边用两段折线近似即可（画布无曲线原语）。
                        let mid = (
                            (edge.start.x + edge.end.x) / 2.0,
                            (edge.start.y + edge.end.y) / 2.0,
                        );
                        p.line(
                            (edge.start.x * zoom, edge.start.y * zoom),
                            (mid.0 * zoom, mid.1 * zoom),
                            1.5,
                            theme.border,
                        );
                        p.line(
                            (mid.0 * zoom, mid.1 * zoom),
                            (edge.end.x * zoom, edge.end.y * zoom),
                            1.5,
                            theme.border,
                        );
                    }
                    let font = cpui::Font::ui(12.0 * zoom.max(0.7));
                    for node in &layout.nodes {
                        let rect = cpui::Rect::new(
                            node.x * zoom,
                            node.y * zoom,
                            node.width * zoom,
                            node.height * zoom,
                        );
                        let bg = if node.depth == 0 {
                            theme.accent
                        } else {
                            theme.muted
                        };
                        p.rounded(rect, 6.0, bg);
                        let fg = if node.depth == 0 {
                            theme.accent_foreground
                        } else {
                            theme.foreground
                        };
                        p.text(
                            font,
                            (node.x * zoom + 10.0 * zoom, node.y * zoom + 6.0 * zoom),
                            &node.title,
                            fg,
                        );
                        if node.has_children {
                            let t = if node.collapsed { "+" } else { "−" };
                            p.text(
                                font,
                                (
                                    node.x * zoom + node.width * zoom - 14.0 * zoom,
                                    node.y * zoom + 6.0 * zoom,
                                ),
                                t,
                                theme.muted_foreground,
                            );
                        }
                    }
                });
        });
    }

    /// 信息面板：基本字段、默认应用、SHA-256、EXIF、标签评分与快捷操作。
    pub(super) fn render_info_panel(&mut self, ui: &mut Ui<'_>) {
        let theme = ui.theme();
        let mut close = false;
        let mut copy_path: Option<String> = None;
        let mut copy_text: Option<String> = None;
        let mut compute_hash: Option<String> = None;
        let mut open_with: Option<(String, String)> = None;
        let mut choose_other: Option<String> = None;
        let mut set_rating: Option<(String, u8)> = None;
        let mut tag_submit: Option<(String, String)> = None;
        let mut tag_write: Option<(String, Vec<String>)> = None;
        let mut eject: Option<String> = None;
        ui.column()
            .w_fill()
            .h_fill()
            .bg(theme.background)
            .children(|ui| {
                // 头部：36 高、正文大小加粗，底部细分隔线，操作按钮靠右。
                ui.row()
                    .w_fill()
                    .h(36)
                    .pl(12)
                    .pr(6)
                    .items_center()
                    .children(|ui| {
                        ui.text(tr0("info-title"))
                            .text_size(theme.font_size)
                            .font_semibold();
                        ui.spacer();
                        ui.row().gap(2).items_center().children(|ui| {
                            let icon_size = theme.font_size_sm + 2.0;
                            let pin_icon = glyph_for(ui, "pin", icon_size);
                            ui.toggle(&mut self.side_panel.pinned, tr0("preview-pin"))
                                .icon(pin_icon)
                                .icon_only()
                                .tooltip(tr0("preview-pin"))
                                .small()
                                .outline();
                            if let Some(volume) = self.info.volume.clone() {
                                let eject_icon = glyph_for(ui, "eject", icon_size);
                                let eject_tooltip = tr(
                                    "home.disk.eject_tooltip",
                                    std::slice::from_ref(&volume.name),
                                );
                                if ui
                                    .button(tr0("disk-eject"))
                                    .icon(eject_icon)
                                    .small()
                                    .ghost()
                                    .icon_only()
                                    .tooltip(eject_tooltip)
                                    .clicked()
                                {
                                    eject = Some(volume.path.clone());
                                }
                            }
                            let close_icon = glyph_for(ui, "close", icon_size);
                            if ui
                                .button(tr0("info-close"))
                                .icon(close_icon)
                                .small()
                                .ghost()
                                .icon_only()
                                .tooltip(tr0("info-close"))
                                .clicked()
                            {
                                close = true;
                            }
                        });
                    });
                ui.separator();
                ui.scroll().fill().children(|ui| {
                    ui.column()
                        .w_fill()
                        .px(12)
                        .pt(8)
                        .pb(12)
                        .gap(8)
                        .children(|ui| {
                            let target = self.info.target.clone();
                            let Some(target) = target else {
                                let empty_icon = glyph_for(ui, "folder", 22.0);
                                ui.empty(tr(
                                    "operation.count",
                                    &[self.info.selection_count.to_string()],
                                ))
                                .icon(empty_icon);
                                return;
                            };
                            let summary_count = self.info.selection_count;
                            let summary_bytes = self.info.selection_bytes;
                            if summary_count > 1 {
                                // 多选汇总：只显示条数与总大小（含目录时无总大小）。
                                let mut text = tr("ui.103", &[summary_count.to_string()]);
                                if let Some(bytes) = summary_bytes {
                                    text.push_str(" · ");
                                    text.push_str(&crate::logic::format::format_size(bytes as f64));
                                }
                                ui.column().w_fill().gap(2).children(|ui| {
                                    ui.text(&text)
                                        .text_size(theme.font_size)
                                        .font_semibold()
                                        .w_fill()
                                        .line_clamp(2);
                                    ui.text(&target)
                                        .text_sm()
                                        .muted()
                                        .selectable()
                                        .w_fill();
                                });
                                return;
                            }
                            let Some(entry) = self.info.entry.clone() else {
                                // 无选区：目标回退到当前目录，显示文件夹图标、名称、条目数与路径。
                                if self.info.is_directory {
                                    let name = target
                                        .rsplit('/')
                                        .find(|part| !part.is_empty())
                                        .unwrap_or("/");
                                    let summary = tr(
                                        "operation.count",
                                        &[self.info.directory_count.to_string()],
                                    );
                                    info_hero(ui, "folder", name, &summary);
                                    ui.column().text_sm().w_fill().children(|ui| {
                                        ui.description_list().fixed_labels().children(|list| {
                                            list.item(tr0("info-kind"))
                                                .text(tr0("p2-kind-folder"));
                                            list.item(tr0("info-path")).selectable_text(&target);
                                            list.item(tr0("info-items"))
                                                .text(self.info.directory_count);
                                        });
                                    });
                                } else {
                                    let empty_icon = glyph_for(ui, "folder", 22.0);
                                    ui.empty(tr0("ui-084")).icon(empty_icon);
                                }
                                return;
                            };
                            // 身份区：文件名与种类/大小摘要。
                            ui.column().w_fill().gap(2).children(|ui| {
                                ui.text(&entry.name)
                                    .text_size(theme.font_size)
                                    .font_semibold()
                                    .w_fill()
                                    .line_clamp(2);
                                let summary = if entry.kind == contracts::EntryKind::Directory {
                                    match &self.info.folder_stats {
                                        Some(stats) => format!(
                                            "{} · {}",
                                            info::kind_text(&entry),
                                            crate::logic::format::format_size(stats.bytes as f64)
                                        ),
                                        None => info::kind_text(&entry).to_owned(),
                                    }
                                } else {
                                    format!(
                                        "{} · {}",
                                        info::kind_text(&entry),
                                        info::size_text(&entry)
                                    )
                                };
                                ui.text(summary).text_sm().muted();
                            });
                            // 默认应用：标签在上，下拉框与打开按钮并排，共用设置页的紧凑构建。
                            ui.column().w_fill().gap(3).children(|ui| {
                                ui.text(tr0("ui-754")).text_sm().muted();
                                // 候选应用带上图标；默认应用不在候选里时插到最前。
                                let mut entries: Vec<info::AppCandidate> =
                                    self.info.candidates.clone();
                                if let Some(default) = &self.info.default_app {
                                    if !entries
                                        .iter()
                                        .any(|app| app.bundle_id == default.bundle_id)
                                    {
                                        entries.insert(
                                            0,
                                            info::AppCandidate {
                                                bundle_id: default.bundle_id.clone(),
                                                name: default.name.clone(),
                                                icon_base64: default.icon_base64.clone(),
                                            },
                                        );
                                    }
                                }
                                ui.row().w_fill().gap(6).items_center().children(|ui| {
                                    if !entries.is_empty() {
                                        let chosen = super::open_with_picker(
                                            ui,
                                            &tr0("ui-754"),
                                            &entries,
                                            &self.info.selected_app,
                                            self.info
                                                .default_app
                                                .as_ref()
                                                .map(|app| app.bundle_id.as_str()),
                                            true,
                                        );
                                        match chosen {
                                            Some(super::PickedApp::Other) => {
                                                // 「其他应用」：起线程调系统选择器，选择结果直接打开。
                                                choose_other = Some(target.clone());
                                            }
                                            Some(super::PickedApp::App(bundle_id)) => {
                                                self.info.selected_app = bundle_id.clone();
                                                open_with = Some((target.clone(), bundle_id));
                                            }
                                            None => {}
                                        }
                                    }
                                    if ui.button(tr0("p2.contextOpen")).small().clicked() {
                                        let bundle = self.info.selected_app.clone();
                                        if bundle.is_empty() {
                                            open_with = Some((target.clone(), String::new()));
                                        } else {
                                            open_with = Some((target.clone(), bundle));
                                        }
                                    }
                                });
                            });
                            // 基本字段：标签列固定宽度不换行，值在右侧换行。
                            ui.column().text_sm().w_fill().children(|ui| {
                                ui.description_list().fixed_labels().children(|list| {
                                    list.item(tr0("info-created"))
                                        .text(info::time_text(entry.created_ms));
                                    list.item(tr0("info-modified"))
                                        .text(info::time_text(entry.modified_ms));
                                    list.item(tr0("info-path")).selectable_text(&entry.path);
                                    // 复制路径紧贴在位置值下方，单独一行，不随宽度换行。
                                    list.item("").children(|ui| {
                                        if ui
                                            .button(tr0("ui-355"))
                                            .small()
                                            .primary()
                                            .clicked()
                                        {
                                            copy_path = Some(entry.path.clone());
                                        }
                                    });
                                    list.item(tr0("info-size")).text(match &self.info.folder_stats {
                                        Some(stats)
                                            if entry.kind == contracts::EntryKind::Directory =>
                                        {
                                            crate::logic::format::format_size(stats.bytes as f64)
                                        }
                                        _ => info::size_text(&entry),
                                    });
                                    list.item(tr0("info-kind")).text(info::kind_text(&entry));
                                    list.item(tr0("info-accessed"))
                                        .text(info::time_text(entry.accessed_ms));
                                    list.item("SHA-256").children(|ui| {
                                        ui.row().w_fill().items_center().gap(6).children(|ui| {
                                            if let Some(hash) = self.info.hash_cache.get(&target) {
                                                let short: String = hash.chars().take(16).collect();
                                                ui.text(format!("{short}…"))
                                                    .mono()
                                                    .selectable()
                                                    .truncate()
                                                    .w_fill();
                                                if ui
                                                    .button(tr0("ui-012"))
                                                    .small()
                                                    .ghost()
                                                    .clicked()
                                                {
                                                    copy_text = Some(hash.clone());
                                                }
                                            } else if self.info.hashing {
                                                ui.spinner();
                                            } else if ui
                                                .button(tr0("ui-577"))
                                                .small()
                                                .ghost()
                                                .clicked()
                                            {
                                                compute_hash = Some(target.clone());
                                            }
                                            if let Some(error) = &self.info.hash_error {
                                                ui.text(error).text_sm().muted();
                                            }
                                        });
                                    });
                                });
                            });
                            // EXIF：非目录条目都显示分区标题，图片且读到字段时列出。
                            if entry.kind != contracts::EntryKind::Directory {
                                info_section_title(ui, &tr0("info-exif"));
                                let is_image = matches!(
                                    &entry.icon,
                                    contracts::IconDescriptor::FileType { key, .. } if key == "image"
                                );
                                match self.info.meta.as_ref() {
                                    Some(meta) if is_image && info::has_exif_fields(meta) => {
                                        ui.column().text_sm().w_fill().children(|ui| {
                                            ui.description_list().fixed_labels().children(
                                                |list| {
                                                    if let (Some(w), Some(h)) =
                                                        (meta.width, meta.height)
                                                    {
                                                        list.item(tr0("info-dimensions"))
                                                            .text(format!("{w} × {h}"));
                                                    }
                                                    if let Some(taken) = &meta.taken_at {
                                                        list.item(tr0("info-takenAt"))
                                                            .text(taken);
                                                    }
                                                    if let Some(lat) = meta.latitude {
                                                        list.item(tr0("info-latitude"))
                                                            .text(format!("{lat:.5}"));
                                                    }
                                                    if let Some(lon) = meta.longitude {
                                                        list.item(tr0("info-longitude"))
                                                            .text(format!("{lon:.5}"));
                                                    }
                                                },
                                            );
                                        });
                                    }
                                    _ => {
                                        if let Some(error) = &self.info.meta_error {
                                            ui.text(tr(
                                                "ui-runtime-254",
                                                std::slice::from_ref(error),
                                            ))
                                            .text_sm()
                                            .muted();
                                        } else if is_image
                                            && !self.info.meta_loaded
                                            && self.ui_latest_op.contains_key(&UiSlot::InfoMeta)
                                        {
                                            ui.spinner();
                                        } else {
                                            ui.text(tr0("info-noExif")).text_sm().muted();
                                        }
                                    }
                                }
                            }
                            // 标签：输入即筛选已有标签，结果显示在下拉列表里；没有匹配时可新建。
                            info_section_title(ui, &tr0("info-tags"));
                            let options: Vec<(String, String)> = self
                                .info
                                .all_tags
                                .iter()
                                .map(|tag| (tag.id.clone(), tag.name.clone()))
                                .collect();
                            let mut tag_ids: Vec<String> = self
                                .info
                                .tags
                                .iter()
                                .map(|tag| tag.id.clone())
                                .collect();
                            let mut created_tag: Option<String> = None;
                            let changed = ui
                                .multi_combobox(&mut tag_ids, &options)
                                .placeholder(tr0("ui-582"))
                                .aria_label(tr0("ui-582"))
                                .creatable(&mut created_tag)
                                .small()
                                .w_fill()
                                .changed();
                            if changed {
                                self.info.tags = tag_ids
                                    .iter()
                                    .filter_map(|id| {
                                        self.info
                                            .all_tags
                                            .iter()
                                            .find(|tag| &tag.id == id)
                                            .cloned()
                                    })
                                    .collect();
                                tag_write = Some((target.clone(), tag_ids));
                            }
                            if let Some(name) = created_tag {
                                tag_submit = Some((target.clone(), name));
                            }
                            // 评分：点第 n 颗星设为 n 星（清除用单独按钮）。
                            ui.row().gap(2).items_center().children(|ui| {
                                for stars in 1..=5u8 {
                                    let mut pressed = self.info.rating >= stars;
                                    if ui
                                        .toggle(&mut pressed, "★")
                                        .icon(IconName::Star)
                                        .icon_only()
                                        .tooltip("★")
                                        .small()
                                        .outline()
                                        .changed()
                                    {
                                        set_rating = Some((target.clone(), stars));
                                    }
                                }
                                if self.info.rating > 0
                                    && ui
                                        .button(tr0("info-rating-clear"))
                                        .small()
                                        .ghost()
                                        .clicked()
                                {
                                    set_rating = Some((target.clone(), 0));
                                }
                            });
                            if let Some(error) = &self.info.open_error {
                                ui.text(error).text_sm().muted();
                            }
                        });
                });
            });
        if close {
            self.side_panel.visible = false;
            self.side_panel.pinned = false;
        }
        if let Some(path) = copy_path {
            // 复制路径在渲染闭包内无法调用 ui（借用已结束），交给下一帧的动作队列。
            self.pending_copy_text = Some(path);
            self.push_copy_path_toast();
        }
        if let Some(text) = copy_text {
            self.pending_copy_text = Some(text);
            self.push_copy_path_toast();
        }
        if let Some(path) = compute_hash {
            self.spawn_hash(path);
        }
        if let Some(path) = choose_other {
            self.spawn_choose_other_app(path);
        }
        if let Some(path) = eject {
            self.spawn_disk_eject(path);
        }
        if let Some((path, bundle)) = open_with {
            if bundle.is_empty() {
                self.spawn_open_entries(path);
            } else {
                self.spawn_open_with(path, bundle);
            }
        }
        if let Some((path, stars)) = set_rating {
            self.info.rating = stars;
            self.spawn_set_info_rating(path, stars);
        }
        if let Some((path, ids)) = tag_write {
            self.spawn_write_info_tags(path, ids);
        }
        if let Some((path, name)) = tag_submit {
            self.submit_info_tag(path, name);
        }
    }

    /// 信息面板添加标签：不存在时先创建，再写回文件标签列表。
    /// 写入以提交时刻的 `info.tags` 为基准，连续提交不会用旧快照覆盖对方。
    pub(super) fn submit_info_tag(&mut self, path: String, name: String) {
        let existing = self
            .info
            .all_tags
            .iter()
            .find(|tag| tag.name == name)
            .cloned();
        let current: Vec<String> = self.info.tags.iter().map(|tag| tag.id.clone()).collect();
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let target = path.clone();
        let spawned = thread::Builder::new()
            .name("finder-info-tag-add".into())
            .spawn(move || {
                let tag = match existing {
                    Some(tag) => tag,
                    None => match services.create_tag(name.to_owned(), None) {
                        Ok(tag) => tag,
                        Err(error) => {
                            sink.send(AppEvent::InfoTagsWritten {
                                path: target,
                                result: Err(error),
                            });
                            return;
                        }
                    },
                };
                let mut ids = current;
                if !ids.iter().any(|id| id == &tag.id) {
                    ids.push(tag.id);
                }
                let result = services.set_file_tags(target.clone(), ids);
                sink.send(AppEvent::InfoTagsWritten {
                    path: target,
                    result,
                });
            });
        if spawned.is_err() {
            self.info.open_error = Some("failed to start tag writer".to_owned());
        }
    }
}

/// 读取标签列表与各路径的标签、评分；单次读取失败记下首个错误，其余读取成功的照常返回。
pub(super) type TagsSnapshot = (
    Vec<Tag>,
    HashMap<String, Vec<Tag>>,
    HashMap<String, u8>,
    Option<String>,
);

pub(super) fn load_tags_snapshot(services: &FinderServices, paths: &[String]) -> TagsSnapshot {
    let mut error: Option<String> = None;
    let tags = match services.list_tags_by_usage() {
        Ok(tags) => tags,
        Err(err) => {
            error.get_or_insert(err.message);
            Vec::new()
        }
    };
    let mut path_tags = HashMap::new();
    let mut ratings = HashMap::new();
    for path in paths {
        match services.tags_for(path.clone()) {
            Ok(found) => {
                path_tags.insert(path.clone(), found);
            }
            Err(err) => {
                error.get_or_insert(err.message);
            }
        }
        match services.rating_for(path.clone()) {
            Ok(rating) => {
                ratings.insert(path.clone(), rating);
            }
            Err(err) => {
                error.get_or_insert(err.message);
            }
        }
    }
    (tags, path_tags, ratings, error)
}

/// 信息面板用的单路径标签、全部标签与评分。
pub(super) fn load_info_tags_snapshot(
    services: &FinderServices,
    path: &str,
) -> (Vec<Tag>, Vec<Tag>, u8, Option<String>) {
    let (all_tags, mut path_tags, mut ratings, error) =
        load_tags_snapshot(services, &[path.to_owned()]);
    (
        path_tags.remove(path).unwrap_or_default(),
        all_tags,
        ratings.remove(path).unwrap_or(0),
        error,
    )
}

/// 拼接内联 span 的纯文本（标题级别换算用）。
/// 简介面板的分区标题，对应原版 `.info-section-title`。
pub(super) fn info_section_title(ui: &mut Ui<'_>, label: &str) {
    ui.text(label).text_sm().font_semibold().muted();
}

/// 简介面板的头部身份区：图标在上、名称与摘要居中。
pub(super) fn info_hero(ui: &mut Ui<'_>, icon: &str, name: &str, summary: &str) {
    ui.column()
        .w_fill()
        .items_center()
        .gap(4)
        .py(6)
        .children(|ui| {
            let icon = glyph_for(ui, icon, 40.0);
            show_icon_decorative(ui, &icon, 40.0);
            let title_size = ui.theme().font_size;
            ui.text(name)
                .text_size(title_size)
                .font_semibold()
                .line_clamp(2);
            ui.text(summary).text_sm().muted();
        });
}

pub(super) fn spans_plain(spans: &[crate::logic::markdown::Span]) -> String {
    use crate::logic::markdown::Span;
    let mut out = String::new();
    for span in spans {
        match span {
            Span::Text(text) => out.push_str(text),
            Span::Bold(inner) | Span::Italic(inner) => out.push_str(&spans_plain(inner)),
            Span::Code(code) => out.push_str(code),
            Span::Link { label, .. } => out.push_str(&spans_plain(label)),
        }
    }
    out
}

/// 把内联 span 渲染进 rich_text 段落。
pub(super) fn render_rich_spans<'a, K: Clone>(
    t: &mut cpui::RichTextUi<'_, 'a, K>,
    spans: &[crate::logic::markdown::Span],
) {
    use crate::logic::markdown::Span;
    for span in spans {
        match span {
            Span::Text(text) => {
                t.text(text);
            }
            Span::Bold(inner) => {
                t.bold(spans_plain(inner));
            }
            Span::Italic(inner) => {
                t.italic(spans_plain(inner));
            }
            Span::Code(code) => {
                t.code(code);
            }
            Span::Link { label, .. } => {
                t.text(spans_plain(label)).underline();
            }
        }
    }
}

/// Markdown 段落：单个 rich_text 完成全部内联样式。
pub(super) fn render_markdown_spans(ui: &mut Ui<'_>, spans: &[crate::logic::markdown::Span]) {
    ui.rich_text::<()>(|t| render_rich_spans(t, spans));
}

/// 从视图条目重建契约条目（批量重命名预览只需要名称、路径与类型）。
pub(super) fn entry_from_view(entry: &ViewEntry) -> FileEntry {
    FileEntry {
        name: entry.logic.name.clone(),
        path: entry.logic.path.clone(),
        kind: if entry.is_dir() {
            contracts::EntryKind::Directory
        } else {
            contracts::EntryKind::File
        },
        size: entry.logic.size.max(0.0) as u64,
        modified_ms: entry.logic.modified_ms.map(|value| value as i64),
        created_ms: entry.logic.created_ms.map(|value| value as i64),
        accessed_ms: None,
        is_hidden: false,
        icon: entry.icon.clone(),
    }
}
