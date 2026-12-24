use super::*;

/// 解析真实目录路径（展开符号链接，与原生 Finder 进入目录时的路径语义一致）；
/// 哨兵路径或不存在的路径保持原样。
pub(super) fn resolve_dir_path(path: String) -> String {
    if path == HOME_PATH || path == TRASH_PATH || is_tag_path(&path) {
        return path;
    }
    std::fs::canonicalize(&path)
        .ok()
        .and_then(|resolved| resolved.to_str().map(str::to_owned))
        .unwrap_or(path)
}

impl FinderApp {
    /// 标签虚拟位置对应的标签名；找不到（例如标签刚被删除）时返回 \`None\`。
    pub(super) fn tag_name_for_path(&self, path: &str) -> Option<String> {
        let id = tag_id_from_path(path)?;
        self.home
            .tags
            .iter()
            .chain(self.tags_cache.iter())
            .find(|tag| tag.id == id)
            .map(|tag| tag.name.clone())
    }

    pub(super) fn start_load(&mut self, pool: usize, path: String, preserve_selection: bool) {
        if let Some(tag_id) = tag_id_from_path(&path).map(str::to_owned) {
            // 标签是虚拟位置：不监听目录，后台把带该标签的文件整理成普通条目交给窗格，
            // 之后的排序、分组与布局完全沿用当前窗格设置。
            let services = Arc::clone(&self.shared.services);
            let sink = self.window_sink();
            let pane = &mut self.window.panes[pool];
            if let Some(old_id) = pane.request_id.take() {
                services.cancel_request(old_id);
            }
            pane.cancel_flag.store(true, Ordering::Relaxed);
            pane.request_seq += 1;
            let seq = pane.request_seq;
            let cancel_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
            pane.cancel_flag = Arc::clone(&cancel_flag);
            if let Some(old) = pane.watched_path.take() {
                services.unwatch_directory(old);
            }
            pane.path = path.clone();
            pane.loading = true;
            pane.error = None;
            pane.pending_replace = false;
            pane.clear_entries();
            pane.total = 0;
            pane.selected_paths.clear();
            pane.anchor_index = None;
            pane.focus_index = None;
            pane.anchor_path = None;
            pane.focus_path = None;
            pane.gallery_index = 0;
            pane.pending_scroll = None;
            pane.collapsed_groups.clear();
            pane.tree_expanded.clear();
            pane.tree_children.clear();
            if pane.view_mode == ViewMode::Columns {
                pane.reset_columns();
            }
            pane.request_id = Some(format!("finder-desktop-{pool}-{seq}"));
            pane.dirty = true;
            let event_path = path.clone();
            let _ = thread::Builder::new()
                .name("finder-tag-load".into())
                .spawn(move || {
                    if cancel_flag.load(Ordering::Relaxed) {
                        return;
                    }
                    match services.paths_for_tag(tag_id) {
                        Ok(paths) => {
                            let entries = services.entries_for_paths(paths);
                            if cancel_flag.load(Ordering::Relaxed) {
                                return;
                            }
                            let total = entries.len() as u32;
                            sink.send(AppEvent::DirBatch {
                                pool,
                                seq,
                                path: event_path,
                                entries,
                                total,
                                is_final: true,
                            });
                        }
                        Err(err) => {
                            if !cancel_flag.load(Ordering::Relaxed) {
                                sink.send(AppEvent::DirFailed {
                                    pool,
                                    seq,
                                    path: event_path,
                                    code: err.code,
                                    message: err.to_string(),
                                });
                            }
                        }
                    }
                });
            return;
        }
        if path == HOME_PATH {
            // 主页是窗格里的特殊页面：不发起目录流式加载，也不注册目录监听。
            let services = Arc::clone(&self.shared.services);
            let pane = &mut self.window.panes[pool];
            if let Some(old_id) = pane.request_id.take() {
                services.cancel_request(old_id);
            }
            pane.cancel_flag.store(true, Ordering::Relaxed);
            pane.request_seq += 1;
            if let Some(old) = pane.watched_path.take() {
                services.unwatch_directory(old);
            }
            pane.path = HOME_PATH.to_owned();
            pane.loading = false;
            pane.error = None;
            pane.clear_entries();
            pane.total = 0;
            pane.selected_paths.clear();
            pane.pending_scroll = None;
            pane.dirty = true;
            return;
        }
        let path = resolve_dir_path(path);
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let pane = &mut self.window.panes[pool];
        if let Some(old_id) = pane.request_id.take() {
            services.cancel_request(old_id);
        }
        pane.cancel_flag.store(true, Ordering::Relaxed);
        pane.request_seq += 1;
        let seq = pane.request_seq;
        let cancel_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
        pane.cancel_flag = Arc::clone(&cancel_flag);
        pane.path = path.clone();
        pane.loading = true;
        pane.error = None;
        for child_id in pane.child_requests.drain(..) {
            services.cancel_request(child_id);
        }
        pane.tree_loading.clear();
        if preserve_selection {
            // 重载：保留旧条目与视图状态，首批到达后整体替换。
            pane.pending_replace = true;
        } else {
            pane.pending_replace = false;
            pane.selected_paths.clear();
            pane.anchor_index = None;
            pane.focus_index = None;
            pane.anchor_path = None;
            pane.focus_path = None;
            pane.gallery_index = 0;
            pane.clear_entries();
            pane.total = 0;
            pane.pending_scroll = None;
            pane.collapsed_groups.clear();
            pane.tree_expanded.clear();
            pane.tree_children.clear();
            if pane.view_mode == ViewMode::Columns {
                pane.reset_columns();
            }
        }

        if pane.watched_path.as_deref() != Some(path.as_str()) {
            if let Some(old) = pane.watched_path.take() {
                services.unwatch_directory(old);
            }
            if path != TRASH_PATH && services.watch_directory(path.clone()).is_ok() {
                pane.watched_path = Some(path.clone());
            }
        }

        let request_id = format!("finder-desktop-{pool}-{seq}");
        pane.request_id = Some(request_id.clone());
        let request_path = path.clone();
        let event_path = path.clone();
        let thread_cancel = Arc::clone(&cancel_flag);
        let home_dir = self.home_dir.clone();
        let spawned = thread::Builder::new()
            .name("finder-stream-dir".into())
            .spawn(move || {
                // 应用程序视图不是单个目录：合并 /Applications、~/Applications 与系统应用目录，
                // 让 /System/ 下的应用进入「系统应用」分组；其它路径照常流式加载。
                if request_path == APPLICATIONS_PATH {
                    let mut lists: Vec<Vec<FileEntry>> = Vec::new();
                    for dir in crate::logic::applications::application_dirs(&home_dir) {
                        let mut entries = Vec::new();
                        let mut offset = 0u32;
                        loop {
                            if thread_cancel.load(Ordering::Relaxed) {
                                break;
                            }
                            let Ok(page) = services.list_dir(ListDirRequest {
                                path: dir.clone(),
                                include_hidden: true,
                                offset,
                                limit: None,
                                request_id: Some(format!("{request_id}-{offset}")),
                            }) else {
                                break;
                            };
                            entries.extend(page.entries);
                            match page.next_offset {
                                Some(next) if next > offset => offset = next,
                                _ => break,
                            }
                        }
                        lists.push(entries);
                    }
                    let merged = crate::logic::applications::merge_application_file_entries(&lists);
                    if !thread_cancel.load(Ordering::Relaxed) {
                        let total = merged.len() as u32;
                        sink.send(AppEvent::DirBatch {
                            pool,
                            seq,
                            path: event_path,
                            entries: merged,
                            total,
                            is_final: true,
                        });
                    }
                    return;
                }
                let result = services.stream_dir(
                    ListDirRequest {
                        path: request_path,
                        include_hidden: true,
                        offset: 0,
                        limit: None,
                        request_id: Some(request_id),
                    },
                    |batch| {
                        if thread_cancel.load(Ordering::Relaxed) {
                            return false;
                        }
                        let is_final = batch.is_final;
                        sink.send(AppEvent::DirBatch {
                            pool,
                            seq,
                            path: batch.path,
                            entries: batch.entries,
                            total: batch.total,
                            is_final,
                        });
                        !thread_cancel.load(Ordering::Relaxed)
                    },
                );
                if let Err(err) = result {
                    if !thread_cancel.load(Ordering::Relaxed) {
                        sink.send(AppEvent::DirFailed {
                            pool,
                            seq,
                            path: event_path,
                            code: err.code,
                            message: err.to_string(),
                        });
                    }
                }
            });
        if spawned.is_err() {
            let pane = &mut self.window.panes[pool];
            pane.loading = false;
            pane.error = Some("failed to start directory loader".to_owned());
        }
    }

