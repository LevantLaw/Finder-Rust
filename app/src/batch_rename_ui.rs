//! 批量重命名对话框：左侧规则编辑，右侧实时预览，底部预设与执行按钮。

use std::collections::HashMap;

use contracts::{BatchRenamePlan, BatchRenamePreset, FileEntry};
use cpui::Ui;

use crate::i18n::tr0;
use crate::logic::batch_rename::{
    change_rule_type, create_rule, rule_type_label_key, BatchRenameOptions, BatchRenameRule,
    CaseConversionMode, RenameAppliesTo, RenameDateSource, RenamePosition, RenameTarget, RuleType,
    RULE_TYPES,
};
use crate::state::ActiveDialog;

#[derive(Debug, Default)]
pub struct BatchOutcome {
    /// 规则或选项有改动，需要重新防抖预览。
    pub changed: bool,
    pub execute: bool,
    pub cancel: bool,
    pub save_preset: bool,
    pub load_preset: Option<String>,
    pub delete_preset: Option<String>,
}

/// 数字输入框：非法输入不静默丢弃，而是把原文留在框里并在下方提示需要整数。
///
/// 每帧从本地状态取回上一次的原文：一旦原文是整数就同步成模型里的值（预设加载等外部
/// 改动也能刷新显示），不是整数就保留原文并报错，直到改成合法整数为止。
fn number_input(ui: &mut Ui<'_>, label: &str, value: &mut i64, rule: usize) -> bool {
    let mut changed = false;
    let key = ("batchRename.number", rule, label);
    ui.row().gap(6).items_center().children(|ui| {
        ui.text(label).text_sm().muted();
        let mut text = ui.local(key, || value.to_string());
        if text.trim().parse::<i64>().is_ok() {
            text = value.to_string();
        }
        let resp = ui.text_input(&mut text).aria_label(label).w(80).response();
        if resp.changed() {
            if let Ok(parsed) = text.trim().parse::<i64>() {
                *value = parsed;
                changed = true;
            }
        }
        let invalid = text.trim().parse::<i64>().is_err();
        ui.local_mut(key, String::new, |saved| *saved = text.clone());
        if invalid {
            let danger = ui.theme().danger;
            ui.text(tr0("batchRename.invalidNumber"))
                .text_sm()
                .text_color(danger);
        }
    });
    changed
}

fn rule_type_picker(
    ui: &mut Ui<'_>,
    rule: &mut BatchRenameRule,
    index: usize,
    focus_rule: &mut Option<usize>,
) -> bool {
    let mut changed = false;
    let label = tr0(&rule_type_label_key(rule.rule_type));
    let trigger = ui.button(label).small().ghost().response();
    ui.dropdown_menu(&trigger).children(|ui| {
        for rule_type in RULE_TYPES {
            if ui
                .menu_item(tr0(&rule_type_label_key(rule_type)))
                .checked(rule_type == rule.rule_type)
                .clicked()
            {
                *rule = change_rule_type(rule, rule_type);
                *focus_rule = Some(index);
                changed = true;
            }
        }
    });
    changed
}

