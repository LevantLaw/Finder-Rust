use super::*;

impl FinderApp {
    pub(super) fn pump(&mut self) {
        let mut prune_clipboard = false;
        let prev_owner = self.scratch_owner;
        while let Ok(routed) = self.events.try_recv() {
            match routed.target {
                Some(target) => {
                    // 窗口私有事件：切到目标窗口上下文处理，处理完立刻切回进入前的窗口，
                    // 让随后的全局事件始终在进入 `pump` 时的上下文上运行。
                    if self.switch_scratch_for_event(target) {
                        self.handle_event(routed.event, &mut prune_clipboard);
                        self.restore_scratch_owner(prev_owner);
                    }
                    // 目标窗口已关闭：直接丢弃该事件。
                }
                None => {
                    self.handle_event(routed.event, &mut prune_clipboard);
                }
            }
        }
        self.restore_scratch_owner(prev_owner);
        if prune_clipboard {
            self.clipboard
                .retain_existing(|path| Path::new(path).exists());
        }
        self.drain_pending_conflicts();
        self.rebuild_dirty();
        self.settle_pending_select();
    }

    /// 处理单个事件（调用方负责在此之前/之后切好窗口上下文）。
    fn handle_event(&mut self, event: AppEvent, prune_clipboard: &mut bool) {
        // 用单次循环包住 match，保留原逻辑里「跳过当前事件」的 `continue` 写法
        // （`take()` 后条件为 None，循环随即结束）。
        let mut event = Some(event);
        while let Some(event) = event.take() {
            match event {
                AppEvent::DirBatch {
                    pool,
                    seq,
                    path,
                    entries,
                    total,
                    is_final,
                } => {
                    let Some(pane) = self.window.panes.get_mut(pool) else {
                        continue;
                    };
                    if pane.request_seq != seq || pane.path != path {
                        continue;
                    }
                    pane.total = total;
                    if pane.pending_replace {
                        pane.pending_replace = false;
                        pane.replace_batch(entries);
                    } else {
                        pane.merge_batch(entries);
                    }
                    if is_final {
                        pane.loading = false;
                        pane.request_id = None;
                        *prune_clipboard = self.clipboard.mode == ClipMode::Cut;
                    }
                }
                AppEvent::DirFailed {
                    pool,
                    seq,
                    path,
                    message,
                } => {
                    let Some(pane) = self.window.panes.get_mut(pool) else {
                        continue;
                    };
                    if pane.request_seq != seq || pane.path != path {
                        continue;
                    }
                    pane.loading = false;
                    pane.request_id = None;
                    pane.error = Some(message);
                }
                AppEvent::ColumnLoaded {
                    pool,
                    seq,
                    path,
                    result,
                } => {
                    let Some(pane) = self.window.panes.get_mut(pool) else {
                        continue;
                    };
                    if pane.request_seq != seq {
                        continue;
                    }
                    let child_id = child_request_id(pool, seq, false, &path);
                    pane.child_requests.retain(|id| id != &child_id);
                    let hide = pane.hide_settings();
                    let sort = pane.sort;
                    if let Some(column) = pane
                        .columns
                        .iter_mut()
                        .find(|column| column.path == path && column.loading)
                    {
                        column.loading = false;
                        match result {
                            Ok(entries) => {
                                column.entries = process_entries(entries, hide, sort);
                                column.error = None;
                            }
                            Err(message) => {
                                column.error = Some(message);
                            }
                        }
                    }
                }
                AppEvent::TreeLoaded {
                    pool,
                    seq,
                    path,
                    result,
                } => {
                    let Some(pane) = self.window.panes.get_mut(pool) else {
                        continue;
                    };
                    if pane.request_seq != seq {
                        continue;
                    }
                    let child_id = child_request_id(pool, seq, true, &path);
                    pane.child_requests.retain(|id| id != &child_id);
                    pane.tree_loading.remove(&path);
                    let hide = pane.hide_settings();
                    let sort = pane.sort;
                    if let Ok(entries) = result {
                        pane.tree_children
                            .insert(path, process_entries(entries, hide, sort));
                        pane.dirty = true;
                    }
                }
                AppEvent::DirectoryChanged(paths) => {
                    // 同一目录可能正被多个窗口打开，逐个窗口检查并刷新匹配的窗格。
                    // 每个窗口刷新时用该窗口自己的上下文（`reload_pane` → `start_load`
                    // 通过 `window_sink()` 把新的批次事件回传给对应窗口）。
                    self.for_each_window_context(|app| {
                        let mut reload = Vec::new();
                        for (pool, pane) in app.window.panes.iter().enumerate() {
                            if pane.watched_path.is_none() || pane.path == TRASH_PATH {
                                continue;
                            }
                            let current = pane.path.as_str();
                            let matches = paths.iter().any(|changed| changed == current);
                            if matches {
                                reload.push(pool);
                            }
                        }
                        for pool in reload {
                            app.reload_pane(pool);
                        }
                    });
                }
                AppEvent::ImageLoaded { key, bitmap } => {
                    self.images.finish_pending(&key, bitmap);
                }
                AppEvent::OpFinished {
                    op_id,
                    kind,
                    result,
                } => {
                    let dialog_match = self.dialog_op == Some(op_id);
                    match result {
                        Ok(report) => {
                            match kind {
                                OpKind::CreateFolder | OpKind::Rename | OpKind::CreateFile => {
                                    if dialog_match {
                                        self.close_dialog_state();
                                        if let Some(path) = report.completed.first() {
                                            self.pending_select = Some(path.clone());
                                        }
                                    } else if let Some(path) = report.completed.first() {
                                        self.pending_select = Some(path.clone());
                                    }
                                }
                                OpKind::Paste => {
                                    if dialog_match {
                                        self.close_dialog_state();
                                    }
                                    if self.clipboard.mode == ClipMode::Cut {
                                        self.clipboard.finish_paste(&report.completed);
                                    }
                                }
                                _ => {
                                    if dialog_match {
                                        self.close_dialog_state();
                                    }
                                }
                            }
                            match kind {
                                OpKind::Rename => {
                                    self.push_toast(
                                        tr0("ui.runtime.125"),
                                        format!("op-{op_id}"),
                                        true,
                                        false,
                                    );
                                }
                                OpKind::Paste | OpKind::BatchExecute => {
                                    self.push_toast(
                                        tr0("ui.runtime.121"),
                                        format!("op-{op_id}"),
                                        true,
                                        false,
                                    );
                                }
                                OpKind::UndoLast => {
                                    self.next_poll_at = Some(Duration::ZERO);
                                }
                                OpKind::Tags | OpKind::Rating => {
                                    if let Some(failure) = report.failures.first() {
                                        self.show_error_toast(op_id, &failure.message);
                                    }
                                    if !report.completed.is_empty() {
                                        self.spawn_tags_load(report.completed.clone());
                                    }
                                }
                                _ => {}
                            }
                            self.reload_all_panes();
                        }
                        Err(error) => {
                            if matches!(
                                kind,
                                OpKind::Tags
                                    | OpKind::Rating
                                    | OpKind::ShellAction
                                    | OpKind::BatchPreset
                            ) {
                                self.show_error_toast(op_id, &error.message);
                            } else if dialog_match {
                                if matches!(kind, OpKind::CreateFolder | OpKind::Rename) {
                                    self.input_buffers.error = Some(error.message);
                                } else if matches!(kind, OpKind::BatchExecute) {
                                    if let Some(ActiveDialog::BatchRename {
                                        preview_error, ..
                                    }) = self.dialog.as_mut()
                                    {
                                        *preview_error = Some(error.message);
                                    }
                                } else {
                                    self.close_dialog_state();
                                }
                            }
                        }
                    }
                }
                AppEvent::ConflictChecked {
                    op_id,
                    sources,
                    dest_dir,
                    conflicts,
                    mode,
                } => {
                    let check = ConflictCheck {
                        op_id,
                        sources,
                        dest_dir,
                        conflicts,
                        mode,
                    };
                    if self.dialog.is_some() || !self.pending_conflicts.is_empty() {
                        self.pending_conflicts.push_back(check);
                    } else {
                        self.handle_conflict_checked(check);
                    }
                }
                AppEvent::TaskStarted {
                    op_id,
                    task_id: _,
                    result,
                } => match result {
                    Ok(()) => {
                        self.next_poll_at = Some(Duration::ZERO);
                    }
                    Err(error) => {
                        self.show_error_toast(op_id, &error.message);
                    }
                },
                AppEvent::TasksPolled { op_id, snapshots } => {
                    if self.latest_op.get(&OpSlot::TaskPoll).copied() != Some(op_id) {
                        continue;
                    }
                    let previous = std::mem::take(&mut self.task_snapshots);
                    let mut reload = false;
                    for task in &snapshots {
                        let was_terminal = previous
                            .iter()
                            .find(|item| item.id == task.id)
                            .is_some_and(|item| is_terminal_status(item.status));
                        let now_terminal = is_terminal_status(task.status);
                        if now_terminal && !was_terminal {
                            reload = true;
                            match task.status {
                                TaskStatus::Completed => {
                                    self.push_toast(
                                        Self::task_done_text(task),
                                        format!("task-{}", task.id),
                                        task.can_undo,
                                        false,
                                    );
                                }
                                TaskStatus::Failed => {
                                    let message = task
                                        .failures
                                        .first()
                                        .map(|failure| failure.message.clone())
                                        .unwrap_or_else(|| tr0("tasks.literal.067"));
                                    self.push_toast(
                                        message,
                                        format!("task-{}", task.id),
                                        task.can_undo,
                                        true,
                                    );
                                }
                                TaskStatus::Cancelled => {
                                    self.push_toast(
                                        tr0(task_status_label(TaskStatus::Cancelled)),
                                        format!("task-{}", task.id),
                                        task.can_undo,
                                        false,
                                    );
                                }
                                _ => {}
                            }
                            if task.kind == TaskKind::Move && self.clipboard.mode == ClipMode::Cut {
                                self.clipboard
                                    .retain_existing(|path| Path::new(path).exists());
                            }
                        }
                    }
                    self.task_snapshots = snapshots;
                    if reload {
                        self.reload_all_panes();
                    }
                    let active = self
                        .task_snapshots
                        .iter()
                        .any(|task| is_active_status(task.status));
                    if active {
                        self.next_poll_at = Some(self.last_elapsed + Duration::from_millis(200));
                    } else {
                        self.next_poll_at = None;
                    }
                }
                AppEvent::TaskActionDone {
                    op_id,
                    task_id: _,
                    kind,
                    result,
                } => match result {
                    Ok(()) => {
                        if matches!(kind, TaskActionKind::Undo) {
                            self.reload_all_panes();
                        }
                        self.next_poll_at = Some(Duration::ZERO);
                    }
                    Err(error) => {
                        self.show_error_toast(op_id, &error.message);
                    }
                },
                AppEvent::BatchPreviewReady { op_id, result } => {
                    if self.latest_op.get(&OpSlot::BatchPreview).copied() != Some(op_id) {
                        continue;
                    }
                    if let Some(ActiveDialog::BatchRename {
                        preview,
                        preview_error,
                        ..
                    }) = self.dialog.as_mut()
                    {
                        match result {
                            Ok(plan) => {
                                *preview = Some(plan);
                                *preview_error = None;
                            }
                            Err(error) => {
                                *preview_error = Some(error.message);
                            }
                        }
                    }
                }
                AppEvent::PresetsLoaded { op_id: _, presets } => {
                    if let Some(ActiveDialog::BatchRename {
                        presets: slot,
                        presets_loaded,
                        ..
                    }) = self.dialog.as_mut()
                    {
                        *slot = presets;
                        *presets_loaded = true;
                    }
                }
                AppEvent::TagsLoaded {
                    op_id,
                    tags,
                    path_tags,
                    ratings,
                    error,
                } => {
                    if self.latest_op.get(&OpSlot::Tags).copied() != Some(op_id) {
                        continue;
                    }
                    self.tags_cache = tags;
                    self.path_tags = path_tags;
                    self.ratings = ratings;
                    if let Some(message) = error {
                        self.show_error_toast(op_id, &message);
                    }
                    if self.dialog_op == Some(op_id)
                        && matches!(
                            self.dialog,
                            Some(ActiveDialog::NewTag { .. })
                                | Some(ActiveDialog::TagEditor { .. })
                        )
                    {
                        self.close_dialog_state();
                    }
                }
                AppEvent::ExternalDropChecked {
                    op_id,
                    paths,
                    dest_dir,
                    needs_access,
                    force,
                } => {
                    if self.latest_op.get(&OpSlot::ExternalDrop).copied() != Some(op_id) {
                        continue;
                    }
                    if !needs_access.is_empty() {
                        self.set_dialog(
                            ActiveDialog::FolderAccess {
                                paths,
                                dest_dir,
                                denied: needs_access,
                                force,
                            },
                            Some(op_id),
                        );
                        continue;
                    }
                    if self.dialog_op == Some(op_id)
                        && matches!(self.dialog, Some(ActiveDialog::FolderAccess { .. }))
                    {
                        self.close_dialog_state();
                    }
                    let pool = if self.window.panes[self.window.active_pool].path == dest_dir {
                        self.window.active_pool
                    } else {
                        (0..self.window.panes.len())
                            .find(|&index| self.window.panes[index].path == dest_dir)
                            .unwrap_or(self.window.active_pool)
                    };
                    self.apply_drop(
                        pool,
                        dest_dir,
                        DragPaths {
                            paths,
                            source_dir: None,
                        },
                        force,
                    );
                }
                AppEvent::PreviewReady {
                    op_id,
                    path,
                    result,
                } => {
                    if self.ui_latest_op.get(&UiSlot::Preview).copied() != Some(op_id) {
                        continue;
                    }
                    if self.preview.target.as_ref().map(|t| t.path.as_str()) != Some(path.as_str())
                    {
                        continue;
                    }
                    self.preview.loading = false;
                    match result {
                        Ok(content) => {
                            self.preview.truncated = content.truncated;
                            self.preview.tile = Some(crate::preview::tile_from_content(&content));
                            self.preview.error = None;
                            // 图片预览走 ImageLoader 的缩略图解码。
                            if content.kind == contracts::PreviewKind::Image {
                                let key = format!("preview:{}:1600", content.path);
                                self.preview.bitmap_key = Some(key.clone());
                                self.preview.image_path = Some(content.path.clone());
                                if self.images.get(&key).is_none() && self.images.mark_pending(&key)
                                {
                                    images::spawn_image_load(
                                        &self.shared,
                                        key,
                                        ImageKind::Thumbnail {
                                            path: content.path,
                                            max_pixel_size: 1600,
                                        },
                                    );
                                }
                            } else {
                                self.preview.bitmap_key = None;
                                self.preview.image_path = None;
                            }
                        }
                        Err(error) => {
                            self.preview.tile = None;
                            self.preview.error = Some(error.message);
                        }
                    }
                }
                AppEvent::HashComputed {
                    op_id,
                    path,
                    result,
                } => {
                    if self.ui_latest_op.get(&UiSlot::Hash).copied() != Some(op_id) {
                        continue;
                    }
                    if self.info.target.as_deref() != Some(path.as_str()) {
                        continue;
                    }
                    self.info.hashing = false;
                    match result {
                        Ok(hash) => {
                            self.info.hash_cache.insert(path, hash);
                            self.info.hash_error = None;
                        }
                        Err(error) => {
                            self.info.hash_error = Some(error.message);
                        }
                    }
                }
                AppEvent::PhotoMetaLoaded {
                    op_id,
                    path,
                    result,
                } => {
                    if self.ui_latest_op.get(&UiSlot::InfoMeta).copied() != Some(op_id) {
                        continue;
                    }
                    if self.info.target.as_deref() != Some(path.as_str()) {
                        continue;
                    }
                    self.info.meta_loaded = true;
                    match result {
                        Ok(meta) => {
                            self.info.meta = Some(meta);
                            self.info.meta_error = None;
                        }
                        Err(error) => {
                            self.info.meta = None;
                            self.info.meta_error = Some(error.message);
                        }
                    }
                }
                AppEvent::VolumeLoaded {
                    op_id,
                    path,
                    volume,
                } => {
                    if self.ui_latest_op.get(&UiSlot::Volume).copied() != Some(op_id) {
                        continue;
                    }
                    if self.window.active().path != path {
                        continue;
                    }
                    self.info.volume = volume;
                }
                AppEvent::AppsLoaded {
                    op_id,
                    path,
                    default_app,
                    candidates,
                    error,
                } => {
                    if self.ui_latest_op.get(&UiSlot::DefaultApp).copied() != Some(op_id) {
                        continue;
                    }
                    if self.info.target.as_deref() != Some(path.as_str()) {
                        continue;
                    }
                    self.info.default_app = default_app.clone();
                    self.info.candidates = candidates;
                    self.info.selected_app =
                        default_app.map(|app| app.bundle_id).unwrap_or_default();
                    if let Some(message) = error {
                        self.info.open_error = Some(message);
                    }
                }
                AppEvent::OtherAppChosen {
                    op_id,
                    path,
                    result,
                } => {
                    if self.ui_latest_op.get(&UiSlot::DefaultApp).copied() != Some(op_id) {
                        continue;
                    }
                    if self.info.target.as_deref() != Some(path.as_str()) {
                        continue;
                    }
                    match result {
                        Ok(Some(choice)) => {
                            self.info.selected_app = choice.bundle_id.clone();
                            self.info.open_error = None;
                            self.spawn_open_with(path, choice.bundle_id);
                        }
                        Ok(None) => {}
                        Err(error) => {
                            self.info.open_error = Some(error.message);
                        }
                    }
                }
                AppEvent::RatingSaved {
                    path,
                    stars,
                    result,
                    ..
                } => {
                    if self.info.target.as_deref() != Some(path.as_str()) {
                        continue;
                    }
                    match result {
                        Ok(()) => {
                            self.info.open_error = None;
                            self.info.rating = stars;
                        }
                        Err(error) => {
                            self.info.open_error = Some(error.message);
                        }
                    }
                }
                AppEvent::VolumeEjected {
                    op_id,
                    path: _,
                    result,
                } => {
                    if self.ui_latest_op.get(&UiSlot::Volume).copied() != Some(op_id) {
                        continue;
                    }
                    match result {
                        Ok(()) => {
                            self.info.volume = None;
                            self.info.open_error = None;
                            self.reload_all_panes();
                            self.spawn_home_load();
                            if self.tools_loaded {
                                self.spawn_disk_load();
                            }
                        }
                        Err(error) => {
                            self.info.open_error = Some(error.message);
                        }
                    }
                }
                AppEvent::InfoTagsWritten { path, result } => {
                    if self.info.target.as_deref() != Some(path.as_str()) {
                        continue;
                    }
                    match result {
                        Ok(()) => {
                            self.info.open_error = None;
                            self.respawn_info_tags(&path);
                        }
                        Err(error) => {
                            self.info.open_error = Some(error.message);
                        }
                    }
                }
                AppEvent::InfoOpenDone { path, result } => {
                    if self.info.target.as_deref() != Some(path.as_str()) {
                        continue;
                    }
                    if let Err(error) = result {
                        self.info.open_error = Some(error.message);
                    }
                }
                AppEvent::InfoTagsLoaded {
                    op_id,
                    path,
                    tags,
                    all_tags,
                    rating,
                    error,
                } => {
                    if self.ui_latest_op.get(&UiSlot::InfoTags).copied() != Some(op_id) {
                        continue;
                    }
                    if self.info.target.as_deref() != Some(path.as_str()) {
                        continue;
                    }
                    self.info.tags = tags;
                    self.info.all_tags = all_tags;
                    self.info.rating = rating;
                    if let Some(message) = error {
                        self.info.open_error = Some(message);
                    }
                }
                AppEvent::SearchUpdated {
                    op_id,
                    request_id,
                    event,
                } => {
                    // 三重校验：op_id 最新、request_id 匹配、浮层仍打开；任一不符丢弃。
                    if self.ui_latest_op.get(&UiSlot::Search).copied() != Some(op_id) {
                        continue;
                    }
                    if !self.search.open || self.search.request_id != request_id {
                        continue;
                    }
                    self.search.hits = crate::search_ui::hits_from_contract(event.hits);
                    self.search.status = Some(event.status);
                    self.search.has_more = event.has_more;
                    self.search.loading = !event.done;
                    self.search.error = None;
                    self.search.active = crate::logic::search_model::clamp_active(
                        self.search.active,
                        self.search.hits.len(),
                    );
                    // 新快照可能换了活动命中，右侧预览跟随。
                    self.sync_search_preview();
                }
                AppEvent::SearchFinished {
                    op_id,
                    request_id,
                    result,
                } => {
                    if self.ui_latest_op.get(&UiSlot::Search).copied() != Some(op_id) {
                        continue;
                    }
                    if !self.search.open || self.search.request_id != request_id {
                        continue;
                    }
                    self.search.loading = false;
                    // 请求结束即清空编号：之后的改词或关闭不再取消一个已完成的请求。
                    self.search.request_id.clear();
                    if let Err(error) = result {
                        self.search.error = Some(error.message);
                    }
                }
                AppEvent::IndexUpdated { op_id, result } => {
                    let for_overlay =
                        self.ui_latest_op.get(&UiSlot::SearchIndex).copied() == Some(op_id);
                    let for_settings = self.ui_latest_op.get(&UiSlot::Settings).copied()
                        == Some(op_id)
                        && self.settings.open
                        && self.settings.page == SettingsPage::Search;
                    if !for_overlay && !for_settings {
                        continue;
                    }
                    if for_overlay {
                        self.search.indexing = false;
                    }
                    match result {
                        Ok(status) => {
                            if for_overlay {
                                self.search.status = Some(status.clone());
                                if self.search.open && !is_blank_query(&self.search.query) {
                                    self.search_debounce_deadline =
                                        Some(self.last_elapsed + SEARCH_DEBOUNCE);
                                }
                            }
                            if for_settings {
                                if let Some(SettingsPageData::Search(d)) =
                                    self.settings.data.as_mut()
                                {
                                    d.busy = false;
                                    d.scanning = status.scanning;
                                    d.index_status =
                                        tr("p2.searchIndexed", &[status.indexed.to_string()]);
                                }
                            }
                        }
                        Err(error) => {
                            if for_settings {
                                if let Some(SettingsPageData::Search(d)) =
                                    self.settings.data.as_mut()
                                {
                                    d.busy = false;
                                    d.message = Some(error.message.clone());
                                }
                            }
                            if for_overlay {
                                self.search.error = Some(error.message);
                            }
                        }
                    }
                }
                AppEvent::SearchIndexCleared { op_id, result } => {
                    if self.ui_latest_op.get(&UiSlot::Settings).copied() != Some(op_id) {
                        continue;
                    }
                    if let Some(SettingsPageData::Search(d)) = self.settings.data.as_mut() {
                        d.busy = false;
                        match result {
                            Ok(()) => {
                                self.settings.index_cleared = true;
                                d.message = Some(tr0("ui.068"));
                            }
                            Err(error) => {
                                d.message = Some(error.message);
                            }
                        }
                    }
                }
                AppEvent::SearchConfigLoaded {
                    options,
                    custom_folders,
                    status,
                } => {
                    if !self.search.open {
                        continue;
                    }
                    self.search.options = options;
                    self.search.custom_folders = custom_folders;
                    if status.is_some() {
                        self.search.status = status;
                    }
                    self.search.config_loaded = true;
                    if self.search.scope == SearchScope::Global && !self.search.indexing {
                        self.spawn_index_directories();
                    }
                    if !is_blank_query(&self.search.query) {
                        self.search_debounce_deadline = Some(self.last_elapsed + SEARCH_DEBOUNCE);
                    }
                }
                AppEvent::SettingsLoaded { op_id, page, data } => {
                    if self.ui_latest_op.get(&UiSlot::Settings).copied() != Some(op_id) {
                        continue;
                    }
                    if !self.settings.open || self.settings.page != page {
                        continue;
                    }
                    self.settings.loading = false;
                    self.settings.data = Some(data);
                }
                AppEvent::SettingSaved { key, value, result } => {
                    self.settings.saving.remove(&key);
                    if let Err(error) = result {
                        self.rollback_setting(&key, &value);
                        self.settings.error = Some(error.message);
                    }
                }
                AppEvent::AppSettingsSaveDone {
                    key,
                    previous,
                    result,
                    language,
                    manager,
                    appearance,
                } => {
                    self.settings.saving.remove(&key);
                    match result {
                        Ok(()) => {
                            if let Some(language) = language {
                                self.language = language.clone();
                                self.settings.apply_setting("app_language", &language);
                            }
                            if let Some(outcome) = manager {
                                self.settings.apply_manager(outcome);
                            }
                            if let Some(appearance) = appearance {
                                self.apply_appearance_setting(&appearance);
                            }
                        }
                        Err(error) => {
                            self.settings.error = Some(error.message.clone());
                            if let Some(previous) = previous {
                                self.settings.apply_setting(&key, &previous);
                                if key == "app_language" {
                                    self.language = i18n::install_for(&previous);
                                }
                            }
                            // 默认管理器切换失败：开关回到服务当前状态并清掉忙碌标记，
                            // 错误文本同时写进 manager_message。
                            if let Some(outcome) = manager {
                                self.settings.apply_manager(outcome);
                            }
                        }
                    }
                }
                AppEvent::ShortcutsLoaded {
                    op_id,
                    action,
                    id,
                    result,
                } => {
                    if self.ui_latest_op.get(&UiSlot::Settings).copied() != Some(op_id) {
                        continue;
                    }
                    self.settings.saving.remove("__shortcuts__");
                    match result {
                        Ok(list) => {
                            self.apply_shortcut_list(list);
                            match action {
                                ShortcutOp::Load => {}
                                ShortcutOp::Set | ShortcutOp::Reset => {
                                    self.settings.draft = None;
                                    self.settings.recording = None;
                                    self.settings.conflict = None;
                                    self.settings.recording_error = None;
                                    self.settings.draft_id = None;
                                }
                                ShortcutOp::ResetAll => {
                                    self.settings.draft = None;
                                    self.settings.recording = None;
                                    self.settings.conflict = None;
                                    self.settings.recording_error = None;
                                    self.settings.draft_id = None;
                                }
                            }
                        }
                        Err(error) => {
                            if let Some(id) = id {
                                self.settings.draft_id = Some(id);
                            }
                            self.settings.error = Some(error.message);
                        }
                    }
                }
                AppEvent::MigrationActionDone { result } => {
                    self.migration.busy = false;
                    self.migration.confirm_open = false;
                    match result {
                        Ok(status) => {
                            let notice = if status.migrated {
                                Some(tr0("p2.migration.migratedNotice"))
                            } else if status.rolled_back {
                                Some(tr0("p2.migration.rolledBackNotice"))
                            } else {
                                None
                            };
                            self.migration.status = Some(status);
                            self.migration.notice = notice;
                            self.migration.error = None;
                            // 让主题、字号、会话等启动时缓存下一帧重读。
                            self.settings_version = self.settings_version.wrapping_add(1);
                        }
                        Err(error) => {
                            self.migration.error = Some(error.message);
                        }
                    }
                }
                AppEvent::OpenWithLoaded { op_id, data } => {
                    if self.ui_latest_op.get(&UiSlot::Settings).copied() != Some(op_id) {
                        continue;
                    }
                    let mut data = data;
                    data.loading = false;
                    self.settings.open_with = Some(data.clone());
                    if let Some(SettingsPageData::OpenWith(page)) = self.settings.data.as_mut() {
                        page.default_rows = data.default_rows;
                        page.installed = data.installed;
                        page.apps = data.apps;
                        page.default_apps = data.default_apps;
                        page.loading = false;
                    }
                }
                AppEvent::ContextOpenWithLoaded {
                    op_id,
                    path,
                    candidates,
                } => {
                    if self.context_open_with_path.as_deref() != Some(path.as_str())
                        || self.context_open_with_op != op_id
                    {
                        continue;
                    }
                    self.context_open_with = candidates;
                }
                AppEvent::MoveFolderChosen { paths, dest_dir } => {
                    if let Some(dest_dir) = dest_dir {
                        let current = self.window.panes[self.window.active_pool].path.clone();
                        if dest_dir != current {
                            self.enqueue_task(
                                TaskKind::Move,
                                paths,
                                Some(dest_dir),
                                ConflictAction::KeepBoth,
                            );
                        }
                    }
                }
                AppEvent::SessionSaved { result } => {
                    self.session_save_spawned = false;
                    self.next_session_save_at = None;
                    if let Err(error) = result {
                        self.push_toast(
                            error.message,
                            format!("session-save-{}", self.last_elapsed.as_millis()),
                            false,
                            true,
                        );
                    }
                }
                AppEvent::DirectoryPrefsLoaded { pool, path, raw } => {
                    if self
                        .window
                        .panes
                        .get(pool)
                        .is_none_or(|pane| pane.path != path)
                    {
                        continue;
                    }
                    self.apply_directory_prefs(pool, raw.as_deref());
                }
                AppEvent::DirectoryPrefsSaved {
                    pool,
                    path,
                    reset,
                    result,
                } => {
                    if let Err(error) = result {
                        self.push_toast(
                            error.message,
                            format!("dir-prefs-{}", self.last_elapsed.as_millis()),
                            false,
                            true,
                        );
                    } else if reset {
                        // 重置后恢复全局默认的视图与排序。
                        let (view, global_sort) = self.global_defaults();
                        let Some(pane) = self.window.panes.get_mut(pool) else {
                            continue;
                        };
                        if pane.path != path {
                            continue;
                        }
                        pane.sort = global_sort;
                        pane.view_mode = view;
                        if view == ViewMode::Columns {
                            pane.reset_columns();
                        }
                        pane.sort_entries();
                    }
                }
                AppEvent::HomeDataLoaded { op_id, result } => {
                    if self.latest_op.get(&OpSlot::Home).copied() != Some(op_id) {
                        continue;
                    }
                    self.home.loading = false;
                    self.home_loaded = true;
                    match result {
                        Ok(data) => {
                            if !self.home_prefs_local {
                                self.home.prefs = data.prefs;
                            }
                            self.home.disks = data.disks;
                            self.sync_volume_icons();
                            self.home.favorites = data.favorites;
                            self.home.tags = data.tags;
                            self.home.tag_paths = data.tag_paths;
                            self.home.script_map = data.script_map;
                            self.home.error = None;
                        }
                        Err(error) => self.home.error = Some(error.message),
                    }
                }
                AppEvent::HomeSearchDone {
                    op_id,
                    query,
                    result,
                } => {
                    if self.latest_op.get(&OpSlot::HomeSearch).copied() != Some(op_id) {
                        continue;
                    }
                    if query != self.home.query.trim() {
                        continue;
                    }
                    match result {
                        Ok(hits) => self.home.search_hits = hits,
                        Err(_) => self.home.search_hits.clear(),
                    }
                }
                AppEvent::DiskEjected {
                    op_id,
                    path,
                    result,
                } => match result {
                    Ok(()) => {
                        self.push_toast(
                            tr("p2.tools.ejected", &[crate::logic::home::basename(&path)]),
                            format!("disk-eject-{op_id}"),
                            false,
                            false,
                        );
                        self.spawn_home_load();
                        if self.tools_loaded {
                            self.spawn_disk_load();
                        }
                    }
                    Err(_) => {
                        self.push_toast(
                            tr(
                                "home.disk.eject_failed",
                                &[crate::logic::home::basename(&path)],
                            ),
                            format!("disk-eject-{op_id}"),
                            false,
                            true,
                        );
                        if self.window.workspace == Some(WorkspacePage::Tools) {
                            self.tools.error = Some(tr0("disk.eject-error"));
                        }
                    }
                },
                AppEvent::ScriptStarted {
                    op_id,
                    name,
                    result,
                } => match result {
                    Ok(()) => self.push_toast(
                        tr("home.script.started", &[name]),
                        format!("script-start-{op_id}"),
                        false,
                        false,
                    ),
                    Err(error) => {
                        self.push_toast(error.message, format!("script-start-{op_id}"), false, true)
                    }
                },
                AppEvent::SystemOpenDone {
                    op_id,
                    kind,
                    result,
                } => {
                    if let Err(error) = result {
                        let message = if kind == SystemOpenKind::OpenUrl {
                            tr0("settings.review.open_failed")
                        } else {
                            error.message
                        };
                        self.push_toast(message, format!("system-open-{op_id}"), false, true);
                    }
                }
                AppEvent::StagingLoaded { op_id, result } => {
                    if self.latest_op.get(&OpSlot::Delivery).copied() != Some(op_id) {
                        continue;
                    }
                    match result {
                        Ok(entries) => {
                            self.delivery.staging = entries;
                            self.delivery.error = None;
                            if let Some(after) = self.staging_after.take() {
                                match after {
                                    StagingAfter::ToastStaged => self.push_toast(
                                        tr0("p2.delivery.staged"),
                                        format!("staging-{op_id}"),
                                        false,
                                        false,
                                    ),
                                    StagingAfter::ToastCleared => self.push_toast(
                                        tr0("p2.delivery.cleared"),
                                        format!("staging-{op_id}"),
                                        false,
                                        false,
                                    ),
                                    StagingAfter::OpenDelivery => {
                                        self.window.workspace = Some(WorkspacePage::Delivery);
                                        self.delivery.tab = DeliveryTab::Staging;
                                        self.push_toast(
                                            tr0("p2.delivery.staged"),
                                            format!("staging-{op_id}"),
                                            false,
                                            false,
                                        );
                                    }
                                }
                            }
                        }
                        Err(error) => {
                            self.staging_after = None;
                            self.delivery.error = Some(error.message);
                        }
                    }
                }
                AppEvent::LocalSendLoaded {
                    op_id,
                    status,
                    airdrop_ok,
                    menu_bar,
                } => {
                    if self.latest_op.get(&OpSlot::Delivery).copied() != Some(op_id) {
                        continue;
                    }
                    self.delivery_loaded = true;
                    self.delivery.alias = status.alias.clone();
                    self.delivery.receive_dir = status.receive_directory.clone();
                    self.delivery.status = Some(status);
                    self.delivery.airdrop_ok = Some(airdrop_ok);
                    self.delivery.menu_bar = menu_bar;
                }
                AppEvent::LocalSendActionDone {
                    op_id,
                    kind,
                    result,
                } => {
                    self.delivery.busy = false;
                    match result {
                        Ok(status) => {
                            self.delivery.error = None;
                            match kind {
                                LocalSendActionKind::SetAlias => {
                                    self.delivery.alias = status.alias.clone();
                                    self.push_toast(
                                        tr0("p2.localsend.aliasSaved"),
                                        format!("ls-action-{op_id}"),
                                        false,
                                        false,
                                    );
                                }
                                LocalSendActionKind::SetDir => {
                                    self.delivery.receive_dir = status.receive_directory.clone();
                                    self.push_toast(
                                        tr0("p2.localsend.dirSaved"),
                                        format!("ls-action-{op_id}"),
                                        false,
                                        false,
                                    );
                                }
                                LocalSendActionKind::Start => self.push_toast(
                                    tr0("p2.localsend.started"),
                                    format!("ls-action-{op_id}"),
                                    false,
                                    false,
                                ),
                                LocalSendActionKind::Stop => self.push_toast(
                                    tr0("p2.localsend.stopped"),
                                    format!("ls-action-{op_id}"),
                                    false,
                                    false,
                                ),
                                LocalSendActionKind::SetEnabled => {}
                            }
                            self.delivery.status = Some(status);
                        }
                        Err(error) => self.delivery.error = Some(error.message),
                    }
                }
                AppEvent::LocalSendConnected { op_id, result } => match result {
                    Ok(device) => {
                        let text = tr(
                            "p2.localsend.connected",
                            &[
                                device.alias.clone(),
                                device.address.clone(),
                                device.port.to_string(),
                            ],
                        );
                        self.delivery.device = Some(device);
                        self.delivery.error = None;
                        self.delivery.notice = Some(text.clone());
                        self.push_toast(text, format!("ls-connect-{op_id}"), false, false);
                    }
                    Err(error) => {
                        self.delivery.device = None;
                        self.delivery.error = Some(error.message);
                    }
                },
                AppEvent::LocalSendSent { op_id, result } => {
                    self.delivery.busy = false;
                    match result {
                        Ok(report) => {
                            self.delivery.pin_prompt = false;
                            self.delivery.pin_value.clear();
                            self.delivery.pin_error = None;
                            self.delivery.error = None;
                            if report.sent == 0 && !report.skipped.is_empty() {
                                let text = tr(
                                    "p2.localsend.sentSkipped",
                                    &[report.sent.to_string(), report.skipped.len().to_string()],
                                );
                                self.push_toast(text, format!("ls-send-{op_id}"), false, false);
                            } else {
                                let text = tr("w4.egibxwnut.hxsy", &[report.sent.to_string()]);
                                self.push_toast(text, format!("ls-send-{op_id}"), false, false);
                            }
                        }
                        Err(error) => {
                            let message = error.message;
                            if message.contains("PIN") {
                                self.delivery.pin_prompt = true;
                                self.delivery.pin_error = Some(message);
                                self.delivery.error = None;
                            } else {
                                self.delivery.error = Some(message);
                            }
                        }
                    }
                }
                AppEvent::LocalSendIncoming { op_id, request } => {
                    if self.latest_op.get(&OpSlot::DeliveryIncoming).copied() != Some(op_id) {
                        self.delivery.incoming_busy = false;
                        continue;
                    }
                    self.delivery.incoming_busy = false;
                    if self.window.workspace != Some(WorkspacePage::Delivery) {
                        continue;
                    }
                    if let Some(request) = request {
                        if self.delivery.incoming.is_none() {
                            self.delivery.incoming_dir = request.default_directory.clone();
                            self.delivery.incoming = Some(request);
                        }
                    }
                }
                AppEvent::IncomingResponded {
                    op_id,
                    accepted,
                    result,
                } => {
                    self.delivery.incoming_busy = false;
                    match result {
                        Ok(()) => {
                            if accepted {
                                let count = self
                                    .delivery
                                    .incoming
                                    .as_ref()
                                    .map(|request| request.files.len())
                                    .unwrap_or(0);
                                let text = tr(
                                    "p2.localsend.received",
                                    &[count.to_string(), self.delivery.incoming_dir.clone()],
                                );
                                self.delivery.notice = Some(text.clone());
                                self.push_toast(text, format!("ls-recv-{op_id}"), false, false);
                            }
                            self.delivery.incoming = None;
                            self.delivery.error = None;
                        }
                        Err(error) => {
                            // 保留请求，对话框重新打开，错误显示在页面错误条。
                            self.delivery.error = Some(error.message);
                        }
                    }
                }
                AppEvent::AirdropDone { op_id, result } => match result {
                    Ok(()) => self.push_toast(
                        tr0("p2.delivery.airdropSent"),
                        format!("airdrop-{op_id}"),
                        false,
                        false,
                    ),
                    Err(error) => {
                        self.push_toast(error.message, format!("airdrop-{op_id}"), false, true)
                    }
                },
                AppEvent::MenuBarToggled {
                    op_id,
                    running,
                    result,
                } => match result {
                    Ok(()) => {
                        self.delivery.menu_bar = running;
                        let text = if running {
                            tr0("p2.delivery.menuBarOn")
                        } else {
                            tr0("p2.delivery.menuBarOff")
                        };
                        self.push_toast(text, format!("menubar-{op_id}"), false, false);
                    }
                    Err(error) => {
                        self.push_toast(error.message, format!("menubar-{op_id}"), false, true)
                    }
                },
                AppEvent::NetworkDiscovered { op_id, servers } => {
                    if self.latest_op.get(&OpSlot::NetworkDiscover).copied() != Some(op_id) {
                        continue;
                    }
                    self.network.discovering = false;
                    self.network.servers = servers;
                }
                AppEvent::MountParsed {
                    op_id,
                    input,
                    result,
                } => {
                    if self.latest_op.get(&OpSlot::NetworkMount).copied() != Some(op_id) {
                        continue;
                    }
                    if input != self.network.mount_input.trim() {
                        continue;
                    }
                    match result {
                        Ok(parsed) => {
                            self.network.parsed = Some(parsed);
                            self.network.parse_error = None;
                        }
                        Err(_) => {
                            self.network.parsed = None;
                            let lower = input.to_ascii_lowercase();
                            let key = if lower.starts_with("webdav://")
                                || lower.starts_with("http://")
                                || lower.starts_with("https://")
                            {
                                "network.webdav-invalid-address"
                            } else {
                                "network.invalid-address"
                            };
                            self.network.parse_error = Some(key.to_owned());
                        }
                    }
                }
                AppEvent::MountDone { op_id, result } => match result {
                    Ok(mount) => {
                        self.network.error = None;
                        self.push_toast(
                            tr(
                                "p2.network.mounted",
                                std::slice::from_ref(&mount.mount_point),
                            ),
                            format!("mount-{op_id}"),
                            false,
                            false,
                        );
                        self.spawn_mounts_load();
                    }
                    Err(error) => {
                        self.network.error = Some(mount_error_text(&error));
                    }
                },
                AppEvent::UnmountDone {
                    op_id,
                    mount_point,
                    result,
                } => match result {
                    Ok(()) => {
                        self.network.error = None;
                        self.push_toast(
                            tr("p2.network.unmounted", &[mount_point]),
                            format!("unmount-{op_id}"),
                            false,
                            false,
                        );
                        self.spawn_mounts_load();
                    }
                    Err(error) => {
                        self.push_toast(error.message, format!("unmount-{op_id}"), false, true);
                    }
                },
                AppEvent::MountsLoaded { op_id: _, mounts } => {
                    self.mounts_loaded = true;
                    self.network.mounts = mounts;
                    // 网络挂载与侧栏「磁盘」共用按路径缓存的原生图标（只后台读一次）。
                    self.sync_volume_icons();
                }
                AppEvent::MountIconsLoaded { icons } => {
                    for (point, encoded) in icons {
                        let bitmap = encoded.as_deref().and_then(|raw| {
                            use base64::Engine;
                            let bytes =
                                base64::engine::general_purpose::STANDARD.decode(raw).ok()?;
                            cpui::Bitmap::from_png(&bytes).ok()
                        });
                        self.mount_icons.insert(point, bitmap);
                    }
                }
                AppEvent::LocationsLoaded { op_id, result } => {
                    if self.latest_op.get(&OpSlot::NetworkLocations).copied() != Some(op_id) {
                        continue;
                    }
                    match result {
                        Ok(locations) => {
                            self.network.locations = locations;
                            self.network.error = None;
                        }
                        Err(error) => self.network.error = Some(error.message),
                    }
                }
                AppEvent::LocationSaved { op_id, result } => match result {
                    Ok(locations) => {
                        self.network.locations = locations;
                        self.network.error = None;
                        self.push_toast(
                            tr0("p2.network.locationSaved"),
                            format!("location-{op_id}"),
                            false,
                            false,
                        );
                    }
                    Err(error) => self.network.error = Some(error.message),
                },
                AppEvent::LocationDeleted { op_id: _, result } => match result {
                    Ok(locations) => {
                        self.network.locations = locations;
                        self.network.error = None;
                    }
                    Err(error) => self.network.error = Some(error.message),
                },
                AppEvent::SftpFingerprintDone { op_id: _, result } => match result {
                    Ok(fingerprint) => {
                        self.network.sftp_form.trusted_fingerprint = fingerprint.clone();
                        self.network.fingerprint_notice = Some(fingerprint);
                        self.network.error = None;
                    }
                    Err(error) => self.network.error = Some(error.message),
                },
                AppEvent::SftpListed {
                    op_id,
                    path,
                    result,
                } => {
                    if self.latest_op.get(&OpSlot::Sftp).copied() != Some(op_id) {
                        continue;
                    }
                    if path != self.network.sftp_cwd {
                        continue;
                    }
                    self.network.busy = false;
                    match result {
                        Ok(entries) => {
                            self.network.error = None;
                            self.network.sftp_entries = entries;
                            if self.network.sftp_request.is_none() {
                                if let Some(request) = self.pending_sftp_request.take() {
                                    let username = request.username.clone();
                                    let host = request.host.clone();
                                    let cwd = self.network.sftp_cwd.clone();
                                    self.network.sftp_request = Some(request);
                                    let text = tr("p2.network.connected", &[username, host, cwd]);
                                    self.network.notice = Some(text.clone());
                                    self.push_toast(
                                        text,
                                        format!("sftp-connect-{op_id}"),
                                        false,
                                        false,
                                    );
                                }
                            }
                        }
                        Err(error) => {
                            if self.network.sftp_request.is_none() {
                                self.pending_sftp_request = None;
                            }
                            self.network.error = Some(error.message);
                        }
                    }
                }
                AppEvent::SftpReadDone {
                    op_id,
                    path,
                    result,
                } => {
                    if self.latest_op.get(&OpSlot::SftpRead).copied() != Some(op_id) {
                        continue;
                    }
                    if self.network.pending_edit_path.as_deref() != Some(path.as_str()) {
                        continue;
                    }
                    self.network.pending_edit_path = None;
                    match result {
                        Ok(bytes) => match String::from_utf8(bytes) {
                            Ok(text) => {
                                let original = text.clone();
                                self.network.sftp_editing = Some(SftpEdit {
                                    path,
                                    text,
                                    original,
                                });
                                self.network.error = None;
                            }
                            Err(_) => {
                                self.network.error = Some(tr0("p2.network.binary_not_editable"));
                            }
                        },
                        Err(error) => self.network.error = Some(error.message),
                    }
                }
                AppEvent::SftpWriteDone {
                    op_id,
                    path,
                    result,
                } => match result {
                    Ok(()) => {
                        if let Some(edit) = self.network.sftp_editing.as_mut() {
                            if edit.path == path {
                                edit.original = edit.text.clone();
                            }
                        }
                        self.network.error = None;
                        self.push_toast(
                            tr("p2.network.pushedBack", &[path]),
                            format!("sftp-write-{op_id}"),
                            false,
                            false,
                        );
                    }
                    Err(error) => self.network.error = Some(error.message),
                },
                AppEvent::FolderChosen {
                    op_id,
                    purpose,
                    result,
                } => {
                    if self.pending_choose != Some(purpose) {
                        continue;
                    }
                    self.pending_choose = None;
                    match result {
                        // 用户取消：不改任何状态。
                        Ok(None) => {}
                        Ok(Some(path)) => {
                            self.refresh_sandbox();
                            match purpose {
                                ChooseFolderPurpose::LocalSendReceiveDir => {
                                    self.delivery.receive_dir = path.clone();
                                    self.spawn_localsend_action(
                                        LocalSendActionKind::SetDir,
                                        move |services| {
                                            services.localsend_set_receive_directory(path)
                                        },
                                    );
                                }
                                ChooseFolderPurpose::IncomingDir => {
                                    self.delivery.incoming_dir = path;
                                }
                                ChooseFolderPurpose::SftpKey => {
                                    self.network.sftp_form.key_path = path;
                                }
                                _ => {}
                            }
                        }
                        Err(error) => {
                            self.refresh_sandbox();
                            self.push_toast(
                                error.message,
                                format!("choose-folder-{op_id}"),
                                false,
                                true,
                            );
                        }
                    }
                }
                AppEvent::SandboxLoaded { op_id, status } => {
                    if self.latest_op.get(&OpSlot::Sandbox).copied() != Some(op_id) {
                        continue;
                    }
                    self.sandbox.status = Some(status);
                    self.sandbox.loading = false;
                    self.sandbox.busy = false;
                    self.sandbox.error = None;
                }
                AppEvent::FolderRevoked {
                    op_id,
                    path,
                    result,
                } => {
                    if self.latest_op.get(&OpSlot::Sandbox).copied() != Some(op_id) {
                        continue;
                    }
                    match result {
                        Ok(()) => {
                            if let Some(status) = self.sandbox.status.as_mut() {
                                status.authorized_roots.retain(|root| root != &path);
                                status.unavailable_roots.retain(|root| root != &path);
                            }
                            self.sandbox.notice = Some(tr0("sandbox.revoked"));
                            self.push_toast(
                                tr0("sandbox.revoked"),
                                format!("sandbox-revoke-{op_id}"),
                                false,
                                false,
                            );
                            self.refresh_sandbox();
                        }
                        Err(error) => {
                            self.sandbox.error = Some(error.message.clone());
                            self.sandbox.busy = false;
                            self.push_toast(
                                error.message,
                                format!("sandbox-revoke-{op_id}"),
                                false,
                                true,
                            );
                            self.refresh_sandbox();
                        }
                    }
                }
                AppEvent::BridgeStatusLoaded { op_id, status } => {
                    if self.latest_op.get(&OpSlot::Bridge).copied() != Some(op_id) {
                        continue;
                    }
                    self.bridge_status = Some(status);
                }
                AppEvent::MigrationLoaded { op_id, result } => {
                    if self.latest_op.get(&OpSlot::Migration).copied() != Some(op_id) {
                        continue;
                    }
                    match result {
                        Ok(status) => {
                            self.migration.status = Some(status);
                            self.migration.error = None;
                        }
                        Err(error) => self.migration.error = Some(error.message),
                    }
                }
                AppEvent::DiskListLoaded { op_id, result } => {
                    if self.latest_op.get(&OpSlot::Disk).copied() != Some(op_id) {
                        continue;
                    }
                    match result {
                        Ok(disks) => {
                            self.tools.disks = disks;
                            self.tools.error = None;
                            self.sync_volume_icons();
                        }
                        Err(error) => self.tools.error = Some(error.message),
                    }
                }
                AppEvent::ContainerMountsLoaded { mounts } => {
                    self.container_mounts = mounts;
                }
                AppEvent::PhotoMetaDone {
                    op_id,
                    path: _,
                    result,
                } => {
                    if self.latest_op.get(&OpSlot::Photo).copied() != Some(op_id) {
                        continue;
                    }
                    match result {
                        Ok(meta) => {
                            self.tools.meta = Some(meta);
                            self.tools.error = None;
                        }
                        Err(error) => self.tools.error = Some(error.message),
                    }
                }
                AppEvent::PhotoCoverDone {
                    op_id,
                    directory: _,
                    result,
                } => {
                    if self.latest_op.get(&OpSlot::Photo).copied() != Some(op_id) {
                        continue;
                    }
                    match result {
                        Ok(Some(cover)) => {
                            self.tools.notice =
                                Some(tr("p2.tools.cover", std::slice::from_ref(&cover.path)));
                            self.tools.cover = Some(cover.path);
                        }
                        Ok(None) => {
                            self.tools.cover = None;
                            self.tools.notice = Some(tr0("p2.tools.noImages"));
                        }
                        Err(error) => self.tools.error = Some(error.message),
                    }
                }
                AppEvent::PhotoAnalysisDone {
                    op_id,
                    path: _,
                    result,
                } => {
                    if self.latest_op.get(&OpSlot::Photo).copied() != Some(op_id) {
                        continue;
                    }
                    self.tools.analyzing = false;
                    match result {
                        Ok(analysis) => {
                            self.tools.analysis = Some(analysis);
                            self.tools.error = None;
                        }
                        Err(error) => {
                            self.tools.error =
                                Some(if error.code == contracts::ErrorCode::Unsupported {
                                    tr0("p2.tools.aiDisabled")
                                } else {
                                    error.message
                                });
                        }
                    }
                }
                AppEvent::PhotoStatsLoaded {
                    op_id: _,
                    result: _,
                } => {}
                AppEvent::PluginsLoaded { op_id, result } => {
                    if self.latest_op.get(&OpSlot::Plugins).copied() != Some(op_id) {
                        continue;
                    }
                    match result {
                        Ok(plugins) => {
                            self.tools.plugins = plugins;
                            self.tools.error = None;
                        }
                        Err(error) => self.tools.error = Some(error.message),
                    }
                }
                AppEvent::PluginToggled {
                    op_id: _,
                    plugin_id,
                    enabled,
                    result,
                } => match result {
                    Ok(()) => {
                        for plugin in &mut self.tools.plugins {
                            if plugin.manifest.id == plugin_id {
                                plugin.enabled = enabled;
                            }
                        }
                    }
                    Err(error) => self.tools.error = Some(error.message),
                },
                AppEvent::PluginExecuted { op_id: _, result } => {
                    self.tools.busy = false;
                    match result {
                        Ok(executed) => {
                            self.tools.error = None;
                            self.tools.plugin_result = Some(executed);
                        }
                        Err(error) => self.tools.error = Some(error.message),
                    }
                }
            }
        }
    }

    pub(super) fn drain_pending_conflicts(&mut self) {
        while self.dialog.is_none() {
            let Some(check) = self.pending_conflicts.pop_front() else {
                break;
            };
            self.handle_conflict_checked(check);
        }
    }

    pub(super) fn handle_conflict_checked(&mut self, check: ConflictCheck) {
        let ConflictCheck {
            op_id,
            sources,
            dest_dir,
            conflicts,
            mode,
        } = check;
        if conflicts.is_empty() {
            self.run_paste(mode, sources, dest_dir, ConflictAction::Skip);
            return;
        }
        let choices = vec![ConflictChoice::Skip; conflicts.len()];
        self.set_dialog(
            ActiveDialog::Conflict {
                dest_dir,
                sources,
                conflicts,
                choices,
                apply_to_remaining: false,
                mode,
            },
            Some(op_id),
        );
    }
}
