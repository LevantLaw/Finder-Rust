//! 批量重命名：规则引擎、预览与冲突检测、预设、整批撤销。

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Local};
use contracts::{
    AppError, BatchRenamePlan, BatchRenamePreset, BatchRenamePreviewItem, BatchRenameRequest,
    BatchRenameRule, BatchRenameRuleType, BatchRenameService, CaseConversionMode, ErrorCode,
    FileEntry, OpFailure, OpPair, OpReport, RenameAppliesTo, RenameDateSource, RenamePosition,
    RenameSort, RenameTarget, SettingsStore,
};
use regex::{Captures, Regex};

const PRESETS_KEY: &str = "batch_rename_presets_v1";

pub struct RenameManager {
    settings: Arc<dyn SettingsStore>,
    last_undo: Mutex<Vec<OpPair>>,
    last_undo_at: Mutex<Option<i64>>,
    /// 上一次撤销的配对，供重做时按原方向重新应用。
    last_redo: Mutex<Vec<OpPair>>,
}

impl RenameManager {
    pub fn new(settings: Arc<dyn SettingsStore>) -> Self {
        Self {
            settings,
            last_undo: Mutex::new(Vec::new()),
            last_undo_at: Mutex::new(None),
            last_redo: Mutex::new(Vec::new()),
        }
    }
}

impl BatchRenameService for RenameManager {
    fn preview(&self, request: &BatchRenameRequest) -> Result<BatchRenamePlan, AppError> {
        Ok(generate_preview(request))
    }

    fn execute(&self, request: &BatchRenameRequest) -> Result<OpReport, AppError> {
        let plan = generate_preview(request);
        if !plan.can_execute {
            return Err(AppError::new(
                ErrorCode::InvalidPath,
                "预览有错误、冲突或没有变化，请调整规则",
            ));
        }
        let items: Vec<_> = plan
            .items
            .into_iter()
            .filter(|i| i.is_included && i.is_changed && !i.has_error && !i.has_conflict)
            .collect();
        let mut report = OpReport::default();
        // 两阶段：先全部改成临时名，再改成目标名，支持 A↔B 互换。
        let mut staged: Vec<(usize, PathBuf, PathBuf, &BatchRenamePreviewItem)> = Vec::new();
        for (index, item) in items.iter().enumerate() {
            let source = PathBuf::from(&item.original_path);
            let parent = source.parent().unwrap_or_else(|| Path::new("."));
            let temp = parent.join(format!(
                ".finder-rust-rename-{}-{index}.tmp",
                std::process::id()
            ));
            match fs::rename(&source, &temp) {
                Ok(()) => staged.push((index, temp, PathBuf::from(&item.new_path), item)),
                Err(err) => report.failures.push(OpFailure {
                    path: item.original_path.clone(),
                    message: err.to_string(),
                }),
            }
        }
        for (_index, temp, target, item) in staged {
            if target.symlink_metadata().is_ok() {
                let _ = fs::rename(&temp, &item.original_path);
                report.failures.push(OpFailure {
                    path: item.original_path.clone(),
                    message: format!("目标已存在: {}", item.new_path),
                });
                continue;
            }
            match fs::rename(&temp, &target) {
                Ok(()) => {
                    report.completed.push(item.original_path.clone());
                    report.pairs.push(OpPair {
                        source: item.original_path.clone(),
                        target: item.new_path.clone(),
                    });
                }
                Err(err) => {
                    let _ = fs::rename(&temp, &item.original_path);
                    report.failures.push(OpFailure {
                        path: item.original_path.clone(),
                        message: err.to_string(),
                    });
                }
            }
        }
        if let Ok(mut guard) = self.last_undo.lock() {
            *guard = report.pairs.clone();
        }
        // 新的重命名会让之前撤销留下的重做记录失效。
        if let Ok(mut guard) = self.last_redo.lock() {
            guard.clear();
        }
        if !report.pairs.is_empty() {
            if let Ok(mut at) = self.last_undo_at.lock() {
                *at = Some(chrono::Utc::now().timestamp_millis());
            }
        }
        Ok(report)
    }

