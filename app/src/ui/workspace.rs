use super::*;

impl FinderApp {
    /// 测试访问器：投送页状态（只读）。
    pub fn delivery_state(&self) -> &DeliveryState {
        &self.delivery
    }

    /// 测试访问器：网络页状态（只读）。
    pub fn network_state(&self) -> &NetworkState {
        &self.network
    }

    /// 打开工作区页面（侧栏入口与测试用）。
    pub fn open_workspace(&mut self, page: WorkspacePage) {
        self.window.workspace = Some(page);
    }

    /// 测试访问器：直接走条目右键「投送」的动作入口。
    pub fn debug_send_to_delivery(&mut self, paths: Vec<String>) {
        let pool = self.window.active_pool;
        self.apply_pane_action(pool, PaneAction::SendToDelivery { paths });
    }

    /// 测试访问器：改挂载地址并触发 200ms 防抖解析。
    pub fn debug_set_mount_input(&mut self, input: &str) {
        self.network.mount_input = input.to_owned();
        self.network.parsed = None;
        self.network.parse_error = None;
        self.next_mount_parse_at = Some(self.last_elapsed + MOUNT_PARSE_DEBOUNCE);
    }

    /// 测试访问器：注入局域网发现结果。
    pub fn debug_inject_servers(&mut self, servers: Vec<contracts::NetworkServer>) {
        self.network.discovering = false;
        self.network.servers = servers;
    }

    /// 测试访问器：接收请求轮询次数。
    pub fn incoming_poll_count(&self) -> u64 {
        self.incoming_polls
    }

    // ---------- 沙盒、默认管理器与桥接 ----------

    /// 测试访问器：沙盒状态（只读）。
    pub fn sandbox_state(&self) -> &SandboxState {
        &self.sandbox
    }

    /// 测试访问器：注入构造的沙盒状态并停止后续自动覆盖。
    pub fn debug_set_sandbox_status(&mut self, status: contracts::SandboxStatus) {
        self.sandbox_loaded = true;
        self.sandbox.loading = false;
        self.sandbox.status = Some(status);
    }

    /// 测试访问器：模拟已发起一次目录选择（不弹系统面板），等待 `FolderChosen`。
    pub fn debug_begin_choose(&mut self, purpose: ChooseFolderPurpose) {
        self.pending_choose = Some(purpose);
    }

    /// 测试访问器：当前等待结果的目录选择用途。
    pub fn debug_pending_choose(&self) -> Option<ChooseFolderPurpose> {
        self.pending_choose
    }

    /// 测试访问器：桥接能力（只读）。
    pub fn bridge_status_value(&self) -> Option<contracts::BridgeStatus> {
        self.bridge_status.clone()
    }

    /// 测试访问器：注入构造的桥接能力并停止启动读取覆盖。
    pub fn debug_set_bridge_status(&mut self, status: contracts::BridgeStatus) {
        self.bridge_loaded = true;
        self.bridge_status = Some(status);
    }

    /// 测试访问器：注入右键菜单的隔空投送可用性。
    pub fn debug_set_airdrop_available(&mut self, available: bool) {
        self.airdrop_available = available;
    }

    /// 测试访问器：注入一条 LocalSend 接收请求。
    pub fn debug_send_incoming(&mut self, request: contracts::LocalSendIncomingRequest) {
        let op_id = 9_999_999;
        self.latest_op.insert(OpSlot::DeliveryIncoming, op_id);
        self.shared.sink.send(AppEvent::LocalSendIncoming {
            op_id,
            request: Some(request),
        });
    }

    /// 测试访问器：注入一条 LocalSend 发送失败（PIN 或普通错误）。
    pub fn debug_send_localsend_result(
        &mut self,
        result: Result<contracts::LocalSendSendResult, AppError>,
    ) {
        self.shared.sink.send(AppEvent::LocalSendSent {
            op_id: 9_999_998,
            result,
        });
    }

    /// 测试访问器：工具页状态（只读）。
    pub fn tools_state(&self) -> &ToolsState {
        &self.tools
    }

    /// 测试访问器：迁移区块状态（只读）。
    pub fn migration_state(&self) -> &MigrationState {
        &self.migration
    }

    /// 测试访问器：通过应用自身的服务写入设置（会递增 `settings_version`）。
    pub fn debug_set_setting(&mut self, key: &str, value: &str) {
        let _ = self
            .shared
            .services
            .set_setting(key.to_owned(), value.to_owned());
    }

    /// 测试访问器：注入插件列表。
    pub fn debug_inject_plugins(&mut self, plugins: Vec<contracts::InstalledPlugin>) {
        let op_id = 9_999_996;
        self.latest_op.insert(OpSlot::Plugins, op_id);
        self.shared.sink.send(AppEvent::PluginsLoaded {
            op_id,
            result: Ok(plugins),
        });
    }

