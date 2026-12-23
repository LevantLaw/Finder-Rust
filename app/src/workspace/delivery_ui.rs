//! 投送页渲染：暂存区与 LocalSend 两个页签。
//!
//! 渲染闭包只把交互记进 `Vec<DeliveryAction>`，服务调用与状态变化在
//! `FinderApp::handle_delivery_action` 与 `pump` 里处理；输入框草稿直接改 `DeliveryState`。

use cpui::Ui;

use crate::i18n::{tr, tr0};
use crate::logic::format::format_size;
use crate::state::{DeliveryAction, DeliveryState, DeliveryTab};

pub fn render(
    ui: &mut Ui<'_>,
    delivery: &mut DeliveryState,
    current_path: &str,
    actions: &mut Vec<DeliveryAction>,
) {
    ui.column().w_fill().h_fill().p(16).gap(12).children(|ui| {
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.heading(tr0("ui.552"));
            ui.spacer();
            if ui.button(tr0("p2.refreshStatus")).small().ghost().clicked() {
                actions.push(DeliveryAction::Refresh);
            }
            if ui.button(tr0("dialog.close")).small().ghost().clicked() {
                actions.push(DeliveryAction::Close);
            }
        });
        ui.tabs(
            &mut delivery.tab,
            &[
                (DeliveryTab::Staging, tr0("p2.delivery.staging")),
                (DeliveryTab::LocalSend, tr0("settings.localsend")),
            ],
        );
        if let Some(error) = delivery.error.clone() {
            ui.alert(error);
        }
        if let Some(notice) = delivery.notice.clone() {
            ui.text(notice).text_sm().muted();
        }
        ui.scroll().fill().w_fill().children(|ui| {
            ui.column()
                .w_fill()
                .gap(12)
                .children(|ui| match delivery.tab {
                    DeliveryTab::Staging => render_staging(ui, delivery, current_path, actions),
                    DeliveryTab::LocalSend => render_localsend(ui, delivery, actions),
                });
        });
    });
}

fn render_staging(
    ui: &mut Ui<'_>,
    delivery: &mut DeliveryState,
    current_path: &str,
    actions: &mut Vec<DeliveryAction>,
) {
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.text(tr("p2.delivery.currentDir", &[current_path.to_owned()]))
            .text_sm()
            .muted();
        ui.spacer();
        if ui.button(tr0("p2.delivery.stageCurrent")).small().clicked() {
            actions.push(DeliveryAction::StageCurrent);
        }
        if ui
            .button(tr0("p2.delivery.clear"))
            .small()
            .danger()
            .disabled(delivery.staging.is_empty())
            .clicked()
        {
            actions.push(DeliveryAction::ClearStaging);
        }
    });

    if delivery.staging.is_empty() {
        ui.text(tr0("p2.delivery.empty")).text_sm().muted();
    }
    for entry in delivery.staging.clone() {
        let shown_location = entry
            .current_location
            .clone()
            .unwrap_or_else(|| entry.location.clone());
        let target = entry
            .current_location
            .clone()
            .unwrap_or_else(|| entry.location.clone());
        let is_dir = std::path::Path::new(&target).is_dir();
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.text(entry.name.clone()).font_bold();
            ui.text(shown_location.clone()).text_sm().muted();
            ui.spacer();
            if ui.button(tr0("network.open")).small().ghost().clicked() {
                actions.push(DeliveryAction::OpenEntry {
                    path: target.clone(),
                    is_dir,
                });
            }
            if ui.button(tr0("settings.remove")).small().danger().clicked() {
                actions.push(DeliveryAction::RemoveStaging(entry.id.clone()));
            }
        });
    }

    ui.row().w_fill().gap(8).items_center().children(|ui| {
        let airdrop_ok = delivery.airdrop_ok.unwrap_or(false);
        let airdrop = ui
            .button(tr0("p2.delivery.airdropSend"))
            .small()
            .disabled(!airdrop_ok || delivery.staging.is_empty())
            .tooltip(tr0("p2.delivery.needsBridge"));
        if airdrop.clicked() {
            actions.push(DeliveryAction::Airdrop);
        }
        let menu_label = if delivery.menu_bar {
            tr0("p2.delivery.menuBarStop")
        } else {
            tr0("p2.delivery.menuBarStart")
        };
        if ui.button(menu_label).small().clicked() {
            actions.push(DeliveryAction::ToggleMenuBar);
        }
    });
}