    fn undo(&self) -> Result<OpReport, AppError> {
        let pairs = self
            .last_undo
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        if pairs.is_empty() {
            return Err(AppError::new(ErrorCode::NotFound, "没有可撤销的批量重命名"));
        }
        if let Ok(mut at) = self.last_undo_at.lock() {
            *at = None;
        }
        let mut report = OpReport::default();
        // 两阶段撤销：先全部移到临时名，再还原到原路径，避免 A↔B 互换撤销时互相覆盖。
        let mut staged: Vec<(PathBuf, OpPair)> = Vec::new();
        for (index, pair) in pairs.into_iter().rev().enumerate() {
            let current = PathBuf::from(&pair.target);
            let parent = current.parent().unwrap_or_else(|| Path::new("."));
            let temp = parent.join(format!(
                ".finder-rust-undo-{}-{index}.tmp",
                std::process::id()
            ));
            match fs::rename(&current, &temp) {
                Ok(()) => staged.push((temp, pair)),
                Err(err) => report.failures.push(OpFailure {
                    path: pair.target.clone(),
                    message: err.to_string(),
                }),
            }
        }
        for (temp, pair) in staged {
            let original = PathBuf::from(&pair.source);
            if original.symlink_metadata().is_ok() {
                let _ = fs::rename(&temp, &pair.target);
                report.failures.push(OpFailure {
                    path: pair.target.clone(),
                    message: format!("原路径已存在: {}", pair.source),
                });
                continue;
            }
            match fs::rename(&temp, &original) {
                Ok(()) => {
                    report.completed.push(pair.target.clone());
                    report.pairs.push(pair);
                }
                Err(err) => {
                    let _ = fs::rename(&temp, &pair.target);
                    report.failures.push(OpFailure {
                        path: pair.target.clone(),
                        message: err.to_string(),
                    });
                }
            }
        }
        if let Ok(mut guard) = self.last_redo.lock() {
            *guard = report.pairs.clone();
        }
        Ok(report)
    }

    fn redo(&self) -> Result<OpReport, AppError> {
        let pairs = self
            .last_redo
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        if pairs.is_empty() {
            return Err(AppError::new(ErrorCode::NotFound, "没有可重做的批量重命名"));
        }
        let mut report = OpReport::default();
        // 两阶段重做：与 execute 相同，先移到临时名再改回目标名。
        let mut staged: Vec<(PathBuf, OpPair)> = Vec::new();
        for (index, pair) in pairs.into_iter().enumerate() {
            let current = PathBuf::from(&pair.source);
            let parent = current.parent().unwrap_or_else(|| Path::new("."));
            let temp = parent.join(format!(
                ".finder-rust-redo-{}-{index}.tmp",
                std::process::id()
            ));
            match fs::rename(&current, &temp) {
                Ok(()) => staged.push((temp, pair)),
                Err(err) => report.failures.push(OpFailure {
                    path: pair.source.clone(),
                    message: err.to_string(),
                }),
            }
        }
        for (temp, pair) in staged {
            let target = PathBuf::from(&pair.target);
            if target.symlink_metadata().is_ok() {
                let _ = fs::rename(&temp, &pair.source);
                report.failures.push(OpFailure {
                    path: pair.source.clone(),
                    message: format!("目标已存在: {}", pair.target),
                });
                continue;
            }
            match fs::rename(&temp, &target) {
                Ok(()) => {
                    report.completed.push(pair.target.clone());
                    report.pairs.push(pair);
                }
                Err(err) => {
                    let _ = fs::rename(&temp, &pair.source);
                    report.failures.push(OpFailure {
                        path: pair.source.clone(),
                        message: err.to_string(),
                    });
                }
            }
        }
        if let Ok(mut guard) = self.last_undo.lock() {
            *guard = report.pairs.clone();
        }
        if !report.pairs.is_empty() {
            if let Ok(mut at) = self.last_undo_at.lock() {
                *at = Some(chrono::Utc::now().timestamp_millis());
            }
        }
        Ok(report)
    }