    pub(super) fn spawn_child_load(&mut self, pool: usize, seq: u64, path: String, tree: bool) {
        let services = Arc::clone(&self.shared.services);
        let sink = self.window_sink();
        let request_path = path.clone();
        let event_path = path.clone();
        let request_id = child_request_id(pool, seq, tree, &event_path);
        self.window.panes[pool]
            .child_requests
            .push(request_id.clone());
        let spawned = thread::Builder::new()
            .name("finder-child-dir".into())
            .spawn(move || {
                let result = services
                    .list_dir(ListDirRequest {
                        path: request_path,
                        include_hidden: true,
                        offset: 0,
                        limit: Some(LIST_LIMIT),
                        request_id: Some(request_id),
                    })
                    .map(|response| response.entries)
                    .map_err(|err| err.to_string());
                if tree {
                    sink.send(AppEvent::TreeLoaded {
                        pool,
                        seq,
                        path: event_path,
                        result,
                    });
                } else {
                    sink.send(AppEvent::ColumnLoaded {
                        pool,
                        seq,
                        path: event_path,
                        result,
                    });
                }
            });
        if spawned.is_err() {
            let sink = self.window_sink();
            if tree {
                sink.send(AppEvent::TreeLoaded {
                    pool,
                    seq,
                    path,
                    result: Err("failed to start directory loader".to_owned()),
                });
            } else {
                sink.send(AppEvent::ColumnLoaded {
                    pool,
                    seq,
                    path,
                    result: Err("failed to start directory loader".to_owned()),
                });
            }
        }
    }

