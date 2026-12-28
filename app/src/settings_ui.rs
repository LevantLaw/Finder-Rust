//! 设置窗口：左侧十页导航与十个设置页的渲染，以及快捷键录制控件和冲突确认对话框。
//!
//! 渲染只往 `SettingsAction` 里记录请求，不直接改应用状态；录制按键的捕获在 `app.rs` 里完成。

use cpui::{Color, Side, Sizing, Ui};

use crate::i18n::{tr, tr0};
use crate::logic::settings_model::{
    FONT_FAMILY_OPTIONS, MAX_ICON_LABEL_SIZE, MAX_UI_FONT_SIZE, MIN_ICON_LABEL_SIZE,
    MIN_UI_FONT_SIZE,
};
use crate::logic::shortcuts::{format_binding_display, SHORTCUT_DEFINITIONS};
use crate::state::{
    GeneralData, MigrationAction, MigrationState, SettingsAction, SettingsAlert, SettingsPage,
    SettingsPageData, SettingsState, ShortcutConflict, SIDEBAR_AI_ITEMS,
};

/// 设置窗口对话框的 CPUI 键。
pub const SETTINGS_DIALOG_KEY: &str = "finder-settings";
/// 设置页确认框的 CPUI 键。
pub const ALERT_DIALOG_KEY: &str = "settings-alert";
/// 快捷键冲突确认框的 CPUI 键。
pub const CONFLICT_DIALOG_KEY: &str = "shortcut-conflict";

/// 设置面板宽度：左侧导航 + 紧凑主体内容区。
const SHEET_WIDTH: f32 = 720.0;
/// 左侧导航栏宽度。
const NAV_WIDTH: f32 = 180.0;
/// 主体内容区最大宽度，避免宽屏下拉得过于松散。
const CONTENT_MAX_WIDTH: f32 = 500.0;
/// 表单行右侧控件的常用宽度（原版下拉 148–220）。
const CONTROL_WIDTH: f32 = 180.0;

/// 分区标题：小号半粗次要色，对应原版 `.settings-section-title`。
fn section_title(ui: &mut Ui<'_>, text: impl std::fmt::Display) {
    ui.text(text).text_sm().font_semibold().muted();
}

/// 一个分区：标题在上，控件组卡片在下。
fn section(ui: &mut Ui<'_>, title: impl std::fmt::Display, children: impl FnOnce(&mut Ui<'_>)) {
    ui.column().w_fill().gap(6).children(|ui| {
        section_title(ui, title);
        children(ui);
    });
}

/// 控件组卡片：圆角表面色块，行之间由调用方用 `ui.separator()` 分隔。
fn group(ui: &mut Ui<'_>, children: impl FnOnce(&mut Ui<'_>)) {
    let theme = ui.theme();
    ui.column()
        .w_fill()
        .gap(0)
        .bg(theme.surface)
        .border(1, theme.border)
        .rounded_lg()
        .children(children);
}

/// 子项组：在卡片内缩进一层，左侧一条细竖线标明从属关系。
/// 目前用于「显示」页的缩略图子类型；工作台页的子项改用普通的 `indented` 缩进行。
fn sub_group(ui: &mut Ui<'_>, children: impl FnOnce(&mut Ui<'_>)) {
    let theme = ui.theme();
    ui.row()
        .w_fill()
        .gap(8)
        .pl(12)
        .py(2)
        .bg(theme.muted.alpha(0.25))
        .children(|ui| {
            ui.column().w(2).h_fill().bg(theme.border).rounded(1.0);
            ui.column().w_fill().gap(0).children(children);
        });
}

/// 缩进的子项组：在卡片内缩进一层表示从属关系，不加底色或竖线。
fn indented(ui: &mut Ui<'_>, children: impl FnOnce(&mut Ui<'_>)) {
    ui.column().w_fill().gap(0).pl(16).children(children);
}

/// 分段控件（文字选项）：选中值写回 `value`，返回本帧是否变化。
fn segmented_text(
    ui: &mut Ui<'_>,
    value: &mut String,
    label: impl std::fmt::Display,
    items: &[(String, String)],
) -> bool {
    ui.segmented(value)
        .small()
        .aria_label(label)
        .children(|group| {
            for (choice, text) in items {
                group.item(choice.clone(), text.clone());
            }
        })
}

