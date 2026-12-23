//! 工具页渲染：磁盘、照片、插件三个页签。
//!
//! 渲染闭包只把交互记进 `Vec<ToolsAction>`，服务调用与状态变化在
//! `FinderApp::handle_tools_action` 与 `pump` 里处理；输入框草稿直接改 `ToolsState`。

use cpui::Ui;

use crate::i18n::{tr, tr0};
use crate::icons::glyph_for;
use crate::logic::format::format_size;
use crate::state::{plugin_command_title, ToolsAction, ToolsState, ToolsTab};

pub fn render(ui: &mut Ui<'_>, tools: &mut ToolsState, actions: &mut Vec<ToolsAction>) {
    ui.column().w_fill().h_fill().p(16).gap(12).children(|ui| {
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.heading(tr0("toolbar.more.tools"));
            ui.spacer();
            if ui.button(tr0("toolbar.refresh")).small().ghost().clicked() {
                actions.push(ToolsAction::Refresh);
            }
            if ui.button(tr0("dialog.close")).small().ghost().clicked() {
                actions.push(ToolsAction::Close);
            }
        });
        ui.tabs(
            &mut tools.tab,
            &[
                (ToolsTab::Disks, tr0("disk.list")),
                (ToolsTab::Photos, tr0("p2.tools.photos")),
                (ToolsTab::Plugins, tr0("p2.tools.plugins")),
            ],
        );
        if let Some(error) = tools.error.clone() {
            ui.alert(error);
        }
        if let Some(notice) = tools.notice.clone() {
            ui.text(notice).text_sm().muted();
        }
        ui.scroll().fill().w_fill().children(|ui| {
            ui.column().w_fill().gap(12).children(|ui| match tools.tab {
                ToolsTab::Disks => render_disks(ui, tools, actions),
                ToolsTab::Photos => render_photos(ui, tools, actions),
                ToolsTab::Plugins => render_plugins(ui, tools, actions),
            });
        });
    });
}

fn render_disks(ui: &mut Ui<'_>, tools: &ToolsState, actions: &mut Vec<ToolsAction>) {
    if tools.disks.is_empty() {
        ui.text(tr0("disk.empty")).text_sm().muted();
        return;
    }
    // 有选中卷时显示详情，否则显示概览列表。
    if let Some(path) = &tools.selected_disk {
        if let Some(disk) = tools.disks.iter().find(|disk| &disk.path == path) {
            render_disk_detail(ui, disk, actions);
            return;
        }
    }
    render_disk_overview(ui, tools, actions);
}

/// 概览：每个卷一行，名称、占用进度条与「可用 / 共」；点击进入详情。
fn render_disk_overview(ui: &mut Ui<'_>, tools: &ToolsState, actions: &mut Vec<ToolsAction>) {
    for disk in &tools.disks {
        let theme = ui.theme();
        let (_, resp) = ui
            .row()
            .w_fill()
            .px(12)
            .py(10)
            .gap(12)
            .items_center()
            .rounded_md()
            .hover(|style| style.bg(theme.muted))
            .children_with_response(|ui| {
                ui.column().w_fill().gap(4).children(|ui| {
                    ui.row().gap(6).items_center().children(|ui| {
                        ui.text(disk.name.clone()).font_bold();
                        if disk.is_external {
                            ui.text(tr0("disk.external")).text_sm().muted();
                        }
                        if disk.is_disk_image {
                            ui.text(tr0("disk.image")).text_sm().muted();
                        }
                        if disk.is_read_only {
                            ui.text(tr0("disk.read-only")).text_sm().muted();
                        }
                    });
                    ui.text(tr(
                        "disk.available.of",
                        &[
                            format_size(disk.free_bytes as f64),
                            format_size(disk.total_bytes as f64),
                        ],
                    ))
                    .text_sm()
                    .muted();
                });
                ui.row().w(140.0).children(|ui| {
                    ui.progress(disk.used_percent / 100.0);
                });
            });
        if resp.clicked() {
            actions.push(ToolsAction::SelectDisk(disk.path.clone()));
        }
        // 推出按钮放在行下方右侧，避免与「点击进入详情」抢同一片点击区。
        if disk.can_eject {
            ui.row().w_fill().justify_end().children(|ui| {
                if ui.button(tr0("disk.eject")).small().ghost().clicked() {
                    actions.push(ToolsAction::Eject(disk.path.clone()));
                }
            });
        }
        ui.separator();
    }
    ui.text(tr0("disk.apfs-shared")).text_sm().muted();
}

