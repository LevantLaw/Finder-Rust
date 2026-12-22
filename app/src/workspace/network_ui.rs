//! 网络页渲染：发现、挂载、位置、SFTP 四个页签与 SFTP 文本编辑器。
//!
//! 渲染闭包只把交互记进 `Vec<NetworkAction>`，服务调用与状态变化在
//! `FinderApp::handle_network_action` 与 `pump` 里处理；输入框草稿直接改 `NetworkState`。

use contracts::RemoteServiceType;
use cpui::Ui;

use crate::i18n::{tr, tr0};
use crate::icons::glyph_for;
use crate::logic::format::format_size;
use crate::state::{
    parse_sftp_port, service_label, NetworkAction, NetworkState, NetworkTab, SftpForm,
};

pub fn render(ui: &mut Ui<'_>, network: &mut NetworkState, actions: &mut Vec<NetworkAction>) {
    ui.column().w_fill().h_fill().p(16).gap(12).children(|ui| {
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.heading(tr0("network.title"));
            ui.spacer();
            if ui.button(tr0("network.refresh")).small().ghost().clicked() {
                actions.push(NetworkAction::Refresh);
            }
            if ui.button(tr0("dialog.close")).small().ghost().clicked() {
                actions.push(NetworkAction::Close);
            }
        });
        ui.tabs(
            &mut network.tab,
            &[
                (NetworkTab::Discover, tr0("p2.network.discover")),
                (NetworkTab::Mount, tr0("p2.network.mount")),
                (NetworkTab::Locations, tr0("p2.network.locations")),
                (NetworkTab::Sftp, tr0("p2.network.sftp")),
            ],
        );
        if let Some(error) = network.error.clone() {
            ui.alert(error);
        }
        if let Some(notice) = network.notice.clone() {
            ui.text(notice).text_sm().muted();
        }
        ui.scroll().fill().w_fill().children(|ui| {
            ui.column()
                .w_fill()
                .gap(12)
                .children(|ui| match network.tab {
                    NetworkTab::Discover => render_discover(ui, network, actions),
                    NetworkTab::Mount => render_mount(ui, network, actions),
                    NetworkTab::Locations => render_locations(ui, network, actions),
                    NetworkTab::Sftp => render_sftp(ui, network, actions),
                });
        });
    });
}

fn render_discover(ui: &mut Ui<'_>, network: &NetworkState, actions: &mut Vec<NetworkAction>) {
    ui.text(tr0("p2.network.hintDiscover")).text_sm().muted();
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        if ui
            .button(tr0("p2.network.search"))
            .small()
            .disabled(network.discovering)
            .clicked()
        {
            actions.push(NetworkAction::Discover);
        }
        if network.discovering {
            ui.spinner();
            ui.text(tr0("p2.network.searching")).text_sm().muted();
        } else if !network.servers.is_empty() {
            ui.text(tr("p2.network.found", &[network.servers.len().to_string()]))
                .text_sm()
                .muted();
        }
    });
    if network.servers.is_empty() && !network.discovering {
        ui.text(tr0("p2.network.none")).muted();
        ui.text(tr0("network.empty")).text_sm().muted();
    }
    for server in network.servers.clone() {
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.text(server.name.clone()).font_bold();
            ui.text(format!("{}:{}", server.host, server.port))
                .text_sm()
                .muted();
            ui.text(service_label(server.service)).text_sm().muted();
            ui.spacer();
            if server.service == RemoteServiceType::Sftp {
                if ui
                    .button(tr0("network.connect-short"))
                    .small()
                    .ghost()
                    .clicked()
                {
                    actions.push(NetworkAction::UseServer(server.clone()));
                }
            } else if ui
                .button(tr0("p2.network.goMount"))
                .small()
                .ghost()
                .clicked()
            {
                actions.push(NetworkAction::UseServer(server.clone()));
            }
        });
    }
}