    /// 测试访问器：注入迁移状态。
    pub fn debug_inject_migration(&mut self, status: contracts::MigrationStatus) {
        let op_id = 9_999_995;
        self.latest_op.insert(OpSlot::Migration, op_id);
        self.shared.sink.send(AppEvent::MigrationLoaded {
            op_id,
            result: Ok(status),
        });
    }
}

impl FinderApp {
    /// 离开工作区页面：停止轮询，清空 PIN 草稿与 SFTP 凭据。
    pub(super) fn leave_workspace(&mut self) {
        self.window.workspace = None;
        self.next_incoming_poll_at = None;
        self.delivery.pin_prompt = false;
        self.delivery.pin_value.clear();
        self.delivery.pin_error = None;
        self.delivery.incoming = None;
        self.delivery.incoming_busy = false;
        self.clear_sftp_connection();
        self.pending_choose = None;
        self.next_mount_parse_at = None;
    }

    /// 断开 SFTP 或关闭网络页时清空连接与凭据。
    pub(super) fn clear_sftp_connection(&mut self) {
        self.network.sftp_request = None;
        self.pending_sftp_request = None;
        self.network.sftp_entries.clear();
        self.network.sftp_editing = None;
        self.network.sftp_cwd.clear();
        self.network.pending_edit_path = None;
        self.network.fingerprint_notice = None;
        self.network.sftp_form.password.clear();
        self.network.sftp_form.passphrase.clear();
        self.network.sftp_form.trusted_fingerprint.clear();
    }

    pub(super) fn maybe_load_delivery(&mut self) {
        if self.window.workspace == Some(WorkspacePage::Delivery) && !self.delivery_loaded {
            self.delivery_loaded = true;
            self.spawn_delivery_load();
        }
    }

    /// 投送页首次打开或刷新：并行读暂存区、LocalSend 状态、隔空投送支持与菜单栏状态。
    pub(super) fn spawn_delivery_load(&mut self) {
        let op_id = self.next_op();
        self.latest_op.insert(OpSlot::Delivery, op_id);
        let quicklook_ok = self.quicklook_ok();
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let staging_services = Arc::clone(&services);
        let staging_sink = Arc::clone(&sink);
        let _ = thread::Builder::new()
            .name("finder-delivery".into())
            .spawn(move || {
                let result = staging_services.delivery_list_staging();
                staging_sink.send(AppEvent::StagingLoaded { op_id, result });
            });
        let _ = thread::Builder::new()
            .name("finder-localsend".into())
            .spawn(move || {
                let status = services.localsend_status();
                let airdrop_ok = services.airdrop_supported() && quicklook_ok;
                let menu_bar = services.delivery_menu_bar_running();
                sink.send(AppEvent::LocalSendLoaded {
                    op_id,
                    status,
                    airdrop_ok,
                    menu_bar,
                });
            });
    }

    pub(super) fn maybe_load_network(&mut self) {
        if self.window.workspace == Some(WorkspacePage::Network) && !self.network_loaded {
            self.network_loaded = true;
            self.spawn_locations_load();
            self.spawn_mounts_load();
        }
    }

    pub(super) fn maybe_load_mounts(&mut self) {
        if !self.mounts_loaded {
            self.mounts_loaded = true;
            self.spawn_mounts_load();
        }
    }

    /// 状态栏要显示当前卷的可用容量，启动时后台读一次磁盘列表。
    pub(super) fn maybe_load_status_disks(&mut self) {
        if !self.status_disks_loaded {
            self.status_disks_loaded = true;
            self.spawn_disk_load();
        }
    }

    pub(super) fn spawn_mounts_load(&mut self) {
        let op_id = self.next_op();
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-mounts".into())
            .spawn(move || {
                let mounts = services.network_list_mounts();
                sink.send(AppEvent::MountsLoaded { op_id, mounts });
            });
    }

    pub(super) fn spawn_locations_load(&mut self) {
        let op_id = self.next_op();
        self.latest_op.insert(OpSlot::NetworkLocations, op_id);
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-locations".into())
            .spawn(move || {
                let result = services.network_list_locations();
                sink.send(AppEvent::LocationsLoaded { op_id, result });
            });
    }

    /// 挂载地址输入 200ms 防抖后解析。
    pub(super) fn maybe_parse_mount(&mut self, ui: &mut Ui<'_>) {
        if self.window.workspace != Some(WorkspacePage::Network) {
            return;
        }
        let Some(due) = self.next_mount_parse_at else {
            return;
        };
        if self.last_elapsed < due {
            ui.request_repaint_after(due - self.last_elapsed);
            return;
        }
        self.next_mount_parse_at = None;
        let input = self.network.mount_input.trim().to_owned();
        if input.is_empty() {
            self.network.parsed = None;
            self.network.parse_error = None;
            return;
        }
        let op_id = self.next_op();
        self.latest_op.insert(OpSlot::NetworkMount, op_id);
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let request_input = input.clone();
        let _ = thread::Builder::new()
            .name("finder-mount-parse".into())
            .spawn(move || {
                let result = services.network_parse_mount_address(request_input.clone());
                sink.send(AppEvent::MountParsed {
                    op_id,
                    input: request_input,
                    result,
                });
            });
    }