/// 表单行：左侧标签与说明，右侧控件，对应原版 `.settings-row`。
fn row(
    ui: &mut Ui<'_>,
    label: impl std::fmt::Display,
    description: Option<&str>,
    control: impl FnOnce(&mut Ui<'_>),
) {
    row_tinted(ui, label, description, None, control);
}

/// 与 `row` 相同，但说明文字可带状态色。
fn row_tinted(
    ui: &mut Ui<'_>,
    label: impl std::fmt::Display,
    description: Option<&str>,
    description_color: Option<Color>,
    control: impl FnOnce(&mut Ui<'_>),
) {
    ui.row()
        .w_fill()
        .items_center()
        .gap(12)
        .px(12)
        .py(8)
        .children(|ui| {
            ui.column().w_fill().gap(2).children(|ui| {
                ui.text(label);
                if let Some(description) = description {
                    let text = ui.text(description).text_sm();
                    if let Some(color) = description_color {
                        text.text_color(color);
                    } else {
                        text.muted();
                    }
                }
            });
            ui.row().items_center().gap(8).children(control);
        });
}

/// 上下堆叠的表单行：标签在上，整行宽度的控件在下（分段控件放得开）。
fn stacked_row(ui: &mut Ui<'_>, label: impl std::fmt::Display, control: impl FnOnce(&mut Ui<'_>)) {
    ui.column().w_fill().gap(6).px(12).py(8).children(|ui| {
        ui.text(label);
        control(ui);
    });
}

/// 表单行里的开关：标签已由行左侧显示，这里只留无障碍名。
fn row_switch(ui: &mut Ui<'_>, value: &mut bool, label: &str) -> bool {
    ui.switch(value, "").aria_label(label).changed()
}

/// 表单行里的说明小字（用于行外的附加状态）。
fn note(ui: &mut Ui<'_>, text: &str) {
    ui.text(text).text_sm().muted();
}

/// 渲染一次设置窗口，返回记录到的动作；`focus_pending` 在聚焦录制控件后清掉。
pub fn render(
    ui: &mut Ui<'_>,
    key: &'static str,
    state: &mut SettingsState,
    focus_pending: &mut Option<String>,
    migration: &mut MigrationState,
) -> Vec<SettingsAction> {
    let mut actions: Vec<SettingsAction> = Vec::new();
    // 录制中 Escape 用于取消录制，不关闭设置窗口或确认框；确认框自己处理 Escape。
    let recording = state.recording.is_some();
    let escape_guarded = recording || state.conflict.is_some() || state.alert.is_some();
    if recording {
        ui.take_key(cpui::Key::Escape);
    }

    ui.sheet(key)
        .title(tr0("p2.settings.title"))
        .side(Side::Right)
        .size(SHEET_WIDTH)
        .children(|ui| {
            let theme = ui.theme();
            ui.row().w_fill().h_fill().gap(16).children(|ui| {
                let mut selected = state.page;
                // 与侧栏一致：选中/悬停底色用强调色与背景混合，卡片底色淡化，选中项才看得出来。
                let mut nav_theme = theme;
                nav_theme.muted = theme.accent.mix(theme.background, 0.78);
                ui.with_theme(nav_theme, |ui| {
                    ui.column()
                        .w(Sizing::Fixed(NAV_WIDTH))
                        .h_fill()
                        .p(8)
                        .gap(2)
                        .bg(theme.muted.alpha(0.45))
                        .rounded_lg()
                        .children(|ui| {
                            let icon_size = ui.theme().font_size + 2.0;
                            for page in SettingsPage::ALL {
                                let icon_name = format!("settings-{}", page.as_str());
                                let icon = crate::icons::glyph_for(ui, &icon_name, icon_size);
                                ui.sidebar_item(&mut selected, page, tr0(page.title_key()))
                                    .icon(icon);
                            }
                        });
                });
                if selected != state.page {
                    actions.push(SettingsAction::SelectPage(selected));
                }
                ui.column().w_fill().h_fill().gap(12).children(|ui| {
                    if state.page == SettingsPage::About {
                        render_about_header(ui, &mut actions);
                    } else {
                        ui.heading(tr0(state.page.title_key()));
                    }
                    if let Some(error) = &state.error {
                        ui.alert(error.clone()).danger();
                    }
                    if let Some(notice) = &state.notice {
                        note(ui, notice);
                    }
                    let matching = state
                        .data
                        .as_ref()
                        .is_some_and(|data| data.page() == state.page);
                    if matching {
                        ui.scroll().fill().w_fill().children(|ui| {
                            ui.column()
                                .w_fill()
                                .max_w(CONTENT_MAX_WIDTH)
                                .gap(12)
                                .pb(8)
                                .children(|ui| {
                                    if let Some(data) = state.data.take() {
                                        let data = render_page(
                                            ui,
                                            state,
                                            data,
                                            focus_pending,
                                            migration,
                                            &mut actions,
                                        );
                                        state.data = Some(data);
                                    }
                                });
                        });
                    } else if state.loading || state.data.is_some() {
                        ui.row().gap(8).items_center().children(|ui| {
                            ui.spinner();
                            ui.text(tr0("settings.database.loading")).muted();
                        });
                    }
                });
            });
        });

    if ui.dialog_dismissed(key) && !escape_guarded {
        actions.push(SettingsAction::Close);
    }
    if actions.contains(&SettingsAction::Close) {
        ui.close_dialog(key);
    }

    render_alert(ui, state, &mut actions);
    render_conflict(ui, state, &mut actions);
    let mut migration_actions = Vec::new();
    crate::migration_ui::render_dialog(ui, migration, &mut migration_actions);
    for action in migration_actions {
        actions.push(SettingsAction::Migration(action));
    }

    actions
}

fn render_page(
    ui: &mut Ui<'_>,
    state: &mut SettingsState,
    mut data: SettingsPageData,
    focus_pending: &mut Option<String>,
    migration: &mut MigrationState,
    actions: &mut Vec<SettingsAction>,
) -> SettingsPageData {
    match &mut data {
        SettingsPageData::General(d) => render_general(ui, d, actions),
        SettingsPageData::Appearance(d) => render_appearance(ui, d, actions),
        SettingsPageData::Display(d) => render_display(ui, d, actions),
        SettingsPageData::Sidebar(d) => render_sidebar(ui, state, d, actions),
        SettingsPageData::Files(d) => render_files(ui, d, actions),
        SettingsPageData::Search(d) => render_search(ui, d, actions),
        SettingsPageData::OpenWith(d) => render_open_with(ui, d, actions),
        SettingsPageData::Integrations(d) => render_integrations(ui, d, actions),
        SettingsPageData::Shortcuts(d) => render_shortcuts(ui, state, d, focus_pending, actions),
        SettingsPageData::About(d) => render_about(
            ui,
            d,
            &mut state.update,
            &mut state.about_notes_open,
            migration,
            actions,
        ),
    }
    data
}

fn render_alert(ui: &mut Ui<'_>, state: &mut SettingsState, actions: &mut Vec<SettingsAction>) {
    let Some(alert) = state.alert else {
        return;
    };
    ui.open_dialog(ALERT_DIALOG_KEY);
    let (title, description, confirm, danger) = match alert {
        SettingsAlert::ResetAllShortcuts => (
            tr0("p2.shortcuts.resetAll"),
            tr0("p2.page.shortcuts.hint"),
            tr0("ui.070"),
            true,
        ),
        SettingsAlert::PhotoLocationConfirm => (
            tr0("settings.photo_location"),
            tr0("settings.photo_location-description"),
            tr0("ui.070"),
            false,
        ),
        SettingsAlert::RestartToUpdate => (
            tr0("settings.update.restart_title"),
            tr0("settings.update.restart_description"),
            tr0("settings.update.restart_confirm"),
            false,
        ),
    };
    let dialog = ui
        .alert_dialog(ALERT_DIALOG_KEY, title)
        .description(description)
        .cancel(tr0("settings.cancel"))
        .confirm(confirm);
    let dialog = if danger { dialog.danger() } else { dialog };
    let confirmed = dialog.confirmed();
    let dismissed = ui.dialog_dismissed(ALERT_DIALOG_KEY);
    if confirmed || dismissed {
        ui.close_dialog(ALERT_DIALOG_KEY);
        if confirmed {
            actions.push(match alert {
                SettingsAlert::ResetAllShortcuts => SettingsAction::ResetAllConfirmed,
                SettingsAlert::PhotoLocationConfirm => SettingsAction::PhotoLocationConfirmed,
                SettingsAlert::RestartToUpdate => SettingsAction::RestartToUpdateConfirmed,
            });
        } else {
            actions.push(match alert {
                SettingsAlert::ResetAllShortcuts => SettingsAction::ResetAllCancelled,
                SettingsAlert::PhotoLocationConfirm => SettingsAction::PhotoLocationCancelled,
                SettingsAlert::RestartToUpdate => SettingsAction::RestartToUpdateCancelled,
            });
        }
    }
}

fn render_conflict(ui: &mut Ui<'_>, state: &mut SettingsState, actions: &mut Vec<SettingsAction>) {
    let Some(ShortcutConflict {
        other_label,
        binding,
        ..
    }) = state.conflict.clone()
    else {
        return;
    };
    ui.open_dialog(CONFLICT_DIALOG_KEY);
    let description = tr(
        "settings.shortcuts.conflict-description",
        &[other_label, format_binding_display(&binding)],
    );
    let confirmed = ui
        .alert_dialog(
            CONFLICT_DIALOG_KEY,
            tr0("settings.shortcuts.conflict-title"),
        )
        .description(description)
        .cancel(tr0("settings.cancel"))
        .confirm(tr0("settings.shortcuts.conflict-replace"))
        .danger()
        .confirmed();
    let dismissed = ui.dialog_dismissed(CONFLICT_DIALOG_KEY);
    if confirmed || dismissed {
        ui.close_dialog(CONFLICT_DIALOG_KEY);
        actions.push(if confirmed {
            SettingsAction::ConflictReplace
        } else {
            SettingsAction::ConflictCancel
        });
    }
}

// ---------- 通用页 ----------

fn render_general(ui: &mut Ui<'_>, d: &mut GeneralData, actions: &mut Vec<SettingsAction>) {
    let languages: Vec<(String, String)> = vec![
        ("system".into(), tr0("settings.system")),
        ("zh-CN".into(), "简体中文".into()),
        ("zh-Hant".into(), "繁體中文".into()),
        ("en".into(), "English".into()),
        ("fr".into(), "Français".into()),
    ];
    let mut language = d.language.clone();
    let mut hide = d.hide_status_bar_icon;
    let mut confirm_quit = d.confirm_before_quit;
    let mut manager = d.manager_is_default;
    section(ui, tr0("settings.system"), |ui| {
        group(ui, |ui| {
            row(ui, tr0("settings.language"), None, |ui| {
                if ui
                    .select(&mut language, &languages)
                    .w(CONTROL_WIDTH)
                    .aria_label(tr0("settings.language"))
                    .changed()
                {
                    actions.push(SettingsAction::LanguageChanged(language.clone()));
                }
            });
            ui.separator();
            row(ui, tr0("settings.default_manager"), None, |ui| {
                if ui
                    .switch(&mut manager, "")
                    .aria_label(tr0("settings.default_manager"))
                    .disabled(!d.manager_status_known || d.busy)
                    .changed()
                {
                    actions.push(SettingsAction::DefaultManagerToggle(manager));
                }
            });
            ui.separator();
            row(ui, tr0("settings.hide_status_bar_icon"), None, |ui| {
                if row_switch(ui, &mut hide, &tr0("settings.hide_status_bar_icon")) {
                    actions.push(SettingsAction::BoolChanged {
                        key: "app.hide_status_bar_icon".into(),
                        value: hide,
                    });
                }
            });
            ui.separator();
            row(ui, tr0("settings.confirm_before_quit"), None, |ui| {
                if row_switch(ui, &mut confirm_quit, &tr0("settings.confirm_before_quit")) {
                    actions.push(SettingsAction::BoolChanged {
                        key: "confirm_before_quit".into(),
                        value: confirm_quit,
                    });
                }
            });
        });
        if !d.manager_message.is_empty() {
            note(ui, d.manager_message.as_str());
        }
    });

    let mut photo = d.photo_location;
    section(ui, tr0("settings.photo_location_section"), |ui| {
        group(ui, |ui| {
            row(ui, tr0("settings.photo_location"), None, |ui| {
                if row_switch(ui, &mut photo, &tr0("settings.photo_location")) {
                    actions.push(SettingsAction::PhotoLocationToggle(photo));
                }
            });
        });
    });

    render_permissions(ui, d, actions);
    render_notifications(ui, d, actions);

    // 这里的「存储空间」是应用自己的索引与配置数据库，不是磁盘剩余空间；
    // 标题与说明都写明，避免与「工作台 → 磁盘管理」的容量混淆。
    section(ui, tr0("storage.section"), |ui| {
        group(ui, |ui| {
            row(
                ui,
                tr0("storage.database"),
                Some(d.db_status.as_str()),
                |ui| {
                    if ui
                        .button(tr0("storage.optimize.button"))
                        .small()
                        .disabled(d.busy)
                        .clicked()
                    {
                        actions.push(SettingsAction::OptimizeDatabase);
                    }
                },
            );
        });
        if !d.db_message.is_empty() {
            note(ui, d.db_message.as_str());
        }
    });
}

/// macOS 系统权限：逐项列出，开关如实反映当前状态；点开关跳转对应系统设置面板。
fn render_permissions(ui: &mut Ui<'_>, d: &GeneralData, actions: &mut Vec<SettingsAction>) {
    section(ui, tr0("permissions.title"), |ui| {
        group(ui, |ui| {
            let mut first = true;
            for state in &d.permissions {
                if !first {
                    ui.separator();
                }
                first = false;
                let label = tr0(state.kind.label_key());
                let status = if state.granted {
                    tr0("permissions.granted")
                } else {
                    tr0("permissions.not_granted")
                };
                let color = if state.granted {
                    ui.theme().success
                } else {
                    ui.theme().danger
                };
                row_tinted(
                    ui,
                    label.clone(),
                    Some(status.as_str()),
                    Some(color),
                    |ui| {
                        let mut on = state.granted;
                        if ui
                            .switch(&mut on, "")
                            .aria_label(label.clone())
                            .tooltip(tr0("permissions.open_settings_tip"))
                            .changed()
                        {
                            actions.push(SettingsAction::OpenPermission(state.kind));
                        }
                    },
                );
            }
        });
        note(ui, &tr0("permissions.hint"));
        if d.permissions.iter().any(|state| !state.granted) {
            note(ui, &tr0("permissions.restart_hint"));
        }
    });
}

/// 通知（toast）：显示时长与类目开关。
fn render_notifications(ui: &mut Ui<'_>, d: &mut GeneralData, actions: &mut Vec<SettingsAction>) {
    let durations: Vec<(String, String)> = vec![
        ("3".into(), tr0("settings.notifications.duration_3s")),
        ("4".into(), tr0("settings.notifications.duration_4s")),
        ("6".into(), tr0("settings.notifications.duration_6s")),
        ("8".into(), tr0("settings.notifications.duration_8s")),
    ];
    let mut duration = d.notify_duration.clone();
    let mut file_ops = d.notify_file_ops;
    let mut copy_path = d.notify_copy_path;
    let mut other = d.notify_other;
    section(ui, tr0("settings.notifications.section"), |ui| {
        group(ui, |ui| {
            stacked_row(ui, tr0("settings.notifications.duration"), |ui| {
                if segmented_text(
                    ui,
                    &mut duration,
                    tr0("settings.notifications.duration"),
                    &durations,
                ) {
                    actions.push(SettingsAction::StringChanged {
                        key: "toast_duration".into(),
                        value: duration.clone(),
                    });
                }
            });
            ui.separator();
            row(ui, tr0("settings.notifications.file_ops"), None, |ui| {
                if row_switch(ui, &mut file_ops, &tr0("settings.notifications.file_ops")) {
                    actions.push(SettingsAction::BoolChanged {
                        key: "toast_file_ops".into(),
                        value: file_ops,
                    });
                }
            });
            ui.separator();
            row(ui, tr0("settings.notifications.copy_path"), None, |ui| {
                if row_switch(ui, &mut copy_path, &tr0("settings.notifications.copy_path")) {
                    actions.push(SettingsAction::BoolChanged {
                        key: "toast_copy_path".into(),
                        value: copy_path,
                    });
                }
            });
            ui.separator();
            row(ui, tr0("settings.notifications.other"), None, |ui| {
                if row_switch(ui, &mut other, &tr0("settings.notifications.other")) {
                    actions.push(SettingsAction::BoolChanged {
                        key: "toast_other".into(),
                        value: other,
                    });
                }
            });
        });
        note(ui, &tr0("settings.notifications.hint"));
    });
}

// ---------- 外观页 ----------

fn render_appearance(
    ui: &mut Ui<'_>,
    d: &mut crate::state::AppearanceData,
    actions: &mut Vec<SettingsAction>,
) {
    let schemes: Vec<(String, String)> = vec![
        ("system".into(), tr0("ui.248")),
        ("light".into(), tr0("ui.224")),
        ("dark".into(), tr0("ui.227")),
    ];
    let mut scheme = d.color_scheme.clone();
    section(ui, tr0("ui.139"), |ui| {
        group(ui, |ui| {
            row(ui, tr0("ui.236"), Some(&tr0("ui.249")), |ui| {
                if ui
                    .select(&mut scheme, &schemes)
                    .w(CONTROL_WIDTH)
                    .aria_label(tr0("settings.theme"))
                    .changed()
                {
                    actions.push(SettingsAction::ColorSchemeChanged(scheme.clone()));
                }
            });
        });
        ui.row().w_fill().justify_end().children(|ui| {
            if ui
                .button(tr0("p2.appearance.apply"))
                .small()
                .primary()
                .clicked()
            {
                actions.push(SettingsAction::SaveTheme);
            }
        });
    });

    let families: Vec<(String, String)> = FONT_FAMILY_OPTIONS
        .iter()
        .map(|option| {
            let label = option
                .label_key
                .map(tr0)
                .or_else(|| option.label.map(str::to_owned))
                .unwrap_or_else(|| option.value.to_owned());
            (option.value.to_owned(), label)
        })
        .collect();
    let mut family = d.font_family.clone();
    let unit_hint = tr0("settings.font-size-unit");
    section(ui, tr0("ui.166"), |ui| {
        group(ui, |ui| {
            row(ui, tr0("settings.font-family"), None, |ui| {
                if ui
                    .select(&mut family, &families)
                    .w(CONTROL_WIDTH)
                    .aria_label(tr0("settings.font-family"))
                    .changed()
                {
                    actions.push(SettingsAction::FontFamilyChanged(family.clone()));
                }
            });
        });
        if d.restart_hint {
            note(ui, &tr0("settings.font-family-restart"));
        }
    });
    section(ui, tr0("settings.text-size"), |ui| {
        group(ui, |ui| {
            row(ui, tr0("settings.font-ui-size"), None, |ui| {
                let mut size = d.ui_font_size;
                if ui
                    .number_input(&mut size, MIN_UI_FONT_SIZE..=MAX_UI_FONT_SIZE)
                    .w(CONTROL_WIDTH)
                    .aria_label(tr0("settings.font-ui-size"))
                    .changed()
                {
                    actions.push(SettingsAction::UiFontSizeChanged(size));
                }
            });
            ui.separator();
            row(ui, tr0("settings.font-pane-size"), None, |ui| {
                let mut size = d.pane_font_size;
                if ui
                    .number_input(&mut size, MIN_UI_FONT_SIZE..=MAX_UI_FONT_SIZE)
                    .w(CONTROL_WIDTH)
                    .aria_label(tr0("settings.font-pane-size"))
                    .changed()
                {
                    actions.push(SettingsAction::PaneFontSizeChanged(size));
                }
            });
            ui.separator();
            row(ui, tr0("settings.font-icon-size"), None, |ui| {
                let mut size = d.icon_label_size;
                if ui
                    .number_input(&mut size, MIN_ICON_LABEL_SIZE..=MAX_ICON_LABEL_SIZE)
                    .w(CONTROL_WIDTH)
                    .aria_label(tr0("settings.font-icon-size"))
                    .changed()
                {
                    actions.push(SettingsAction::IconLabelSizeChanged(size));
                }
            });
        });
        note(ui, &unit_hint);
    });
}

// ---------- 显示页 ----------

fn render_display(
    ui: &mut Ui<'_>,
    d: &mut crate::state::DisplayData,
    actions: &mut Vec<SettingsAction>,
) {
    use crate::logic::panes::PaneLayout;
    use crate::logic::session::ViewMode;

    let view_modes = [
        (ViewMode::Grid, "ui.011"),
        (ViewMode::List, "ui.005"),
        (ViewMode::Tree, "ui.023"),
        (ViewMode::Columns, "file_list.column_view"),
        (ViewMode::Gallery, "file_list.gallery_view"),
    ];
    let mut view_mode = d.view_mode.clone();
    let sort_fields: Vec<(String, String)> = vec![
        ("Name".into(), tr0("ui.010")),
        ("Modified".into(), tr0("ui.003")),
        ("Size".into(), tr0("ui.013")),
        ("Type".into(), tr0("ui.025")),
    ];
    let mut sort_field = d.sort_field.clone();
    let mut ascending = d.sort_ascending;
    let group_fields: Vec<(String, String)> = vec![
        ("None".into(), tr0("ui.000")),
        ("Type".into(), tr0("ui.025")),
        ("Modified".into(), tr0("ui.003")),
        ("Size".into(), tr0("ui.013")),
    ];
    let mut group_field = d.group_field.clone();
    let priorities: Vec<(String, String)> = vec![
        ("None".into(), tr0("ui.001")),
        ("Files".into(), tr0("ui.019")),
        ("Folders".into(), tr0("ui.020")),
    ];
    let mut priority = d.sort_priority.clone();
    let layouts: Vec<(String, String)> = PaneLayout::ALL
        .iter()
        .map(|layout| (layout.as_str().to_owned(), tr0(layout.label_key())))
        .collect();
    let mut pane_layout = d.pane_layout.clone();

    section(ui, tr0("settings.defaults"), |ui| {
        group(ui, |ui| {
            stacked_row(ui, tr0("ui.763"), |ui| {
                let options = view_mode_options(&view_modes);
                if segmented_text(ui, &mut view_mode, tr0("ui.763"), &options) {
                    actions.push(SettingsAction::StringChanged {
                        key: "ViewMode".into(),
                        value: view_mode.clone(),
                    });
                }
            });
            ui.separator();
            stacked_row(ui, tr0("ui.764"), |ui| {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    if segmented_text(ui, &mut sort_field, tr0("ui.018"), &sort_fields) {
                        actions.push(SettingsAction::StringChanged {
                            key: "SortField".into(),
                            value: sort_field.clone(),
                        });
                    }
                    let dirs = [(true, tr0("ui.008")), (false, tr0("ui.009"))];
                    if ui
                        .segmented(&mut ascending)
                        .small()
                        .aria_label(tr0("settings.sort-direction"))
                        .children(|group| {
                            for (asc, text) in &dirs {
                                group.item(*asc, text.clone());
                            }
                        })
                    {
                        actions.push(SettingsAction::StringChanged {
                            key: "SortAscending".into(),
                            value: ascending.to_string(),
                        });
                    }
                });
            });
            ui.separator();
            stacked_row(ui, tr0("ui.765"), |ui| {
                if segmented_text(ui, &mut group_field, tr0("ui.765"), &group_fields) {
                    actions.push(SettingsAction::StringChanged {
                        key: "GroupField".into(),
                        value: group_field.clone(),
                    });
                }
            });
            ui.separator();
            stacked_row(ui, tr0("ui.016"), |ui| {
                if segmented_text(ui, &mut priority, tr0("ui.016"), &priorities) {
                    actions.push(SettingsAction::StringChanged {
                        key: "SortPriority".into(),
                        value: priority.clone(),
                    });
                }
            });
            ui.separator();
            stacked_row(ui, tr0("ui.766"), |ui| {
                let layout_items: Vec<(String, String, cpui::IconSource)> = layouts
                    .iter()
                    .map(|(value, label)| {
                        let icon_name = PaneLayout::from_str(value)
                            .map(PaneLayout::icon_name)
                            .unwrap_or("pane-layout-single");
                        let icon = crate::icons::glyph_for(ui, icon_name, 16.0);
                        (value.clone(), label.clone(), icon)
                    })
                    .collect();
                if ui
                    .segmented(&mut pane_layout)
                    .small()
                    .aria_label(tr0("ui.766"))
                    .children(|group| {
                        for (value, label, icon) in &layout_items {
                            group
                                .item(value.clone(), label.clone())
                                .icon(icon.clone())
                                .icon_only()
                                .tooltip(label.clone());
                        }
                    })
                {
                    actions.push(SettingsAction::StringChanged {
                        key: "DefaultPaneLayout".into(),
                        value: pane_layout.clone(),
                    });
                }
            });
            ui.separator();
            row(ui, tr0("ui.767"), Some(&tr0("ui.769")), |ui| {
                ui.text(d.start_path.as_str()).text_sm().muted().truncate();
                if ui.button(tr0("ui.768")).small().clicked() {
                    actions.push(SettingsAction::ChooseStartPath);
                }
            });
        });
    });

    let mut hide_system = d.hide_system_files;
    let mut toolbar_tags = d.show_toolbar_tags;
    let mut covers = d.folder_photo_covers;
    section(ui, tr0("ui.155"), |ui| {
        group(ui, |ui| {
            row(ui, tr0("ui.270"), None, |ui| {
                if row_switch(ui, &mut hide_system, &tr0("ui.270")) {
                    actions.push(SettingsAction::BoolChanged {
                        key: "HideSystemFiles".into(),
                        value: hide_system,
                    });
                }
            });
            ui.separator();
            row(ui, tr0("tags.toolbar.visible"), None, |ui| {
                if row_switch(ui, &mut toolbar_tags, &tr0("tags.toolbar.visible")) {
                    actions.push(SettingsAction::BoolChanged {
                        key: "show_toolbar_tags".into(),
                        value: toolbar_tags,
                    });
                }
            });
            ui.separator();
            row(ui, tr0("ui.194"), None, |ui| {
                if row_switch(ui, &mut covers, &tr0("ui.194")) {
                    actions.push(SettingsAction::BoolChanged {
                        key: "folder_photo_covers".into(),
                        value: covers,
                    });
                }
            });
        });
    });

    let mut show_size = d.show_icon_file_size;
    let mut master = d
        .thumbnails
        .get(crate::logic::thumbnail::ThumbnailSettingKey::Master);
    section(ui, tr0("settings.document-thumbnails"), |ui| {
        group(ui, |ui| {
            row(ui, tr0("settings.show-icon-file-size"), None, |ui| {
                if row_switch(ui, &mut show_size, &tr0("settings.show-icon-file-size")) {
                    actions.push(SettingsAction::BoolChanged {
                        key: "show_icon_file_size".into(),
                        value: show_size,
                    });
                }
            });
            ui.separator();
            row(ui, tr0("settings.document-thumbnails"), None, |ui| {
                if row_switch(ui, &mut master, &tr0("settings.document-thumbnails")) {
                    actions.push(SettingsAction::BoolChanged {
                        key: "document_thumbnails".into(),
                        value: master,
                    });
                    d.thumbnails
                        .set(crate::logic::thumbnail::ThumbnailSettingKey::Master, master);
                }
            });
            sub_group(ui, |ui| {
                let mut first = true;
                for key in crate::logic::thumbnail::THUMBNAIL_SETTING_KEYS {
                    if key == crate::logic::thumbnail::ThumbnailSettingKey::Master {
                        continue;
                    }
                    let Some(label_key) = thumbnail_label_key(key) else {
                        continue;
                    };
                    let mut value = d.thumbnails.get(key);
                    if !first {
                        ui.separator();
                    }
                    first = false;
                    row(ui, tr0(label_key), None, |ui| {
                        if ui
                            .switch(&mut value, "")
                            .aria_label(tr0(label_key))
                            .disabled(!master)
                            .changed()
                        {
                            actions.push(SettingsAction::BoolChanged {
                                key: key.as_str().to_owned(),
                                value,
                            });
                            d.thumbnails.set(key, value);
                        }
                    });
                }
            });
        });
    });
}