fn render_mount(ui: &mut Ui<'_>, network: &mut NetworkState, actions: &mut Vec<NetworkAction>) {
    ui.text(tr0("p2.network.hintMount")).text_sm().muted();
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        let resp = ui
            .text_input(&mut network.mount_input)
            .aria_label(tr0("p2.network.mountPlaceholder"))
            .placeholder(tr0("p2.network.mountPlaceholder"))
            .response();
        if resp.changed() {
            actions.push(NetworkAction::MountInputChanged);
        }
        if ui
            .button(tr0("p2.network.mount"))
            .small()
            .primary()
            .disabled(network.mount_input.trim().is_empty() || network.parsed.is_none())
            .clicked()
        {
            actions.push(NetworkAction::Mount);
        }
    });
    if let Some(parsed) = network.parsed.clone() {
        ui.text(format!(
            "{} · {} · {}",
            service_label(parsed.service),
            parsed.host,
            parsed.share
        ))
        .text_sm()
        .muted();
    }
    if let Some(error_key) = network.parse_error.clone() {
        ui.text(tr0(&error_key)).text_sm().muted();
    }
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.row().w(240.0).children(|ui| {
            let _ = ui
                .text_input(&mut network.location_name)
                .aria_label(tr0("p2.network.locationName"))
                .placeholder(tr0("p2.network.locationName"))
                .response();
        });
        if ui
            .button(tr0("p2.network.saveLocation"))
            .small()
            .disabled(
                network.location_name.trim().is_empty()
                    || network.mount_input.trim().is_empty()
                    || network.parsed.is_none(),
            )
            .clicked()
        {
            actions.push(NetworkAction::SaveLocation);
        }
    });

    ui.text(tr0("p2.network.currentMounts")).text_sm().muted();
    if network.mounts.is_empty() {
        ui.text(tr0("p2.network.noMounts")).text_sm().muted();
    }
    for mount in network.mounts.clone() {
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.text(mount.remote.clone());
            ui.text(mount.mount_point.clone()).text_sm().muted();
            ui.text(service_label(mount.service)).text_sm().muted();
            ui.spacer();
            if ui.button(tr0("network.open")).small().ghost().clicked() {
                actions.push(NetworkAction::OpenMount(mount.mount_point.clone()));
            }
            if ui
                .button(tr0("p2.network.unmount"))
                .small()
                .danger()
                .clicked()
            {
                actions.push(NetworkAction::RequestUnmount(mount.clone()));
            }
        });
    }
}

fn render_locations(ui: &mut Ui<'_>, network: &mut NetworkState, actions: &mut Vec<NetworkAction>) {
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.text(tr0("p2.network.hintLocations")).text_sm().muted();
        ui.spacer();
        if ui.button(tr0("network.refresh")).small().ghost().clicked() {
            actions.push(NetworkAction::RefreshLocations);
        }
    });
    if network.locations.is_empty() {
        ui.text(tr0("p2.network.noLocations")).text_sm().muted();
    }
    for location in network.locations.clone() {
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.text(location.name.clone()).font_bold();
            ui.text(location.input.clone()).text_sm().muted();
            ui.spacer();
            if ui.button(tr0("p2.network.use")).small().ghost().clicked() {
                actions.push(NetworkAction::UseLocation(location.input.clone()));
            }
            if ui
                .button(tr0("tasks.action.delete"))
                .small()
                .danger()
                .clicked()
            {
                actions.push(NetworkAction::DeleteLocation(location.id.clone()));
            }
        });
    }
}