    /// 投送页打开期间每 1000ms 轮询接收请求；页面关闭即停止。
    pub(super) fn maybe_poll_incoming(&mut self, ui: &mut Ui<'_>) {
        if self.window.workspace != Some(WorkspacePage::Delivery) {
            self.next_incoming_poll_at = None;
            return;
        }
        if self.delivery.incoming_busy {
            return;
        }
        let due = self.next_incoming_poll_at;
        if !due_incoming_poll(self.last_elapsed, due) {
            if let Some(at) = due {
                ui.request_repaint_after(at.saturating_sub(self.last_elapsed));
            }
            return;
        }
        self.next_incoming_poll_at = Some(self.last_elapsed + INCOMING_POLL_INTERVAL);
        self.delivery.incoming_busy = true;
        self.incoming_polls += 1;
        let op_id = self.next_op();
        self.latest_op.insert(OpSlot::DeliveryIncoming, op_id);
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-incoming".into())
            .spawn(move || {
                let request = services.localsend_pending_incoming();
                sink.send(AppEvent::LocalSendIncoming { op_id, request });
            });
        ui.request_repaint_after(INCOMING_POLL_INTERVAL);
    }

    pub(super) fn spawn_staging_add(&mut self, paths: Vec<String>, after: Option<StagingAfter>) {
        let op_id = self.next_op();
        self.latest_op.insert(OpSlot::Delivery, op_id);
        self.staging_after = after;
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-staging".into())
            .spawn(move || {
                let result = services.delivery_add_staging(paths);
                sink.send(AppEvent::StagingLoaded { op_id, result });
            });
    }

    pub(super) fn spawn_localsend_action<F>(&mut self, kind: LocalSendActionKind, job: F)
    where
        F: FnOnce(&FinderServices) -> Result<LocalSendStatus, AppError> + Send + 'static,
    {
        let op_id = self.next_op();
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-localsend".into())
            .spawn(move || {
                let result = job(&services);
                sink.send(AppEvent::LocalSendActionDone {
                    op_id,
                    kind,
                    result,
                });
            });
    }

    pub(super) fn spawn_choose_folder(&mut self, purpose: ChooseFolderPurpose) {
        self.pending_choose = Some(purpose);
        let op_id = self.next_op();
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-choose-folder".into())
            .spawn(move || {
                let result = services.choose_folder();
                sink.send(AppEvent::FolderChosen {
                    op_id,
                    purpose,
                    result,
                });
            });
    }

    /// 沙盒状态：首帧后台读一次。
    pub(super) fn maybe_load_sandbox(&mut self) {
        if !self.sandbox_loaded {
            self.sandbox_loaded = true;
            self.refresh_sandbox();
        }
    }

    /// 后台重新读一次 `sandbox_status()`；撤销、重试与选择文件夹后也走这里。
    pub(super) fn refresh_sandbox(&mut self) {
        let op_id = self.next_op();
        self.latest_op.insert(OpSlot::Sandbox, op_id);
        self.sandbox.loading = true;
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-sandbox".into())
            .spawn(move || {
                let status = services.sandbox_status();
                sink.send(AppEvent::SandboxLoaded { op_id, status });
            });
    }

    /// 沙盒区块渲染时记下的动作。
    pub(super) fn handle_sandbox_action(&mut self, action: SandboxAction) {
        match action {
            SandboxAction::ChooseFolder => {
                self.spawn_choose_folder(ChooseFolderPurpose::Sandbox);
            }
            SandboxAction::Revoke(path) => {
                self.sandbox.confirm_revoke = Some(path);
            }
            SandboxAction::RevokeConfirmed => {
                if let Some(path) = self.sandbox.confirm_revoke.take() {
                    self.spawn_revoke_folder(path);
                }
            }
            SandboxAction::RevokeCancelled => {
                self.sandbox.confirm_revoke = None;
            }
            SandboxAction::Retry => {
                let op_id = self.next_op();
                self.latest_op.insert(OpSlot::Sandbox, op_id);
                self.sandbox.busy = true;
                self.sandbox.loading = true;
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-sandbox".into())
                    .spawn(move || {
                        let status = services.sandbox_retry_unavailable();
                        sink.send(AppEvent::SandboxLoaded { op_id, status });
                    });
            }
        }
    }

