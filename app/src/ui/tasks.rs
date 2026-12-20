use super::*;

impl FinderApp {
    pub(super) fn task_done_text(task: &TaskSnapshot) -> String {
        match task.kind {
            TaskKind::Copy => tr("ui.runtime.111", &[task.completed.to_string()]),
            TaskKind::Move => tr0("ui.runtime.118"),
            TaskKind::Trash => tr0("operation.Trash"),
        }
    }

    /// 把复制/移动/删除到废纸篓交给任务队列并启动。
    pub(super) fn enqueue_task(
        &mut self,
        kind: TaskKind,
        sources: Vec<String>,
        dest_dir: Option<String>,
        conflict: ConflictAction,
    ) -> Option<String> {
        let result = self
            .shared
            .services
            .enqueue_task(kind, sources, dest_dir, conflict);
        match result {
            Ok(task_id) => {
                self.next_poll_at = Some(Duration::ZERO);
                self.start_task(task_id.clone());
                Some(task_id)
            }
            Err(error) => {
                let op_id = self.next_op();
                self.show_error_toast(op_id, &error.message);
                None
            }
        }
    }

    pub(super) fn start_task(&mut self, task_id: String) {
        let op_id = self.next_op();
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-task-start".into())
            .spawn(move || {
                let result = services.start_task(task_id.clone());
                sink.send(AppEvent::TaskStarted {
                    op_id,
                    task_id,
                    result,
                });
            });
        self.next_poll_at = Some(Duration::ZERO);
    }

    pub(super) fn run_task_action(&mut self, task_id: String, kind: TaskActionKind) {
        let op_id = self.next_op();
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let id = task_id.clone();
        let _ = thread::Builder::new()
            .name("finder-task-action".into())
            .spawn(move || {
                let result = match kind {
                    TaskActionKind::Pause => services.pause_task(id),
                    TaskActionKind::Resume => services.resume_task(id),
                    TaskActionKind::Cancel => services.cancel_task(id),
                    TaskActionKind::Retry => services.retry_task(id),
                    TaskActionKind::Undo => services.undo_task(id),
                };
                sink.send(AppEvent::TaskActionDone {
                    op_id,
                    task_id,
                    kind,
                    result,
                });
            });
        self.next_poll_at = Some(Duration::ZERO);
    }

    pub(super) fn poll_tasks_if_due(&mut self, ui: &mut Ui<'_>) {
        let Some(at) = self.next_poll_at else {
            return;
        };
        if self.last_elapsed < at {
            // 空闲时没有输入事件，也要保证到点重绘来驱动下一次轮询。
            ui.request_repaint_after(at - self.last_elapsed);
            return;
        }
        self.next_poll_at = None;
        let op_id = self.next_op();
        self.latest_op.insert(OpSlot::TaskPoll, op_id);
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-task-poll".into())
            .spawn(move || {
                let snapshots = services.task_snapshot();
                sink.send(AppEvent::TasksPolled { op_id, snapshots });
            });
    }

    pub(super) fn spawn_tags_load(&mut self, paths: Vec<String>) -> u64 {
        let op_id = self.next_op();
        self.latest_op.insert(OpSlot::Tags, op_id);
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-tags".into())
            .spawn(move || {
                let (tags, path_tags, ratings, error) = load_tags_snapshot(&services, &paths);
                sink.send(AppEvent::TagsLoaded {
                    op_id,
                    tags,
                    path_tags,
                    ratings,
                    error,
                });
            });
        op_id
    }
}

impl FinderApp {
    pub(super) fn spawn_hash(&mut self, path: String) {
        if self.info.hashing || self.info.hash_cache.contains_key(&path) {
            return;
        }
        let op_id = self.next_op();
        self.info.hashing = true;
        self.info.hash_error = None;
        self.ui_latest_op.insert(UiSlot::Hash, op_id);
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let spawned = thread::Builder::new()
            .name("finder-hash".into())
            .spawn(move || {
                let result = services.file_hash(path.clone());
                sink.send(AppEvent::HashComputed {
                    op_id,
                    path,
                    result,
                });
            });
        if spawned.is_err() {
            self.info.hashing = false;
            self.info.hash_error = Some("failed to start hash worker".to_owned());
        }
    }

    pub(super) fn spawn_quicklook(&mut self, path: String) {
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let target = path.clone();
        let spawned = thread::Builder::new()
            .name("finder-quicklook".into())
            .spawn(move || {
                if let Err(error) = services.quicklook_open(path) {
                    sink.send(AppEvent::InfoOpenDone {
                        path: target,
                        result: Err(error),
                    });
                }
            });
        if spawned.is_err() {
            self.info.open_error = Some("failed to start quicklook".to_owned());
        }
    }

    pub(super) fn spawn_open_in_terminal(&mut self, path: String) {
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let target = path.clone();
        let spawned = thread::Builder::new()
            .name("finder-terminal".into())
            .spawn(move || {
                if let Err(error) = services.open_in_terminal(path) {
                    sink.send(AppEvent::InfoOpenDone {
                        path: target,
                        result: Err(error),
                    });
                }
            });
        if spawned.is_err() {
            self.info.open_error = Some("failed to start terminal opener".to_owned());
        }
    }