    fn last_undo_at(&self) -> Option<i64> {
        self.last_undo_at.lock().ok().and_then(|at| *at)
    }

    fn list_presets(&self) -> Result<Vec<BatchRenamePreset>, AppError> {
        let raw = self.settings.get_setting(PRESETS_KEY)?;
        Ok(raw
            .and_then(|json| serde_json::from_str::<Vec<BatchRenamePreset>>(&json).ok())
            .unwrap_or_default())
    }

    fn save_preset(&self, preset: BatchRenamePreset) -> Result<Vec<BatchRenamePreset>, AppError> {
        if preset.name.trim().is_empty() {
            return Err(AppError::new(ErrorCode::InvalidPath, "预设名称不能为空"));
        }
        let mut presets = self.list_presets()?;
        presets.retain(|p| p.name != preset.name);
        presets.push(preset);
        self.write_presets(&presets)?;
        Ok(presets)
    }

    fn delete_preset(&self, name: &str) -> Result<Vec<BatchRenamePreset>, AppError> {
        let mut presets = self.list_presets()?;
        presets.retain(|p| p.name != name);
        self.write_presets(&presets)?;
        Ok(presets)
    }
}

impl RenameManager {
    fn write_presets(&self, presets: &[BatchRenamePreset]) -> Result<(), AppError> {
        let json = serde_json::to_string(presets)
            .map_err(|err| AppError::new(ErrorCode::Internal, err.to_string()))?;
        self.settings.set_setting(PRESETS_KEY, &json)
    }
}

