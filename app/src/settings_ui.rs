//! 设置窗口：左侧十页导航与十个设置页的渲染，以及快捷键录制控件和冲突确认对话框。
//!
//! 渲染只往 `SettingsAction` 里记录请求，不直接改应用状态；录制按键的捕获在 `app.rs` 里完成。

use cpui::{Side, Sizing, Ui};

use crate::i18n::{tr, tr0};
use crate::logic::settings_model::{
    FONT_FAMILY_OPTIONS, MAX_ICON_LABEL_SIZE, MAX_UI_FONT_SIZE, MIN_ICON_LABEL_SIZE,
    MIN_UI_FONT_SIZE,
};
use crate::logic::shortcuts::{format_binding_display, SHORTCUT_DEFINITIONS};
use crate::state::{
    GeneralData, MigrationAction, MigrationState, SandboxAction, SandboxState, SettingsAction,
    SettingsAlert, SettingsPage, SettingsPageData, SettingsState, ShortcutConflict,
    SIDEBAR_AI_ITEMS,
};

/// 设置窗口对话框的 CPUI 键。
pub const SETTINGS_DIALOG_KEY: &str = "finder-settings";
/// 设置页确认框的 CPUI 键。
pub const ALERT_DIALOG_KEY: &str = "settings-alert";
/// 快捷键冲突确认框的 CPUI 键。
pub const CONFLICT_DIALOG_KEY: &str = "shortcut-conflict";

/// 设置面板宽度：原版设置窗口约 1080 宽，右侧面板取 880，内容区留出约 620。
const SHEET_WIDTH: f32 = 880.0;
/// 左侧导航栏宽度（原版 216）。
const NAV_WIDTH: f32 = 200.0;
/// 表单行右侧控件的常用宽度（原版下拉 148–220）。
const CONTROL_WIDTH: f32 = 180.0;

/// 分区标题：小号半粗次要色，对应原版 `.settings-section-title`。
fn section_title(ui: &mut Ui<'_>, text: impl std::fmt::Display) {
    ui.text(text).text_sm().font_semibold().muted();
}