    pub(super) fn spawn_revoke_folder(&mut self, path: String) {
        let op_id = self.next_op();
        self.latest_op.insert(OpSlot::Sandbox, op_id);
        self.sandbox.busy = true;
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-sandbox".into())
            .spawn(move || {
                let result = services.revoke_folder_access(path.clone());
                sink.send(AppEvent::FolderRevoked {
                    op_id,
                    path,
                    result,
                });
            });
    }

    /// 桥接能力：启动后首帧后台读一次。
    pub(super) fn maybe_load_bridge_status(&mut self) {
        if self.bridge_loaded {
            return;
        }
        self.bridge_loaded = true;
        let op_id = self.next_op();
        self.latest_op.insert(OpSlot::Bridge, op_id);
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-bridge".into())
            .spawn(move || {
                let status = services.bridge_status();
                sink.send(AppEvent::BridgeStatusLoaded { op_id, status });
            });
    }

    /// QuickLook 是否可用：桥接状态还没读回来时先按可用处理。
    pub(super) fn quicklook_ok(&self) -> bool {
        self.bridge_status
            .as_ref()
            .map(|status| status.quicklook)
            .unwrap_or(true)
    }

    pub(super) fn render_workspace_page(&mut self, ui: &mut Ui<'_>) {
        let theme = ui.theme();
        ui.column()
            .fill()
            .w_fill()
            .bg(theme.background)
            .children(|ui| match self.window.workspace {
                Some(WorkspacePage::Delivery) => self.render_delivery_page(ui),
                Some(WorkspacePage::Network) => self.render_network_page(ui),
                Some(WorkspacePage::Tools) => self.render_tools_page(ui),
                _ => {}
            });
    }

    pub(super) fn render_delivery_page(&mut self, ui: &mut Ui<'_>) {
        let current_path = self.window.panes[self.window.active_pool].path.clone();
        let mut actions: Vec<DeliveryAction> = Vec::new();
        delivery_ui::render(ui, &mut self.delivery, &current_path, &mut actions);
        for action in actions {
            self.handle_delivery_action(action);
        }
    }

    pub(super) fn render_network_page(&mut self, ui: &mut Ui<'_>) {
        let mut actions: Vec<NetworkAction> = Vec::new();
        network_ui::render(ui, &mut self.network, &mut actions);
        for action in actions {
            self.handle_network_action(action);
        }
    }

    /// 迁移区块动作处理：服务调用放在后台线程，结果经 `AppEvent` 回到 `pump`。
    pub(crate) fn run_migration_action(&mut self, action: MigrationAction) {
        match action {
            MigrationAction::Load => {
                if self.migration.busy {
                    return;
                }
                let op_id = self.next_op();
                self.latest_op.insert(OpSlot::Migration, op_id);
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-migration".into())
                    .spawn(move || {
                        let result = services.migration_status();
                        sink.send(AppEvent::MigrationLoaded { op_id, result });
                    });
            }
            MigrationAction::Migrate => {
                if self.migration.busy {
                    return;
                }
                self.migration.busy = true;
                self.migration.error = None;
                self.migration.notice = None;
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-migration".into())
                    .spawn(move || {
                        let result = services.migrate_data();
                        sink.send(AppEvent::MigrationActionDone { result });
                    });
            }
            MigrationAction::Rollback => {
                if self.migration.busy {
                    return;
                }
                self.migration.confirm_open = true;
            }
            MigrationAction::RollbackConfirmed => {
                self.migration.confirm_open = false;
                if self.migration.busy {
                    return;
                }
                self.migration.busy = true;
                self.migration.error = None;
                self.migration.notice = None;
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-migration".into())
                    .spawn(move || {
                        let result = services.rollback_migration();
                        sink.send(AppEvent::MigrationActionDone { result });
                    });
            }
            MigrationAction::RollbackCancelled => {
                self.migration.confirm_open = false;
            }
        }
    }
}