    pub(super) fn spawn_open_with(&mut self, path: String, bundle_id: String) {
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let target = path.clone();
        let spawned = thread::Builder::new()
            .name("finder-open-with".into())
            .spawn(move || {
                let result = services.open_with_app(vec![path], bundle_id);
                if let Err(error) = result {
                    sink.send(AppEvent::InfoOpenDone {
                        path: target,
                        result: Err(error),
                    });
                }
            });
        if spawned.is_err() {
            self.info.open_error = Some("failed to start app opener".to_owned());
        }
    }
}

impl FinderApp {
    /// 「其他应用…」：在后台调系统选择器，结果解析后走打开或刷新候选。
    pub(super) fn spawn_choose_other_app(&mut self, path: String) {
        let op_id = self.next_op();
        self.ui_latest_op.insert(UiSlot::DefaultApp, op_id);
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let target = path.clone();
        let spawned = thread::Builder::new()
            .name("finder-choose-app".into())
            .spawn(move || {
                let result = services
                    .choose_application()
                    .map(|raw| raw.and_then(|raw| info::parse_app_choice(&raw)));
                sink.send(AppEvent::OtherAppChosen {
                    op_id,
                    path: target,
                    result,
                });
            });
        if spawned.is_err() {
            self.info.open_error = Some("failed to start application chooser".to_owned());
        }
    }

    /// 弹出卷：按活动窗格路径调用 `disk_eject`，成功后刷新窗格。
    pub(super) fn spawn_disk_eject(&mut self, path: String) {
        let op_id = self.next_op();
        self.ui_latest_op.insert(UiSlot::Volume, op_id);
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let target = path.clone();
        let spawned = thread::Builder::new()
            .name("finder-disk-eject".into())
            .spawn(move || {
                let result = services.disk_eject(path.clone());
                sink.send(AppEvent::VolumeEjected {
                    op_id,
                    path: target,
                    result,
                });
            });
        if spawned.is_err() {
            self.info.open_error = Some(tr0("disk-eject-error"));
        }
    }
}

impl FinderApp {
    pub(super) fn task_panel(
        &mut self,
        ui: &mut Ui<'_>,
        trigger: &Response,
        requests: &mut Vec<(String, TaskActionKind)>,
    ) {
        let mut ordered = self.task_snapshots.clone();
        ordered.sort_by(|a, b| {
            b.created_at_ms
                .cmp(&a.created_at_ms)
                .then_with(|| b.id.cmp(&a.id))
        });
        ui.popover(trigger)
            .side(Side::Bottom)
            .align(Align::End)
            .w(380)
            .children(|ui| {
                ui.text(tr0("tasks.literal.000")).text_sm().muted();
                if ordered.is_empty() {
                    ui.text(tr0("tasks.literal.012")).text_sm().muted();
                    return;
                }
                for task in &ordered {
                    ui.column().gap(4).children(|ui| {
                        ui.row().gap(8).items_center().children(|ui| {
                            ui.text(tr(task_kind_label(task.kind), &[task.total.to_string()]));
                            ui.text(tr0(task_status_label(task.status)))
                                .text_sm()
                                .muted();
                        });
                        ui.progress(task_progress(task) as f64);
                        if task.failed > 0 {
                            ui.text(format!("{}: {}", tr0("tasks.literal.067"), task.failed))
                                .text_sm()
                                .muted();
                        }
                        for failure in &task.failures {
                            ui.text(format!("{} — {}", failure.path, failure.message))
                                .text_sm()
                                .muted();
                        }
                        let buttons = task_actions(task);
                        ui.row().gap(4).children(|ui| {
                            if buttons.pause
                                && ui.button(tr0("operation.pause")).small().ghost().clicked()
                            {
                                requests.push((task.id.clone(), TaskActionKind::Pause));
                            }
                            if buttons.resume
                                && ui.button(tr0("operation.resume")).small().ghost().clicked()
                            {
                                requests.push((task.id.clone(), TaskActionKind::Resume));
                            }
                            if buttons.cancel
                                && ui.button(tr0("operation.stop")).small().ghost().clicked()
                            {
                                requests.push((task.id.clone(), TaskActionKind::Cancel));
                            }
                            if buttons.retry
                                && ui.button(tr0("operation.retry")).small().ghost().clicked()
                            {
                                requests.push((task.id.clone(), TaskActionKind::Retry));
                            }
                            if buttons.undo
                                && ui
                                    .button(tr0("tasks.literal.015"))
                                    .small()
                                    .ghost()
                                    .clicked()
                            {
                                requests.push((task.id.clone(), TaskActionKind::Undo));
                            }
                        });
                    });
                }
            });
    }
}

pub(super) fn is_active_status(status: TaskStatus) -> bool {
    matches!(
        status,
        TaskStatus::Queued | TaskStatus::Running | TaskStatus::Paused
    )
}

pub(super) fn is_terminal_status(status: TaskStatus) -> bool {
    matches!(
        status,
        TaskStatus::Completed | TaskStatus::Cancelled | TaskStatus::Failed | TaskStatus::Undone
    )
}