fn generate_preview(request: &BatchRenameRequest) -> BatchRenamePlan {
    let excluded: HashSet<&str> = request.excluded_paths.iter().map(String::as_str).collect();
    let dir_paths: HashSet<String> = request
        .entries
        .iter()
        .filter(|e| e.kind == contracts::EntryKind::Directory)
        .map(|e| e.path.clone())
        .collect();
    let mut entries: Vec<&FileEntry> = request.entries.iter().collect();
    match request.options.sort {
        RenameSort::Input | RenameSort::Manual => {}
        sort => {
            entries.sort_by(|a, b| match sort {
                RenameSort::Name => natural_cmp(&a.name, &b.name),
                RenameSort::Created => a
                    .created_ms
                    .unwrap_or(i64::MIN)
                    .cmp(&b.created_ms.unwrap_or(i64::MIN)),
                RenameSort::Modified => a
                    .modified_ms
                    .unwrap_or(i64::MIN)
                    .cmp(&b.modified_ms.unwrap_or(i64::MIN)),
                _ => {
                    let key = |e: &FileEntry| {
                        request
                            .photo_dates
                            .get(&e.path)
                            .copied()
                            .unwrap_or_else(|| {
                                if request.options.photo_sort_fallback_to_modified {
                                    e.modified_ms.unwrap_or(i64::MAX)
                                } else {
                                    i64::MAX
                                }
                            })
                    };
                    key(a).cmp(&key(b))
                }
            });
            if request.options.descending {
                entries.reverse();
            }
        }
    }

    let mut rule_errors: HashMap<usize, String> = HashMap::new();
    let mut regexes: HashMap<usize, Regex> = HashMap::new();
    for (index, rule) in request.rules.iter().enumerate() {
        match validate_rule(rule) {
            Ok(()) => {
                if rule.kind == BatchRenameRuleType::FindReplace && !rule.find_text.is_empty() {
                    let pattern = if rule.use_regex {
                        rule.find_text.clone()
                    } else {
                        regex::escape(&rule.find_text)
                    };
                    match Regex::new(&pattern).map(|_| {
                        regex::RegexBuilder::new(&pattern)
                            .case_insensitive(!rule.case_sensitive)
                            .build()
                    }) {
                        Ok(Ok(re)) => {
                            regexes.insert(index, re);
                        }
                        _ => {
                            rule_errors.insert(index, "正则表达式无效".into());
                        }
                    }
                }
            }
            Err(message) => {
                rule_errors.insert(index, message.into());
            }
        }
    }

    let captured_at = if request.captured_at > 0 {
        request.captured_at
    } else {
        chrono::Utc::now().timestamp_millis()
    };
    let mut counters: HashMap<(usize, String), i64> = HashMap::new();
    let mut items = Vec::with_capacity(entries.len());
    for entry in &entries {
        let is_dir = entry.kind == contracts::EntryKind::Directory;
        let is_included = !excluded.contains(entry.path.as_str());
        let mut current = entry.name.clone();
        let mut steps = Vec::with_capacity(request.rules.len());
        let mut has_error = false;
        let mut error_reason = String::new();
        for (index, rule) in request.rules.iter().enumerate() {
            if is_included && rule.is_enabled && applies(rule, entry) {
                let dir_key = if request.options.restart_per_directory {
                    parent_of(&entry.path)
                } else {
                    String::new()
                };
                let rank = *counters.get(&(index, dir_key.clone())).unwrap_or(&0);
                counters.insert((index, dir_key), rank + 1);
                if let Some(message) = rule_errors.get(&index) {
                    has_error = true;
                    error_reason = format!("第 {} 步：{message}", index + 1);
                } else {
                    match apply(
                        rule,
                        &current,
                        entry,
                        is_dir,
                        rank,
                        captured_at,
                        request.photo_dates.get(&entry.path).copied(),
                        regexes.get(&index),
                    ) {
                        Ok(next) => current = next,
                        Err(message) => {
                            has_error = true;
                            error_reason = format!("第 {} 步：{message}", index + 1);
                        }
                    }
                }
            }
            steps.push(current.clone());
        }
        let mut is_manual = false;
        if is_included {
            if let Some(manual) = request.manual_names.get(&entry.path) {
                current = manual.clone();
                is_manual = true;
                has_error = false;
                error_reason.clear();
            }
        }
        let mut invalid_name = false;
        if is_included {
            if let Some(invalid) = validate_name(&current) {
                has_error = true;
                error_reason = invalid.to_string();
                invalid_name = true;
            }
        }
        let new_name = if invalid_name {
            entry.name.clone()
        } else {
            current.clone()
        };
        let new_path = join_parent(&entry.path, &new_name);
        items.push(BatchRenamePreviewItem {
            original_path: entry.path.clone(),
            original_name: entry.name.clone(),
            new_name,
            new_path,
            is_included,
            is_manual,
            is_changed: entry.name != current,
            has_error,
            has_conflict: false,
            error_reason,
            steps,
        });
    }

    // 父文件夹也参与重命名时，父子都标错。
    let changed_dirs: HashSet<String> = items
        .iter()
        .filter(|i| {
            i.is_included && i.is_changed && !i.has_error && dir_paths.contains(&i.original_path)
        })
        .map(|i| i.original_path.clone())
        .collect();
    let mut offending_parents: HashSet<String> = HashSet::new();
    for item in items.iter_mut().filter(|i| i.is_included) {
        let mut parent = parent_of(&item.original_path);
        while !parent.is_empty() {
            if changed_dirs.contains(&parent) {
                item.has_error = true;
                item.error_reason = "父文件夹也参与重命名，请排除其中一方".into();
                offending_parents.insert(parent.clone());
                break;
            }
            let next = parent_of(&parent);
            if next == parent {
                break;
            }
            parent = next;
        }
    }
    for item in items.iter_mut().filter(|i| i.is_included) {
        if offending_parents.contains(&item.original_path) {
            item.has_error = true;
            item.error_reason = "父文件夹也参与重命名，请排除其中一方".into();
        }
    }

    // 按目录检查冲突与批次内重名。
    let mut by_dir: HashMap<String, Vec<usize>> = HashMap::new();
    for (index, item) in items.iter().enumerate() {
        by_dir
            .entry(parent_of(&item.original_path))
            .or_default()
            .push(index);
    }
    for (dir, indices) in by_dir {
        let existing: Vec<String> = fs::read_dir(&dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        let mut occupied: HashSet<String> = existing.iter().map(|n| n.to_lowercase()).collect();
        for &index in &indices {
            let item = &items[index];
            if item.is_included && item.is_changed && !item.has_error {
                occupied.remove(&item.original_name.to_lowercase());
            } else {
                occupied.insert(item.original_name.to_lowercase());
            }
        }
        let mut targets: HashMap<String, Vec<usize>> = HashMap::new();
        for &index in &indices {
            if !(items[index].is_included && items[index].is_changed && !items[index].has_error) {
                continue;
            }
            if request.options.resolve_conflicts {
                let (stem, ext) = split_name(
                    &items[index].new_name,
                    dir_paths.contains(&items[index].original_path),
                );
                let mut suffix = 2;
                let mut name = items[index].new_name.clone();
                while occupied.contains(&name.to_lowercase())
                    || targets.contains_key(&name.to_lowercase())
                {
                    name = format!("{stem} ({suffix}){ext}");
                    suffix += 1;
                }
                if let Some(invalid) = validate_name(&name) {
                    items[index].has_error = true;
                    items[index].error_reason = invalid.to_string();
                    continue;
                }
                items[index].new_name = name;
                items[index].new_path =
                    join_parent(&items[index].original_path, &items[index].new_name);
            }
            let key = items[index].new_name.to_lowercase();
            targets.entry(key.clone()).or_default().push(index);
            if occupied.contains(&key) {
                items[index].has_conflict = true;
                items[index].error_reason = "目标名称已存在".into();
            }
        }
        for sharing in targets.values().filter(|list| list.len() > 1) {
            for &index in sharing {
                items[index].has_conflict = true;
                items[index].error_reason = "批次内目标名称重复".into();
            }
        }
        let mut seen: HashMap<String, Vec<usize>> = HashMap::new();
        for &index in &indices {
            if items[index].is_included {
                seen.entry(items[index].original_name.to_lowercase())
                    .or_default()
                    .push(index);
            }
        }
        for repeated in seen.values().filter(|list| list.len() > 1) {
            for &index in repeated {
                items[index].has_error = true;
                items[index].error_reason = "源项目重复或名称等价".into();
            }
        }
    }

    let can_execute = items.iter().any(|i| i.is_included && i.is_changed)
        && items
            .iter()
            .all(|i| !i.is_included || (!i.has_error && !i.has_conflict));
    BatchRenamePlan { items, can_execute }
}

fn parent_of(path: &str) -> String {
    Path::new(path)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn join_parent(path: &str, name: &str) -> String {
    Path::new(path)
        .parent()
        .map(|p| p.join(name).to_string_lossy().into_owned())
        .unwrap_or_else(|| name.to_string())
}

fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (mut i, mut j) = (0usize, 0usize);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let si = i;
            let sj = j;
            while i < a.len() && a[i].is_ascii_digit() {
                i += 1;
            }
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let left: String = a[si..i].iter().collect();
            let right: String = b[sj..j].iter().collect();
            let left = left.trim_start_matches('0');
            let right = right.trim_start_matches('0');
            let ord = left.len().cmp(&right.len()).then_with(|| left.cmp(right));
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
        } else {
            let ord = a[i].to_uppercase().next().cmp(&b[j].to_uppercase().next());
            i += 1;
            j += 1;
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
        }
    }
    (a.len() - i).cmp(&(b.len() - j))
}

