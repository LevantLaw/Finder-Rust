//! 主页（「最近使用」）渲染：搜索框与最近打开的路径、最近打开的文件、最近的下载三类分组。
//!
//! 渲染闭包只把交互记进 `Vec<HomeAction>`，服务调用与状态变化在
//! `FinderApp::handle_home_action` 与 `pump` 里处理。

use cpui::Ui;

use crate::i18n::tr0;
use crate::logic::home::{basename, format_parent_path, is_downloads_path};
use crate::logic::path::{display_path, HOME_PATH, TRASH_PATH};
use crate::state::{HomeAction, HomeState};

/// 主页渲染需要的窗口侧只读数据。
pub struct HomeView<'a> {
    pub home_dir: &'a str,
    pub recent: &'a [String],
    pub recent_files: &'a [String],
}

pub fn render(
    ui: &mut Ui<'_>,
    home: &mut HomeState,
    view: &HomeView<'_>,
    actions: &mut Vec<HomeAction>,
) {
    ui.scroll().fill().w_fill().children(|ui| {
        ui.column().w_fill().p(16).gap(12).children(|ui| {
            render_top_row(ui, home, actions);

            if !home.query.trim().is_empty() && !home.search_hits.is_empty() {
                ui.column().w_fill().gap(4).children(|ui| {
                    for hit in home.search_hits.clone() {
                        ui.row().w_fill().gap(8).items_center().children(|ui| {
                            if ui.button(hit.name.clone()).small().ghost().clicked() {
                                actions.push(HomeAction::OpenSearchHit(hit.clone()));
                            }
                            ui.text(format_parent_path(&hit.path, Some(view.home_dir)))
                                .text_sm()
                                .muted();
                        });
                    }
                });
            }

            render_recent_paths(ui, view, actions);
            render_recent_files(ui, view, actions);
            render_recent_downloads(ui, view, actions);
        });
    });
}

fn render_top_row(ui: &mut Ui<'_>, home: &mut HomeState, actions: &mut Vec<HomeAction>) {
    let icon = crate::icons::glyph_for(ui, "stopwatch", ui.theme().font_size + 4.0);
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        crate::icons::show_icon_decorative(ui, &icon, ui.theme().font_size + 4.0);
        ui.text(tr0("sidebar.workbench")).font_semibold();
        ui.row().w_fill().children(|ui| {
            let resp = ui
                .text_input(&mut home.query)
                .aria_label(tr0("home.search.placeholder"))
                .placeholder(tr0("home.search.placeholder"))
                .clearable()
                .w_fill()
                .response();
            if resp.changed() {
                actions.push(HomeAction::SearchChanged);
            }
            if resp.submitted() {
                if let Some(hit) = home.search_hits.first().cloned() {
                    actions.push(HomeAction::OpenSearchHit(hit));
                }
            }
        });
    });
}

fn open_path_button(ui: &mut Ui<'_>) -> cpui::Response {
    let icon = crate::icons::glyph_for(ui, "locate", ui.theme().font_size_sm + 2.0);
    ui.button(tr0("home.action.openPath"))
        .icon(icon)
        .small()
        .ghost()
        .icon_only()
        .tooltip(tr0("home.action.openPath"))
        .response()
}

fn render_group(ui: &mut Ui<'_>, title: String, empty: bool, rows: impl FnOnce(&mut Ui<'_>)) {
    ui.column().w_fill().gap(6).children(|ui| {
        ui.text(title).text_sm().font_semibold().muted();
        if empty {
            ui.text(tr0("home.recentEmpty")).text_sm().muted();
            return;
        }
        let theme = ui.theme();
        ui.column()
            .w_fill()
            .gap(0)
            .bg(theme.surface)
            .border(1, theme.border)
            .rounded_lg()
            .children(rows);
    });
}

fn render_recent_paths(ui: &mut Ui<'_>, view: &HomeView<'_>, actions: &mut Vec<HomeAction>) {
    let paths: Vec<&String> = view
        .recent
        .iter()
        .filter(|path| path.as_str() != HOME_PATH && path.as_str() != TRASH_PATH)
        .take(5)
        .collect();
    let empty = paths.is_empty();
    render_group(ui, tr0("home.recentPaths"), empty, |ui| {
        for (index, path) in paths.iter().enumerate() {
            if index > 0 {
                ui.separator();
            }
            let label = display_path(path, Some(view.home_dir));
            let icon_name = if path.as_str() == view.home_dir {
                "home"
            } else {
                "folder"
            };
            ui.row()
                .w_fill()
                .gap(4)
                .items_center()
                .pr(8)
                .children(|ui| {
                    let icon = crate::icons::glyph_for(ui, icon_name, ui.theme().font_size + 3.0);
                    let mut current: Option<String> = None;
                    let clicked = ui
                        .sidebar_item(&mut current, Some((*path).clone()), label)
                        .icon(icon)
                        .response()
                        .clicked();
                    if clicked {
                        actions.push(HomeAction::Navigate((*path).clone()));
                    }
                    if open_path_button(ui).clicked() {
                        actions.push(HomeAction::Navigate((*path).clone()));
                    }
                });
        }
    });
}

fn render_recent_files(ui: &mut Ui<'_>, view: &HomeView<'_>, actions: &mut Vec<HomeAction>) {
    let files: Vec<&String> = view.recent_files.iter().take(5).collect();
    render_recent_file_group(ui, tr0("home.recentFiles"), &files, actions);
}

fn render_recent_downloads(ui: &mut Ui<'_>, view: &HomeView<'_>, actions: &mut Vec<HomeAction>) {
    let downloads: Vec<&String> = view
        .recent_files
        .iter()
        .filter(|path| is_downloads_path(path))
        .take(5)
        .collect();
    render_recent_file_group(ui, tr0("home.recentDownloads"), &downloads, actions);
}

fn render_recent_file_group(
    ui: &mut Ui<'_>,
    title: String,
    items: &[&String],
    actions: &mut Vec<HomeAction>,
) {
    let empty = items.is_empty();
    render_group(ui, title, empty, |ui| {
        for (index, path) in items.iter().enumerate() {
            if index > 0 {
                ui.separator();
            }
            ui.row()
                .w_fill()
                .gap(4)
                .items_center()
                .pr(8)
                .children(|ui| {
                    let icon = crate::icons::glyph_for(ui, "file-text", ui.theme().font_size + 3.0);
                    let mut current: Option<String> = None;
                    let clicked = ui
                        .sidebar_item(&mut current, Some((**path).clone()), basename(path))
                        .icon(icon)
                        .response()
                        .clicked();
                    if clicked {
                        actions.push(HomeAction::OpenFile((**path).clone()));
                    }
                    if open_path_button(ui).clicked() {
                        let parent = crate::logic::home::parent_directory(path);
                        actions.push(HomeAction::Navigate(parent));
                    }
                });
        }
    });
}