fn rule_fields(
    ui: &mut Ui<'_>,
    rule: &mut BatchRenameRule,
    index: usize,
    focus_rule: &mut Option<usize>,
) -> bool {
    let mut changed = false;
    match rule.rule_type {
        RuleType::FindReplace => {
            let find = ui
                .text_input(&mut rule.find_text)
                .aria_label(tr0("batchRename.field.find"))
                .placeholder(tr0("batchRename.field.find"))
                .response();
            if *focus_rule == Some(index) {
                ui.focus(&find);
                if find.focused() {
                    *focus_rule = None;
                }
            }
            if find.changed() {
                changed = true;
            }
            if ui
                .text_input(&mut rule.replace_text)
                .aria_label(tr0("batchRename.field.replace"))
                .placeholder(tr0("batchRename.field.replace"))
                .changed()
            {
                changed = true;
            }
            if ui
                .checkbox(&mut rule.use_regex, tr0("batchRename.field.useRegex"))
                .changed()
            {
                changed = true;
            }
            if ui
                .checkbox(
                    &mut rule.case_sensitive,
                    tr0("batchRename.field.caseSensitive"),
                )
                .changed()
            {
                changed = true;
            }
            if number_input(
                ui,
                &tr0("batchRename.field.matchOccurrence"),
                &mut rule.match_occurrence,
                index,
            ) {
                changed = true;
            }
            let targets = [
                (RenameTarget::Name, tr0("batchRename.target.name")),
                (RenameTarget::Extension, tr0("batchRename.target.extension")),
                (RenameTarget::FullName, tr0("batchRename.target.fullName")),
            ];
            if ui
                .select(&mut rule.target, &targets)
                .aria_label(tr0("batchRename.field.target"))
                .changed()
            {
                changed = true;
            }
        }
        RuleType::AddPrefix => {
            let resp = ui
                .text_input(&mut rule.prefix_text)
                .aria_label(tr0("batchRename.field.prefix"))
                .placeholder(tr0("batchRename.field.prefix"))
                .response();
            if *focus_rule == Some(index) {
                ui.focus(&resp);
                if resp.focused() {
                    *focus_rule = None;
                }
            }
            if resp.changed() {
                changed = true;
            }
        }
        RuleType::AddSuffix => {
            let resp = ui
                .text_input(&mut rule.suffix_text)
                .aria_label(tr0("batchRename.field.suffix"))
                .placeholder(tr0("batchRename.field.suffix"))
                .response();
            if *focus_rule == Some(index) {
                ui.focus(&resp);
                if resp.focused() {
                    *focus_rule = None;
                }
            }
            if resp.changed() {
                changed = true;
            }
        }
        RuleType::Sequence => {
            if number_input(
                ui,
                &tr0("batchRename.field.sequenceStart"),
                &mut rule.sequence_start,
                index,
            ) {
                changed = true;
            }
            if number_input(
                ui,
                &tr0("batchRename.field.sequenceStep"),
                &mut rule.sequence_step,
                index,
            ) {
                changed = true;
            }
            if number_input(
                ui,
                &tr0("batchRename.field.sequencePadding"),
                &mut rule.sequence_padding,
                index,
            ) {
                changed = true;
            }
            if ui
                .text_input(&mut rule.separator)
                .aria_label(tr0("batchRename.field.separator"))
                .placeholder(tr0("batchRename.field.separator"))
                .changed()
            {
                changed = true;
            }
        }
        RuleType::Date => {
            if ui
                .text_input(&mut rule.date_format)
                .aria_label(tr0("batchRename.field.dateFormat"))
                .placeholder(tr0("batchRename.field.dateFormat"))
                .changed()
            {
                changed = true;
            }
            let options = [
                (RenameDateSource::Current, tr0("batchRename.date.current")),
                (RenameDateSource::Created, tr0("batchRename.date.created")),
                (RenameDateSource::Modified, tr0("batchRename.date.modified")),
                (
                    RenameDateSource::PhotoTaken,
                    tr0("batchRename.date.photoTaken"),
                ),
            ];
            if ui
                .select(&mut rule.date_source, &options)
                .aria_label(tr0("batchRename.field.dateSource"))
                .changed()
            {
                changed = true;
            }
            if ui
                .checkbox(
                    &mut rule.fallback_to_modified,
                    tr0("batchRename.field.fallbackToModified"),
                )
                .changed()
            {
                changed = true;
            }
        }
        RuleType::CaseConversion => {
            let options = [
                (
                    CaseConversionMode::Uppercase,
                    tr0("batchRename.case.uppercase"),
                ),
                (
                    CaseConversionMode::Lowercase,
                    tr0("batchRename.case.lowercase"),
                ),
                (
                    CaseConversionMode::TitleCase,
                    tr0("batchRename.case.titleCase"),
                ),
            ];
            if ui
                .select(&mut rule.case_mode, &options)
                .aria_label(tr0("batchRename.field.caseMode"))
                .changed()
            {
                changed = true;
            }
            let targets = [
                (RenameTarget::Name, tr0("batchRename.target.name")),
                (RenameTarget::Extension, tr0("batchRename.target.extension")),
                (RenameTarget::FullName, tr0("batchRename.target.fullName")),
            ];
            if ui
                .select(&mut rule.target, &targets)
                .aria_label(tr0("batchRename.field.target"))
                .changed()
            {
                changed = true;
            }
            if ui
                .checkbox(
                    &mut rule.apply_to_extension,
                    tr0("batchRename.field.extensionText"),
                )
                .changed()
            {
                changed = true;
            }
        }
        RuleType::InsertText => {
            let resp = ui
                .text_input(&mut rule.text)
                .aria_label(tr0("batchRename.field.text"))
                .placeholder(tr0("batchRename.field.text"))
                .response();
            if *focus_rule == Some(index) {
                ui.focus(&resp);
                if resp.focused() {
                    *focus_rule = None;
                }
            }
            if resp.changed() {
                changed = true;
            }
            let options = [
                (RenamePosition::Before, tr0("batchRename.placement.before")),
                (RenamePosition::After, tr0("batchRename.placement.after")),
                (
                    RenamePosition::AtPosition,
                    tr0("batchRename.placement.atPosition"),
                ),
            ];
            if ui.select(&mut rule.placement, &options).changed() {
                changed = true;
            }
            if rule.placement == RenamePosition::AtPosition
                && number_input(
                    ui,
                    &tr0("batchRename.field.position"),
                    &mut rule.position,
                    index,
                )
            {
                changed = true;
            }
        }
        RuleType::RemoveText => {
            if number_input(
                ui,
                &tr0("batchRename.field.position"),
                &mut rule.position,
                index,
            ) {
                changed = true;
            }
            if number_input(
                ui,
                &tr0("batchRename.field.removeLength"),
                &mut rule.remove_length,
                index,
            ) {
                changed = true;
            }
        }
        RuleType::Template => {
            let resp = ui
                .text_input(&mut rule.template_text)
                .aria_label(tr0("batchRename.field.templateText"))
                .placeholder(tr0("batchRename.field.templateText"))
                .response();
            if *focus_rule == Some(index) {
                ui.focus(&resp);
                if resp.focused() {
                    *focus_rule = None;
                }
            }
            if resp.changed() {
                changed = true;
            }
        }
        RuleType::Cleanup => {
            if ui
                .checkbox(
                    &mut rule.trim_whitespace,
                    tr0("batchRename.field.trimWhitespace"),
                )
                .changed()
            {
                changed = true;
            }
            if ui
                .checkbox(
                    &mut rule.collapse_whitespace,
                    tr0("batchRename.field.collapseWhitespace"),
                )
                .changed()
            {
                changed = true;
            }
            if ui
                .checkbox(
                    &mut rule.normalize_separators,
                    tr0("batchRename.field.normalizeSeparators"),
                )
                .changed()
            {
                changed = true;
            }
        }
        RuleType::Extension => {
            let resp = ui
                .text_input(&mut rule.extension_text)
                .aria_label(tr0("batchRename.field.extensionText"))
                .placeholder(tr0("batchRename.field.extensionText"))
                .response();
            if *focus_rule == Some(index) {
                ui.focus(&resp);
                if resp.focused() {
                    *focus_rule = None;
                }
            }
            if resp.changed() {
                changed = true;
            }
        }
    }
    changed
}