fn validate_rule(rule: &BatchRenameRule) -> Result<(), &'static str> {
    if rule.sequence_start < 0
        || !(1..=10000).contains(&rule.sequence_step)
        || rule.sequence_padding > 12
    {
        return Err("编号范围无效（步长 1–10000，位数 0–12）");
    }
    if rule.position < 0 || rule.remove_length < 0 || rule.match_occurrence < -1 {
        return Err("字符位置或匹配序号无效");
    }
    if rule.use_regex && rule.find_text.is_empty() {
        return Err("正则表达式不能为空");
    }
    Ok(())
}

fn validate_name(name: &str) -> Option<&'static str> {
    if name.trim().is_empty() || name == "." || name == ".." {
        return Some("文件名不能为空或为 . / ..");
    }
    if name.contains(['/', '\\', '\0', ':']) {
        return Some("包含非法文件名字符");
    }
    if name.len() > 255 {
        return Some("文件名过长");
    }
    None
}

fn split_name(name: &str, is_dir: bool) -> (String, String) {
    if is_dir {
        return (name.to_string(), String::new());
    }
    match name.rfind('.') {
        Some(dot) if dot > 0 => (name[..dot].to_string(), name[dot..].to_string()),
        _ => (name.to_string(), String::new()),
    }
}

fn applies(rule: &BatchRenameRule, entry: &FileEntry) -> bool {
    let is_dir = entry.kind == contracts::EntryKind::Directory;
    if (rule.applies_to == RenameAppliesTo::Files && is_dir)
        || (rule.applies_to == RenameAppliesTo::Folders && !is_dir)
    {
        return false;
    }
    if rule.file_extensions.trim().is_empty() || is_dir {
        return true;
    }
    let ext = split_name(&entry.name, false).1;
    let ext = ext.trim_start_matches('.');
    rule.file_extensions
        .split([',', '，', ';'])
        .map(|part| part.trim().trim_start_matches(['*', '.']))
        .filter(|part| !part.is_empty())
        .any(|part| part.eq_ignore_ascii_case(ext))
}