fn render_localsend(
    ui: &mut Ui<'_>,
    delivery: &mut DeliveryState,
    actions: &mut Vec<DeliveryAction>,
) {
    let Some(status) = delivery.status.clone() else {
        ui.text(tr0("p2.refreshStatus")).text_sm().muted();
        return;
    };
    let mut enabled = status.enabled;
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        let state_text = if status.running {
            tr(
                "p2.localsend.receiving",
                &[status.listening_port.to_string()],
            )
        } else {
            tr0("p2.localsend.notRunning")
        };
        ui.text(state_text);
        let fingerprint: String = status.fingerprint.chars().take(16).collect();
        ui.text(tr("p2.localsend.fingerprint", &[fingerprint]))
            .text_sm()
            .muted();
        ui.spacer();
        if ui
            .switch(
                &mut enabled,
                if status.enabled {
                    tr0("p2.localsend.disableReceive")
                } else {
                    tr0("p2.localsend.enableReceive")
                },
            )
            .changed()
        {
            actions.push(DeliveryAction::SetEnabled(enabled));
        }
        if status.running {
            if ui
                .button(tr0("p2.localsend.stopReceiving"))
                .small()
                .clicked()
            {
                actions.push(DeliveryAction::Stop);
            }
        } else if ui
            .button(tr0("p2.localsend.startReceiving"))
            .small()
            .clicked()
        {
            actions.push(DeliveryAction::Start);
        }
    });
    if let Some(last_error) = status.last_error.clone() {
        ui.text(last_error).text_sm().muted();
    }

    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.row().w(240.0).children(|ui| {
            let _ = ui
                .text_input(&mut delivery.alias)
                .aria_label(tr0("p2.localsend.aliasPlaceholder"))
                .placeholder(tr0("p2.localsend.aliasPlaceholder"))
                .response();
        });
        if ui
            .button(tr0("p2.localsend.saveAlias"))
            .small()
            .primary()
            .clicked()
        {
            actions.push(DeliveryAction::SaveAlias);
        }
    });
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.row().w(320.0).children(|ui| {
            let _ = ui
                .text_input(&mut delivery.receive_dir)
                .aria_label(tr0("p2.localsend.dirPlaceholder"))
                .placeholder(tr0("p2.localsend.dirPlaceholder"))
                .response();
        });
        if ui
            .button(tr0("p2.localsend.saveDir"))
            .small()
            .primary()
            .clicked()
        {
            actions.push(DeliveryAction::SaveDir);
        }
        if ui
            .button(tr0("settings.choose_folder"))
            .small()
            .ghost()
            .clicked()
        {
            actions.push(DeliveryAction::ChooseDir);
        }
    });

    ui.text(tr0("p2.localsend.sendToDevice")).text_sm().muted();
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.row().w(200.0).children(|ui| {
            let _ = ui
                .text_input(&mut delivery.address)
                .aria_label(tr0("p2.localsend.peerIp"))
                .placeholder(tr0("p2.localsend.peerIp"))
                .response();
        });
        ui.text(tr0("ui.497"));
        ui.row().w(80.0).children(|ui| {
            let _ = ui
                .text_input(&mut delivery.port)
                .aria_label(tr0("ui.497"))
                .response();
        });
        if ui
            .button(tr0("network.connect-short"))
            .small()
            .primary()
            .clicked()
        {
            actions.push(DeliveryAction::Connect);
        }
        if let Some(device) = delivery.device.clone() {
            ui.text(tr(
                "p2.localsend.connected",
                &[
                    device.alias.clone(),
                    device.address.clone(),
                    device.port.to_string(),
                ],
            ))
            .text_sm()
            .muted();
        }
    });
    ui.textarea(&mut delivery.send_paths)
        .aria_label(tr0("p2.localsend.pathsPlaceholder"))
        .placeholder(tr0("p2.localsend.pathsPlaceholder"))
        .multiline(4);
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        if ui
            .button(tr0("context.send"))
            .small()
            .primary()
            .disabled(delivery.device.is_none() || delivery.busy)
            .clicked()
        {
            actions.push(DeliveryAction::Send);
        }
        if delivery.busy {
            ui.spinner();
        }
    });
}

/// PIN 对话框内容；`FinderApp::render_delivery_dialogs` 负责 open/close 与动作处理。
pub fn render_pin_dialog(
    ui: &mut Ui<'_>,
    delivery: &mut DeliveryState,
    actions: &mut Vec<DeliveryAction>,
) {
    ui.dialog("localsend-pin")
        .title(tr0("ui.500"))
        .children(|ui| {
            let _ = ui
                .text_input(&mut delivery.pin_value)
                .password()
                .aria_label(tr0("ui.501"))
                .placeholder(tr0("ui.501"))
                .response();
            if let Some(error) = delivery.pin_error.clone() {
                ui.alert(error);
            }
            ui.row().w_fill().gap(8).justify_end().children(|ui| {
                if ui.button(tr0("settings.cancel")).small().ghost().clicked() {
                    actions.push(DeliveryAction::PinCancel);
                }
                if ui.button(tr0("ui.502")).small().primary().clicked() {
                    actions.push(DeliveryAction::PinConfirm);
                }
            });
        });
}

/// 接收请求对话框内容；`incoming` 存在且不在响应中时显示。
pub fn render_incoming_dialog(
    ui: &mut Ui<'_>,
    delivery: &mut DeliveryState,
    actions: &mut Vec<DeliveryAction>,
) {
    let Some(request) = delivery.incoming.clone() else {
        return;
    };
    let total: u64 = request.files.iter().map(|file| file.size).sum();
    let summary = tr(
        "p2.localsend.filesSummary",
        &[request.files.len().to_string(), format_size(total as f64)],
    );
    ui.dialog("localsend-incoming")
        .title(tr0("ui.503"))
        .children(|ui| {
            ui.text(format!("{}: {}", tr0("ui.504"), request.alias));
            ui.text(summary).text_sm().muted();
            ui.text(tr0("ui.505")).text_sm().muted();
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.row().w(260.0).children(|ui| {
                    let _ = ui
                        .text_input(&mut delivery.incoming_dir)
                        .aria_label(tr0("ui.505"))
                        .placeholder(tr0("ui.505"))
                        .response();
                });
                if ui
                    .button(tr0("settings.choose_folder"))
                    .small()
                    .ghost()
                    .clicked()
                {
                    actions.push(DeliveryAction::IncomingChooseDir);
                }
            });
            ui.row().w_fill().gap(8).justify_end().children(|ui| {
                if ui.button(tr0("settings.cancel")).small().ghost().clicked() {
                    actions.push(DeliveryAction::IncomingReject);
                }
                if ui.button(tr0("dialog.confirm")).small().primary().clicked() {
                    actions.push(DeliveryAction::IncomingAccept);
                }
            });
        });
}