/// 绘制批量重命名对话框；只修改 `dialog` 里的字段，服务调用交给调用方。
pub fn render(ui: &mut Ui<'_>, key: &str, dialog: &mut ActiveDialog) -> BatchOutcome {
    let ActiveDialog::BatchRename {
        pool: _,
        entries,
        rules,
        options,
        excluded_paths,
        manual_names,
        preview,
        preview_error,
        presets,
        preview_op: _,
        preview_due: _,
        selected_rule,
        preset_name,
        presets_loaded: _,
        undo_available: _,
        focus_rule,
    } = dialog
    else {
        return BatchOutcome::default();
    };
    let mut outcome = BatchOutcome::default();
    let entries_count = entries.len();
    let theme = ui.theme();
    let mut remove_rule: Option<usize> = None;

    ui.dialog(key)
        .title(format!("{} ({entries_count})", tr0("ui.349")))
        .children(|ui| {
            ui.row().w_fill().gap(16).children(|ui| {
                // 左侧：规则与选项
                ui.column().w(380).gap(8).children(|ui| {
                    ui.text(tr0("batchRename.rules")).text_sm().muted();
                    let add_resp = ui.button(tr0("batchRename.addRule")).small().response();
                    ui.dropdown_menu(&add_resp).children(|ui| {
                        for rule_type in RULE_TYPES {
                            if ui.menu_item(tr0(&rule_type_label_key(rule_type))).clicked() {
                                rules.push(create_rule(rule_type));
                                *selected_rule = rules.len() - 1;
                                *focus_rule = Some(rules.len() - 1);
                                outcome.changed = true;
                            }
                        }
                    });
                    if rules.is_empty() {
                        ui.text(tr0("batchRename.noRules")).text_sm().muted();
                    }
                    for (index, rule) in rules.iter_mut().enumerate() {
                        ui.column().gap(4).p(8).bordered().children(|ui| {
                            ui.row().w_fill().gap(6).items_center().children(|ui| {
                                if ui
                                    .checkbox(&mut rule.is_enabled, tr0("batchRename.enabled"))
                                    .changed()
                                {
                                    outcome.changed = true;
                                }
                                if rule_type_picker(ui, rule, index, focus_rule) {
                                    outcome.changed = true;
                                }
                                ui.spacer();
                                if ui
                                    .button(tr0("batchRename.removeRule"))
                                    .small()
                                    .ghost()
                                    .clicked()
                                {
                                    remove_rule = Some(index);
                                }
                            });
                            ui.row().w_fill().gap(6).items_center().children(|ui| {
                                let apply_options = [
                                    (RenameAppliesTo::All, tr0("batchRename.apply.all")),
                                    (RenameAppliesTo::Files, tr0("batchRename.apply.files")),
                                    (RenameAppliesTo::Folders, tr0("batchRename.apply.folders")),
                                ];
                                if ui
                                    .select(&mut rule.applies_to, &apply_options)
                                    .aria_label(tr0("batchRename.appliesTo"))
                                    .changed()
                                {
                                    outcome.changed = true;
                                }
                                if ui
                                    .text_input(&mut rule.file_extensions)
                                    .aria_label(tr0("batchRename.field.fileExtensions"))
                                    .placeholder(tr0("batchRename.field.fileExtensions"))
                                    .w(140)
                                    .changed()
                                {
                                    outcome.changed = true;
                                }
                            });
                            if rule_fields(ui, rule, index, focus_rule) {
                                outcome.changed = true;
                            }
                        });
                    }
                    if ui
                        .checkbox(
                            &mut options.resolve_conflicts,
                            tr0("batchRename.resolveConflicts"),
                        )
                        .changed()
                    {
                        outcome.changed = true;
                    }
                    // 预设：保存 / 加载 / 删除
                    ui.text(tr0("batchRename.presets")).text_sm().muted();
                    ui.row().gap(6).items_center().children(|ui| {
                        let _ = ui
                            .text_input(preset_name)
                            .aria_label(tr0("batchRename.presetName"))
                            .placeholder(tr0("batchRename.presetName"));
                        if ui
                            .button(tr0("batchRename.savePreset"))
                            .small()
                            .disabled(preset_name.trim().is_empty())
                            .clicked()
                        {
                            outcome.save_preset = true;
                        }
                    });
                    for preset in presets.iter() {
                        ui.row().gap(6).items_center().children(|ui| {
                            ui.text(&preset.name).text_sm();
                            ui.spacer();
                            if ui
                                .button(tr0("batchRename.loadPreset"))
                                .small()
                                .ghost()
                                .clicked()
                            {
                                outcome.load_preset = Some(preset.name.clone());
                            }
                            if ui
                                .button(tr0("batchRename.deletePreset"))
                                .small()
                                .ghost()
                                .clicked()
                            {
                                outcome.delete_preset = Some(preset.name.clone());
                            }
                        });
                    }
                });

                // 右侧：预览表
                ui.column().w_fill().gap(6).children(|ui| {
                    ui.text(tr0("batchRename.preview")).text_sm().muted();
                    if let Some(error) = preview_error.as_ref() {
                        ui.alert(error.clone());
                    }
                    let Some(plan) = preview.as_ref() else {
                        ui.text(tr0("batchRename.noChanges")).text_sm().muted();
                        return;
                    };
                    if plan.items.is_empty() {
                        ui.text(tr0("batchRename.noChanges")).text_sm().muted();
                    }
                    for item in &plan.items {
                        let mut excluded = excluded_paths.contains(&item.original_path);
                        ui.row().w_fill().gap(6).items_center().children(|ui| {
                            if ui.checkbox(&mut excluded, &item.original_name).changed() {
                                if excluded {
                                    if !excluded_paths.contains(&item.original_path) {
                                        excluded_paths.push(item.original_path.clone());
                                    }
                                } else {
                                    excluded_paths.retain(|path| path != &item.original_path);
                                }
                                outcome.changed = true;
                            }
                            ui.text("→").muted();
                            let color = if item.has_error || item.has_conflict {
                                theme.danger
                            } else if !item.is_included {
                                theme.muted_foreground
                            } else {
                                theme.foreground
                            };
                            ui.text(&item.new_name).text_color(color);
                            if !item.error_reason.is_empty() {
                                ui.text(&item.error_reason)
                                    .text_sm()
                                    .text_color(theme.danger);
                            }
                            ui.spacer();
                            let mut manual = manual_names
                                .get(&item.original_path)
                                .cloned()
                                .unwrap_or_default();
                            if ui
                                .text_input(&mut manual)
                                .aria_label(tr0("batchRename.manualHint"))
                                .w(140)
                                .placeholder(tr0("batchRename.manualHint"))
                                .changed()
                            {
                                if manual.is_empty() {
                                    manual_names.remove(&item.original_path);
                                } else {
                                    manual_names.insert(item.original_path.clone(), manual);
                                }
                                outcome.changed = true;
                            }
                        });
                    }
                });
            });

            ui.row().w_fill().gap(8).justify_end().children(|ui| {
                if ui.button(tr0("dialog.cancel")).small().ghost().clicked() {
                    outcome.cancel = true;
                }
                let can_execute = preview.as_ref().is_some_and(|plan| plan.can_execute);
                if ui
                    .button(tr0("batchRename.execute"))
                    .small()
                    .primary()
                    .disabled(!can_execute)
                    .clicked()
                {
                    outcome.execute = true;
                }
            });
        });

    if let Some(index) = remove_rule {
        if index < rules.len() {
            rules.remove(index);
            *focus_rule = None;
            outcome.changed = true;
        }
    }
    if ui.dialog_dismissed(key) {
        outcome.cancel = true;
    }
    outcome
}

