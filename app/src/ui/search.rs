use super::*;

impl FinderApp {
    /// 测试用访问器：搜索浮层是否打开。
    pub fn search_is_open(&self) -> bool {
        self.search.open
    }

    /// 测试用访问器：当前查询文本。
    pub fn search_query(&self) -> &str {
        &self.search.query
    }

    /// 测试用访问器：当前结果命中数量。
    pub fn search_hit_count(&self) -> usize {
        self.search.hits.len()
    }

    /// 测试用访问器：当前活动项下标（按分组展开后的扁平顺序）。
    pub fn search_active(&self) -> usize {
        self.search.active
    }

    /// 测试用访问器：当前活动命中的路径。
    pub fn search_active_hit(&self) -> Option<String> {
        self.search
            .hits
            .get(self.search.active)
            .map(|hit| hit.path.clone())
    }

    /// 测试用访问器：当前搜索请求编号。
    pub fn search_request_id(&self) -> &str {
        &self.search.request_id
    }

    /// 测试用访问器：被取消过的搜索请求编号列表。
    pub fn cancelled_search_request_ids(&self) -> &[String] {
        &self.cancelled_search_ids
    }

    /// 测试用访问器：当前搜索范围。
    pub fn search_scope(&self) -> SearchScope {
        self.search.scope
    }

    /// 测试用访问器：当前搜索状态（索引数量、根目录与扫描标志）。
    pub fn search_status(&self) -> Option<&contracts::SearchStatus> {
        self.search.status.as_ref()
    }

    /// 测试用访问器：是否还有更多结果。
    pub fn search_has_more(&self) -> bool {
        self.search.has_more
    }

    /// 测试用访问器：是否正在建立索引。
    pub fn search_indexing(&self) -> bool {
        self.search.indexing
    }

    /// 测试用访问器：浮层右侧预览的目标路径（活动命中）。
    pub fn search_preview_target(&self) -> Option<&str> {
        self.search
            .preview_target
            .as_ref()
            .map(|target| target.path.as_str())
    }

    /// 测试用访问器：当前搜索槽位的 op_id。
    pub fn debug_search_op_id(&self) -> u64 {
        self.ui_latest_op.get(&UiSlot::Search).copied().unwrap_or(0)
    }

    /// 测试用访问器：当前搜索配置是否已读取完成。
    pub fn debug_search_config_loaded(&self) -> bool {
        self.search.config_loaded
    }

    /// 测试用访问器：直接注入一条应用事件，用于模拟过期尾部事件等难以稳定复现的时序。
    pub fn debug_send_event(&self, event: AppEvent) {
        self.shared.sink.send(event);
    }

    /// 测试用访问器：某个图片缓存键是否已被请求过（已缓存、加载中或已失败）。
    pub fn debug_image_requested(&self, key: &str) -> bool {
        self.images.contains(key) || self.images.is_pending(key) || self.images.is_failed(key)
    }

    /// 测试用访问器：某个图片缓存键的位图是否已在缓存里。
    pub fn debug_image_cached(&self, key: &str) -> bool {
        self.images.contains(key)
    }

    /// 测试用访问器：把标签读取槽位设为指定 op id，便于注入 `TagsLoaded`。
    pub fn debug_set_tags_op_id(&mut self, op_id: u64) {
        self.latest_op.insert(OpSlot::Tags, op_id);
    }

    /// 测试用访问器：模拟一个仍在进行的搜索请求编号。
    pub fn debug_set_search_request_id(&mut self, request_id: &str) {
        self.search.request_id = request_id.to_owned();
    }
}

impl FinderApp {
    /// 记录被取消的请求编号（测试用），只保留最近 32 条，避免常驻进程里无限增长。
    pub(super) fn remember_cancelled_search(&mut self, request_id: String) {
        const LIMIT: usize = 32;
        if self.cancelled_search_ids.len() >= LIMIT {
            self.cancelled_search_ids.remove(0);
        }
        self.cancelled_search_ids.push(request_id);
    }