    pub(super) fn navigate(&mut self, pool: usize, path: String) {
        let path = if path == "~" || path == "~/" {
            self.home_dir.clone()
        } else if path == "~/.Trash" {
            TRASH_PATH.to_owned()
        } else {
            resolve_dir_path(path)
        };
        let current = self.window.panes[pool].path.clone();
        if current == path {
            self.window.panes[pool].omnibox = None;
            self.reload_pane(pool);
            return;
        }
        self.window.panes[pool].history = push_history(&self.window.panes[pool].history, &path);
        self.window.panes[pool].omnibox = None;
        self.start_load(pool, path.clone(), false);
        if !is_tag_path(&path) {
            self.window.recent = add_recent(&self.window.recent, &path, 20);
        }
        self.schedule_session_save();
        self.load_directory_prefs(pool);
    }

    pub(super) fn reload_pane(&mut self, pool: usize) {
        let path = self.window.panes[pool].path.clone();
        self.start_load(pool, path, true);
    }

    pub(super) fn go_back(&mut self, pool: usize) {
        let pane = &mut self.window.panes[pool];
        if !can_go_back(&pane.history) {
            return;
        }
        pane.history = go_back(&pane.history);
        let Some(path) = current_entry(&pane.history).map(str::to_owned) else {
            return;
        };
        pane.omnibox = None;
        self.start_load(pool, path.clone(), false);
        if !is_tag_path(&path) {
            self.window.recent = add_recent(&self.window.recent, &path, 20);
        }
    }

    pub(super) fn go_forward(&mut self, pool: usize) {
        let pane = &mut self.window.panes[pool];
        if !can_go_forward(&pane.history) {
            return;
        }
        pane.history = go_forward(&pane.history);
        let Some(path) = current_entry(&pane.history).map(str::to_owned) else {
            return;
        };
        pane.omnibox = None;
        self.start_load(pool, path.clone(), false);
        if !is_tag_path(&path) {
            self.window.recent = add_recent(&self.window.recent, &path, 20);
        }
    }