fn render_sftp(ui: &mut Ui<'_>, network: &mut NetworkState, actions: &mut Vec<NetworkAction>) {
    ui.text(tr0("p2.network.hintSftp")).text_sm().muted();
    let form: &mut SftpForm = &mut network.sftp_form;
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.row().w(240.0).children(|ui| {
            let _ = ui
                .text_input(&mut form.host)
                .aria_label(tr0("p2.network.host"))
                .placeholder(tr0("p2.network.host"))
                .response();
        });
        ui.text(tr0("ui.497"));
        ui.row().w(80.0).children(|ui| {
            let _ = ui
                .text_input(&mut form.port)
                .aria_label(tr0("ui.497"))
                .response();
        });
        ui.row().w(180.0).children(|ui| {
            let _ = ui
                .text_input(&mut form.username)
                .aria_label(tr0("ui.518"))
                .placeholder(tr0("ui.518"))
                .response();
        });
    });
    if parse_sftp_port(&form.port).is_none() {
        ui.text(tr0("network.port-error")).text_sm().muted();
    }
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.row().w(240.0).children(|ui| {
            let _ = ui
                .text_input(&mut form.password)
                .password()
                .aria_label(tr0("ui.510"))
                .placeholder(tr0("ui.510"))
                .response();
        });
        ui.row().w(280.0).children(|ui| {
            let _ = ui
                .text_input(&mut form.key_path)
                .aria_label(tr0("p2.network.keyPath"))
                .placeholder(tr0("p2.network.keyPath"))
                .response();
        });
        if ui
            .button(tr0("network.choose-key"))
            .small()
            .ghost()
            .clicked()
        {
            actions.push(NetworkAction::ChooseKey);
        }
    });
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.row().w(240.0).children(|ui| {
            let _ = ui
                .text_input(&mut form.passphrase)
                .password()
                .aria_label(tr0("p2.network.passphrase"))
                .placeholder(tr0("p2.network.passphrase"))
                .response();
        });
        ui.row().w(320.0).children(|ui| {
            let _ = ui
                .text_input(&mut form.trusted_fingerprint)
                .aria_label(tr0("p2.network.trustedFingerprint"))
                .placeholder(tr0("p2.network.trustedFingerprint"))
                .response();
        });
    });
    if let Some(fingerprint) = network.fingerprint_notice.clone() {
        ui.text(tr("p2.network.fingerprintNotice", &[fingerprint]))
            .text_sm()
            .muted();
    }
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        if ui
            .button(tr0("p2.network.getFingerprint"))
            .small()
            .clicked()
        {
            actions.push(NetworkAction::GetFingerprint);
        }
        if ui
            .button(tr0("p2.network.trustConnect"))
            .small()
            .primary()
            .clicked()
        {
            actions.push(NetworkAction::TrustConnect);
        }
        if network.sftp_request.is_some()
            && ui
                .button(tr0("network.disconnect"))
                .small()
                .danger()
                .clicked()
        {
            actions.push(NetworkAction::Disconnect);
        }
        if network.busy {
            ui.spinner();
        }
    });

    if network.sftp_request.is_none() {
        return;
    }
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.text(network.sftp_cwd.clone()).mono();
        ui.spacer();
        if ui
            .button(tr0("p2.network.parentDir"))
            .small()
            .ghost()
            .clicked()
        {
            actions.push(NetworkAction::SftpParent);
        }
    });
    if network.sftp_entries.is_empty() {
        ui.text(tr0("p2.network.emptyDir")).text_sm().muted();
    }
    for entry in network.sftp_entries.clone() {
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            let icon = glyph_for(
                ui,
                if entry.is_dir { "folder" } else { "file" },
                ui.theme().font_size_sm + 2.0,
            );
            if ui
                .button(entry.name.clone())
                .icon(icon)
                .small()
                .ghost()
                .clicked()
            {
                if entry.is_dir {
                    actions.push(NetworkAction::SftpOpenDir(entry.path.clone()));
                } else {
                    actions.push(NetworkAction::SftpOpenFile(entry.path.clone()));
                }
            }
            if !entry.is_dir {
                ui.text(format_size(entry.size as f64)).text_sm().muted();
            }
        });
    }
    if network.sftp_editing.is_some() {
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            let path = network
                .sftp_editing
                .as_ref()
                .map(|edit| edit.path.clone())
                .unwrap_or_default();
            ui.text(path).mono();
            ui.spacer();
            if ui.button(tr0("dialog.close")).small().ghost().clicked() {
                actions.push(NetworkAction::SftpCloseEditor);
            }
            if ui
                .button(tr0("p2.network.savePushBack"))
                .small()
                .primary()
                .clicked()
            {
                actions.push(NetworkAction::SftpSave);
            }
        });
        if let Some(edit) = network.sftp_editing.as_mut() {
            let _ = ui
                .textarea(&mut edit.text)
                .mono()
                .multiline(14)
                .aria_label(edit.path.clone());
        }
    }
}