/// 一个分区：标题在上，控件组卡片在下。
fn section(ui: &mut Ui<'_>, title: impl std::fmt::Display, children: impl FnOnce(&mut Ui<'_>)) {
    ui.column().w_fill().gap(8).children(|ui| {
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

/// 表单行：左侧标签与说明，右侧控件，对应原版 `.settings-row`。
fn row(
    ui: &mut Ui<'_>,
    label: impl std::fmt::Display,
    description: Option<&str>,
    control: impl FnOnce(&mut Ui<'_>),
) {
    ui.row()
        .w_fill()
        .items_center()
        .gap(16)
        .px(16)
        .py(12)
        .children(|ui| {
            ui.column().w_fill().gap(2).children(|ui| {
                ui.text(label);
                if let Some(description) = description {
                    ui.text(description).text_sm().muted();
                }
            });
            ui.row().items_center().gap(8).children(control);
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
    sandbox: &mut SandboxState,
    sandbox_actions: &mut Vec<SandboxAction>,
) -> Vec<SettingsAction> {
    let mut actions: Vec<SettingsAction> = Vec::new();
    // 录制中 Escape 用于取消录制，不关闭设置窗口或确认框；确认框自己处理 Escape。
    let recording = state.recording.is_some();
    let escape_guarded = recording
        || state.conflict.is_some()
        || state.alert.is_some()
        || sandbox.confirm_revoke.is_some();
    if recording {
        ui.take_key(cpui::Key::Escape);
    }

    ui.sheet(key)
        .title(tr0("p2.settings.title"))
        .side(Side::Right)
        .size(SHEET_WIDTH)
        .children(|ui| {
            let theme = ui.theme();
            ui.row().w_fill().h_fill().gap(20).children(|ui| {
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
                    ui.heading(tr0(state.page.title_key()));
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
                            ui.column().w_fill().gap(20).pb(8).children(|ui| {
                                if let Some(data) = state.data.take() {
                                    let data = render_page(
                                        ui,
                                        state,
                                        data,
                                        focus_pending,
                                        migration,
                                        sandbox,
                                        sandbox_actions,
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
    crate::sandbox_ui::render_dialogs(ui, sandbox, sandbox_actions);
    let mut migration_actions = Vec::new();
    crate::migration_ui::render_dialog(ui, migration, &mut migration_actions);
    for action in migration_actions {
        actions.push(SettingsAction::Migration(action));
    }

    actions
}

#[allow(clippy::too_many_arguments)]
fn render_page(
    ui: &mut Ui<'_>,
    state: &mut SettingsState,
    mut data: SettingsPageData,
    focus_pending: &mut Option<String>,
    migration: &mut MigrationState,
    sandbox: &mut SandboxState,
    sandbox_actions: &mut Vec<SandboxAction>,
    actions: &mut Vec<SettingsAction>,
) -> SettingsPageData {
    match &mut data {
        SettingsPageData::General(d) => render_general(ui, d, sandbox, sandbox_actions, actions),
        SettingsPageData::Appearance(d) => render_appearance(ui, d, actions),
        SettingsPageData::Display(d) => render_display(ui, d, actions),
        SettingsPageData::Sidebar(d) => render_sidebar(ui, state, d, actions),
        SettingsPageData::Files(d) => render_files(ui, d, actions),
        SettingsPageData::Search(d) => render_search(ui, d, actions),
        SettingsPageData::OpenWith(d) => render_open_with(ui, d, actions),
        SettingsPageData::Integrations(d) => render_integrations(ui, d, actions),
        SettingsPageData::Shortcuts(d) => render_shortcuts(ui, state, d, focus_pending, actions),
        SettingsPageData::About(d) => render_about(ui, d, migration, actions),
    }
    data
}

fn render_alert(ui: &mut Ui<'_>, state: &mut SettingsState, actions: &mut Vec<SettingsAction>) {
    let Some(alert) = state.alert else {
        return;
    };
    ui.open_dialog(ALERT_DIALOG_KEY);
    let (title, description, confirm, danger) = match alert {
        SettingsAlert::ClearIndex => (
            tr0("settings.search_locations"),
            tr0("settings.search_locations"),
            tr0("ui.070"),
            true,
        ),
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
                SettingsAlert::ClearIndex => SettingsAction::ClearIndexConfirmed,
                SettingsAlert::ResetAllShortcuts => SettingsAction::ResetAllConfirmed,
                SettingsAlert::PhotoLocationConfirm => SettingsAction::PhotoLocationConfirmed,
            });
        } else {
            actions.push(match alert {
                SettingsAlert::ClearIndex => SettingsAction::ClearIndexCancelled,
                SettingsAlert::ResetAllShortcuts => SettingsAction::ResetAllCancelled,
                SettingsAlert::PhotoLocationConfirm => SettingsAction::PhotoLocationCancelled,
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

fn render_general(
    ui: &mut Ui<'_>,
    d: &mut GeneralData,
    sandbox: &mut SandboxState,
    sandbox_actions: &mut Vec<SandboxAction>,
    actions: &mut Vec<SettingsAction>,
) {
    let languages: Vec<(String, String)> = vec![
        ("system".into(), tr0("settings.system")),
        ("zh-CN".into(), "简体中文".into()),
        ("zh-Hant".into(), "繁體中文".into()),
        ("en".into(), "English".into()),
        ("fr".into(), "Français".into()),
    ];
    let mut language = d.language.clone();
    let mut hide = d.hide_status_bar_icon;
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

    crate::sandbox_ui::render(ui, sandbox, sandbox_actions);

    section(ui, tr0("storage.section"), |ui| {
        group(ui, |ui| {
            row(
                ui,
                tr0("storage.database"),
                Some(d.db_status.as_str()),
                |ui| {
                    if ui
                        .button(tr0("storage.optimize.button"))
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
            if ui.button(tr0("p2.appearance.apply")).primary().clicked() {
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
            ui.separator();
            row(ui, tr0("settings.font-ui-size"), Some(&unit_hint), |ui| {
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
            row(ui, tr0("settings.font-icon-size"), Some(&unit_hint), |ui| {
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
        if d.restart_hint {
            note(ui, &tr0("settings.font-family-restart"));
        }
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
            row(ui, tr0("ui.763"), None, |ui| {
                if ui
                    .select(&mut view_mode, &view_mode_options(&view_modes))
                    .w(CONTROL_WIDTH)
                    .aria_label(tr0("ui.763"))
                    .changed()
                {
                    actions.push(SettingsAction::StringChanged {
                        key: "ViewMode".into(),
                        value: view_mode.clone(),
                    });
                }
            });
            ui.separator();
            row(ui, tr0("ui.764"), None, |ui| {
                if ui
                    .select(&mut sort_field, &sort_fields)
                    .w(CONTROL_WIDTH)
                    .aria_label(tr0("ui.018"))
                    .changed()
                {
                    actions.push(SettingsAction::StringChanged {
                        key: "SortField".into(),
                        value: sort_field.clone(),
                    });
                }
                let dirs = [(true, tr0("ui.008")), (false, tr0("ui.009"))];
                if ui
                    .select(&mut ascending, &dirs)
                    .w(110)
                    .aria_label(tr0("settings.sort-direction"))
                    .changed()
                {
                    actions.push(SettingsAction::StringChanged {
                        key: "SortAscending".into(),
                        value: ascending.to_string(),
                    });
                }
            });
            ui.separator();
            row(ui, tr0("ui.765"), None, |ui| {
                if ui
                    .select(&mut group_field, &group_fields)
                    .w(CONTROL_WIDTH)
                    .aria_label(tr0("ui.765"))
                    .changed()
                {
                    actions.push(SettingsAction::StringChanged {
                        key: "GroupField".into(),
                        value: group_field.clone(),
                    });
                }
            });
            ui.separator();
            row(ui, tr0("ui.016"), None, |ui| {
                if ui
                    .select(&mut priority, &priorities)
                    .w(CONTROL_WIDTH)
                    .aria_label(tr0("ui.016"))
                    .changed()
                {
                    actions.push(SettingsAction::StringChanged {
                        key: "SortPriority".into(),
                        value: priority.clone(),
                    });
                }
            });
            ui.separator();
            row(ui, tr0("ui.766"), None, |ui| {
                if ui
                    .select(&mut pane_layout, &layouts)
                    .w(CONTROL_WIDTH)
                    .aria_label(tr0("ui.766"))
                    .changed()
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
                if ui.button(tr0("ui.768")).clicked() {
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

    let mut master = d
        .thumbnails
        .get(crate::logic::thumbnail::ThumbnailSettingKey::Master);
    section(ui, tr0("settings.document-thumbnails"), |ui| {
        group(ui, |ui| {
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
            for key in crate::logic::thumbnail::THUMBNAIL_SETTING_KEYS {
                if key == crate::logic::thumbnail::ThumbnailSettingKey::Master {
                    continue;
                }
                let Some(label_key) = thumbnail_label_key(key) else {
                    continue;
                };
                let mut value = d.thumbnails.get(key);
                ui.separator();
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
                if ui.button(tr0("sidebar.groups.add")).clicked() {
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
                    if ui.button(tr0("settings.choose_folder")).clicked() {
                        actions.push(SettingsAction::AddGroupPath(id.clone()));
                    }
                    if ui.button(tr0("sidebar.groups.delete")).ghost().clicked() {
                        actions.push(SettingsAction::DeleteGroup(id.clone()));
                    }
                });
                for path in &group.paths {
                    row(ui, path.as_str(), None, |ui| {
                        if ui.button(tr0("settings.remove")).ghost().clicked() {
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
                    .slider(&mut value, 1..=4)
                    .step(1)
                    .aria_label(tr0("tasks.concurrency"))
                    .changed()
                {
                    actions.push(SettingsAction::ConcurrencyChanged(value));
                }
                ui.text(value.to_string()).text_sm();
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
                    if ui.button(tr0("settings.remove")).ghost().clicked() {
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
                    if ui.button(tr0("ui.231")).clicked() {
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
    section(ui, tr0("ui.190"), |ui| {
        group(ui, |ui| {
            ui.column().w_fill().gap(8).px(16).py(12).children(|ui| {
                ui.text(tr0("ui.240")).text_sm().muted();
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    if ui
                        .text_input(&mut d.folder_draft)
                        .placeholder(tr0("ui.232"))
                        .aria_label(tr0("ui.232"))
                        .w_fill()
                        .response()
                        .changed()
                    {
                        actions.push(SettingsAction::SearchFolderDraftChanged(
                            d.folder_draft.clone(),
                        ));
                    }
                    if ui.button(tr0("ui.229")).clicked() {
                        actions.push(SettingsAction::AddSearchFolder);
                    }
                    if ui.button(tr0("settings.choose_folder")).clicked() {
                        actions.push(SettingsAction::ChooseSearchFolder);
                    }
                });
            });
            if d.custom_folders.is_empty() {
                ui.separator();
                ui.row().w_fill().px(16).py(12).children(|ui| {
                    note(ui, &tr0("ui.170"));
                });
            }
            for folder in &d.custom_folders {
                ui.separator();
                row(ui, folder.as_str(), None, |ui| {
                    if ui.button(tr0("ui.239")).ghost().clicked() {
                        actions.push(SettingsAction::RemoveSearchFolder(folder.clone()));
                    }
                });
            }
        });
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            if d.scanning || d.busy {
                ui.spinner();
            }
            if !d.index_status.is_empty() {
                ui.text(d.index_status.as_str())
                    .text_sm()
                    .muted()
                    .truncate();
            }
            ui.spacer();
            if ui.button(tr0("search.index")).disabled(d.busy).clicked() {
                actions.push(SettingsAction::BuildIndex);
            }
            if ui.button(tr0("ui.068")).danger().disabled(d.busy).clicked() {
                actions.push(SettingsAction::ClearIndex);
            }
        });
        if let Some(message) = &d.message {
            note(ui, message);
        }
    });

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
                let mut options: Vec<(String, String)> = Vec::new();
                for candidate in &candidates {
                    options.push((candidate.bundle_id.clone(), candidate.name.clone()));
                }
                let mut selected = d.default_apps.get(extension).cloned().unwrap_or_default();
                let label = format!(".{extension}");
                row(ui, label.clone(), None, |ui| {
                    if options.is_empty() {
                        ui.text(tr0("ui.676")).text_sm().muted();
                    } else if ui
                        .select(&mut selected, &options)
                        .w(CONTROL_WIDTH)
                        .aria_label(label.clone())
                        .changed()
                    {
                        actions.push(SettingsAction::SetDefaultApp {
                            extension: extension.to_owned(),
                            bundle_id: selected.clone(),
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
                    if ui.button(tr0("ui.754")).disabled(ext.is_empty()).clicked() {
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
                    if ui.button(tr0("ui.755")).clicked() {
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
                            if ui.button(tr0("ui.754")).clicked() {
                                actions.push(SettingsAction::ChooseOtherApp(bundle_id.clone()));
                            }
                        });
                    }
                    if ui.button(tr0("settings.cancel")).ghost().clicked() {
                        actions.push(SettingsAction::CloseOtherApps);
                    }
                });
            });
        }
    });
}

// ---------- 集成页 ----------

fn render_integrations(
    ui: &mut Ui<'_>,
    d: &mut crate::state::IntegrationsData,
    actions: &mut Vec<SettingsAction>,
) {
    let mut file_delivery = d.file_delivery_enabled;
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
        });
    });

    let mut ai = d.ai_analysis_enabled;
    section(ui, tr0("settings.ai_analysis.section"), |ui| {
        group(ui, |ui| {
            row(ui, tr0("settings.ai_analysis"), None, |ui| {
                if row_switch(ui, &mut ai, &tr0("settings.ai_analysis")) {
                    actions.push(SettingsAction::BoolChanged {
                        key: "ai_analysis_enabled".into(),
                        value: ai,
                    });
                }
            });
        });
        if !d.ai_stats.is_empty() {
            note(ui, d.ai_stats.as_str());
        }
    });

    let mut enabled = d.localsend.enabled;
    let status = if d.localsend.running {
        tr(
            "p2.localsend.receiving",
            &[d.localsend.listening_port.to_string()],
        )
    } else {
        tr0("p2.localsend.notRunning")
    };
    section(ui, tr0("settings.localsend"), |ui| {
        group(ui, |ui| {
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
            ui.separator();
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
                if ui.button(tr0("p2.localsend.saveAlias")).clicked() {
                    actions.push(SettingsAction::LocalSendAliasCommit);
                }
            });
            ui.separator();
            row(ui, tr0("ui.182"), None, |ui| {
                ui.text(d.receive_dir.as_str()).text_sm().muted().truncate();
                if ui.button(tr0("ui.361")).clicked() {
                    actions.push(SettingsAction::ChooseReceiveDir);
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
                        .button(if d.localsend.running {
                            tr0("p2.localsend.stopReceiving")
                        } else {
                            tr0("p2.localsend.startReceiving")
                        })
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
        if let Some(error) = &d.localsend.last_error {
            note(ui, error);
        }
        if let Some(error) = &d.error {
            note(ui, error);
        }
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
    let mut last_group = "";
    let mut first = true;
    group(ui, |ui| {
        for item in &state.shortcuts {
            if item.group != last_group {
                last_group = item.group.as_str();
                if !first {
                    ui.separator();
                }
                ui.row().w_fill().px(16).pt(12).pb(4).children(|ui| {
                    section_title(ui, item.group.as_str());
                });
            } else if !first {
                ui.separator();
            }
            first = false;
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
                    let button = ui.button(shown_binding.as_str());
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
                        && ui.button(tr0("settings.save")).primary().clicked()
                    {
                        actions.push(SettingsAction::SaveShortcut(id.clone()));
                    }
                    if (recording || (editing && draft.is_some()))
                        && ui.button(tr0("settings.cancel")).ghost().clicked()
                    {
                        actions.push(SettingsAction::CancelRecording);
                    }
                    if (item.binding != item.default_binding || editing || recording)
                        && ui
                            .button(tr0("ui.runtime.135"))
                            .ghost()
                            .tooltip(tr("ui.runtime.133", std::slice::from_ref(&item.label)))
                            .clicked()
                    {
                        actions.push(SettingsAction::ResetShortcut(id.clone()));
                    }
                } else {
                    ui.button(shown_binding.as_str())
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
}

// ---------- 关于页 ----------

fn render_about(
    ui: &mut Ui<'_>,
    d: &mut crate::state::AboutData,
    migration: &mut MigrationState,
    actions: &mut Vec<SettingsAction>,
) {
    section(
        ui,
        tr(
            "settings.version",
            std::slice::from_ref(&d.info.app_version),
        ),
        |ui| {
            group(ui, |ui| {
                let mut first = true;
                for (label_key, value) in [
                    ("p2.about.settingsDb", d.info.db_path.as_str()),
                    ("p2.about.searchDb", d.info.search_db_path.as_str()),
                    ("p2.about.tagsDb", d.info.tags_db_path.as_str()),
                ] {
                    if !first {
                        ui.separator();
                    }
                    first = false;
                    row(ui, tr0(label_key), None, |ui| {
                        ui.text(value).text_sm().mono().truncate().selectable();
                    });
                }
            });
        },
    );

    ui.separator();
    let mut migration_actions: Vec<MigrationAction> = Vec::new();
    crate::migration_ui::render(ui, migration, &mut migration_actions);
    for action in migration_actions {
        actions.push(SettingsAction::Migration(action));
    }

    section(ui, tr0("settings.feedback.title"), |ui| {
        note(ui, &tr0("settings.feedback.subtitle"));
        let mut redact = d.redact;
        let mut logs = d.include_logs;
        let mut report = d.report.clone();
        group(ui, |ui| {
            row(ui, tr0("settings.feedback.redact_names"), None, |ui| {
                if row_switch(ui, &mut redact, &tr0("settings.feedback.redact_names")) {
                    actions.push(SettingsAction::ReportRedactToggle(redact));
                }
            });
            ui.separator();
            row(ui, tr0("settings.feedback.include_logs"), None, |ui| {
                if row_switch(ui, &mut logs, &tr0("settings.feedback.include_logs")) {
                    actions.push(SettingsAction::ReportIncludeLogsToggle(logs));
                }
            });
            ui.separator();
            ui.column().w_fill().gap(8).px(16).py(12).children(|ui| {
                ui.textarea(&mut report).mono().read_only();
                ui.row().gap(6).children(|ui| {
                    if ui.button(tr0("settings.feedback.refresh")).clicked() {
                        actions.push(SettingsAction::RefreshReport);
                    }
                    if ui.button(tr0("settings.feedback.copy")).clicked() {
                        actions.push(SettingsAction::CopyReport);
                    }
                    if ui.button(tr0("settings.feedback.github_submit")).clicked() {
                        actions.push(SettingsAction::OpenGithub);
                    }
                });
                if let Some(notice) = &d.notice {
                    note(ui, notice);
                }
            });
        });
        ui.row().w_fill().gap(6).children(|ui| {
            if ui.button(tr0("settings.feedback.github")).ghost().clicked() {
                actions.push(SettingsAction::OpenFeedback);
            }
            if ui.button(tr0("settings.review")).ghost().clicked() {
                actions.push(SettingsAction::OpenGithub);
            }
        });
    });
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