    pub(super) fn go_up(&mut self, pool: usize) {
        let path = self.window.panes[pool].path.clone();
        if path == TRASH_PATH {
            let home = self.home_dir.clone();
            self.navigate(pool, home);
            return;
        }
        if is_tag_path(&path) {
            self.navigate(pool, HOME_PATH.to_owned());
            return;
        }
        let parent = parent_path(&path);
        if parent != path {
            self.navigate(pool, parent);
        }
    }

    pub(super) fn release_pane(&mut self, pool: usize) {
        let home = self.home_dir.clone();
        let pane = &mut self.window.panes[pool];
        let seq = pane.request_seq;
        if let Some(id) = pane.request_id.take() {
            self.shared.services.cancel_request(id);
        }
        for child_id in pane.child_requests.drain(..) {
            self.shared.services.cancel_request(child_id);
        }
        pane.cancel_flag.store(true, Ordering::Relaxed);
        if let Some(old) = pane.watched_path.take() {
            self.shared.services.unwatch_directory(old);
        }
        *pane = PaneState::new(home);
        pane.request_seq = seq;
    }

    pub(super) fn change_layout(&mut self, next: PaneLayout) {
        let prev = self.window.layout;
        if prev == next {
            return;
        }
        let old_order = self.window.order.clone();
        let plan = plan_layout_change(prev, next);
        let next_count = pane_layout_def(next).slots.len();
        let mut new_order: Vec<usize> = if plan.added > 0 {
            let mut order = old_order.clone();
            let used: HashSet<usize> = order.iter().copied().collect();
            let mut free: Vec<usize> = (0..4).filter(|pool| !used.contains(pool)).collect();
            for _ in 0..plan.added {
                if !free.is_empty() {
                    order.push(free.remove(0));
                }
            }
            order
        } else if plan.removed > 0 {
            plan.kept
                .iter()
                .map(|&slot| pane_pool_index(&old_order, slot))
                .collect()
        } else {
            old_order.clone()
        };
        new_order.truncate(next_count);
        let new_set: HashSet<usize> = new_order.iter().copied().collect();
        let removed: Vec<usize> = old_order
            .iter()
            .copied()
            .filter(|pool| !new_set.contains(pool))
            .collect();
        let added: Vec<usize> = new_order
            .iter()
            .copied()
            .filter(|pool| !old_order.contains(pool))
            .collect();
        self.window.order = new_order;
        self.window.layout = next;
        for pool in removed {
            self.release_pane(pool);
        }
        // 新增窗格打开设置里的默认起始路径，并套用「设置-显示」的全局默认视图与排序。
        // 新增窗格严格走全局默认，不读取目录偏好，避免旧目录记忆覆盖默认视图。
        let start = self.default_start_path();
        let (view_mode, sort) = self.global_defaults();
        for &pool in &added {
            self.release_pane(pool);
            {
                let pane = &mut self.window.panes[pool];
                pane.view_mode = view_mode;
                pane.sort = sort;
                pane.history = push_history(&EMPTY_HISTORY, &start);
            }
            self.start_load(pool, start.clone(), false);
        }
        if let Some(last) = added.last() {
            self.window.active_pool = *last;
        } else if !self.window.order.contains(&self.window.active_pool) {
            self.window.active_pool = self.window.order.first().copied().unwrap_or(0);
        }
        self.schedule_session_save();
    }
}

