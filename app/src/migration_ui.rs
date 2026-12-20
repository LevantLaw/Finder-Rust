//! 迁移区块：可复用的状态组件与动作处理，供设置关于页与测试调用。
//!
//! `render` 只读 `MigrationState` 并把按钮点击记进 `Vec<MigrationAction>`；
//! `render_dialog` 在顶层绘制回滚确认框；`FinderApp::handle_migration_action`
//! 负责起线程调用 `migration_status` / `migrate_data` / `rollback_migration`。

use cpui::Ui;

use crate::i18n::{tr, tr0};
use crate::state::{MigrationAction, MigrationState};
use crate::ui::FinderApp;

/// 回滚确认框的 CPUI 键。
pub const ROLLBACK_DIALOG_KEY: &str = "migration-rollback";

/// 迁移区块内容：状态行、迁移键或备份路径、迁移与回滚按钮。
pub fn render(ui: &mut Ui<'_>, migration: &mut MigrationState, actions: &mut Vec<MigrationAction>) {
    ui.text(tr0("p2.migration.title")).font_bold();
    if let Some(error) = migration.error.clone() {
        ui.alert(error).danger();
    }
    if let Some(notice) = migration.notice.clone() {
        ui.text(notice).text_sm().muted();
    }
    let Some(status) = migration.status.clone() else {
        if migration.busy {
            ui.spinner();
        }
        return;
    };
    if status.needs_migration && !status.migrated {
        ui.text(tr0("p2.migration.detected")).text_sm().muted();
        if ui
            .button(tr0("p2.migration.run"))
            .small()
            .disabled(migration.busy)
            .clicked()
        {
            actions.push(MigrationAction::Migrate);
        }
    } else if status.migrated {
        ui.text(tr0("p2.migration.migrated")).text_sm().muted();
    } else if status.rolled_back {
        ui.text(tr0("p2.migration.rolledBack")).text_sm().muted();
    }
    if !status.migrated_keys.is_empty() {
        ui.text(tr("p2.migration.keys", &[status.migrated_keys.join(", ")]))
            .text_sm()
            .muted();
    } else if let Some(backup) = &status.backup_path {
        ui.text(tr("p2.migration.backup", std::slice::from_ref(backup)))
            .text_sm()
            .muted()
            .truncate();
    }
    if status.migrated
        && ui
            .button(tr0("p2.migration.rollback"))
            .small()
            .ghost()
            .disabled(migration.busy)
            .clicked()
    {
        actions.push(MigrationAction::Rollback);
    }
    if migration.busy {
        ui.spinner();
    }
}

/// 回滚确认框：确认后返回 `RollbackConfirmed`，取消或关闭返回 `RollbackCancelled`。
pub fn render_dialog(
    ui: &mut Ui<'_>,
    migration: &mut MigrationState,
    actions: &mut Vec<MigrationAction>,
) {
    if !migration.confirm_open {
        return;
    }
    ui.open_dialog(ROLLBACK_DIALOG_KEY);
    let confirmed = ui
        .alert_dialog(ROLLBACK_DIALOG_KEY, tr0("p2.migration.rollback"))
        .description(tr0("p2.migration.rollback"))
        .cancel(tr0("settings.cancel"))
        .confirm(tr0("dialog.confirm"))
        .danger()
        .confirmed();
    let dismissed = ui.dialog_dismissed(ROLLBACK_DIALOG_KEY);
    if confirmed || dismissed {
        ui.close_dialog(ROLLBACK_DIALOG_KEY);
        actions.push(if confirmed {
            MigrationAction::RollbackConfirmed
        } else {
            MigrationAction::RollbackCancelled
        });
    }
}

/// 迁移区块动作入口：转交 `FinderApp::run_migration_action` 处理。
pub fn handle_migration_action(app: &mut FinderApp, action: MigrationAction) {
    app.run_migration_action(action);
}