impl FinderApp {
    /// 投送页交互处理：服务调用放后台线程，状态变化集中在 `pump`。
    pub(super) fn handle_delivery_action(&mut self, action: DeliveryAction) {
        match action {
            DeliveryAction::SetTab(tab) => self.delivery.tab = tab,
            DeliveryAction::Close => self.leave_workspace(),
            DeliveryAction::StageCurrent => {
                let path = self.window.panes[self.window.active_pool].path.clone();
                if path == HOME_PATH || path == TRASH_PATH {
                    return;
                }
                self.spawn_staging_add(vec![path], Some(StagingAfter::ToastStaged));
            }
            DeliveryAction::ClearStaging => {
                let op_id = self.next_op();
                self.latest_op.insert(OpSlot::Delivery, op_id);
                self.staging_after = Some(StagingAfter::ToastCleared);
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-staging".into())
                    .spawn(move || {
                        let result = services
                            .delivery_clear_staging()
                            .and_then(|()| services.delivery_list_staging());
                        sink.send(AppEvent::StagingLoaded { op_id, result });
                    });
            }
            DeliveryAction::RemoveStaging(id) => {
                let op_id = self.next_op();
                self.latest_op.insert(OpSlot::Delivery, op_id);
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-staging".into())
                    .spawn(move || {
                        let result = services.delivery_remove_staging(id);
                        sink.send(AppEvent::StagingLoaded { op_id, result });
                    });
            }
            DeliveryAction::OpenEntry { path, is_dir } => {
                let pool = self.window.active_pool;
                self.window.workspace = None;
                if is_dir {
                    self.navigate(pool, path);
                } else {
                    let parent = parent_path(&path);
                    self.navigate(pool, parent);
                    self.pending_select = Some(path);
                }
            }
            DeliveryAction::Airdrop => {
                let paths: Vec<String> = self
                    .delivery
                    .staging
                    .iter()
                    .map(|entry| {
                        entry
                            .current_location
                            .clone()
                            .unwrap_or_else(|| entry.location.clone())
                    })
                    .collect();
                if paths.is_empty() {
                    return;
                }
                let op_id = self.next_op();
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-airdrop".into())
                    .spawn(move || {
                        let result = services.airdrop_send(paths);
                        sink.send(AppEvent::AirdropDone { op_id, result });
                    });
            }
            DeliveryAction::ToggleMenuBar => {
                let op_id = self.next_op();
                let running = !self.delivery.menu_bar;
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-menubar".into())
                    .spawn(move || {
                        let result = if running {
                            services.delivery_menu_bar_start()
                        } else {
                            services.delivery_menu_bar_stop()
                        };
                        sink.send(AppEvent::MenuBarToggled {
                            op_id,
                            running,
                            result,
                        });
                    });
            }
            DeliveryAction::Refresh => {
                self.delivery_loaded = true;
                self.spawn_delivery_load();
            }
            DeliveryAction::SetEnabled(enabled) => {
                self.spawn_localsend_action(LocalSendActionKind::SetEnabled, move |services| {
                    services.localsend_set_enabled(enabled)
                });
            }
            DeliveryAction::SaveAlias => {
                let alias = self.delivery.alias.clone();
                self.spawn_localsend_action(LocalSendActionKind::SetAlias, move |services| {
                    services.localsend_set_alias(alias)
                });
            }
            DeliveryAction::SaveDir => {
                let dir = self.delivery.receive_dir.clone();
                self.spawn_localsend_action(LocalSendActionKind::SetDir, move |services| {
                    services.localsend_set_receive_directory(dir)
                });
            }
            DeliveryAction::ChooseDir => {
                self.spawn_choose_folder(ChooseFolderPurpose::LocalSendReceiveDir);
            }
            DeliveryAction::Start => {
                self.spawn_localsend_action(LocalSendActionKind::Start, |services| {
                    services.localsend_start()
                });
            }
            DeliveryAction::Stop => {
                self.spawn_localsend_action(LocalSendActionKind::Stop, |services| {
                    services.localsend_stop()
                });
            }
            DeliveryAction::Connect => {
                let address = self.delivery.address.trim().to_owned();
                let Some(port) = parse_localsend_port(&self.delivery.port) else {
                    self.delivery.error = Some(tr0("ui.runtime.239"));
                    return;
                };
                if address.is_empty() {
                    self.delivery.error = Some(tr0("localsend.invalid_ip"));
                    return;
                }
                let op_id = self.next_op();
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-localsend-connect".into())
                    .spawn(move || {
                        let result = services.localsend_connect(address, port);
                        sink.send(AppEvent::LocalSendConnected { op_id, result });
                    });
            }
            DeliveryAction::Send => {
                let Some(device) = self.delivery.device.clone() else {
                    return;
                };
                let paths = split_send_paths(&self.delivery.send_paths);
                if paths.is_empty() {
                    return;
                }
                self.delivery.busy = true;
                let op_id = self.next_op();
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-localsend-send".into())
                    .spawn(move || {
                        let result = services.localsend_send(device, paths, None);
                        sink.send(AppEvent::LocalSendSent { op_id, result });
                    });
            }
            DeliveryAction::PinConfirm => {
                let pin = self.delivery.pin_value.trim().to_owned();
                self.delivery.pin_value.clear();
                self.delivery.pin_prompt = false;
                self.delivery.pin_error = None;
                let Some(device) = self.delivery.device.clone() else {
                    return;
                };
                let paths = split_send_paths(&self.delivery.send_paths);
                if paths.is_empty() {
                    return;
                }
                self.delivery.busy = true;
                let op_id = self.next_op();
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-localsend-send".into())
                    .spawn(move || {
                        let result = services.localsend_send(device, paths, Some(pin));
                        sink.send(AppEvent::LocalSendSent { op_id, result });
                    });
            }
            DeliveryAction::PinCancel => {
                self.delivery.pin_prompt = false;
                self.delivery.pin_value.clear();
                self.delivery.pin_error = None;
            }
            DeliveryAction::IncomingAccept => {
                let Some(request) = self.delivery.incoming.clone() else {
                    return;
                };
                let dir = self.delivery.incoming_dir.trim().to_owned();
                self.delivery.incoming_busy = true;
                let op_id = self.next_op();
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-localsend-incoming".into())
                    .spawn(move || {
                        let result = services.localsend_respond_incoming(
                            request.id,
                            true,
                            if dir.is_empty() { None } else { Some(dir) },
                        );
                        sink.send(AppEvent::IncomingResponded {
                            op_id,
                            accepted: true,
                            result,
                        });
                    });
            }
            DeliveryAction::IncomingReject => {
                let Some(request) = self.delivery.incoming.clone() else {
                    return;
                };
                self.delivery.incoming_busy = true;
                let op_id = self.next_op();
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-localsend-incoming".into())
                    .spawn(move || {
                        let result = services.localsend_respond_incoming(request.id, false, None);
                        sink.send(AppEvent::IncomingResponded {
                            op_id,
                            accepted: false,
                            result,
                        });
                    });
            }
            DeliveryAction::IncomingChooseDir => {
                self.spawn_choose_folder(ChooseFolderPurpose::IncomingDir);
            }
        }
    }