fn view_mode_options(
    modes: &[(crate::logic::session::ViewMode, &'static str)],
) -> Vec<(String, String)> {
    modes
        .iter()
        .map(|(mode, key)| {
            (
                crate::logic::session::view_mode_setting_name(*mode).to_owned(),
                tr0(key),
            )
        })
        .collect()
}

fn thumbnail_label_key(key: crate::logic::thumbnail::ThumbnailSettingKey) -> Option<&'static str> {
    use crate::logic::thumbnail::ThumbnailSettingKey as K;
    match key {
        K::Pdf => Some("settings.document-thumbnails-pdf"),
        K::Office => Some("settings.document-thumbnails-office"),
        K::Text => Some("settings.document-thumbnails-text"),
        K::Image => Some("settings.document-thumbnails-image"),
        K::Audio => Some("settings.document-thumbnails-audio"),
        K::Video => Some("settings.document-thumbnails-video"),
        K::Master => None,
    }
}

// ---------- 侧栏页 ----------

fn render_sidebar(
    ui: &mut Ui<'_>,
    state: &mut SettingsState,
    d: &mut crate::state::SidebarData,
    actions: &mut Vec<SettingsAction>,
) {
    section(ui, tr0("ui.192"), |ui| {
        group(ui, |ui| {
            let mut first = true;
            for item in crate::logic::sidebar::SIDEBAR_VISIBILITY_ITEMS {
                if !first {
                    ui.separator();
                }
                first = false;
                let mut value = d.visibility.get(item.setting_key).copied().unwrap_or(true);
                row(ui, tr0(item.label_key), None, |ui| {
                    if row_switch(ui, &mut value, &tr0(item.label_key)) {
                        d.visibility.insert(item.setting_key.to_owned(), value);
                        actions.push(SettingsAction::BoolChanged {
                            key: item.setting_key.to_owned(),
                            value,
                        });
                    }
                });
            }
        });
    });

    section(ui, tr0("ui.131"), |ui| {
        group(ui, |ui| {
            let mut first = true;
            for (key, label_key) in SIDEBAR_AI_ITEMS {
                if !first {
                    ui.separator();
                }
                first = false;
                let mut value = d.ai.get(key).copied().unwrap_or(true);
                row(ui, tr0(label_key), None, |ui| {
                    if row_switch(ui, &mut value, &tr0(label_key)) {
                        d.ai.insert(key.to_owned(), value);
                        actions.push(SettingsAction::BoolChanged {
                            key: key.to_owned(),
                            value,
                        });
                    }
                });
            }
        });
    });

    section(ui, tr0("sidebar.groups.title"), |ui| {
        group(ui, |ui| {
            row(ui, tr0("sidebar.groups.name"), None, |ui| {
                if ui
                    .text_input(&mut state.group_draft)
                    .placeholder(tr0("sidebar.groups.name"))
                    .aria_label(tr0("sidebar.groups.name"))
                    .w(CONTROL_WIDTH)
                    .response()
                    .changed()
                {
                    actions.push(SettingsAction::GroupDraftChanged(state.group_draft.clone()));
                }
                if ui.button(tr0("sidebar.groups.add")).small().clicked() {
                    actions.push(SettingsAction::AddGroup);
                }
            });
            if let Some(error) = &d.group_error {
                note(ui, error);
            }
            for group in &d.groups {
                ui.separator();
                let id = group.id.clone();
                row(ui, group.name.as_str(), None, |ui| {
                    if ui.button(tr0("settings.choose_folder")).small().clicked() {
                        actions.push(SettingsAction::AddGroupPath(id.clone()));
                    }
                    if ui
                        .button(tr0("sidebar.groups.delete"))
                        .small()
                        .danger()
                        .clicked()
                    {
                        actions.push(SettingsAction::DeleteGroup(id.clone()));
                    }
                });
                for path in &group.paths {
                    row(ui, path.as_str(), None, |ui| {
                        if ui.button(tr0("settings.remove")).small().danger().clicked() {
                            actions.push(SettingsAction::RemoveGroupPath {
                                id: id.clone(),
                                path: path.clone(),
                            });
                        }
                    });
                }
            }
        });
    });
}

// ---------- 文件页 ----------

fn render_files(
    ui: &mut Ui<'_>,
    d: &mut crate::state::FilesData,
    actions: &mut Vec<SettingsAction>,
) {
    let mut value = d.concurrency;
    let mut select = d.select_after_paste;
    let mut confirm = d.confirm_before_trash;
    let mut up = d.double_click_empty_area_go_up;
    section(ui, tr0("settings.file_operations"), |ui| {
        group(ui, |ui| {
            row(ui, tr0("tasks.concurrency"), None, |ui| {
                if ui
                    .number_input(&mut value, 1..=8)
                    .step(1)
                    .small()
                    .w(96)
                    .aria_label(tr0("tasks.concurrency"))
                    .changed()
                {
                    actions.push(SettingsAction::ConcurrencyChanged(value));
                }
            });
            ui.separator();
            row(ui, tr0("settings.select_after_paste"), None, |ui| {
                if row_switch(ui, &mut select, &tr0("settings.select_after_paste")) {
                    actions.push(SettingsAction::BoolChanged {
                        key: "select_after_paste".into(),
                        value: select,
                    });
                }
            });
            ui.separator();
            row(ui, tr0("settings.confirm_trash"), None, |ui| {
                if row_switch(ui, &mut confirm, &tr0("settings.confirm_trash")) {
                    actions.push(SettingsAction::BoolChanged {
                        key: "confirm_before_trash".into(),
                        value: confirm,
                    });
                }
            });
            ui.separator();
            row(ui, tr0("settings.double_click_up"), None, |ui| {
                if row_switch(ui, &mut up, &tr0("settings.double_click_up")) {
                    actions.push(SettingsAction::BoolChanged {
                        key: "double_click_empty_area_go_up".into(),
                        value: up,
                    });
                }
            });
        });
    });

    section(ui, tr0("ui.156"), |ui| {
        group(ui, |ui| {
            let mut first = true;
            for app in &d.open_with_apps {
                if !first {
                    ui.separator();
                }
                first = false;
                let mut on = app.is_top_level;
                row(ui, app.label.as_str(), None, |ui| {
                    if ui
                        .switch(&mut on, "")
                        .aria_label(app.label.clone())
                        .changed()
                    {
                        actions.push(SettingsAction::OpenWithAppTopLevel { id: app.id, on });
                    }
                    if ui.button(tr0("settings.remove")).small().danger().clicked() {
                        actions.push(SettingsAction::OpenWithAppRemove(app.id));
                    }
                });
            }
            if !first {
                ui.separator();
            }
            ui.row()
                .w_fill()
                .gap(8)
                .items_center()
                .px(16)
                .py(12)
                .children(|ui| {
                    if ui
                        .text_input(state_free_new_app_label(d))
                        .placeholder(tr0("ui.230"))
                        .w_fill()
                        .response()
                        .changed()
                    {
                        actions.push(SettingsAction::NewAppLabelChanged(d.new_app_label.clone()));
                    }
                    if ui.button(tr0("ui.231")).small().clicked() {
                        actions.push(SettingsAction::AddOpenWithApp);
                    }
                });
        });
    });
}

/// 直接借用 `new_app_label`（TextInput 需要 `&mut String`）。
fn state_free_new_app_label(d: &mut crate::state::FilesData) -> &mut String {
    &mut d.new_app_label
}

// ---------- 搜索页 ----------

fn render_search(
    ui: &mut Ui<'_>,
    d: &mut crate::state::SearchData,
    actions: &mut Vec<SettingsAction>,
) {
    section(ui, tr0("search.options.title"), |ui| {
        group(ui, |ui| {
            let mut first = true;
            for (key, value, label, description) in [
                (
                    "SearchPinyinEnabled",
                    d.pinyin,
                    "search.option.pinyin",
                    Some("search.option.pinyin.desc"),
                ),
                (
                    "SearchIncludeContent",
                    d.include_content,
                    "search.option.content",
                    Some("search.option.content.desc"),
                ),
                (
                    "HideSystemFiles",
                    d.hide_system,
                    "search.option.hideSystem",
                    None,
                ),
                (
                    "HideDotFiles",
                    d.hide_dot_files,
                    "search.option.hideDotFiles",
                    None,
                ),
                (
                    "HideDotFolders",
                    d.hide_dot_folders,
                    "search.option.hideDotFolders",
                    None,
                ),
            ] {
                if !first {
                    ui.separator();
                }
                first = false;
                let mut v = value;
                let label_text = tr0(label);
                row(
                    ui,
                    label_text.clone(),
                    description.map(tr0).as_deref(),
                    |ui| {
                        if row_switch(ui, &mut v, &label_text) {
                            actions.push(SettingsAction::BoolChanged {
                                key: key.into(),
                                value: v,
                            });
                        }
                    },
                );
            }
        });
    });
}

// ---------- 打开方式页 ----------

/// 设置页的默认应用下拉框：共用「打开方式」构建，无障碍名用行标签（`.txt`）。
fn app_picker(
    ui: &mut Ui<'_>,
    label: &str,
    candidates: &[crate::info::AppCandidate],
    selected: &str,
) -> Option<String> {
    match crate::ui::open_with_picker(ui, label, candidates, selected, Some(selected), false)? {
        crate::ui::PickedApp::App(bundle_id) => Some(bundle_id),
        crate::ui::PickedApp::Other => None,
    }
}

fn render_open_with(
    ui: &mut Ui<'_>,
    d: &mut crate::state::OpenWithData,
    actions: &mut Vec<SettingsAction>,
) {
    if d.loading {
        ui.row().gap(8).items_center().children(|ui| {
            ui.spinner();
            ui.text(tr0("settings.database.loading")).muted();
        });
        return;
    }
    if let Some(error) = &d.error {
        note(ui, error);
    }
    section(ui, tr0("ui.754"), |ui| {
        group(ui, |ui| {
            let mut first = true;
            for extension in crate::state::COMMON_DEFAULT_APP_EXTENSIONS {
                if !first {
                    ui.separator();
                }
                first = false;
                let candidates = d.default_rows.get(extension).cloned().unwrap_or_default();
                let selected = d.default_apps.get(extension).cloned().unwrap_or_default();
                let label = format!(".{extension}");
                row(ui, label.clone(), None, |ui| {
                    if candidates.is_empty() {
                        ui.text(tr0("ui.676")).text_sm().muted();
                        return;
                    }
                    if let Some(bundle_id) = app_picker(ui, &label, &candidates, &selected) {
                        actions.push(SettingsAction::SetDefaultApp {
                            extension: extension.to_owned(),
                            bundle_id,
                        });
                    }
                });
            }
        });
    });

    section(ui, tr0("ui.343"), |ui| {
        group(ui, |ui| {
            ui.row()
                .w_fill()
                .gap(8)
                .items_center()
                .px(16)
                .py(12)
                .children(|ui| {
                    if ui
                        .text_input(&mut d.custom_extension)
                        .placeholder(".ext")
                        .mono()
                        .w(140)
                        .response()
                        .changed()
                    {
                        actions.push(SettingsAction::CustomExtensionChanged(
                            d.custom_extension.clone(),
                        ));
                    }
                    let ext = d
                        .custom_extension
                        .trim()
                        .trim_start_matches('.')
                        .to_lowercase();
                    if ui
                        .button(tr0("ui.754"))
                        .small()
                        .disabled(ext.is_empty())
                        .clicked()
                    {
                        let candidates = d.default_rows.get(&ext).cloned().unwrap_or_default();
                        let mut selected = d.default_apps.get(&ext).cloned().unwrap_or_default();
                        let options: Vec<(String, String)> = candidates
                            .iter()
                            .map(|c| (c.bundle_id.clone(), c.name.clone()))
                            .collect();
                        if let Some(c) = candidates.first() {
                            selected = c.bundle_id.clone();
                        }
                        if !options.is_empty() {
                            actions.push(SettingsAction::SetDefaultApp {
                                extension: ext.clone(),
                                bundle_id: selected,
                            });
                        } else {
                            actions.push(SettingsAction::ShowOtherApps(ext.clone()));
                        }
                    }
                    if ui.button(tr0("ui.755")).small().clicked() {
                        actions.push(SettingsAction::ShowOtherApps(ext.clone()));
                    }
                });
        });

        if let Some(ext) = d.other_extension.clone() {
            note(ui, ext.as_str());
            group(ui, |ui| {
                ui.column().w_fill().gap(8).px(16).py(12).children(|ui| {
                    if ui
                        .text_input(&mut d.other_query)
                        .placeholder(tr0("ui.188"))
                        .w_fill()
                        .response()
                        .changed()
                    {
                        actions.push(SettingsAction::OtherQueryChanged(d.other_query.clone()));
                    }
                    let query = d.other_query.trim().to_lowercase();
                    let matches: Vec<_> = d
                        .installed
                        .iter()
                        .filter(|app| {
                            query.is_empty()
                                || app.name.to_lowercase().contains(&query)
                                || app.bundle_id.to_lowercase().contains(&query)
                        })
                        .collect();
                    if matches.is_empty() {
                        note(ui, &tr0("ui.677"));
                    }
                    for app in matches {
                        let bundle_id = app.bundle_id.clone();
                        let name = app.name.clone();
                        row(ui, name.as_str(), None, |ui| {
                            if ui.button(tr0("ui.754")).small().clicked() {
                                actions.push(SettingsAction::ChooseOtherApp(bundle_id.clone()));
                            }
                        });
                    }
                    if ui.button(tr0("settings.cancel")).small().ghost().clicked() {
                        actions.push(SettingsAction::CloseOtherApps);
                    }
                });
            });
        }
    });
}

// ---------- 集成页 ----------

/// 给「打开」按钮拼上同行的目标名称，避免一排同名「打开」按钮在无障碍树里无法区分。
fn open_label(target: &str) -> String {
    format!("{} {target}", tr0("network.open"))
}

fn render_integrations(
    ui: &mut Ui<'_>,
    d: &mut crate::state::IntegrationsData,
    actions: &mut Vec<SettingsAction>,
) {
    let mut file_delivery = d.file_delivery_enabled;
    let mut enabled = d.localsend.enabled;
    let status = if d.localsend.running {
        tr(
            "p2.localsend.receiving",
            &[d.localsend.listening_port.to_string()],
        )
    } else {
        tr0("p2.localsend.notRunning")
    };
    section(ui, tr0("settings.file_delivery"), |ui| {
        group(ui, |ui| {
            row(ui, tr0("settings.file_delivery.title"), None, |ui| {
                if row_switch(ui, &mut file_delivery, &tr0("settings.file_delivery.title")) {
                    actions.push(SettingsAction::BoolChanged {
                        key: "file_delivery_enabled".into(),
                        value: file_delivery,
                    });
                }
            });
            ui.separator();
            row(
                ui,
                tr0("settings.enable_localsend"),
                Some(status.as_str()),
                |ui| {
                    if row_switch(ui, &mut enabled, &tr0("settings.enable_localsend")) {
                        actions.push(SettingsAction::LocalSendToggle(enabled));
                    }
                },
            );
            // 别名、接收目录、启停从属于上面的 LocalSend 开关，缩进一层表示层级。
            indented(ui, |ui| {
                row(ui, tr0("ui.245"), None, |ui| {
                    if ui
                        .text_input(&mut d.alias)
                        .placeholder(tr0("p2.localsend.aliasPlaceholder"))
                        .w(CONTROL_WIDTH)
                        .response()
                        .changed()
                    {
                        actions.push(SettingsAction::LocalSendAliasChanged(d.alias.clone()));
                    }
                    if ui
                        .button(tr0("p2.localsend.saveAlias"))
                        .small()
                        .primary()
                        .clicked()
                    {
                        actions.push(SettingsAction::LocalSendAliasCommit);
                    }
                });
                row(ui, tr0("ui.182"), None, |ui| {
                    ui.text(d.receive_dir.as_str()).text_sm().muted().truncate();
                    if ui.button(tr0("ui.361")).small().clicked() {
                        actions.push(SettingsAction::ChooseReceiveDir);
                    }
                });
                ui.row().w_fill().justify_end().px(12).pb(8).children(|ui| {
                    if ui
                        .button(if d.localsend.running {
                            tr0("p2.localsend.stopReceiving")
                        } else {
                            tr0("p2.localsend.startReceiving")
                        })
                        .small()
                        .disabled(d.busy || !d.localsend.enabled)
                        .clicked()
                    {
                        actions.push(if d.localsend.running {
                            SettingsAction::LocalSendStop
                        } else {
                            SettingsAction::LocalSendStart
                        });
                    }
                });
            });
        });
        if let Some(error) = &d.localsend.last_error {
            note(ui, error);
        }
        if let Some(error) = &d.error {
            note(ui, error);
        }
    });

    section(ui, tr0("settings.connect_server"), |ui| {
        group(ui, |ui| {
            row(ui, tr0("p2.network.locations"), None, |ui| {
                if ui
                    .button(tr0("network.open"))
                    .small()
                    .aria_label(open_label(&tr0("p2.network.locations")))
                    .clicked()
                {
                    actions.push(SettingsAction::OpenWorkspace(
                        crate::workspace::WorkspacePage::Network,
                    ));
                }
            });
        });
    });

    section(ui, tr0("toolbar.more.tools"), |ui| {
        group(ui, |ui| {
            row(ui, tr0("disk.list"), None, |ui| {
                if ui
                    .button(tr0("network.open"))
                    .small()
                    .aria_label(open_label(&tr0("disk.list")))
                    .clicked()
                {
                    actions.push(SettingsAction::OpenToolsTab(crate::state::ToolsTab::Disks));
                }
            });
            ui.separator();
            row(ui, tr0("p2.tools.photos"), None, |ui| {
                if ui
                    .button(tr0("network.open"))
                    .small()
                    .aria_label(open_label(&tr0("p2.tools.photos")))
                    .clicked()
                {
                    actions.push(SettingsAction::OpenToolsTab(crate::state::ToolsTab::Photos));
                }
            });
            ui.separator();
            row(ui, tr0("p2.tools.plugins"), None, |ui| {
                if ui
                    .button(tr0("network.open"))
                    .small()
                    .aria_label(open_label(&tr0("p2.tools.plugins")))
                    .clicked()
                {
                    actions.push(SettingsAction::OpenToolsTab(
                        crate::state::ToolsTab::Plugins,
                    ));
                }
            });
        });
    });

    let mut ai = d.ai_analysis_enabled;
    let stats = (!d.ai_stats.is_empty()).then_some(d.ai_stats.as_str());
    section(ui, tr0("settings.ai_analysis.section"), |ui| {
        group(ui, |ui| {
            row(ui, tr0("settings.ai_analysis"), stats, |ui| {
                if row_switch(ui, &mut ai, &tr0("settings.ai_analysis")) {
                    actions.push(SettingsAction::BoolChanged {
                        key: "ai_analysis_enabled".into(),
                        value: ai,
                    });
                }
            });
        });
    });
}

// ---------- 快捷键页 ----------

fn render_shortcuts(
    ui: &mut Ui<'_>,
    state: &mut SettingsState,
    d: &mut crate::state::ShortcutsData,
    focus_pending: &mut Option<String>,
    actions: &mut Vec<SettingsAction>,
) {
    let mut hints = d.hints_enabled;
    group(ui, |ui| {
        row(ui, tr0("ui.073"), Some(&tr0("ui.004")), |ui| {
            if row_switch(ui, &mut hints, &tr0("ui.073")) {
                actions.push(SettingsAction::HintsToggle(hints));
            }
        });
        ui.separator();
        ui.row()
            .w_fill()
            .justify_end()
            .px(16)
            .py(12)
            .children(|ui| {
                if ui
                    .button(tr0("ui.runtime.134"))
                    .small()
                    .ghost()
                    .disabled(state.shortcuts.is_empty())
                    .clicked()
                {
                    actions.push(SettingsAction::ResetAllShortcuts);
                }
            });
    });

    if state.shortcuts.is_empty() && !state.loading {
        note(ui, &tr0("p2.page.shortcuts.hint"));
    }

    let recording_id = state.recording.clone();
    let editing_id = state.draft_id.clone();
    let draft = state.draft.clone();
    let mut start = 0;
    while start < state.shortcuts.len() {
        let group_name = state.shortcuts[start].group.clone();
        let mut end = start + 1;
        while end < state.shortcuts.len() && state.shortcuts[end].group == group_name {
            end += 1;
        }
        section(ui, group_name.as_str(), |ui| {
            group(ui, |ui| {
                for (offset, item) in state.shortcuts[start..end].iter().enumerate() {
                    if offset > 0 {
                        ui.separator();
                    }
                    let id = item.id.clone();
                    let recording = recording_id.as_deref() == Some(id.as_str());
                    let editing = editing_id.as_deref() == Some(id.as_str()) && !recording;
                    let shown_binding = if recording {
                        tr0("ui.runtime.150")
                    } else {
                        let binding = if editing {
                            draft.as_deref().unwrap_or(item.binding.as_str())
                        } else {
                            item.binding.as_str()
                        };
                        format_binding_display(binding)
                    };
                    row(ui, item.label.as_str(), None, |ui| {
                        if item.editable {
                            let button = ui.button(shown_binding.as_str()).small();
                            let button = if recording {
                                button.tooltip(tr0("ui.runtime.011"))
                            } else {
                                button
                            };
                            let resp = button.response();
                            if recording && focus_pending.as_deref() == Some(id.as_str()) {
                                ui.focus(&resp);
                                if resp.focused() {
                                    *focus_pending = None;
                                }
                            }
                            if resp.clicked() && !recording {
                                actions.push(SettingsAction::StartRecording(id.clone()));
                            }
                            if editing
                                && draft.is_some()
                                && ui.button(tr0("settings.save")).small().primary().clicked()
                            {
                                actions.push(SettingsAction::SaveShortcut(id.clone()));
                            }
                            if (recording || (editing && draft.is_some()))
                                && ui.button(tr0("settings.cancel")).small().ghost().clicked()
                            {
                                actions.push(SettingsAction::CancelRecording);
                            }
                            if (item.binding != item.default_binding || editing || recording)
                                && ui
                                    .button(tr0("ui.runtime.135"))
                                    .small()
                                    .ghost()
                                    .tooltip(tr(
                                        "ui.runtime.133",
                                        std::slice::from_ref(&item.label),
                                    ))
                                    .clicked()
                            {
                                actions.push(SettingsAction::ResetShortcut(id.clone()));
                            }
                        } else {
                            ui.button(shown_binding.as_str())
                                .small()
                                .disabled(true)
                                .tooltip(tr0("ui.runtime.212"));
                        }
                    });
                    if recording {
                        if let Some(error) = &state.recording_error {
                            ui.row()
                                .w_fill()
                                .px(16)
                                .pb(10)
                                .children(|ui| note(ui, error));
                        }
                    } else if editing {
                        if let Some(error) = &state.error {
                            ui.row()
                                .w_fill()
                                .px(16)
                                .pb(10)
                                .children(|ui| note(ui, error));
                        }
                    }
                }
            });
        });
        start = end;
    }
}

// ---------- 关于页 ----------

const REPO_URL: &str = "https://github.com/LevantLaw/Finder-Rust";

/// 关于页顶部的应用 logo，只解码一次。
static APP_LOGO: std::sync::LazyLock<Option<cpui::Bitmap>> = std::sync::LazyLock::new(|| {
    cpui::Bitmap::from_png(include_bytes!("../assets/app-icon/128x128.png")).ok()
});

/// 关于页专属头部：左侧返回按钮。
fn render_about_header(ui: &mut Ui<'_>, actions: &mut Vec<SettingsAction>) {
    ui.row().w_fill().items_center().gap(8).children(|ui| {
        let back_icon = crate::icons::glyph_for(ui, "back", ui.theme().font_size_sm + 2.0);
        if ui
            .button(tr0("settings.about.back"))
            .small()
            .ghost()
            .icon(back_icon)
            .clicked()
        {
            actions.push(SettingsAction::AboutBack);
        }
    });
}

/// 更新状态的一句话说明，显示在版本号下方；检测到新版本时用强调色。
fn update_conclusion(update: &crate::state::UpdateView) -> (String, bool) {
    use crate::state::UpdatePhase;
    match update.phase {
        UpdatePhase::Idle => (tr0("settings.about.update_idle"), false),
        UpdatePhase::Checking => (tr0("ui.695"), false),
        UpdatePhase::UpToDate => (tr0("ui.685"), false),
        UpdatePhase::Available => (tr("ui.687", std::slice::from_ref(&update.version)), true),
        UpdatePhase::Downloading => (download_progress_text(update.progress), true),
        UpdatePhase::Downloaded => (tr0("settings.update.ready_hint"), true),
        UpdatePhase::Failed => (tr0("settings.update.failed"), false),
    }
}

/// 下载中的进度说明：百分比、预计剩余时间；总量未知时只显示已下载大小。
fn download_progress_text(progress: Option<crate::logic::update::DownloadProgress>) -> String {
    use crate::logic::update::download_percent;
    let Some(progress) = progress else {
        return tr0("settings.update.progress_starting");
    };
    let Some(percent) = download_percent(progress.downloaded, progress.total) else {
        let size = crate::logic::format::format_size(progress.downloaded as f64);
        return tr("settings.update.progress_size", &[size]);
    };
    let percent = percent.to_string();
    match progress.eta_secs {
        Some(secs) if secs < 60 => tr("settings.update.progress_eta", &[percent, secs.to_string()]),
        Some(secs) => tr(
            "settings.update.progress_eta_minutes",
            &[percent, secs.div_ceil(60).to_string()],
        ),
        None => tr("settings.update.progress", &[percent]),
    }
}

/// 更新日志区的标题和正文：发现新版本时展示新版本说明，否则展示当前已安装版本的更新日志。
fn release_notes(update: &crate::state::UpdateView, current: &str) -> (String, String) {
    use crate::state::UpdatePhase;
    if update.phase == UpdatePhase::Available {
        let title = tr("ui.693", std::slice::from_ref(&update.version));
        let notes = update.notes.trim();
        let body = if notes.is_empty() {
            tr0("ui.692")
        } else {
            crate::logic::update::plain_notes(notes)
        };
        return (title, body);
    }
    let title = tr("ui.693", &[current.to_string()]);
    let body =
        crate::logic::update::changelog_for_version(crate::logic::update::CHANGELOG, current)
            .map(|text| crate::logic::update::plain_notes(&text))
            .unwrap_or_else(|| tr0("ui.691"));
    (title, body)
}

fn render_about(
    ui: &mut Ui<'_>,
    d: &mut crate::state::AboutData,
    update: &mut crate::state::UpdateView,
    notes_open: &mut bool,
    migration: &mut MigrationState,
    actions: &mut Vec<SettingsAction>,
) {
    // 顶部：logo、应用名、版本号与更新按钮。
    ui.row().w_fill().items_center().gap(16).children(|ui| {
        if let Some(logo) = APP_LOGO.as_ref() {
            ui.image(logo).size(72.0, 72.0).alt("Finder-Rust");
        }
        ui.column().gap(4).children(|ui| {
            ui.heading("Finder-Rust");
            ui.row().items_center().gap(8).children(|ui| {
                ui.text(tr(
                    "settings.version",
                    std::slice::from_ref(&d.info.app_version),
                ))
                .text_sm()
                .muted();
                render_update_control(ui, update, actions);
            });
            let (conclusion, highlight) = update_conclusion(update);
            let accent = ui.theme().accent;
            if highlight {
                ui.text(conclusion).text_sm().text_color(accent);
            } else {
                ui.text(conclusion).text_sm().muted();
            }
        });
    });

    let mut auto_check = d.auto_check;
    let mut auto_download = d.auto_download;
    section(ui, tr0("settings.about.auto_update"), |ui| {
        group(ui, |ui| {
            row(
                ui,
                tr0("settings.about.auto_check"),
                Some(&tr0("settings.about.auto_check_desc")),
                |ui| {
                    if row_switch(ui, &mut auto_check, &tr0("settings.about.auto_check")) {
                        actions.push(SettingsAction::BoolChanged {
                            key: "update_auto_check".into(),
                            value: auto_check,
                        });
                    }
                },
            );
            ui.separator();
            row(
                ui,
                tr0("settings.about.auto_download"),
                Some(&tr0("settings.about.auto_download_desc")),
                |ui| {
                    if row_switch(ui, &mut auto_download, &tr0("settings.about.auto_download")) {
                        actions.push(SettingsAction::BoolChanged {
                            key: "update_auto_download".into(),
                            value: auto_download,
                        });
                    }
                },
            );
        });
    });

    section(ui, tr0("settings.about.links"), |ui| {
        group(ui, |ui| {
            row(ui, tr0("p2.about.repo"), Some(REPO_URL), |ui| {
                let icon =
                    crate::icons::glyph_for(ui, "arrow-up-right", ui.theme().font_size_sm + 2.0);
                if ui
                    .button(REPO_URL)
                    .icon(icon)
                    .link()
                    .small()
                    .icon_only()
                    .tooltip(REPO_URL)
                    .clicked()
                {
                    actions.push(SettingsAction::OpenGithub);
                }
            });
            ui.separator();
            // 设置、搜索、标签三个数据库都在同一个应用数据目录里：合并成一项，右侧直达目录。
            let data_dir = data_directory(&d.info.db_path);
            row(ui, tr0("settings.about.data"), data_dir.as_deref(), |ui| {
                let icon = crate::icons::glyph_for(ui, "locate", ui.theme().font_size_sm + 2.0);
                if ui
                    .button(tr0("home.action.openPath"))
                    .icon(icon)
                    .small()
                    .ghost()
                    .icon_only()
                    .tooltip(tr0("home.action.openPath"))
                    .clicked()
                {
                    actions.push(SettingsAction::OpenDataDir);
                }
            });
            ui.separator();
            row(ui, tr0("settings.about.release_notes"), None, |ui| {
                let label = if *notes_open {
                    tr0("settings.about.collapse")
                } else {
                    tr0("settings.about.view")
                };
                if ui.button(label).link().small().clicked() {
                    actions.push(SettingsAction::ToggleAboutNotes);
                }
            });
            if *notes_open {
                let (title, body) = release_notes(update, &d.info.app_version);
                ui.separator();
                ui.column().w_fill().gap(4).px(12).py(8).children(|ui| {
                    ui.text(title).text_sm().font_semibold();
                    ui.text(body).text_sm().selectable();
                });
            }
        });
    });
    if let Some(error) = update.error.as_deref() {
        note(ui, error);
    }

    let has_migration = migration.error.is_some()
        || migration.notice.is_some()
        || migration.busy
        || migration.status.as_ref().is_some_and(|s| {
            s.needs_migration
                || s.migrated
                || s.rolled_back
                || !s.migrated_keys.is_empty()
                || s.backup_path.is_some()
        });
    if has_migration {
        let mut migration_actions: Vec<MigrationAction> = Vec::new();
        crate::migration_ui::render(ui, migration, &mut migration_actions);
        for action in migration_actions {
            actions.push(SettingsAction::Migration(action));
        }
    }
}

/// 数据库文件所在的用户数据目录（显示为 `~/...` 的短路径）。
fn data_directory(db_path: &str) -> Option<String> {
    let parent = std::path::Path::new(db_path).parent()?;
    let text = parent.to_string_lossy().into_owned();
    Some(crate::logic::path::display_path(
        &text,
        std::env::var("HOME").ok().as_deref(),
    ))
}

/// 版本号右侧的更新控件：按钮随检查/下载阶段变化。
fn render_update_control(
    ui: &mut Ui<'_>,
    update: &mut crate::state::UpdateView,
    actions: &mut Vec<SettingsAction>,
) {
    use crate::state::UpdatePhase;
    match update.phase {
        UpdatePhase::Idle | UpdatePhase::UpToDate => {
            if ui.button(tr0("settings.update.check")).small().clicked() {
                actions.push(SettingsAction::CheckUpdate);
            }
        }
        UpdatePhase::Checking => {
            ui.spinner();
        }
        UpdatePhase::Available => {
            if ui.button(tr0("ui.696")).small().primary().clicked() {
                actions.push(SettingsAction::StartUpdateDownload);
            }
        }
        UpdatePhase::Downloading => {
            ui.spinner();
        }
        UpdatePhase::Downloaded => {
            if ui
                .button(tr0("settings.update.restart_confirm"))
                .small()
                .primary()
                .clicked()
            {
                actions.push(SettingsAction::RestartToUpdateRequested);
            }
        }
        UpdatePhase::Failed => {
            if ui.button(tr0("ui.697")).small().clicked() {
                actions.push(SettingsAction::RetryUpdate);
            }
        }
    }
}

/// 快捷键定义表里可编辑项的默认绑定（测试与占位用）。
pub fn default_bindings() -> Vec<(&'static str, &'static str)> {
    SHORTCUT_DEFINITIONS
        .iter()
        .filter(|d| d.editable)
        .map(|d| (d.id, d.default_binding))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_bindings_are_unique() {
        let mut seen = std::collections::BTreeSet::new();
        let bindings = default_bindings();
        assert!(!bindings.is_empty());
        for binding in &bindings {
            assert!(seen.insert(*binding), "重复默认绑定: {binding:?}");
        }
    }
}
