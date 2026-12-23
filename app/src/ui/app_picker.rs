//! 「打开方式」下拉框的共用构建：设置页默认应用、简介页默认应用，以及右键「打开方式」子菜单。
//!
//! 三处统一用比常规控件小一档的宽度、高度与字号；触发按钮保持 ComboBox 角色，
//! 候选条目保持 ListBoxOption 角色，无障碍名由调用方传入（设置页用扩展名，简介页用行标签）。

use super::*;

/// 打开方式触发按钮与下拉面板的宽度：比设置页常规控件（180）小一档。
pub(crate) const PICKER_WIDTH: f32 = 156.0;

/// 打开方式菜单的紧凑主题：行高降到 24，字号比正文小一档。
pub(crate) fn compact_menu_theme(theme: cpui::Theme) -> cpui::Theme {
    theme
        .compact()
        .with_font_size((theme.font_size - 1.0).max(9.0))
}

/// 用户在下拉框里的选择。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PickedApp {
    /// 选中某个应用（bundle id）。
    App(String),
    /// 末尾的「其他…」，由调用方打开系统应用选择器。
    Other,
}

/// 把默认应用从候选里拆出来：它固定排在最上方，其余应用留在横线下方。
pub(crate) fn split_default<'a>(
    apps: &'a [info::AppCandidate],
    default: Option<&str>,
) -> (Option<&'a info::AppCandidate>, Vec<&'a info::AppCandidate>) {
    let default_app = default.and_then(|id| apps.iter().find(|app| app.bundle_id == id));
    let rest = apps
        .iter()
        .filter(|app| default_app.is_none_or(|d| d.bundle_id != app.bundle_id))
        .collect();
    (default_app, rest)
}

/// 打开方式下拉框：触发按钮显示当前应用的图标与名称，展开后列出候选应用。
/// 默认应用固定在最上方并标注「（默认）」，下方用横线与其他应用隔开；
/// `other` 为真时在末尾追加分隔线与「其他…」。
pub(crate) fn open_with_picker(
    ui: &mut Ui<'_>,
    label: &str,
    apps: &[info::AppCandidate],
    selected: &str,
    default: Option<&str>,
    other: bool,
) -> Option<PickedApp> {
    let shown = apps
        .iter()
        .find(|app| app.bundle_id == selected)
        .or_else(|| default.and_then(|id| apps.iter().find(|app| app.bundle_id == id)))
        .or_else(|| apps.first())?;
    let mut trigger = ui
        .button(shown.name.as_str())
        .small()
        .align_start()
        .w(PICKER_WIDTH);
    if let Some(icon) = app_icons::app_icon_source(shown.icon_base64.as_deref()) {
        trigger = trigger.icon(icon);
    }
    let trigger = trigger
        .aria_role(cpui::accesskit::Role::ComboBox)
        .aria_label(label)
        .response();
    ui.dropdown_menu(&trigger)
        .min_width(PICKER_WIDTH)
        .children(|ui| {
            let mut chosen = None;
            let theme = compact_menu_theme(ui.theme());
            let (default_app, rest) = split_default(apps, default);
            ui.with_theme(theme, |ui| {
                if let Some(app) = default_app {
                    let ic = app_icons::open_with_icon(ui, app.icon_base64.as_deref());
                    let text = tr("open-with-default", std::slice::from_ref(&app.name));
                    if ui
                        .menu_item(text)
                        .icon(ic)
                        .aria_role(cpui::accesskit::Role::ListBoxOption)
                        .clicked()
                    {
                        chosen = Some(PickedApp::App(app.bundle_id.clone()));
                    }
                    if !rest.is_empty() || other {
                        ui.menu_separator();
                    }
                }
                for app in &rest {
                    let ic = app_icons::open_with_icon(ui, app.icon_base64.as_deref());
                    if ui
                        .menu_item(app.name.as_str())
                        .icon(ic)
                        .aria_role(cpui::accesskit::Role::ListBoxOption)
                        .clicked()
                    {
                        chosen = Some(PickedApp::App(app.bundle_id.clone()));
                    }
                }
                if other {
                    if !rest.is_empty() || default_app.is_none() {
                        ui.menu_separator();
                    }
                    if ui
                        .menu_item(tr0("ui.755"))
                        .aria_role(cpui::accesskit::Role::ListBoxOption)
                        .clicked()
                    {
                        chosen = Some(PickedApp::Other);
                    }
                }
            });
            chosen
        })
        .flatten()
}