#[allow(clippy::too_many_arguments)]
fn apply(
    rule: &BatchRenameRule,
    current: &str,
    entry: &FileEntry,
    is_dir: bool,
    rank: i64,
    captured_at: i64,
    photo_date: Option<i64>,
    regex: Option<&Regex>,
) -> Result<String, String> {
    let (stem, extension) = split_name(current, is_dir);
    let target = if rule.apply_to_extension
        && matches!(
            rule.kind,
            BatchRenameRuleType::FindReplace | BatchRenameRuleType::CaseConversion
        ) {
        RenameTarget::FullName
    } else {
        rule.target
    };
    if rule.kind == BatchRenameRuleType::Extension {
        if is_dir {
            return Ok(current.to_string());
        }
        let ext = rule.extension_text.trim_start_matches('.');
        return Ok(if ext.is_empty() {
            stem
        } else {
            format!("{stem}.{ext}")
        });
    }
    if is_dir && target == RenameTarget::Extension {
        return Ok(current.to_string());
    }
    let input = if is_dir || target == RenameTarget::FullName {
        current.to_string()
    } else if target == RenameTarget::Extension {
        extension.trim_start_matches('.').to_string()
    } else {
        stem.clone()
    };
    let number = rule
        .sequence_start
        .checked_add(rank.checked_mul(rule.sequence_step).ok_or("编号溢出")?)
        .ok_or("编号溢出")?;
    let output = match rule.kind {
        BatchRenameRuleType::FindReplace => replace(&input, rule, regex),
        BatchRenameRuleType::AddPrefix => format!("{}{input}", rule.prefix_text),
        BatchRenameRuleType::AddSuffix => format!("{input}{}", rule.suffix_text),
        BatchRenameRuleType::InsertText => insert(&input, &rule.text, rule, false),
        BatchRenameRuleType::RemoveText => remove(&input, rule.position, rule.remove_length),
        BatchRenameRuleType::Sequence => {
            let value = format!("{number}");
            let pad = rule.sequence_padding as usize;
            let padded = if value.len() < pad {
                format!("{}{value}", "0".repeat(pad - value.len()))
            } else {
                value
            };
            insert(&input, &padded, rule, true)
        }
        BatchRenameRuleType::Date => {
            let date = resolve_date(rule, entry, captured_at, photo_date)?;
            let formatted = format_date(date, &rule.date_format);
            insert(&input, &formatted, rule, true)
        }
        BatchRenameRuleType::CaseConversion => match rule.case_mode {
            CaseConversionMode::Uppercase => input.to_uppercase(),
            CaseConversionMode::Lowercase => input.to_lowercase(),
            CaseConversionMode::TitleCase => title_case(&input),
        },
        BatchRenameRuleType::Template => {
            template(rule, &input, entry, number, captured_at, photo_date)?
        }
        BatchRenameRuleType::Cleanup => cleanup(&input, rule),
        BatchRenameRuleType::Extension => unreachable!(),
    };
    Ok(if is_dir || target == RenameTarget::FullName {
        output
    } else if target == RenameTarget::Extension {
        let trimmed = output.trim_start_matches('.');
        if trimmed.is_empty() {
            stem
        } else {
            format!("{stem}.{trimmed}")
        }
    } else {
        format!("{output}{extension}")
    })
}