    /// 打开搜索浮层并重置查询状态；`global` 决定默认范围。
    pub(super) fn open_search(&mut self, global: bool) {
        if !self.search.request_id.is_empty() {
            let old = std::mem::take(&mut self.search.request_id);
            self.remember_cancelled_search(old.clone());
            self.shared.services.cancel_search(old);
        }
        self.search.open = true;
        // 设置尚未读取，等 `SearchConfigLoaded` 回来后才能对完整的目录列表建索引。
        self.search.config_loaded = false;
        self.search.scope = if global {
            SearchScope::Global
        } else {
            SearchScope::Current
        };
        self.search.query.clear();
        self.search.hits.clear();
        self.search.active = 0;
        self.search.error = None;
        self.search.has_more = false;
        self.search.loading = false;
        self.search.preview_target = None;
        // 浮层右侧从空预览开始，不显示窗格上一次选中的文件。
        self.reset_preview(None);
        self.search_debounce_deadline = None;
        self.search_focus_pending = true;
        self.modal_open = true;
        self.spawn_search_config_load();
    }

    /// 关闭搜索浮层：递增 op_id、取消当前请求并清空 request_id。
    pub(super) fn close_search(&mut self) {
        if !self.search.open {
            return;
        }
        self.search.open = false;
        self.search.loading = false;
        self.search.indexing = false;
        self.search_debounce_deadline = None;
        self.search_focus_pending = false;
        let op_id = self.next_op();
        self.ui_latest_op.insert(UiSlot::Search, op_id);
        let request_id = std::mem::take(&mut self.search.request_id);
        if !request_id.is_empty() {
            self.remember_cancelled_search(request_id.clone());
            self.shared.services.cancel_search(request_id);
        }
        self.search.preview_target = None;
        // 浮层关闭后右侧预览回到窗格选区，由下一帧的 `sync_side_panel` 接管。
    }

    /// 读取搜索设置键并写入选项与自定义目录；同时刷新索引状态。
    pub(super) fn spawn_search_config_load(&mut self) {
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-search-config".into())
            .spawn(move || {
                let options = crate::logic::search_model::SearchOptions {
                    hide_system_files: crate::logic::thumbnail::parse_bool_setting(
                        services
                            .get_setting("HideSystemFiles".into())
                            .ok()
                            .flatten()
                            .as_deref(),
                        true,
                    ),
                    hide_dot_files: crate::logic::thumbnail::parse_bool_setting(
                        services
                            .get_setting("HideDotFiles".into())
                            .ok()
                            .flatten()
                            .as_deref(),
                        true,
                    ),
                    hide_dot_folders: crate::logic::thumbnail::parse_bool_setting(
                        services
                            .get_setting("HideDotFolders".into())
                            .ok()
                            .flatten()
                            .as_deref(),
                        true,
                    ),
                    use_pinyin: crate::logic::thumbnail::parse_bool_setting(
                        services
                            .get_setting("SearchPinyinEnabled".into())
                            .ok()
                            .flatten()
                            .as_deref(),
                        true,
                    ),
                    search_content: crate::logic::thumbnail::parse_bool_setting(
                        services
                            .get_setting("SearchIncludeContent".into())
                            .ok()
                            .flatten()
                            .as_deref(),
                        true,
                    ),
                };
                let raw_folders = services
                    .get_setting("global_search_custom_folders".into())
                    .ok()
                    .flatten();
                let custom_folders = crate::search_ui::clean_custom_folders(raw_folders.as_deref());
                // 过滤掉旧默认目录后写回，避免遗留值每轮都被过滤。
                if raw_folders.as_deref().is_some_and(|raw| {
                    crate::logic::search_model::parse_custom_folders(raw) != custom_folders
                }) {
                    let _ = services.set_setting(
                        "global_search_custom_folders".into(),
                        custom_folders.join("\n"),
                    );
                }
                let status = services.search_status().ok();
                sink.send(AppEvent::SearchConfigLoaded {
                    options,
                    custom_folders,
                    status,
                });
            });
    }

    /// 防抖到期且查询非空时发起一次流式搜索；空白查询直接清结果并取消旧请求。
    pub(super) fn maybe_run_search(&mut self, ui: &mut Ui<'_>) {
        if !self.search.open {
            return;
        }
        let Some(deadline) = self.search_debounce_deadline else {
            return;
        };
        if ui.elapsed() < deadline {
            ui.request_repaint_after(deadline - ui.elapsed());
            return;
        }
        self.search_debounce_deadline = None;
        if is_blank_query(&self.search.query) {
            self.search.hits.clear();
            self.search.has_more = false;
            self.search.loading = false;
            self.search.error = None;
            self.search.active = 0;
            let request_id = std::mem::take(&mut self.search.request_id);
            if !request_id.is_empty() {
                self.remember_cancelled_search(request_id.clone());
                self.shared.services.cancel_search(request_id);
            }
            let op_id = self.next_op();
            self.ui_latest_op.insert(UiSlot::Search, op_id);
            self.search.preview_target = None;
            return;
        }
        self.spawn_search_request();
    }

