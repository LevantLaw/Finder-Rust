use super::*;

impl FinderApp {
    pub(super) fn push_toast(&mut self, text: String, key: String, undo: bool, danger: bool) {
        self.pending_toasts.push(PendingToast {
            text,
            key,
            undo,
            danger,
            destructive: false,
            persistent: false,
            category: crate::logic::notify::ToastCategory::Other,
        });
    }

    /// 文件操作结果提示：属于「文件操作」类目，可撤销时按 `destructive` 决定按钮颜色
    /// 与是否常驻（危险操作不自动关闭）。
    pub(super) fn push_file_op_toast(
        &mut self,
        text: String,
        key: String,
        undo: bool,
        destructive: bool,
    ) {
        self.pending_toasts.push(PendingToast {
            text,
            key,
            undo,
            danger: false,
            destructive: destructive && undo,
            persistent: false,
            category: crate::logic::notify::ToastCategory::FileOp,
        });
    }

    /// 永久删除的提示：不可撤销，常驻到用户手动关闭。
    pub(super) fn push_permanent_delete_toast(&mut self, text: String, key: String) {
        self.pending_toasts.push(PendingToast {
            text,
            key,
            undo: false,
            danger: true,
            destructive: false,
            persistent: true,
            category: crate::logic::notify::ToastCategory::FileOp,
        });
    }

    /// 复制路径的提示，单独一类，可在设置里关闭。
    pub(super) fn push_copy_path_toast(&mut self) {
        self.pending_toasts.push(PendingToast {
            text: tr0("ui.runtime.107"),
            key: "copy-path".into(),
            undo: false,
            danger: false,
            destructive: false,
            persistent: false,
            category: crate::logic::notify::ToastCategory::CopyPath,
        });
    }

    pub(super) fn show_error_toast(&mut self, op_id: u64, message: &str) {
        self.push_toast(message.to_owned(), format!("op-{op_id}"), false, true);
    }
}