/// 详情：单卷的总容量/可用/空闲、进度条与技术信息；顶部可返回列表。
fn render_disk_detail(ui: &mut Ui<'_>, disk: &contracts::DiskInfo, actions: &mut Vec<ToolsAction>) {
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        let back_icon = glyph_for(ui, "back", ui.theme().font_size_sm + 2.0);
        let button = ui.button(tr0("disk.back")).small().ghost().icon(back_icon);
        if button.clicked() {
            actions.push(ToolsAction::BackToDisks);
        }
    });
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.heading(disk.name.clone());
        if disk.is_external {
            ui.text(tr0("disk.external")).text_sm().muted();
        }
        if disk.is_disk_image {
            ui.text(tr0("disk.image")).text_sm().muted();
        }
        ui.spacer();
        if disk.can_eject && ui.button(tr0("disk.eject")).small().ghost().clicked() {
            actions.push(ToolsAction::Eject(disk.path.clone()));
        }
    });
    ui.row().w_fill().children(|ui| {
        ui.progress(disk.used_percent / 100.0);
    });
    field(ui, tr0("disk.total"), &format_size(disk.total_bytes as f64));
    field(
        ui,
        tr0("disk.available"),
        &format_size(disk.free_bytes as f64),
    );
    field(
        ui,
        tr0("disk.access"),
        &tr0(if disk.is_read_only {
            "disk.read-only"
        } else {
            "disk.read-write"
        }),
    );
    field(
        ui,
        tr0("disk.connection"),
        &tr0(if disk.is_external {
            "disk.external"
        } else {
            "disk.internal"
        }),
    );
    field(ui, tr0("disk.mount-path"), &disk.path);
    if let Some(format) = &disk.format {
        field(ui, tr0("disk.format"), format);
    }
    if let Some(device) = &disk.device_identifier {
        field(ui, tr0("disk.device"), device);
    }
    if let Some(uuid) = &disk.volume_uuid {
        field(ui, tr0("disk.uuid"), uuid);
    }
    // APFS 卷的可用空间与容器内其他卷共享，不能跨卷相加——先说明再给数。
    ui.text(tr0("disk.apfs-shared")).text_sm().muted();
}

/// 详情里的一行「标签 + 值」。
fn field(ui: &mut Ui<'_>, label: String, value: &str) {
    ui.row().w_fill().py(4).gap(12).children(|ui| {
        ui.text(label).text_sm().muted().w(140.0);
        ui.text(value).text_sm().selectable();
    });
}

fn render_photos(ui: &mut Ui<'_>, tools: &mut ToolsState, actions: &mut Vec<ToolsAction>) {
    if !tools.ai_enabled {
        ui.text(tr0("p2.tools.aiDisabled")).text_sm().muted();
    }
    let path_label = tr0("p2.tools.photoPath");
    ui.text_input(&mut tools.photo_path)
        .placeholder(path_label.clone())
        .aria_label(path_label);
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        if ui.button(tr0("p2.tools.readMeta")).small().clicked() {
            actions.push(ToolsAction::ReadMeta);
        }
        if ui.button(tr0("p2.tools.pickCover")).small().clicked() {
            actions.push(ToolsAction::PickCover);
        }
        let mut analyze = ui
            .button(tr0("p2.tools.aiAnalyze"))
            .small()
            .primary()
            .disabled(!tools.ai_enabled || tools.analyzing);
        if !tools.ai_enabled {
            analyze = analyze.tooltip(tr0("p2.tools.aiDisabled"));
        }
        if analyze.clicked() {
            actions.push(ToolsAction::Analyze);
        }
        if tools.analyzing {
            ui.spinner();
        }
    });
    if let Some(meta) = &tools.meta {
        let unknown = tr0("p2.tools.unknown");
        let width = meta
            .width
            .map(|value| value.to_string())
            .unwrap_or_else(|| unknown.clone());
        let height = meta
            .height
            .map(|value| value.to_string())
            .unwrap_or_else(|| unknown.clone());
        let taken = meta.taken_at.clone().unwrap_or(unknown);
        ui.text(tr(
            "p2.tools.meta",
            &[meta.path.clone(), width, height, taken],
        ))
        .text_sm();
    }
    if let Some(cover) = &tools.cover {
        ui.text(tr("p2.tools.cover", std::slice::from_ref(cover)))
            .text_sm();
    }
    if let Some(analysis) = &tools.analysis {
        if !analysis.classifications.is_empty() {
            let names: Vec<String> = analysis
                .classifications
                .iter()
                .map(|class| class.display_name.clone())
                .collect();
            ui.text(tr("p2.tools.aiClasses", &[names.join(", ")]))
                .text_sm();
        }
        if analysis.tags.is_empty() {
            ui.text(tr0("p2.tools.aiNoTags")).text_sm().muted();
        } else {
            ui.text(tr("p2.tools.aiTags", &[analysis.tags.join(", ")]))
                .text_sm();
        }
        if let Some(ocr) = &analysis.ocr_text {
            if !ocr.trim().is_empty() {
                ui.text(tr("p2.tools.aiOcr", std::slice::from_ref(ocr)))
                    .text_sm();
            }
        }
        ui.text(tr("p2.tools.aiFaces", &[analysis.faces.len().to_string()]))
            .text_sm();
    }
}