    pub(super) fn spawn_search_request(&mut self) {
        if !self.search.request_id.is_empty() {
            let old = std::mem::take(&mut self.search.request_id);
            self.remember_cancelled_search(old.clone());
            self.shared.services.cancel_search(old);
        }
        self.search_request_seq += 1;
        let request_id = format!("search-{}", self.search_request_seq);
        self.search.request_id = request_id.clone();
        let op_id = self.next_op();
        self.ui_latest_op.insert(UiSlot::Search, op_id);
        self.search.loading = true;
        self.search.error = None;
        let current_path = self.window.active().path.clone();
        let request = crate::search_ui::build_request(
            self.search.scope,
            &current_path,
            &self.search.query,
            &self.search.options,
        );
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let id = request_id.clone();
        let _ = thread::Builder::new()
            .name("finder-ui".into())
            .spawn(move || {
                let sink_for_stream = Arc::clone(&sink);
                let id_for_stream = id.clone();
                let result = services.search_stream(request, &id, move |event| {
                    sink_for_stream.send(AppEvent::SearchUpdated {
                        op_id,
                        request_id: id_for_stream.clone(),
                        event,
                    });
                });
                sink.send(AppEvent::SearchFinished {
                    op_id,
                    request_id: id,
                    result,
                });
            });
    }