impl FinderApp {
    pub(super) fn spawn_batch_preview(&mut self) {
        let Some(ActiveDialog::BatchRename {
            entries,
            rules,
            options,
            excluded_paths,
            manual_names,
            ..
        }) = self.dialog.as_ref()
        else {
            return;
        };
        let captured_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis() as i64)
            .unwrap_or(0);
        let request = crate::batch_rename_ui::build_request(
            entries,
            rules,
            options,
            excluded_paths,
            manual_names,
            captured_at,
        );
        let op_id = self.next_op();
        self.latest_op.insert(OpSlot::BatchPreview, op_id);
        if let Some(ActiveDialog::BatchRename {
            preview_op,
            preview_due,
            ..
        }) = self.dialog.as_mut()
        {
            *preview_op = op_id;
            *preview_due = None;
        }
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let _ = thread::Builder::new()
            .name("finder-batch-preview".into())
            .spawn(move || {
                let result = services.preview_batch_rename(request);
                sink.send(AppEvent::BatchPreviewReady { op_id, result });
            });
    }

    pub(super) fn maybe_spawn_batch_preview(&mut self, ui: &mut Ui<'_>) {
        let due = match self.dialog.as_ref() {
            Some(ActiveDialog::BatchRename { preview_due, .. }) => *preview_due,
            _ => return,
        };
        if let Some(due) = due {
            if self.last_elapsed >= due {
                self.spawn_batch_preview();
            } else {
                ui.request_repaint_after(due - self.last_elapsed);
            }
        }
    }

    pub(super) fn spawn_presets_load(&mut self) {
        let op_id = self.next_op();
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let _ = thread::Builder::new()
            .name("finder-presets".into())
            .spawn(move || {
                let presets = services.list_batch_rename_presets().unwrap_or_default();
                sink.send(AppEvent::PresetsLoaded { op_id, presets });
            });
    }

    pub(super) fn save_batch_preset(&mut self) {
        let Some(ActiveDialog::BatchRename {
            rules,
            options,
            preset_name,
            ..
        }) = self.dialog.as_ref()
        else {
            return;
        };
        let name = preset_name.trim().to_owned();
        if name.is_empty() {
            return;
        }
        let preset = crate::batch_rename_ui::build_preset(name, rules, options);
        let op_id = self.next_op();
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let _ = thread::Builder::new()
            .name("finder-preset-save".into())
            .spawn(move || match services.save_batch_rename_preset(preset) {
                Ok(presets) => {
                    sink.send(AppEvent::PresetsLoaded { op_id, presets });
                }
                Err(error) => {
                    sink.send(AppEvent::OpFinished {
                        op_id,
                        kind: OpKind::BatchPreset,
                        result: Err(error),
                    });
                }
            });
    }

    pub(super) fn delete_batch_preset(&mut self, name: String) {
        let op_id = self.next_op();
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let _ = thread::Builder::new()
            .name("finder-preset-delete".into())
            .spawn(move || match services.delete_batch_rename_preset(name) {
                Ok(presets) => {
                    sink.send(AppEvent::PresetsLoaded { op_id, presets });
                }
                Err(error) => {
                    sink.send(AppEvent::OpFinished {
                        op_id,
                        kind: OpKind::BatchPreset,
                        result: Err(error),
                    });
                }
            });
    }

    pub(super) fn load_batch_preset(&mut self, name: &str) {
        let Some(ActiveDialog::BatchRename {
            presets,
            rules,
            options,
            ..
        }) = self.dialog.as_mut()
        else {
            return;
        };
        if let Some(preset) = presets.iter().find(|preset| preset.name == name).cloned() {
            *rules = preset.rules.iter().map(br::from_contract_rule).collect();
            *options = br::from_contract_options(&preset.options);
        }
        let due = self.last_elapsed + Duration::from_millis(150);
        if let Some(ActiveDialog::BatchRename { preview_due, .. }) = self.dialog.as_mut() {
            *preview_due = Some(due);
        }
        self.repaint_due = Some(due);
    }

    pub(super) fn open_batch_rename(&mut self, pool: usize) {
        let selected = self.selected_in_order(pool);
        if selected.is_empty() {
            return;
        }
        let pane = &self.window.panes[pool];
        let entries: Vec<FileEntry> = selected
            .iter()
            .filter_map(|path| pane.find_entry(path))
            .map(entry_from_view)
            .collect();
        if entries.is_empty() {
            return;
        }
        let dialog = ActiveDialog::BatchRename {
            pool,
            entries,
            rules: Vec::new(),
            options: br::default_options(),
            excluded_paths: Vec::new(),
            manual_names: HashMap::new(),
            preview: None,
            preview_error: None,
            presets: Vec::new(),
            preview_op: 0,
            preview_due: None,
            selected_rule: 0,
            preset_name: String::new(),
            presets_loaded: false,
            undo_available: false,
            focus_rule: None,
        };
        self.set_dialog(dialog, None);
        self.spawn_presets_load();
    }

    pub(super) fn execute_batch_rename_dialog(&mut self) {
        let Some(ActiveDialog::BatchRename {
            entries,
            rules,
            options,
            excluded_paths,
            manual_names,
            preview,
            ..
        }) = self.dialog.as_ref()
        else {
            return;
        };
        if !crate::batch_rename_ui::can_execute(preview) {
            return;
        }
        let captured_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis() as i64)
            .unwrap_or(0);
        let request: BatchRenameRequest = crate::batch_rename_ui::build_request(
            entries,
            rules,
            options,
            excluded_paths,
            manual_names,
            captured_at,
        );
        let op_id = self.spawn_op(OpKind::BatchExecute, move |services| {
            services.execute_batch_rename(request)
        });
        self.dialog_op = Some(op_id);
    }

    pub(super) fn spawn_toggle_tag(&mut self, paths: Vec<String>, tag_id: String) {
        let op_id = self.next_op();
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let _ = thread::Builder::new()
            .name("finder-tag-toggle".into())
            .spawn(move || {
                let mut report = OpReport::default();
                for path in &paths {
                    let result = (|| -> Result<(), AppError> {
                        let current = services.tags_for(path.clone())?;
                        let mut ids: Vec<String> =
                            current.iter().map(|tag| tag.id.clone()).collect();
                        if ids.iter().any(|id| id == &tag_id) {
                            ids.retain(|id| id != &tag_id);
                        } else {
                            ids.push(tag_id.clone());
                        }
                        services.set_file_tags(path.clone(), ids)
                    })();
                    match result {
                        Ok(()) => report.completed.push(path.clone()),
                        Err(err) => report.failures.push(OpFailure {
                            path: path.clone(),
                            message: err.message,
                        }),
                    }
                }
                sink.send(AppEvent::OpFinished {
                    op_id,
                    kind: OpKind::Tags,
                    result: Ok(report),
                });
            });
    }

    pub(super) fn spawn_set_rating(&mut self, paths: Vec<String>, stars: u8) {
        let op_id = self.next_op();
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let _ = thread::Builder::new()
            .name("finder-rating".into())
            .spawn(move || {
                let result = (|| -> Result<OpReport, AppError> {
                    let target = if stars == 0 {
                        0
                    } else {
                        let mut all_same = true;
                        for path in &paths {
                            if services.rating_for(path.clone())? != stars {
                                all_same = false;
                                break;
                            }
                        }
                        if all_same {
                            0
                        } else {
                            stars
                        }
                    };
                    let mut report = OpReport::default();
                    for path in &paths {
                        match services.set_rating(path.clone(), target) {
                            Ok(()) => report.completed.push(path.clone()),
                            Err(err) => report.failures.push(OpFailure {
                                path: path.clone(),
                                message: err.message,
                            }),
                        }
                    }
                    Ok(report)
                })();
                sink.send(AppEvent::OpFinished {
                    op_id,
                    kind: OpKind::Rating,
                    result,
                });
            });
    }

    pub(super) fn spawn_create_tag(&mut self, name: String, paths: Vec<String>) {
        let op_id = self.next_op();
        self.latest_op.insert(OpSlot::Tags, op_id);
        self.dialog_op = Some(op_id);
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let _ = thread::Builder::new()
            .name("finder-tag-create".into())
            .spawn(move || match services.create_tag(name, None) {
                Ok(_) => {
                    let (tags, path_tags, ratings, error) = load_tags_snapshot(&services, &paths);
                    sink.send(AppEvent::TagsLoaded {
                        op_id,
                        tags,
                        path_tags,
                        ratings,
                        error,
                    });
                }
                Err(error) => {
                    sink.send(AppEvent::OpFinished {
                        op_id,
                        kind: OpKind::Tags,
                        result: Err(error),
                    });
                }
            });
    }

    pub(super) fn selected_in_order(&self, pool: usize) -> Vec<String> {
        let pane = &self.window.panes[pool];
        let ordered: Vec<String> = pane
            .entries
            .iter()
            .filter(|entry| pane.selected_paths.contains(&entry.logic.path))
            .map(|entry| entry.logic.path.clone())
            .collect();
        if ordered.is_empty() {
            pane.selected_paths.iter().cloned().collect()
        } else {
            ordered
        }
    }

    pub(super) fn spawn_op<F>(&mut self, kind: OpKind, job: F) -> u64
    where
        F: FnOnce(&FinderServices) -> Result<OpReport, AppError> + Send + 'static,
    {
        let op_id = self.next_op();
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let _ = thread::Builder::new()
            .name("finder-op".into())
            .spawn(move || {
                let result = job(&services);
                sink.send(AppEvent::OpFinished {
                    op_id,
                    kind,
                    result,
                });
            });
        op_id
    }

    pub(super) fn confirm_trash_enabled(&self) -> bool {
        self.shared
            .services
            .get_setting("confirm_before_trash".into())
            .ok()
            .flatten()
            .map(|value| value != "false")
            .unwrap_or(true)
    }

    pub(super) fn trash_subject(paths: &[String]) -> String {
        let names: Vec<String> = paths
            .iter()
            .map(|path| trash::entry_display_name(path))
            .collect();
        let quote = |name: &str| tr("confirm.item_quote", &[name.to_owned()]);
        let selected = |count: usize| tr("confirm.selected_items", &[count.to_string()]);
        trash::selection_subject(&names, quote, selected)
    }

    pub(super) fn set_dialog(&mut self, dialog: ActiveDialog, op: Option<u64>) {
        self.dialog = Some(dialog);
        self.dialog_open = false;
        self.dialog_op = op;
        self.input_buffers.clear();
    }

    pub(super) fn close_dialog_state(&mut self) {
        self.dialog = None;
        self.dialog_open = false;
        self.dialog_op = None;
        self.input_buffers.clear();
    }
}