fn render_plugins(ui: &mut Ui<'_>, tools: &mut ToolsState, actions: &mut Vec<ToolsAction>) {
    if tools.plugins.is_empty() {
        ui.text(tr0("p2.tools.plugins")).text_sm().muted();
    }
    for plugin in &tools.plugins {
        ui.column().w_fill().gap(2).children(|ui| {
            ui.row().gap(6).items_center().children(|ui| {
                ui.text(plugin.manifest.name.clone()).font_bold();
                ui.text(plugin.manifest.version.clone()).text_sm().muted();
                ui.text(tr0(if plugin.enabled {
                    "p2.tools.pluginEnabled"
                } else {
                    "p2.tools.pluginDisabled"
                }))
                .text_sm()
                .muted();
                ui.spacer();
                let mut enabled = plugin.enabled;
                if ui.switch(&mut enabled, tr0("p2.tools.plugins")).changed() {
                    actions.push(ToolsAction::PluginToggle {
                        plugin_id: plugin.manifest.id.clone(),
                        enabled,
                    });
                }
            });
            if !plugin.manifest.description.is_empty() {
                ui.text(plugin.manifest.description.clone()).text_sm();
            }
            if let Some(error) = &plugin.last_error {
                ui.text(error.clone()).text_sm().muted();
            }
            if !plugin.manifest.commands.is_empty() {
                ui.text(tr0("p2.tools.pluginCommands")).text_sm().muted();
                ui.row().w_fill().gap(6).children(|ui| {
                    for command in &plugin.manifest.commands {
                        let selected =
                            tools
                                .plugin_command
                                .as_ref()
                                .is_some_and(|(plugin_id, command_id)| {
                                    *plugin_id == plugin.manifest.id && *command_id == command.id
                                });
                        let label = plugin_command_title(&command.id, &command.title);
                        let button = ui.button(label).small();
                        let button = if selected { button.primary() } else { button };
                        if button.clicked() {
                            actions.push(ToolsAction::SelectPluginCommand {
                                plugin_id: plugin.manifest.id.clone(),
                                command_id: command.id.clone(),
                            });
                        }
                    }
                });
            }
        });
    }

    ui.separator();
    if let Some((plugin_id, command_id)) = &tools.plugin_command {
        ui.text(format!("{plugin_id} · {command_id}"))
            .text_sm()
            .muted();
    }
    let file_label = tr0("p2.tools.pluginFile");
    ui.text_input(&mut tools.plugin_file)
        .placeholder(file_label.clone())
        .aria_label(file_label);
    let output_label = tr0("p2.tools.outputDir");
    ui.text_input(&mut tools.plugin_output)
        .placeholder(output_label.clone())
        .aria_label(output_label);
    ui.row().gap(8).items_center().children(|ui| {
        if ui
            .button(tr0("ui.632"))
            .small()
            .primary()
            .disabled(tools.plugin_command.is_none() || tools.busy)
            .clicked()
        {
            actions.push(ToolsAction::ExecutePlugin);
        }
        if tools.busy {
            ui.spinner();
        }
    });
    if let Some(result) = &tools.plugin_result {
        ui.text(result.message.clone()).text_sm();
        for output in &result.outputs {
            ui.text(output.clone()).text_sm().mono().truncate();
        }
        for warning in &result.warnings {
            ui.text(warning.clone()).text_sm().muted();
        }
    }
}