    /// 对去重后的目录列表逐个后台调用 `index_directory`。
    pub(super) fn spawn_index_directories(&mut self) {
        let current = self.window.active().path.clone();
        let folders = global_index_folders(&current, &self.search.custom_folders);
        if folders.is_empty() {
            self.search.indexing = false;
            return;
        }
        let op_id = self.next_op();
        self.ui_latest_op.insert(UiSlot::SearchIndex, op_id);
        self.search.indexing = true;
        let services = Arc::clone(&self.shared.services);
        let sink = Arc::clone(&self.shared.sink);
        let _ = thread::Builder::new()
            .name("finder-ui".into())
            .spawn(move || {
                let mut last = None;
                for folder in folders {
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

    /// 处理浮层渲染记录的动作。
    pub(super) fn handle_search_action(&mut self, ui: &mut Ui<'_>, action: SearchAction) {
        match action {
            SearchAction::QueryChanged => {
                self.search_debounce_deadline = Some(ui.elapsed() + SEARCH_DEBOUNCE);
                ui.request_repaint_after(SEARCH_DEBOUNCE);
            }
            SearchAction::ScopeChanged => {
                // 设置还没读完时切换范围不建索引，等 `SearchConfigLoaded` 带着完整目录一次触发。
                if self.search.scope == SearchScope::Global && self.search.config_loaded {
                    self.spawn_index_directories();
                }
                if !is_blank_query(&self.search.query) {
                    self.search_debounce_deadline = Some(ui.elapsed() + Duration::ZERO);
                    ui.request_repaint();
                }
            }
            SearchAction::OptionsChanged => {
                let services = Arc::clone(&self.shared.services);
                let options = self.search.options;
                let _ = thread::Builder::new()
                    .name("finder-search-settings".into())
                    .spawn(move || {
                        let pairs = [
                            ("HideSystemFiles", options.hide_system_files),
                            ("HideDotFiles", options.hide_dot_files),
                            ("HideDotFolders", options.hide_dot_folders),
                            ("SearchPinyinEnabled", options.use_pinyin),
                            ("SearchIncludeContent", options.search_content),
                        ];
                        for (key, value) in pairs {
                            let _ = services.set_setting(
                                key.to_owned(),
                                if value { "true" } else { "false" }.to_owned(),
                            );
                        }
                    });
                if !is_blank_query(&self.search.query) {
                    self.search_debounce_deadline = Some(ui.elapsed() + SEARCH_DEBOUNCE);
                    ui.request_repaint_after(SEARCH_DEBOUNCE);
                }
            }
            SearchAction::MoveActive(delta) => {
                self.search.active = move_active(self.search.active, self.search.hits.len(), delta);
                self.sync_search_preview();
            }
            SearchAction::SetActive(index) => {
                self.search.active =
                    crate::logic::search_model::clamp_active(index, self.search.hits.len());
                self.sync_search_preview();
            }
            SearchAction::Activate => {
                self.activate_search_hit();
            }
            SearchAction::Index => {
                if !self.search.indexing {
                    self.spawn_index_directories();
                }
            }
            SearchAction::Close => {
                self.close_search();
            }
        }
    }

    /// 活动项变化时更新浮层右侧的预览目标；目标真的变化时重置预览状态并发起新的预览请求。
    /// 浮层右侧直接复用 `render_preview_panel`，它读的是 `self.preview`，所以这里同步写入。
    pub(super) fn sync_search_preview(&mut self) {
        let target = self
            .search
            .hits
            .get(self.search.active)
            .map(|hit| PreviewTarget {
                path: hit.path.clone(),
                name: hit.name.clone(),
            });
        self.search.preview_target = target.clone();
        if self.preview.target == target {
            return;
        }
        self.reset_preview(target);
    }

    /// 换预览目标：清掉旧瓦片与缩放状态，有目标就发起请求，没有就作废旧结果槽位。
    pub(super) fn reset_preview(&mut self, target: Option<PreviewTarget>) {
        self.preview.target = target.clone();
        self.preview.tile = None;
        self.preview.error = None;
        self.preview.truncated = false;
        self.preview.collapsed.clear();
        self.preview.zoom = 1.0;
        self.preview.bitmap_key = None;
        self.preview.image_path = None;
        if let Some(target) = target {
            self.spawn_preview(&target.path);
        } else {
            self.preview.loading = false;
            self.preview.op_id = 0;
            self.ui_latest_op.insert(UiSlot::Preview, 0);
        }
    }

    /// 打开当前活动命中：让活动窗格跳到命中文件父目录并选中它，然后关闭浮层。
    pub(super) fn activate_search_hit(&mut self) {
        let Some(hit) = self.search.hits.get(self.search.active).cloned() else {
            return;
        };
        let parent = parent_directory(&hit.path).to_owned();
        let pool = self.window.active_pool;
        if self.window.panes[pool].path == parent {
            let pane = &mut self.window.panes[pool];
            let flat = (0..pane.flat_indices.len())
                .find(|&flat| pane.flat_path(flat) == Some(hit.path.as_str()));
            if let Some(flat) = flat {
                pane.apply_select(&hit.path, Some(flat), SelectMode::Replace);
            }
        } else {
            self.pending_select = Some(hit.path.clone());
            self.navigate(pool, parent);
        }
        self.close_search();
    }
}

impl FinderApp {
    pub(super) fn persist_search_folders(&mut self, folders: &[String]) {
        if let Some(SettingsPageData::Search(d)) = self.settings.data.as_mut() {
            d.custom_folders = folders.to_vec();
            d.folder_draft.clear();
        }
        self.search.custom_folders = folders.to_vec();
        self.write_setting("global_search_custom_folders", &folders.join("\n"));
    }
}

impl FinderApp {
    pub(super) fn render_search_overlay(&mut self, ui: &mut Ui<'_>) {
        if !self.search.open {
            if self.search_dialog_open {
                ui.close_dialog(SEARCH_DIALOG_KEY);
                self.search_dialog_open = false;
            }
            return;
        }
        self.modal_open = true;
        self.window.popup_open = true;
        if !self.search_dialog_open {
            ui.open_dialog(SEARCH_DIALOG_KEY);
            self.search_dialog_open = true;
        }
        // 搜索状态临时移出 `self`，好让右侧预览列借用 `self` 调 `render_preview_panel`。
        let mut search = std::mem::take(&mut self.search);
        let mut focus_pending = self.search_focus_pending;
        let actions = crate::search_ui::render(
            ui,
            SEARCH_DIALOG_KEY,
            &mut search,
            &mut focus_pending,
            &mut |ui| self.render_preview_panel(ui),
        );
        self.search_focus_pending = focus_pending;
        self.search = search;
        for action in actions {
            self.handle_search_action(ui, action);
        }
    }
}