fn replace(input: &str, rule: &BatchRenameRule, regex: Option<&Regex>) -> String {
    let Some(re) = regex else {
        return input.to_string();
    };
    let matches: Vec<_> = re.find_iter(input).collect();
    if matches.is_empty() {
        return input.to_string();
    }
    let chosen: Option<usize> = match rule.match_occurrence {
        0 => None,
        -1 => Some(matches.len() - 1),
        n if n > 0 => Some(n as usize - 1),
        _ => None,
    };
    let mut out = String::new();
    let mut last = 0usize;
    for (index, m) in matches.iter().enumerate() {
        if let Some(pick) = chosen {
            if pick != index {
                continue;
            }
        }
        out.push_str(&input[last..m.start()]);
        if rule.use_regex {
            if let Some(caps) = re.captures(&input[m.start()..m.end()]) {
                let mut expanded = String::new();
                // 在子串上取捕获组，$n 展开只引用相对位置。
                caps.expand(&rule.replace_text, &mut expanded);
                out.push_str(&expanded);
            } else {
                out.push_str(&rule.replace_text);
            }
        } else {
            out.push_str(&rule.replace_text);
        }
        last = m.end();
    }
    out.push_str(&input[last..]);
    out
}

fn char_offset(input: &str, position: i32) -> usize {
    input
        .char_indices()
        .nth(position as usize)
        .map(|(byte, _)| byte)
        .unwrap_or(input.len())
}

fn insert(input: &str, value: &str, rule: &BatchRenameRule, separated: bool) -> String {
    let sep = if separated && !input.is_empty() {
        rule.separator.as_str()
    } else {
        ""
    };
    match rule.placement {
        RenamePosition::Before => format!("{value}{sep}{input}"),
        RenamePosition::After => format!("{input}{sep}{value}"),
        RenamePosition::AtPosition => {
            let at = char_offset(input, rule.position);
            format!("{}{value}{}", &input[..at], &input[at..])
        }
    }
}

fn remove(input: &str, position: i32, length: i32) -> String {
    let start = char_offset(input, position);
    let end = char_offset(input, position.saturating_add(length));
    format!("{}{}", &input[..start], &input[end..])
}

fn cleanup(input: &str, rule: &BatchRenameRule) -> String {
    let mut out = input.to_string();
    if rule.trim_whitespace {
        out = out.trim().to_string();
    }
    if rule.collapse_whitespace {
        out = Regex::new(r"\s+")
            .unwrap()
            .replace_all(&out, " ")
            .into_owned();
    }
    if rule.normalize_separators {
        out = Regex::new(r"[\s_-]+")
            .unwrap()
            .replace_all(&out, rule.separator.as_str())
            .into_owned();
    }
    out
}

fn title_case(input: &str) -> String {
    Regex::new(r"(^|[\s_-])(\p{L})")
        .unwrap()
        .replace_all(&input.to_lowercase(), |caps: &Captures| {
            format!("{}{}", &caps[1], caps[2].to_uppercase())
        })
        .into_owned()
}

fn local_time(ms: i64) -> Option<DateTime<Local>> {
    DateTime::from_timestamp_millis(ms).map(|d| d.with_timezone(&Local))
}