impl FinderApp {
    pub(super) fn open_new_folder(&mut self, pool: usize) {
        let parent = self.window.panes[pool].path.clone();
        if parent == TRASH_PATH {
            return;
        }
        self.set_dialog(ActiveDialog::NewFolder { parent }, None);
        self.input_buffers.focus_pending = true;
    }

    pub(super) fn open_rename(&mut self, pool: usize, path: Option<String>) {
        let paths = match path {
            Some(path) => vec![path],
            None => self.selected_in_order(pool),
        };
        let Some(first) = paths.first() else {
            return;
        };
        let name = self.window.panes[pool]
            .find_entry(first)
            .map(|entry| entry.logic.name.clone())
            .unwrap_or_else(|| trash::entry_display_name(first));
        self.set_dialog(ActiveDialog::Rename { pool, paths }, None);
        self.input_buffers.rename = name;
        self.input_buffers.focus_pending = true;
    }

    /// 多选重命名时单个条目的新名称：保留扩展名，名称后追加 `(n)`。
    pub(super) fn multi_rename_name(
        base: &str,
        original: &str,
        is_dir: bool,
        index: usize,
    ) -> String {
        let ext = if is_dir {
            ""
        } else {
            match original.rfind('.') {
                Some(dot) if dot > 0 => &original[dot..],
                _ => "",
            }
        };
        format!("{base}({index}){ext}")
    }

