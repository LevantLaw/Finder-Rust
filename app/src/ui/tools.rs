use super::*;

impl FinderApp {
    pub(super) fn render_tools_page(&mut self, ui: &mut Ui<'_>) {
        let mut actions: Vec<ToolsAction> = Vec::new();
        tools_ui::render(ui, &mut self.tools, &mut actions);
        for action in actions {
            self.handle_tools_action(action);
        }
    }

    /// 工具页首次打开：读 AI 开关、磁盘列表与插件列表，默认照片路径取选中图片。
    pub(super) fn maybe_load_tools(&mut self) {
        if self.window.workspace == Some(WorkspacePage::Tools) && !self.tools_loaded {
            self.tools_loaded = true;
            self.refresh_tools_ai_enabled();
            self.spawn_disk_load();
            self.spawn_plugins_load(false);
            if self.tools.photo_path.trim().is_empty() {
                if let Some(path) = self.first_selected_image() {
                    self.tools.photo_path = path;
                }
            }
        }
    }

    pub(super) fn refresh_tools_ai_enabled(&mut self) {
        self.tools.ai_enabled = self
            .shared
            .services
            .get_setting("ai_analysis_enabled".into())
            .ok()
            .flatten()
            .is_none_or(|value| !value.eq_ignore_ascii_case("false"));
    }

    pub(super) fn first_selected_image(&self) -> Option<String> {
        const IMAGE_EXTENSIONS: [&str; 9] = [
            "png", "jpg", "jpeg", "heic", "heif", "webp", "gif", "tif", "tiff",
        ];
        let pane = self.window.panes.get(self.window.active_pool)?;
        pane.selected_paths
            .iter()
            .find(|path| {
                Path::new(path)
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| {
                        IMAGE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str())
                    })
            })
            .cloned()
    }

    pub(super) fn spawn_disk_load(&mut self) {
        let op_id = self.next_op();
        self.latest_op.insert(OpSlot::Disk, op_id);
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let detect_container_mounts = self.container_mounts_enabled;
        let _ = thread::Builder::new()
            .name("finder-tools".into())
            .spawn(move || {
                if detect_container_mounts {
                    let mounts = crate::logic::sidebar::detect_container_mounts();
                    sink.send(AppEvent::ContainerMountsLoaded { mounts });
                }
                let result = services.disk_list();
                sink.send(AppEvent::DiskListLoaded { op_id, result });
            });
    }

    pub(super) fn spawn_plugins_load(&mut self, refresh: bool) {
        let op_id = self.next_op();
        self.latest_op.insert(OpSlot::Plugins, op_id);
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-tools".into())
            .spawn(move || {
                let result = if refresh {
                    services.refresh_plugins()
                } else {
                    services.list_plugins()
                };
                sink.send(AppEvent::PluginsLoaded { op_id, result });
            });
    }
}

impl FinderApp {
    /// 工具页交互处理：服务调用放后台线程，状态变化集中在 `pump`。
    pub(super) fn handle_tools_action(&mut self, action: ToolsAction) {
        match action {
            ToolsAction::SetTab(tab) => {
                self.tools.tab = tab;
                self.tools.selected_disk = None;
            }
            ToolsAction::SelectDisk(path) => self.tools.selected_disk = Some(path),
            ToolsAction::BackToDisks => self.tools.selected_disk = None,
            ToolsAction::Close => self.leave_workspace(),
            ToolsAction::Refresh => match self.tools.tab {
                ToolsTab::Disks => self.spawn_disk_load(),
                ToolsTab::Plugins => self.spawn_plugins_load(true),
                ToolsTab::Photos => self.refresh_tools_ai_enabled(),
            },
            ToolsAction::Eject(path) => {
                let op_id = self.next_op();
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-tools".into())
                    .spawn(move || {
                        let result = services.disk_eject(path.clone());
                        sink.send(AppEvent::DiskEjected {
                            op_id,
                            path,
                            result,
                        });
                    });
            }
            ToolsAction::ReadMeta => {
                let path = self.tools.photo_path.trim().to_owned();
                if path.is_empty() {
                    return;
                }
                let op_id = self.next_op();
                self.latest_op.insert(OpSlot::Photo, op_id);
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-tools".into())
                    .spawn(move || {
                        let result = services.photo_metadata(path.clone());
                        sink.send(AppEvent::PhotoMetaDone {
                            op_id,
                            path,
                            result,
                        });
                    });
            }
            ToolsAction::PickCover => {
                let directory = self.tools.photo_path.trim().to_owned();
                if directory.is_empty() {
                    return;
                }
                let op_id = self.next_op();
                self.latest_op.insert(OpSlot::Photo, op_id);
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-tools".into())
                    .spawn(move || {
                        let result = services.photo_folder_cover(directory.clone());
                        sink.send(AppEvent::PhotoCoverDone {
                            op_id,
                            directory,
                            result,
                        });
                    });
            }
            ToolsAction::Analyze => {
                if !self.tools.ai_enabled || self.tools.analyzing {
                    return;
                }
                let path = self.tools.photo_path.trim().to_owned();
                if path.is_empty() {
                    return;
                }
                self.tools.analyzing = true;
                self.tools.error = None;
                let op_id = self.next_op();
                self.latest_op.insert(OpSlot::Photo, op_id);
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-tools".into())
                    .spawn(move || {
                        let result = services.photo_analyze(path.clone());
                        sink.send(AppEvent::PhotoAnalysisDone {
                            op_id,
                            path,
                            result,
                        });
                    });
            }
            ToolsAction::PluginToggle { plugin_id, enabled } => {
                let op_id = self.next_op();
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-tools".into())
                    .spawn(move || {
                        let result = services.plugin_set_enabled(plugin_id.clone(), enabled);
                        sink.send(AppEvent::PluginToggled {
                            op_id,
                            plugin_id,
                            enabled,
                            result,
                        });
                    });
            }
            ToolsAction::SelectPluginCommand {
                plugin_id,
                command_id,
            } => {
                self.tools.plugin_command = Some((plugin_id, command_id));
                self.tools.plugin_result = None;
            }
            ToolsAction::ExecutePlugin => {
                let Some((plugin_id, command_id)) = self.tools.plugin_command.clone() else {
                    return;
                };
                let file_path = self.tools.plugin_file.trim().to_owned();
                let output_dir = {
                    let out = self.tools.plugin_output.trim();
                    if out.is_empty() {
                        None
                    } else {
                        Some(out.to_owned())
                    }
                };
                let request = PluginExecuteRequest {
                    plugin_id,
                    command_id,
                    files: vec![PluginFile {
                        is_directory: Path::new(&file_path).is_dir(),
                        path: file_path,
                        source: "local".to_owned(),
                    }],
                    output_dir,
                };
                self.tools.busy = true;
                self.tools.error = None;
                self.tools.plugin_result = None;
                let op_id = self.next_op();
                self.latest_op.insert(OpSlot::Plugins, op_id);
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-tools".into())
                    .spawn(move || {
                        let result = services.execute_plugin_command(request);
                        sink.send(AppEvent::PluginExecuted { op_id, result });
                    });
            }
        }
    }
}
