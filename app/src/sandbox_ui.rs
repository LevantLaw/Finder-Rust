//! 设置通用页的沙盒授权区块与撤销确认框。
//!
//! 渲染闭包只往 `Vec<SandboxAction>` 记请求；状态读取、撤销与重试在
//! `FinderApp::handle_sandbox_action` 与 `pump` 里处理。

use contracts::SandboxStatus;
use cpui::Ui;

use crate::i18n::{tr, tr0};
use crate::state::{SandboxAction, SandboxState};

/// 撤销确认框的 CPUI 键。
pub const REVOKE_DIALOG_KEY: &str = "sandbox-revoke";

/// `SandboxStatus` 到提示与列表分组的映射（纯函数）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxBanner {
    pub restricted_hint: Option<&'static str>,
    pub restore_error: Option<&'static str>,
    pub authorized: Vec<String>,
    pub unavailable: Vec<String>,
    pub empty_hint: Option<&'static str>,
}

pub fn sandbox_banner(status: &SandboxStatus) -> SandboxBanner {
    let empty = status.authorized_roots.is_empty() && status.unavailable_roots.is_empty();
    SandboxBanner {
        restricted_hint: status.restricted.then_some("sandbox.restricted"),
        restore_error: status
            .restore_error
            .as_deref()
            .filter(|err| !err.trim().is_empty())
            .map(|_| "sandbox.restore_error"),
        authorized: status.authorized_roots.clone(),
        unavailable: status.unavailable_roots.clone(),
        empty_hint: empty.then_some("sandbox.none"),
    }
}

pub fn render(ui: &mut Ui<'_>, state: &mut SandboxState, actions: &mut Vec<SandboxAction>) {
    ui.separator();
    ui.row().w_fill().items_center().gap(8).children(|ui| {
        ui.text(tr0("sandbox.title")).font_bold();
        ui.spacer();
        if ui
            .button(tr0("sandbox.choose_folder"))
            .small()
            .disabled(state.busy)
            .clicked()
        {
            actions.push(SandboxAction::ChooseFolder);
        }
    });
    if let Some(error) = state.error.clone() {
        ui.alert(error).danger();
    }
    if let Some(notice) = state.notice.clone() {
        ui.text(notice).text_sm().muted();
    }
    let Some(status) = state.status.clone() else {
        if state.loading {
            ui.row().gap(8).items_center().children(|ui| {
                ui.spinner();
                ui.text(tr0("settings.database.loading")).muted();
            });
        }
        return;
    };
    let banner = sandbox_banner(&status);
    if banner.restricted_hint.is_some() {
        ui.text(tr0("sandbox.restricted")).text_sm().muted();
    }
    if let Some(error) = status
        .restore_error
        .clone()
        .filter(|err| !err.trim().is_empty())
    {
        ui.alert(tr("sandbox.restore_error", &[error]));
    }
    if !banner.authorized.is_empty() {
        ui.text(tr0("sandbox.authorized_roots")).text_sm().muted();
        for root in &banner.authorized {
            ui.row().w_fill().gap(6).items_center().children(|ui| {
                ui.text(root.clone()).text_sm().truncate();
                ui.spacer();
                if ui
                    .button(tr0("sandbox.revoke"))
                    .small()
                    .danger()
                    .disabled(state.busy)
                    .clicked()
                {
                    actions.push(SandboxAction::Revoke(root.clone()));
                }
            });
        }
    }
    if !banner.unavailable.is_empty() {
        ui.text(tr0("sandbox.unavailable_roots")).text_sm().muted();
        for root in &banner.unavailable {
            ui.row().w_fill().gap(6).items_center().children(|ui| {
                ui.text(root.clone()).text_sm().truncate();
                ui.spacer();
                if ui
                    .button(tr0("sandbox.retry"))
                    .small()
                    .ghost()
                    .disabled(state.busy)
                    .clicked()
                {
                    actions.push(SandboxAction::Retry);
                }
            });
        }
    }
    if banner.empty_hint.is_some() {
        ui.text(tr0("sandbox.none")).text_sm().muted();
    }
}

/// 撤销确认框，画在设置对话框之外（`settings_ui::render` 调用）。
pub fn render_dialogs(ui: &mut Ui<'_>, state: &mut SandboxState, actions: &mut Vec<SandboxAction>) {
    let Some(path) = state.confirm_revoke.clone() else {
        return;
    };
    ui.open_dialog(REVOKE_DIALOG_KEY);
    let confirmed = ui
        .alert_dialog(REVOKE_DIALOG_KEY, tr0("sandbox.revoke_confirm"))
        .description(path)
        .cancel(tr0("settings.cancel"))
        .confirm(tr0("ui.070"))
        .danger()
        .confirmed();
    let dismissed = ui.dialog_dismissed(REVOKE_DIALOG_KEY);
    if confirmed || dismissed {
        ui.close_dialog(REVOKE_DIALOG_KEY);
        actions.push(if confirmed {
            SandboxAction::RevokeConfirmed
        } else {
            SandboxAction::RevokeCancelled
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(
        restricted: bool,
        authorized: &[&str],
        unavailable: &[&str],
        restore_error: Option<&str>,
    ) -> SandboxStatus {
        SandboxStatus {
            restricted,
            authorized_roots: authorized.iter().map(|s| (*s).to_owned()).collect(),
            unavailable_roots: unavailable.iter().map(|s| (*s).to_owned()).collect(),
            restore_error: restore_error.map(str::to_owned),
        }
    }

    #[test]
    fn sandbox_banner_maps_hints_and_groups() {
        let free = sandbox_banner(&status(false, &[], &[], None));
        assert_eq!(free.restricted_hint, None);
        assert_eq!(free.restore_error, None);
        assert_eq!(free.empty_hint, Some("sandbox.none"));
        assert!(free.authorized.is_empty() && free.unavailable.is_empty());

        let restricted = sandbox_banner(&status(true, &[], &[], None));
        assert_eq!(restricted.restricted_hint, Some("sandbox.restricted"));

        let authorized = sandbox_banner(&status(true, &["/a", "/b"], &[], None));
        assert_eq!(
            authorized.authorized,
            vec!["/a".to_owned(), "/b".to_owned()]
        );
        assert_eq!(authorized.empty_hint, None);

        let unavailable = sandbox_banner(&status(true, &[], &["/gone"], None));
        assert_eq!(unavailable.unavailable, vec!["/gone".to_owned()]);
        assert_eq!(unavailable.empty_hint, None);

        let errored = sandbox_banner(&status(true, &[], &[], Some("denied")));
        assert_eq!(errored.restore_error, Some("sandbox.restore_error"));
        assert_eq!(errored.empty_hint, Some("sandbox.none"));
        let blank = sandbox_banner(&status(true, &[], &[], Some("  ")));
        assert_eq!(blank.restore_error, None);
    }
}