/// 把本地规则与选项打包成预设（保存时用）。
pub fn build_preset(
    name: String,
    rules: &[BatchRenameRule],
    options: &BatchRenameOptions,
) -> BatchRenamePreset {
    BatchRenamePreset {
        name,
        rules: rules
            .iter()
            .map(crate::logic::batch_rename::to_contract_rule)
            .collect(),
        options: crate::logic::batch_rename::to_contract_options(options),
    }
}

/// 把对话框里的内容打包成服务层请求。
pub fn build_request(
    entries: &[FileEntry],
    rules: &[BatchRenameRule],
    options: &BatchRenameOptions,
    excluded_paths: &[String],
    manual_names: &HashMap<String, String>,
    captured_at: i64,
) -> contracts::BatchRenameRequest {
    contracts::BatchRenameRequest {
        entries: entries.to_vec(),
        rules: rules
            .iter()
            .map(crate::logic::batch_rename::to_contract_rule)
            .collect(),
        options: crate::logic::batch_rename::to_contract_options(options),
        excluded_paths: excluded_paths.to_vec(),
        manual_names: manual_names.clone(),
        captured_at,
        photo_dates: HashMap::new(),
    }
}

/// 只读访问当前预览是否可执行（测试与渲染共用）。
pub fn can_execute(preview: &Option<BatchRenamePlan>) -> bool {
    preview.as_ref().is_some_and(|plan| plan.can_execute)
}