impl FinderApp {
    pub(super) fn rebuild_dirty(&mut self) {
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis() as i64)
            .unwrap_or(0);
        for pane in &mut self.window.panes {
            pane.rebuild_groups(now_ms);
        }
    }

    /// 分组顺序依赖当前语言的分组名，语言变化后所有窗口的窗格都需要重建。
    pub(super) fn mark_all_panes_dirty(&mut self) {
        self.for_each_window_context(|app| {
            for pane in &mut app.window.panes {
                pane.dirty = true;
            }
        });
    }

    // ---------- 排序、过滤与视图 ----------

    pub(super) fn set_sort_field(&mut self, pool: usize, field: SortField) {
        let pane = &mut self.window.panes[pool];
        if pane.sort.sort_field == field {
            pane.sort.sort_ascending = !pane.sort.sort_ascending;
        } else {
            pane.sort.sort_field = field;
            pane.sort.sort_ascending = true;
        }
        pane.sort_entries();
        self.schedule_session_save();
        self.save_directory_prefs(pool, self.sort_prefs_patch(pool));
    }

    pub(super) fn set_sort_priority(&mut self, pool: usize, priority: SortPriority) {
        let pane = &mut self.window.panes[pool];
        pane.sort.sort_priority = priority;
        pane.sort_entries();
        self.schedule_session_save();
        self.save_directory_prefs(pool, self.sort_prefs_patch(pool));
    }

    pub(super) fn set_group_field(&mut self, pool: usize, field: GroupField) {
        let pane = &mut self.window.panes[pool];
        pane.sort.group_field = field;
        pane.collapsed_groups.clear();
        pane.dirty = true;
        self.schedule_session_save();
        self.save_directory_prefs(pool, self.sort_prefs_patch(pool));
    }

    pub(super) fn toggle_sort_direction(&mut self, pool: usize) {
        let pane = &mut self.window.panes[pool];
        pane.sort.sort_ascending = !pane.sort.sort_ascending;
        pane.sort_entries();
        self.schedule_session_save();
        self.save_directory_prefs(pool, self.sort_prefs_patch(pool));
    }

    /// 当前窗格的排序补丁（目录偏好保存用）。
    pub(super) fn sort_prefs_patch(&self, pool: usize) -> DirectoryPrefs {
        let sort = self.window.panes[pool].sort;
        DirectoryPrefs {
            sort_field: Some(sort.sort_field),
            sort_ascending: Some(sort.sort_ascending),
            sort_priority: Some(sort.sort_priority),
            group_field: Some(sort.group_field),
            ..DirectoryPrefs::default()
        }
    }

    pub(super) fn toggle_hidden(&mut self, pool: usize) {
        self.window.panes[pool].show_hidden = !self.window.panes[pool].show_hidden;
        self.reload_pane(pool);
    }

    pub(super) fn adjust_scale(&mut self, pool: usize, direction: i32) {
        let pane = &mut self.window.panes[pool];
        pane.view_scale_index = adjust_view_scale_index(pane.view_scale_index, direction);
    }

    pub(super) fn set_view_mode(&mut self, pool: usize, mode: ViewMode) {
        let pane = &mut self.window.panes[pool];
        pane.view_mode = mode;
        match mode {
            ViewMode::Columns => pane.reset_columns(),
            ViewMode::Gallery => {
                let count = pane.flat_indices.len();
                if count > 0 && pane.selected_paths.is_empty() {
                    if let Some(path) = pane.flat_path(0).map(str::to_owned) {
                        pane.apply_select(&path, Some(0), SelectMode::Replace);
                    }
                }
                let focus = pane.focus_flat().unwrap_or(0);
                pane.gallery_index = focus.min(count.saturating_sub(1));
            }
            _ => {}
        }
        self.schedule_session_save();
        self.save_directory_prefs(
            pool,
            DirectoryPrefs {
                view_mode: Some(mode),
                ..DirectoryPrefs::default()
            },
        );
    }

    pub(super) fn open_omnibox(&mut self, pool: usize) {
        let path = self.window.panes[pool].path.clone();
        let text = if is_tag_path(&path) {
            self.tag_name_for_path(&path).unwrap_or(path)
        } else {
            display_path(&path, Some(&self.home_dir))
        };
        let pane = &mut self.window.panes[pool];
        pane.omnibox = Some(OmniboxState {
            text,
            focus_pending: true,
        });
    }

    pub(super) fn resolve_omnibox_input(&self, pool: usize, input: &str) -> String {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return self.home_dir.clone();
        }
        if trimmed == TRASH_PATH || trimmed == "~/.Trash" {
            return TRASH_PATH.to_owned();
        }
        if trimmed == HOME_PATH {
            return HOME_PATH.to_owned();
        }
        if trimmed == "~" || trimmed == "~/" {
            return self.home_dir.clone();
        }
        let expanded = expand_tilde(trimmed, Some(&self.home_dir));
        if expanded.starts_with('/') {
            return normalize_path(&expanded);
        }
        let base = self.window.panes[pool].path.as_str();
        let base = if base == TRASH_PATH {
            self.home_dir.as_str()
        } else {
            base
        };
        normalize_path(&format!("{base}/{expanded}"))
    }

    /// 打开当前选中的全部条目：目录导航到第一个，文件一次性交给系统打开。
    pub(super) fn open_selection(&mut self, pool: usize) {
        let paths = self.selected_in_order(pool);
        if paths.is_empty() {
            return;
        }
        let mut files = Vec::new();
        let mut first_dir = None;
        for path in paths {
            let is_dir = self.window.panes[pool]
                .find_entry(&path)
                .is_some_and(|entry| entry.is_dir());
            if is_dir {
                if first_dir.is_none() {
                    first_dir = Some(path);
                }
            } else {
                files.push(path);
            }
        }
        if let Some(dir) = first_dir {
            self.navigate(pool, dir);
        }
        if !files.is_empty() {
            for path in &files {
                self.window.recent_files = add_recent(&self.window.recent_files, path, 20);
            }
            let services = Arc::clone(&self.shared.services);
            let _ = thread::Builder::new()
                .name("finder-open".into())
                .spawn(move || {
                    let _ = services.open_entries(files);
                });
        }
    }

    pub(super) fn open_entry(&mut self, pool: usize, path: String, is_dir: bool) {
        if is_dir {
            self.navigate(pool, path);
        } else {
            self.window.recent_files = add_recent(&self.window.recent_files, &path, 20);
            let services = Arc::clone(&self.shared.services);
            let _ = thread::Builder::new()
                .name("finder-open".into())
                .spawn(move || {
                    let _ = services.open_entries(vec![path]);
                });
        }
    }

    // ---------- 文件操作 ----------

    pub(super) fn next_op(&mut self) -> u64 {
        let id = self.next_op_id;
        self.next_op_id += 1;
        id
    }

    // ---------- 设置与快捷键的公共状态更新 ----------
}

