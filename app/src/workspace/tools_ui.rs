//! 工具页渲染：磁盘、照片、插件三个页签。
//!
//! 渲染闭包只把交互记进 `Vec<ToolsAction>`，服务调用与状态变化在
//! `FinderApp::handle_tools_action` 与 `pump` 里处理；输入框草稿直接改 `ToolsState`。

use cpui::Ui;

use crate::i18n::{tr, tr0};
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
    for disk in &tools.disks {
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.column().gap(2).children(|ui| {
                ui.row().gap(6).items_center().children(|ui| {
                    ui.text(disk.name.clone()).font_bold();
                    if disk.is_external {
                        ui.text(tr0("p2.tools.external")).text_sm().muted();
                    }
                    if disk.is_read_only {
                        ui.text(tr0("disk.read-only")).text_sm().muted();
                    }
                });
                ui.text(disk.path.clone()).text_sm().muted().truncate();
                ui.text(tr(
                    "p2.tools.diskUsage",
                    &[
                        format_size(disk.total_bytes as f64),
                        format!("{:.0}", disk.used_percent),
                        format_size(disk.free_bytes as f64),
                    ],
                ))
                .text_sm()
                .muted();
            });
            ui.spacer();
            ui.row().w(120.0).children(|ui| {
                ui.progress(disk.used_percent / 100.0);
            });
            if disk.can_eject && ui.button(tr0("disk.eject")).small().ghost().clicked() {
                actions.push(ToolsAction::Eject(disk.path.clone()));
            }
        });
    }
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