    /// 把网络位置的地址填回挂载输入框；`sftp://` 地址直接填 SFTP 表单。
    pub(super) fn apply_location_input(&mut self, input: &str) {
        let trimmed = input.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("sftp://") {
            let rest = &trimmed["sftp://".len()..];
            let (user, host_port) = match rest.rsplit_once('@') {
                Some((user, host_port)) => (Some(user), host_port),
                None => (None, rest),
            };
            let (host, port) = match host_port.rsplit_once(':') {
                Some((host, port))
                    if !port.is_empty() && port.chars().all(|ch| ch.is_ascii_digit()) =>
                {
                    (host, port.to_owned())
                }
                _ => (host_port, "22".to_owned()),
            };
            if let Some(user) = user {
                self.network.sftp_form.username = user.to_owned();
            }
            self.network.sftp_form.host = host.to_owned();
            self.network.sftp_form.port = port;
            self.network.tab = NetworkTab::Sftp;
        } else {
            self.network.mount_input = trimmed.to_owned();
            self.network.parsed = None;
            self.network.parse_error = None;
            self.network.tab = NetworkTab::Mount;
            self.next_mount_parse_at = Some(self.last_elapsed + MOUNT_PARSE_DEBOUNCE);
        }
    }

    /// 网络页交互处理：服务调用放后台线程，状态变化集中在 `pump`。
    pub(super) fn handle_network_action(&mut self, action: NetworkAction) {
        match action {
            NetworkAction::SetTab(tab) => self.network.tab = tab,
            NetworkAction::Close => self.leave_workspace(),
            NetworkAction::Discover => {
                let op_id = self.next_op();
                self.latest_op.insert(OpSlot::NetworkDiscover, op_id);
                self.network.discovering = true;
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-network-discover".into())
                    .spawn(move || {
                        let servers = services.network_discover(DISCOVER_TIMEOUT_MS);
                        sink.send(AppEvent::NetworkDiscovered { op_id, servers });
                    });
            }
            NetworkAction::MountInputChanged => {
                if self.network.mount_input.trim().is_empty() {
                    self.network.parsed = None;
                    self.network.parse_error = None;
                    self.next_mount_parse_at = None;
                } else {
                    self.next_mount_parse_at = Some(self.last_elapsed + MOUNT_PARSE_DEBOUNCE);
                }
            }
            NetworkAction::Mount => {
                let input = self.network.mount_input.trim().to_owned();
                if input.is_empty() {
                    return;
                }
                let op_id = self.next_op();
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-network-mount".into())
                    .spawn(move || {
                        let result = services.network_mount(input);
                        sink.send(AppEvent::MountDone { op_id, result });
                    });
            }
            NetworkAction::SaveLocation => {
                let name = self.network.location_name.trim().to_owned();
                let input = self.network.mount_input.trim().to_owned();
                if name.is_empty() || input.is_empty() {
                    return;
                }
                let op_id = self.next_op();
                let location = NetworkLocation {
                    id: format!("loc-{op_id}"),
                    name,
                    input,
                };
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-network-location".into())
                    .spawn(move || {
                        let result = services.network_save_location(location);
                        sink.send(AppEvent::LocationSaved { op_id, result });
                    });
            }
            NetworkAction::DeleteLocation(id) => {
                let op_id = self.next_op();
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-network-location".into())
                    .spawn(move || {
                        let result = services.network_delete_location(id);
                        sink.send(AppEvent::LocationDeleted { op_id, result });
                    });
            }
            NetworkAction::UseLocation(input) => self.apply_location_input(&input),
            NetworkAction::UseServer(server) => {
                if server.service == RemoteServiceType::Sftp {
                    self.network.sftp_form.host = server.host.clone();
                    self.network.sftp_form.port = server.port.to_string();
                    self.network.tab = NetworkTab::Sftp;
                } else {
                    self.network.mount_input = mount_address_for_server(&server);
                    self.network.parsed = None;
                    self.network.parse_error = None;
                    self.network.tab = NetworkTab::Mount;
                    self.next_mount_parse_at = Some(self.last_elapsed + MOUNT_PARSE_DEBOUNCE);
                }
            }
            NetworkAction::RequestUnmount(mount) => {
                self.network.unmount_confirm = Some(mount);
            }
            NetworkAction::ConfirmUnmount => {
                let Some(mount) = self.network.unmount_confirm.take() else {
                    return;
                };
                let op_id = self.next_op();
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-network-unmount".into())
                    .spawn(move || {
                        let result = services.network_unmount(mount.mount_point.clone());
                        sink.send(AppEvent::UnmountDone {
                            op_id,
                            mount_point: mount.mount_point,
                            result,
                        });
                    });
            }
            NetworkAction::CancelUnmount => self.network.unmount_confirm = None,
            NetworkAction::RefreshMounts => self.spawn_mounts_load(),
            NetworkAction::RefreshLocations => self.spawn_locations_load(),
            NetworkAction::OpenMount(mount_point) => {
                let pool = self.window.active_pool;
                self.window.workspace = None;
                self.navigate(pool, mount_point);
            }
            NetworkAction::GetFingerprint => {
                let request = sftp_request_from_form(&self.network.sftp_form, None);
                let op_id = self.next_op();
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-sftp-fingerprint".into())
                    .spawn(move || {
                        let result = services.sftp_host_fingerprint(request);
                        sink.send(AppEvent::SftpFingerprintDone { op_id, result });
                    });
            }
            NetworkAction::TrustConnect => {
                let trusted = self.network.sftp_form.trusted_fingerprint.trim().to_owned();
                if trusted.is_empty() {
                    self.network.error = Some(tr0("p2.network.needFingerprint"));
                    return;
                }
                let request = sftp_request_from_form(&self.network.sftp_form, Some(trusted));
                let op_id = self.next_op();
                self.latest_op.insert(OpSlot::Sftp, op_id);
                self.network.busy = true;
                self.network.sftp_cwd = ".".to_owned();
                self.network.sftp_editing = None;
                self.network.sftp_entries.clear();
                self.network.fingerprint_notice = None;
                self.pending_sftp_request = Some(request.clone());
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-sftp".into())
                    .spawn(move || {
                        let path = ".".to_owned();
                        let result = services.sftp_list(request, path.clone());
                        sink.send(AppEvent::SftpListed {
                            op_id,
                            path,
                            result,
                        });
                    });
            }
            NetworkAction::SftpOpenDir(path) => {
                let Some(request) = self.network.sftp_request.clone() else {
                    return;
                };
                let op_id = self.next_op();
                self.latest_op.insert(OpSlot::Sftp, op_id);
                self.network.busy = true;
                self.network.sftp_cwd = path.clone();
                self.network.sftp_editing = None;
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-sftp".into())
                    .spawn(move || {
                        let result = services.sftp_list(request, path.clone());
                        sink.send(AppEvent::SftpListed {
                            op_id,
                            path,
                            result,
                        });
                    });
            }
            NetworkAction::SftpParent => {
                let parent = sftp_parent_dir(&self.network.sftp_cwd);
                if parent != self.network.sftp_cwd {
                    self.handle_network_action(NetworkAction::SftpOpenDir(parent));
                }
            }
            NetworkAction::SftpOpenFile(path) => {
                let Some(request) = self.network.sftp_request.clone() else {
                    return;
                };
                let op_id = self.next_op();
                self.latest_op.insert(OpSlot::SftpRead, op_id);
                self.network.pending_edit_path = Some(path.clone());
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-sftp-read".into())
                    .spawn(move || {
                        let result = services.sftp_read(request, path.clone());
                        sink.send(AppEvent::SftpReadDone {
                            op_id,
                            path,
                            result,
                        });
                    });
            }
            NetworkAction::SftpCloseEditor => self.network.sftp_editing = None,
            NetworkAction::SftpSave => {
                let Some(edit) = self.network.sftp_editing.clone() else {
                    return;
                };
                let Some(request) = self.network.sftp_request.clone() else {
                    return;
                };
                let op_id = self.next_op();
                let services = Arc::clone(&self.shared.services);
                let sink = Arc::clone(&self.shared.sink);
                let _ = thread::Builder::new()
                    .name("finder-sftp-write".into())
                    .spawn(move || {
                        let result =
                            services.sftp_write(request, edit.path.clone(), edit.text.into_bytes());
                        sink.send(AppEvent::SftpWriteDone {
                            op_id,
                            path: edit.path,
                            result,
                        });
                    });
            }
            NetworkAction::Disconnect => self.clear_sftp_connection(),
            NetworkAction::ChooseKey => self.spawn_choose_folder(ChooseFolderPurpose::SftpKey),
            NetworkAction::Refresh => {
                self.network_loaded = true;
                self.spawn_locations_load();
                self.spawn_mounts_load();
                if self.network.tab == NetworkTab::Discover {
                    self.handle_network_action(NetworkAction::Discover);
                }
            }
        }
    }