impl FinderApp {
    /// 文件操作完成后刷新每个打开窗口的所有窗格，避免非活动窗口显示过期内容。
    pub(super) fn reload_all_panes(&mut self) {
        self.for_each_window_context(|app| {
            for pool in app.window.order.clone() {
                app.reload_pane(pool);
            }
        });
    }

    pub(super) fn settle_pending_select(&mut self) {
        let Some(target) = self.pending_select.clone() else {
            return;
        };
        for pool in 0..self.window.panes.len() {
            let pane = &mut self.window.panes[pool];
            let found = (0..pane.flat_indices.len())
                .find(|&flat| pane.flat_path(flat) == Some(target.as_str()));
            if let Some(flat) = found {
                pane.apply_select(&target, Some(flat), SelectMode::Replace);
                self.pending_select = None;
                return;
            }
        }
    }
}

pub(super) fn process_entries(
    entries: Vec<FileEntry>,
    hide: crate::logic::sort::HideSettings,
    sort: crate::logic::sort::SortSettings,
) -> Vec<ViewEntry> {
    let mut by_path: std::collections::HashMap<String, ViewEntry> = entries
        .into_iter()
        .map(|entry| {
            let view = ViewEntry::from_contract(entry);
            (view.logic.path.clone(), view)
        })
        .collect();
    let logic: Vec<crate::logic::sort::FileEntry> =
        by_path.values().map(|view| view.logic.clone()).collect();
    let filtered = filter_entries(&logic, hide);
    let sorted = sort_entries(&filtered, sort);
    sorted
        .into_iter()
        .filter_map(|entry| by_path.remove(&entry.path))
        .collect()
}