fn resolve_date(
    rule: &BatchRenameRule,
    entry: &FileEntry,
    captured_at: i64,
    photo_date: Option<i64>,
) -> Result<DateTime<Local>, String> {
    let ms = match rule.date_source {
        RenameDateSource::Current => Some(captured_at),
        RenameDateSource::Created => entry.created_ms,
        RenameDateSource::Modified => entry.modified_ms,
        RenameDateSource::PhotoTaken => photo_date.or(if rule.fallback_to_modified {
            entry.modified_ms
        } else {
            None
        }),
    };
    ms.and_then(local_time).ok_or_else(|| {
        if rule.date_source == RenameDateSource::PhotoTaken {
            "缺少拍摄时间".into()
        } else {
            "缺少文件日期".into()
        }
    })
}

/// 把日期格式（yyyy-MM-dd 等）转成 chrono 的格式串。
fn chrono_format(format: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = format.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let rest: String = chars[i..].iter().collect();
        for (from, to) in [
            ("yyyy", "%Y"),
            ("yy", "%y"),
            ("MM", "%m"),
            ("dd", "%d"),
            ("HH", "%H"),
            ("mm", "%M"),
            ("ss", "%S"),
        ] {
            if rest.starts_with(from) {
                out.push_str(to);
                i += from.len();
                break;
            }
        }
        if i < chars.len()
            && !["yyyy", "yy", "MM", "dd", "HH", "mm", "ss"]
                .iter()
                .any(|f| {
                    let r: String = chars[i..].iter().take(f.len()).collect();
                    r == *f
                })
        {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn format_date(date: DateTime<Local>, format: &str) -> String {
    date.format(&chrono_format(format)).to_string()
}

fn template(
    rule: &BatchRenameRule,
    name: &str,
    entry: &FileEntry,
    number: i64,
    captured_at: i64,
    photo_date: Option<i64>,
) -> Result<String, String> {
    let token_re = Regex::new(r"\{([^{}]+)\}").unwrap();
    let literal = token_re.replace_all(&rule.template_text, "");
    if literal.contains('{') || literal.contains('}') {
        return Err("字段括号不完整".into());
    }
    let mut error: Option<String> = None;
    let output = token_re
        .replace_all(&rule.template_text, |caps: &Captures| {
            if error.is_some() {
                return String::new();
            }
            let inner = &caps[1];
            let (key, format) = match inner.split_once(':') {
                Some((k, f)) => (k, f),
                None => (inner, ""),
            };
            let date_with =
                |source: RenameDateSource, rule: &BatchRenameRule| -> Result<String, String> {
                    let mut copy = rule.clone();
                    copy.date_source = source;
                    let date = resolve_date(&copy, entry, captured_at, photo_date)?;
                    let fmt = if format.is_empty() {
                        rule.date_format.as_str()
                    } else {
                        format
                    };
                    Ok(format_date(date, fmt))
                };
            let result = match key {
                "name" | "名称" => Ok(name.to_string()),
                "parent" | "目录" => Ok(Path::new(&entry.path)
                    .parent()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()),
                "n" | "编号" => {
                    let fmt = if format.is_empty() {
                        "0".repeat(rule.sequence_padding as usize)
                    } else {
                        format.to_string()
                    };
                    let width = fmt.chars().filter(|c| *c == '0').count();
                    let value = format!("{number}");
                    Ok(if value.len() < width {
                        format!("{}{value}", "0".repeat(width - value.len()))
                    } else {
                        value
                    })
                }
                "date" | "日期" => date_with(rule.date_source, rule),
                "created" | "创建日期" => date_with(RenameDateSource::Created, rule),
                "modified" | "修改日期" => date_with(RenameDateSource::Modified, rule),
                "taken" | "拍摄日期" => date_with(RenameDateSource::PhotoTaken, rule),
                other => Err(format!("未知字段：{other}")),
            };
            match result {
                Ok(value) => value,
                Err(message) => {
                    error = Some(message);
                    String::new()
                }
            }
        })
        .into_owned();
    match error {
        Some(message) => Err(message),
        None => Ok(output),
    }
}