    /// 多选重命名的提交请求：每项保留各自扩展名，名称后追加 `(1)`、`(2)` 等编号。
    pub(super) fn multi_rename_request(
        &self,
        pool: usize,
        paths: &[String],
        base: &str,
    ) -> Option<BatchRenameRequest> {
        let pane = &self.window.panes[pool];
        let entries: Vec<FileEntry> = paths
            .iter()
            .filter_map(|path| pane.find_entry(path))
            .map(entry_from_view)
            .collect();
        if entries.is_empty() {
            return None;
        }
        let mut manual_names = HashMap::new();
        for (index, entry) in entries.iter().enumerate() {
            let name = Self::multi_rename_name(
                base,
                &entry.name,
                entry.kind == contracts::EntryKind::Directory,
                index + 1,
            );
            manual_names.insert(entry.path.clone(), name);
        }
        let captured_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis() as i64)
            .unwrap_or(0);
        Some(crate::batch_rename_ui::build_request(
            &entries,
            &[],
            &br::default_options(),
            &[],
            &manual_names,
            captured_at,
        ))
    }

    /// 复制、剪切、粘贴、新建、重命名、删除等动作的唯一入口。
    pub fn apply_file_action(&mut self, pool: usize, action: FileAction) {
        if !self.window.order.contains(&pool) {
            return;
        }
        self.window.active_pool = pool;
        match action {
            FileAction::Copy | FileAction::Cut => {
                let paths = self.selected_in_order(pool);
                if paths.is_empty() {
                    return;
                }
                let mode = if matches!(action, FileAction::Cut) {
                    ClipMode::Cut
                } else {
                    ClipMode::Copy
                };
                self.clipboard.set(paths.clone(), mode, pool);
                self.write_system_clipboard(paths);
            }
            FileAction::Paste => self.start_paste(pool),
            FileAction::NewFolder => self.open_new_folder(pool),
            FileAction::Rename(path) => self.open_rename(pool, path),
            FileAction::Delete => {
                let paths = self.selected_in_order(pool);
                if paths.is_empty() {
                    return;
                }
                if self.window.panes[pool].path == TRASH_PATH {
                    self.confirm_permanent_delete(paths);
                } else if self.confirm_trash_enabled() {
                    let body = tr("confirm.trash_message", &[Self::trash_subject(&paths)]);
                    self.set_dialog(
                        ActiveDialog::Confirm {
                            title_key: "ui.024".into(),
                            body,
                            confirm_key: "ui.024".into(),
                            danger: true,
                            action: FileAction::Delete,
                        },
                        None,
                    );
                } else {
                    self.execute_file_action(FileAction::Delete, paths);
                }
            }
            FileAction::DeletePermanent => {
                let paths = self.selected_in_order(pool);
                if !paths.is_empty() {
                    self.confirm_permanent_delete(paths);
                }
            }
            FileAction::PutBack => {
                let paths = self.selected_in_order(pool);
                if !paths.is_empty() {
                    self.execute_file_action(FileAction::PutBack, paths);
                }
            }
            FileAction::EmptyTrash => {
                let body = tr0("confirm.empty_trash_message");
                self.set_dialog(
                    ActiveDialog::Confirm {
                        title_key: "ui.362".into(),
                        body,
                        confirm_key: "ui.362".into(),
                        danger: true,
                        action: FileAction::EmptyTrash,
                    },
                    None,
                );
            }
            FileAction::Undo => {
                self.spawn_op(OpKind::UndoLast, |services| {
                    services.undo_last_operation().map(|_| OpReport::default())
                });
            }
            FileAction::Redo => {
                self.spawn_op(OpKind::RedoLast, |services| {
                    services.redo_last_operation().map(|_| OpReport::default())
                });
            }
            FileAction::BatchRename => self.open_batch_rename(pool),
            FileAction::ToggleTag { paths, tag_id } => self.spawn_toggle_tag(paths, tag_id),
            FileAction::SetRating { paths, stars } => self.spawn_set_rating(paths, stars),
            FileAction::NewTag => {
                self.set_dialog(
                    ActiveDialog::NewTag {
                        name: String::new(),
                    },
                    None,
                );
                self.input_buffers.focus_pending = true;
            }
            FileAction::EditTags { paths } => {
                let _ = self.spawn_tags_load(paths.clone());
                self.set_dialog(ActiveDialog::TagEditor { paths }, None);
            }
        }
    }

    pub(super) fn confirm_permanent_delete(&mut self, paths: Vec<String>) {
        let body = tr(
            "confirm.permanent_delete_message",
            &[Self::trash_subject(&paths)],
        );
        self.set_dialog(
            ActiveDialog::Confirm {
                title_key: "ui.358".into(),
                body,
                confirm_key: "ui.358".into(),
                danger: true,
                action: FileAction::DeletePermanent,
            },
            None,
        );
    }

    /// 确认类对话框通过后执行具体动作，不再弹确认框。
    pub(super) fn execute_file_action(&mut self, action: FileAction, paths: Vec<String>) {
        match action {
            FileAction::Delete => {
                self.enqueue_task(TaskKind::Trash, paths, None, ConflictAction::Skip);
            }
            FileAction::DeletePermanent => {
                self.spawn_op(OpKind::Delete, move |services| {
                    services.delete_permanent(paths)
                });
            }
            FileAction::PutBack => {
                self.spawn_op(OpKind::PutBack, move |services| {
                    services.put_back_from_trash(paths)
                });
            }
            FileAction::EmptyTrash => {
                self.spawn_op(OpKind::EmptyTrash, move |services| {
                    services.empty_trash().map(|_| OpReport::default())
                });
            }
            _ => {}
        }
    }

    pub(super) fn start_paste(&mut self, pool: usize) {
        let dest_dir = self.window.panes[pool].path.clone();
        if self.clipboard.is_empty() || dest_dir == TRASH_PATH {
            return;
        }
        let sources = self.clipboard.paths.clone();
        let mode = self.clipboard.mode;
        if sources.iter().all(|source| parent_path(source) == dest_dir) {
            return;
        }
        self.check_conflicts_then_run(mode, sources, dest_dir);
    }

    /// 起线程检查目标目录里的同名项，结果经 `ConflictChecked` 回到界面，再决定直接执行还是弹冲突对话框。
    pub(super) fn check_conflicts_then_run(
        &mut self,
        mode: ClipMode,
        sources: Vec<String>,
        dest_dir: String,
    ) {
        let op_id = self.next_op();
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let check_sources = sources.clone();
        let check_dest = dest_dir.clone();
        let _ = thread::Builder::new()
            .name("finder-conflict".into())
            .spawn(move || {
                let conflicts = services.find_conflicts(check_sources.clone(), check_dest.clone());
                sink.send(AppEvent::ConflictChecked {
                    op_id,
                    sources: check_sources,
                    dest_dir: check_dest,
                    conflicts,
                    mode,
                });
            });
    }

    pub(super) fn run_paste(
        &mut self,
        mode: ClipMode,
        sources: Vec<String>,
        dest_dir: String,
        conflict: ConflictAction,
    ) {
        let kind = match mode {
            ClipMode::Copy => TaskKind::Copy,
            ClipMode::Cut => TaskKind::Move,
        };
        self.enqueue_task(kind, sources, Some(dest_dir), conflict);
    }

    pub(super) fn run_paste_with_overrides(
        &mut self,
        mode: ClipMode,
        sources: Vec<String>,
        dest_dir: String,
        conflict: ConflictAction,
        overrides: Vec<TaskConflictOverride>,
    ) {
        let kind = match mode {
            ClipMode::Copy => TaskKind::Copy,
            ClipMode::Cut => TaskKind::Move,
        };
        let result = self.shared.services.enqueue_task_with_conflicts(
            kind,
            sources,
            Some(dest_dir),
            conflict,
            overrides,
        );
        match result {
            Ok(task_id) => {
                self.next_poll_at = Some(Duration::ZERO);
                self.start_task(task_id);
            }
            Err(error) => {
                let op_id = self.next_op();
                self.show_error_toast(op_id, &error.message);
            }
        }
    }

    /// 应用一次拖放：废纸篓落点触发删除；其余先经 `resolve_drop` 过滤同目录与自身子树，
    /// 修饰键可覆盖默认的移动或复制，再走与粘贴相同的冲突检查与任务队列。
    pub fn apply_drop(
        &mut self,
        pool: usize,
        dest_dir: String,
        payload: DragPaths,
        force: Option<DropAction>,
    ) {
        if !self.window.order.contains(&pool) {
            return;
        }
        self.window.active_pool = pool;
        if dest_dir == TRASH_PATH {
            let paths: Vec<String> = payload
                .paths
                .into_iter()
                .filter(|path| path.starts_with('/'))
                .collect();
            if !paths.is_empty() {
                self.enqueue_task(TaskKind::Trash, paths, None, ConflictAction::Skip);
            }
            return;
        }
        let result = drop::resolve_drop(&payload.paths, &dest_dir, payload.source_dir.as_deref());
        let Some(default_action) =
            drop::drop_result_to_action(&result, &dest_dir, payload.source_dir.as_deref())
        else {
            return;
        };
        let mode = match force.unwrap_or(default_action) {
            DropAction::Move => ClipMode::Cut,
            DropAction::Copy => ClipMode::Copy,
            DropAction::None => return,
        };
        self.check_conflicts_then_run(mode, result.paths, dest_dir);
    }

    pub(super) fn start_external_drop_check(
        &mut self,
        paths: Vec<String>,
        force: Option<DropAction>,
    ) {
        let dest_dir = self.window.panes[self.window.active_pool].path.clone();
        let op_id = self.next_op();
        self.latest_op.insert(OpSlot::ExternalDrop, op_id);
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let _ = thread::Builder::new()
            .name("finder-drop-check".into())
            .spawn(move || {
                let normalized: Vec<String> = paths
                    .iter()
                    .map(|path| drop::normalize_drop_path(path))
                    .collect();
                let needs_access: Vec<String> = normalized
                    .iter()
                    .filter(|path| !services.sandbox.can_access(path))
                    .cloned()
                    .collect();
                sink.send(AppEvent::ExternalDropChecked {
                    op_id,
                    paths: normalized,
                    dest_dir,
                    needs_access,
                    force,
                });
            });
    }

    /// 常用位置行之间拖动重排：把 `source` token 移到 `target` token 之前或之后。
    pub(super) fn apply_favorite_reorder(&mut self, source: &str, target: &str, after: bool) {
        if source == target || source == "workbench" {
            return;
        }
        let services = &self.shared.services;
        let raw = services
            .get_setting(FAVORITES_ORDER_KEY.into())
            .ok()
            .flatten();
        let order = parse_favorite_order(raw.as_deref());
        let mut pins: Vec<String> = order
            .iter()
            .filter(|id| is_pin_token(id))
            .map(|id| pin_path_from_token(id).to_owned())
            .collect();
        for path in &self.sidebar_prefs.pins {
            if !pins.iter().any(|existing| existing == path) {
                pins.push(path.clone());
            }
        }
        let merged = merge_favorite_order(&order, &pins);
        // 工作台是固定首行，拖到它上面或下面都表示放到常用位置的最前面。
        let next = if target == "workbench" {
            let mut next: Vec<String> = merged
                .iter()
                .filter(|id| id.as_str() != source)
                .cloned()
                .collect();
            next.insert(0, source.to_owned());
            next
        } else {
            move_favorite_token(&merged, source, target, after)
        };
        if next != merged {
            let _ =
                services.set_setting(FAVORITES_ORDER_KEY.into(), serialize_favorite_order(&next));
        }
    }

    pub(super) fn apply_favorite_drop(
        &mut self,
        target_token: &str,
        after: bool,
        payload: DragPaths,
    ) {
        if target_token == "trash" {
            self.apply_drop(
                self.window.active_pool,
                TRASH_PATH.to_owned(),
                payload,
                None,
            );
            return;
        }
        if payload.paths.is_empty() {
            return;
        }
        let tokens: Vec<String> = payload.paths.iter().map(|path| pin_token(path)).collect();
        let raw = self
            .shared
            .services
            .get_setting(FAVORITES_ORDER_KEY.into())
            .ok()
            .flatten();
        let order = parse_favorite_order(raw.as_deref());
        let mut pins: Vec<String> = order
            .iter()
            .filter(|id| is_pin_token(id))
            .map(|id| pin_path_from_token(id).to_owned())
            .collect();
        for path in &payload.paths {
            if !pins.iter().any(|existing| existing == path) {
                pins.push(path.clone());
            }
        }
        let merged = merge_favorite_order(&order, &pins);
        // 拖到工作台上表示固定到常用位置最前面。
        let next = if target_token == "workbench" {
            let mut next: Vec<String> = merged
                .iter()
                .filter(|id| !tokens.iter().any(|token| token == *id))
                .cloned()
                .collect();
            for (index, token) in tokens.iter().enumerate() {
                next.insert(index, token.clone());
            }
            next
        } else {
            insert_favorite_tokens(&merged, &tokens, Some(target_token), after)
        };
        let _ = self
            .shared
            .services
            .set_setting(FAVORITES_ORDER_KEY.into(), serialize_favorite_order(&next));
    }

    pub fn apply_pane_action(&mut self, pool: usize, action: PaneAction) {
        self.window.active_pool = pool;
        match action {
            PaneAction::Activate => {}
            PaneAction::Navigate(path) => self.navigate(pool, path),
            PaneAction::Back => self.go_back(pool),
            PaneAction::Forward => self.go_forward(pool),
            PaneAction::Up => self.go_up(pool),
            PaneAction::Refresh => self.reload_pane(pool),
            PaneAction::Select { path, index, mode } => {
                self.window.panes[pool].apply_select(&path, index, mode);
                self.schedule_session_save();
            }
            PaneAction::SelectionChanged => self.schedule_session_save(),
            PaneAction::Open { path, is_dir } => self.open_entry(pool, path, is_dir),
            PaneAction::SetSortField(field) => self.set_sort_field(pool, field),
            PaneAction::SetSortPriority(priority) => self.set_sort_priority(pool, priority),
            PaneAction::SetGroupField(field) => self.set_group_field(pool, field),
            PaneAction::ToggleSortDirection => self.toggle_sort_direction(pool),
            PaneAction::ToggleGroup(key) => {
                let pane = &mut self.window.panes[pool];
                if !pane.collapsed_groups.remove(&key) {
                    pane.collapsed_groups.insert(key);
                }
                pane.focus_index = None;
                pane.anchor_index = None;
                pane.focus_path = None;
                pane.anchor_path = None;
                pane.dirty = true;
            }
            PaneAction::SetViewMode(mode) => self.set_view_mode(pool, mode),
            PaneAction::Zoom(direction) => self.adjust_scale(pool, direction),
            PaneAction::ToggleHidden => self.toggle_hidden(pool),
            PaneAction::TogglePreviewPanel => self.toggle_side_panel(PanelMode::Preview),
            PaneAction::ToggleInfoPanel => self.toggle_side_panel(PanelMode::Info),
            PaneAction::ToggleTreeDir(path) => {
                let (need_load, seq) = {
                    let pane = &mut self.window.panes[pool];
                    if pane.tree_expanded.contains(&path) {
                        pane.tree_expanded.remove(&path);
                        (false, 0)
                    } else {
                        pane.tree_expanded.insert(path.clone());
                        let need_load = !pane.tree_children.contains_key(&path)
                            && pane.tree_loading.insert(path.clone());
                        (need_load, pane.request_seq)
                    }
                };
                if need_load {
                    self.spawn_child_load(pool, seq, path, true);
                }
                self.window.panes[pool].dirty = true;
            }
            PaneAction::ColumnPick { col, path, is_dir } => {
                let pane = &mut self.window.panes[pool];
                pane.apply_select(&path, None, SelectMode::Replace);
                if is_dir {
                    let already_next = pane
                        .columns
                        .get(col + 1)
                        .is_some_and(|column| column.path == path);
                    if already_next {
                        pane.columns.truncate(col + 2);
                    } else {
                        pane.columns.truncate(col + 1);
                        pane.columns.push(ColumnState {
                            path: path.clone(),
                            entries: Vec::new(),
                            loading: true,
                            error: None,
                        });
                        let seq = pane.request_seq;
                        self.spawn_child_load(pool, seq, path, false);
                    }
                } else {
                    pane.columns.truncate(col + 1);
                }
            }
            PaneAction::GallerySelect(flat) => {
                let pane = &mut self.window.panes[pool];
                let count = pane.flat_indices.len();
                if flat < count {
                    pane.gallery_index = flat;
                    if let Some(path) = pane.flat_path(flat).map(str::to_owned) {
                        pane.apply_select(&path, Some(flat), SelectMode::Replace);
                        pane.pending_scroll = None;
                    }
                }
            }
            PaneAction::GalleryStep(delta) => {
                let pane = &mut self.window.panes[pool];
                let count = pane.flat_indices.len();
                if count == 0 {
                    return;
                }
                let next = (pane.gallery_index as i32 + delta).clamp(0, count as i32 - 1) as usize;
                pane.gallery_index = next;
                if let Some(path) = pane.flat_path(next).map(str::to_owned) {
                    pane.apply_select(&path, Some(next), SelectMode::Replace);
                    pane.pending_scroll = None;
                }
            }
            PaneAction::OpenSearch => self.open_search(),
            PaneAction::OpenOmnibox => self.open_omnibox(pool),
            PaneAction::CloseOmnibox => {
                self.window.panes[pool].omnibox = None;
            }
            PaneAction::SubmitOmnibox(text) => {
                self.window.panes[pool].omnibox = None;
                let path = self.resolve_omnibox_input(pool, &text);
                self.navigate(pool, path);
            }
            PaneAction::ContextMenu {
                path,
                is_dir,
                index,
            } => {
                if let Some(target) = &path {
                    let pane = &mut self.window.panes[pool];
                    if !pane.selected_paths.contains(target) {
                        pane.apply_select(target, index, SelectMode::Replace);
                    }
                }
                let mut tag_paths = self.selected_in_order(pool);
                if tag_paths.is_empty() {
                    if let Some(path) = &path {
                        tag_paths.push(path.clone());
                    }
                }
                self.window.context_target = Some(ContextTarget { pool, path, is_dir });
                let target = self
                    .window
                    .context_target
                    .as_ref()
                    .and_then(|t| t.path.clone());
                self.refresh_context_menu_data(pool, target);
                let _ = self.spawn_tags_load(tag_paths);
            }
            PaneAction::FileAction(action) => self.apply_file_action(pool, action),
            PaneAction::Drop {
                dest_dir,
                payload,
                force,
            } => self.apply_drop(pool, dest_dir, payload, force),
            PaneAction::QuickLook { path } => {
                self.handle_system_action(SystemAction::QuickLook(path));
            }
            PaneAction::RevealInFinder { paths } => {
                self.handle_system_action(SystemAction::Reveal(paths));
            }
            PaneAction::OpenInTerminal { path } => {
                self.handle_system_action(SystemAction::Terminal(path));
            }
            PaneAction::RunScript { path, command } => {
                self.handle_home_action(pool, HomeAction::RunScript { path, command });
            }
            PaneAction::EditScriptCommands { path } => {
                self.handle_home_action(pool, HomeAction::EditScriptCommands(path));
            }
            PaneAction::CreateShortcut { paths } => {
                let suffix = tr0("shortcut.suffix");
                let mut links = Vec::new();
                for source in paths {
                    let src = std::path::Path::new(&source);
                    let parent = src.parent().unwrap_or_else(|| std::path::Path::new("/"));
                    let stem = src
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let mut name = format!("{stem} {suffix}");
                    let mut n = 2;
                    while parent.join(&name).symlink_metadata().is_ok() {
                        name = format!("{stem} {suffix} {n}");
                        n += 1;
                    }
                    links.push((source, name));
                }
                let _ = self.spawn_op(OpKind::CreateFolder, move |services| {
                    let mut completed = Vec::new();
                    for (source, name) in links {
                        completed.push(services.create_symlink(source, name)?);
                    }
                    Ok(OpReport {
                        completed,
                        ..OpReport::default()
                    })
                });
            }
            PaneAction::OpenWith { paths, bundle_id } => {
                self.spawn_shell_action(move |services| {
                    services.open_with_app(paths, bundle_id)?;
                    Ok(())
                });
            }
            PaneAction::OpenWithAlways {
                paths,
                bundle_id,
                extension,
            } => {
                // Command/Shift 之外的 Option 变体：先用这个应用打开，再把它设为该扩展名的默认应用。
                self.spawn_shell_action(move |services| {
                    services.open_with_app(paths, bundle_id.clone())?;
                    if !services.set_default_application_for_extension(extension, bundle_id)? {
                        return Err(AppError::new(
                            contracts::ErrorCode::Unsupported,
                            "LaunchServices could not set the default application",
                        ));
                    }
                    Ok(())
                });
            }
            PaneAction::OpenWithOther { paths } => self.spawn_open_with_other(paths),
            PaneAction::MoveTo { paths, dest_dir } => {
                if dest_dir != self.window.panes[pool].path {
                    self.enqueue_task(
                        TaskKind::Move,
                        paths,
                        Some(dest_dir),
                        ConflictAction::KeepBoth,
                    );
                }
            }
            PaneAction::MoveToChoose { paths } => self.spawn_move_to_choose(paths),
            PaneAction::ResetDirectoryPrefs => self.reset_directory_prefs(pool),
            PaneAction::SendToDelivery { paths } => {
                // 右键「投送」：交给 delivery_add_staging，成功后打开投送页并切到暂存页签。
                self.spawn_staging_add(paths, Some(StagingAfter::OpenDelivery));
            }
            PaneAction::NewFile { parent, name } => {
                let op_id = self.spawn_op(OpKind::CreateFile, move |services| {
                    services.create_file(parent, name).map(|path| OpReport {
                        completed: vec![path],
                        ..OpReport::default()
                    })
                });
                let _ = op_id;
            }
            PaneAction::TogglePin { path } => self.toggle_pin(&path),
            PaneAction::OpenContaining { path } => {
                let parent = parent_path(&path);
                self.navigate(pool, parent);
                self.pending_select = Some(path);
            }
            PaneAction::GetInfo { path } => {
                let index = (0..self.window.panes[pool].flat_indices.len())
                    .find(|&flat| self.window.panes[pool].flat_path(flat) == Some(path.as_str()));
                let pane = &mut self.window.panes[pool];
                pane.apply_select(&path, index, SelectMode::Replace);
                self.side_panel.visible = true;
                self.side_panel.mode = PanelMode::Info;
                self.side_panel.pinned = false;
            }
            PaneAction::AirdropSend { paths } => {
                self.spawn_shell_action(move |services| {
                    services.airdrop_send(paths)?;
                    Ok(())
                });
            }
            PaneAction::LocalSendSend { paths } => {
                self.set_dialog(
                    ActiveDialog::LocalSend {
                        paths,
                        address: String::new(),
                        port: "53317".to_owned(),
                        error: None,
                    },
                    None,
                );
            }
        }
    }

    /// 把文件写入系统剪贴板，供访达和其他应用粘贴；失败不打断界面。
    fn write_system_clipboard(&self, paths: Vec<String>) {
        let services = Arc::clone(&self.shared.services);
        let _ = thread::Builder::new()
            .name("finder-system-clipboard".into())
            .spawn(move || {
                let _ = services.copy_files(paths);
            });
    }

    /// 右键菜单外壳动作的统一后台入口：失败时经 `OpFinished` 弹出错误提示。
    pub(super) fn spawn_shell_action<F>(&mut self, job: F)
    where
        F: FnOnce(&FinderServices) -> Result<(), AppError> + Send + 'static,
    {
        let _ = self.spawn_op(OpKind::ShellAction, move |services| {
            job(services)?;
            Ok(OpReport::default())
        });
    }

    /// 「其他应用…」：选完应用后用它打开选中的条目。
    pub(super) fn spawn_open_with_other(&mut self, paths: Vec<String>) {
        let op_id = self.next_op();
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let _ = thread::Builder::new()
            .name("finder-open-with-other".into())
            .spawn(move || {
                let result = services.choose_application().and_then(|raw| {
                    match raw.and_then(|raw| info::parse_app_choice(&raw)) {
                        Some(choice) => services.open_with_app(paths.clone(), choice.bundle_id),
                        None => Ok(()),
                    }
                });
                if let Err(error) = result {
                    sink.send(AppEvent::OpFinished {
                        op_id,
                        kind: OpKind::ShellAction,
                        result: Err(error),
                    });
                }
            });
    }

    /// 「移动到…→ 选取…」：后台调系统目录选择器，结果回界面线程。
    pub(super) fn spawn_move_to_choose(&mut self, paths: Vec<String>) {
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let _ = thread::Builder::new()
            .name("finder-move-choose".into())
            .spawn(move || {
                let dest_dir = services.choose_folder().ok().flatten();
                sink.send(AppEvent::MoveFolderChosen { paths, dest_dir });
            });
    }

    /// 切换固定：在 `favorites_order` 末尾加入或移除 `pin:<path>`。
    pub(super) fn toggle_pin(&mut self, path: &str) {
        let services = &self.shared.services;
        let raw = services
            .get_setting(FAVORITES_ORDER_KEY.into())
            .ok()
            .flatten();
        let order = parse_favorite_order(raw.as_deref());
        let mut pins: Vec<String> = order
            .iter()
            .filter(|id| is_pin_token(id))
            .map(|id| pin_path_from_token(id).to_owned())
            .collect();
        if pins.iter().any(|existing| existing == path) {
            pins.retain(|existing| existing != path);
        } else {
            pins.push(path.to_owned());
        }
        let merged = merge_favorite_order(&order, &pins);
        let _ = services.set_setting(
            FAVORITES_ORDER_KEY.into(),
            serialize_favorite_order(&merged),
        );
        self.pinned_paths = pins;
    }

    /// 右键菜单打开时刷新「打开方式」候选、固定目标与发送能力。
    pub(super) fn refresh_context_menu_data(&mut self, pool: usize, path: Option<String>) {
        let services = &self.shared.services;
        let raw = services
            .get_setting(FAVORITES_ORDER_KEY.into())
            .ok()
            .flatten();
        let order = parse_favorite_order(raw.as_deref());
        let pins: Vec<String> = order
            .iter()
            .filter(|id| is_pin_token(id))
            .map(|id| pin_path_from_token(id).to_owned())
            .collect();
        self.context_move_targets = pins.clone();
        self.pinned_paths = pins;
        self.context_open_with_apps = services
            .list_open_with_apps()
            .ok()
            .map(|raw| parse_open_with_apps(&raw))
            .unwrap_or_default();
        self.airdrop_available = services.airdrop_supported();
        self.localsend_available = services.localsend_status().enabled;
        let target = path.or_else(|| Some(self.window.panes[pool].path.clone()));
        self.context_open_with_path = target.clone();
        self.context_open_with.clear();
        self.context_open_with_default = None;
        if let Some(target) = target {
            let op_id = self.next_op();
            self.context_open_with_op = op_id;
            let services = Arc::clone(&self.shared.services);
            let sink = Arc::clone(&self.shared.sink);
            let _ = thread::Builder::new()
                .name("finder-context-open-with".into())
                .spawn(move || {
                    let default_app = services
                        .default_application(target.clone())
                        .ok()
                        .flatten()
                        .and_then(|raw| info::parse_default_application(&raw));
                    let candidates = services
                        .applications_for_path(target.clone())
                        .ok()
                        .map(|raw| info::parse_app_candidates(&raw))
                        .unwrap_or_default();
                    sink.send(AppEvent::ContextOpenWithLoaded {
                        op_id,
                        path: target,
                        default_app,
                        candidates,
                    });
                });
        }
    }

    // ---------- 右侧面板：预览与信息 ----------
}

impl FinderApp {
    pub(super) fn spawn_open_entries(&mut self, path: String) {
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let target = path.clone();
        let spawned = thread::Builder::new()
            .name("finder-open".into())
            .spawn(move || {
                let result = services.open_entries(vec![path]);
                if let Err(error) = result {
                    sink.send(AppEvent::InfoOpenDone {
                        path: target,
                        result: Err(error),
                    });
                }
            });
        if spawned.is_err() {
            self.info.open_error = Some("failed to start opener".to_owned());
        }
    }
}