    /// 投送页的 PIN 与接收请求对话框。
    pub(super) fn render_delivery_dialogs(&mut self, ui: &mut Ui<'_>) {
        if self.delivery.pin_prompt {
            self.modal_open = true;
            self.window.popup_open = true;
            if !self.pin_dialog_open {
                ui.open_dialog(LOCALSEND_PIN_DIALOG_KEY);
                self.pin_dialog_open = true;
            }
            let mut actions: Vec<DeliveryAction> = Vec::new();
            delivery_ui::render_pin_dialog(ui, &mut self.delivery, &mut actions);
            if ui.dialog_dismissed(LOCALSEND_PIN_DIALOG_KEY) {
                actions.push(DeliveryAction::PinCancel);
            }
            let mut close = false;
            for action in actions {
                let cancel = matches!(action, DeliveryAction::PinCancel);
                let confirm = matches!(action, DeliveryAction::PinConfirm);
                self.handle_delivery_action(action);
                if cancel || (confirm && !self.delivery.pin_prompt) {
                    close = true;
                }
            }
            if close || !self.delivery.pin_prompt {
                ui.close_dialog(LOCALSEND_PIN_DIALOG_KEY);
                self.pin_dialog_open = false;
            }
        } else if self.pin_dialog_open {
            ui.close_dialog(LOCALSEND_PIN_DIALOG_KEY);
            self.pin_dialog_open = false;
        }

        let incoming_open = self.delivery.incoming.is_some() && !self.delivery.incoming_busy;
        if incoming_open {
            self.modal_open = true;
            self.window.popup_open = true;
            if !self.incoming_dialog_open {
                ui.open_dialog(LOCALSEND_INCOMING_DIALOG_KEY);
                self.incoming_dialog_open = true;
            }
            let mut actions: Vec<DeliveryAction> = Vec::new();
            delivery_ui::render_incoming_dialog(ui, &mut self.delivery, &mut actions);
            if ui.dialog_dismissed(LOCALSEND_INCOMING_DIALOG_KEY) {
                actions.push(DeliveryAction::IncomingReject);
            }
            for action in actions {
                self.handle_delivery_action(action);
            }
            if !(self.delivery.incoming.is_some() && !self.delivery.incoming_busy) {
                ui.close_dialog(LOCALSEND_INCOMING_DIALOG_KEY);
                self.incoming_dialog_open = false;
            }
        } else if self.incoming_dialog_open {
            ui.close_dialog(LOCALSEND_INCOMING_DIALOG_KEY);
            self.incoming_dialog_open = false;
        }
    }

    /// 侧栏挂载区卸载前的确认框。
    pub(super) fn render_network_dialogs(&mut self, ui: &mut Ui<'_>) {
        if self.network.unmount_confirm.is_some() {
            self.modal_open = true;
            self.window.popup_open = true;
            if !self.unmount_dialog_open {
                ui.open_dialog(NETWORK_UNMOUNT_DIALOG_KEY);
                self.unmount_dialog_open = true;
            }
            let confirmed = ui
                .alert_dialog(
                    NETWORK_UNMOUNT_DIALOG_KEY,
                    tr0("network.disconnect-confirm"),
                )
                .cancel(tr0("settings.cancel"))
                .confirm(tr0("dialog.confirm"))
                .confirmed();
            let dismissed = ui.dialog_dismissed(NETWORK_UNMOUNT_DIALOG_KEY);
            if confirmed {
                ui.close_dialog(NETWORK_UNMOUNT_DIALOG_KEY);
                self.unmount_dialog_open = false;
                self.handle_network_action(NetworkAction::ConfirmUnmount);
            } else if dismissed {
                ui.close_dialog(NETWORK_UNMOUNT_DIALOG_KEY);
                self.unmount_dialog_open = false;
                self.network.unmount_confirm = None;
            }
        } else if self.unmount_dialog_open {
            ui.close_dialog(NETWORK_UNMOUNT_DIALOG_KEY);
            self.unmount_dialog_open = false;
        }
    }
}
