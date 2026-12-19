mod commands;
mod file_drag;
mod home_script;
mod settings_system;
mod state;

use specta_typescript::Typescript;
use tauri_specta::{collect_commands, Builder};

/// 绑定导出路径，相对 `apps/src-tauri`。
const BINDINGS_PATH: &str = "../src/lib/bindings.ts";

fn build_bindings() -> Builder<tauri::Wry> {
    // 文件大小与毫秒时间戳都远小于 2^53，按 JS number 导出不会丢精度。
    Builder::<tauri::Wry>::new()
        .dangerously_cast_bigints_to_number()
        .commands(collect_commands![
            commands::list_dir,
            commands::stream_dir,
            commands::cancel_request,
            commands::watch_directory,
            commands::unwatch_directory,
            commands::thumbnail,
            commands::sidebar_snapshot,
            commands::get_setting,
            commands::set_setting,
            commands::database_storage_status,
            commands::optimize_database,
            commands::list_installed_apps,
            commands::applications_for_path,
            commands::applications_for_extension,
            commands::applications_for_extensions,
            commands::set_default_application_for_extension,
            commands::list_open_with_apps,
            commands::add_open_with_app,
            commands::update_open_with_app,
            commands::remove_open_with_app,
            commands::choose_folder,
            commands::sandbox_status,
            commands::revoke_folder_access,
            commands::open_url,
            commands::open_entries,
            commands::open_with_app,
            commands::reveal_in_finder,
            commands::open_in_terminal,
            commands::choose_application,
            commands::default_application,
            commands::application_path_for_bundle_id,
            commands::icon_for_path,
            commands::icons_for_paths,
            commands::get_directory_preferences,
            commands::save_directory_preferences,
            commands::copy_entries,
            commands::move_entries,
            commands::find_conflicts,
            commands::delete_to_trash,
            commands::delete_permanent,
            commands::put_back_from_trash,
            commands::empty_trash,
            commands::create_folder,
            commands::create_file,
            commands::rename_entry,
            commands::enqueue_task,
            commands::enqueue_task_with_conflicts,
            commands::start_task,
            commands::pause_task,
            commands::resume_task,
            commands::cancel_task,
            commands::retry_task,
            commands::undo_task,
            commands::task_snapshot,
            commands::undo_last_operation,
            commands::preview_file,
            commands::parse_mindmap,
            commands::index_directory,
            commands::search_files,
            commands::search_stream,
            commands::cancel_search,
            commands::search_status,
            commands::clear_search_index,
            commands::list_tags,
            commands::create_tag,
            commands::delete_tag,
            commands::tags_for,
            commands::set_file_tags,
            commands::paths_for_tag,
            commands::set_rating,
            commands::rating_for,
            commands::list_favorite_folders,
            commands::save_favorite_folder,
            commands::delete_favorite_folder,
            commands::list_shortcuts,
            commands::set_shortcut,
            commands::reset_shortcut,
            commands::reset_all_shortcuts,
            commands::diagnostics_info,
            commands::get_theme,
            commands::save_theme,
            commands::preview_batch_rename,
            commands::execute_batch_rename,
            commands::undo_batch_rename,
            commands::list_batch_rename_presets,
            commands::save_batch_rename_preset,
            commands::delete_batch_rename_preset,
            commands::network_parse_mount_address,
            commands::network_mount,
            commands::network_unmount,
            commands::network_list_mounts,
            commands::network_discover,
            commands::network_list_locations,
            commands::network_save_location,
            commands::network_delete_location,
            commands::sftp_host_fingerprint,
            commands::sftp_list,
            commands::sftp_read,
            commands::sftp_write,
            commands::delivery_list_staging,
            commands::delivery_add_staging,
            commands::delivery_remove_staging,
            commands::delivery_clear_staging,
            commands::delivery_update_staging,
            commands::localsend_status,
            commands::localsend_set_enabled,
            commands::localsend_set_alias,
            commands::localsend_set_receive_directory,
            commands::localsend_start,
            commands::localsend_stop,
            commands::localsend_connect,
            commands::localsend_send,
            commands::localsend_pending_incoming,
            commands::localsend_respond_incoming,
            commands::airdrop_supported,
            commands::airdrop_send,
            commands::disk_list,
            commands::disk_eject,
            commands::photo_metadata,
            commands::photo_folder_cover,
            commands::photo_analyze,
            commands::photo_analysis_stats,
            commands::file_hash,
            commands::convert_image,
            commands::convert_document,
            commands::list_plugins,
            commands::refresh_plugins,
            commands::plugin_set_enabled,
            commands::execute_plugin_command,
            commands::quicklook_open,
            commands::start_file_drag,
            commands::internal_drag_source,
            commands::run_home_script,
            commands::default_folder_handler_status,
            commands::set_default_folder_handler,
            commands::sandbox_retry_unavailable,
            commands::copy_file_promises,
            commands::bridge_status,
            commands::delivery_menu_bar_running,
            commands::delivery_menu_bar_start,
            commands::delivery_menu_bar_stop,
            commands::migration_status,
            commands::migrate_data,
            commands::rollback_migration,
            commands::new_window
        ])
}

/// 把 Rust 契约类型生成到前端，契约单一来源。
pub fn export_bindings() -> Result<(), Box<dyn std::error::Error>> {
    build_bindings().export(
        Typescript::default().header("// 由 tauri-specta 生成，不要手改\n"),
        BINDINGS_PATH,
    )?;
    Ok(())
}

/// 应用是否正在退出；退出时允许 main 窗口真正关闭。
static EXITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn run() {
    let builder = build_bindings();

    #[cfg(debug_assertions)]
    export_bindings().expect("failed to export typescript bindings");

    let app = tauri::Builder::default()
        .manage(state::AppState::new())
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            builder.mount_events(app)?;
            // 原生振动材质（HUDWindow），窗口圆角 14px 与透明背景配合前端 CSS 圆角。
            if let Some(window) = tauri::Manager::get_webview_window(app, "main") {
                let _ = window_vibrancy::apply_vibrancy(
                    &window,
                    window_vibrancy::NSVisualEffectMaterial::HudWindow,
                    None,
                    Some(14.0),
                );
            }
            let handle = app.handle().clone();
            match fs_core::DirectoryWatcher::new(move |paths| {
                use tauri::Emitter;
                let _ = handle.emit("directory-changed", paths);
            }) {
                Ok(watcher) => {
                    use tauri::Manager;
                    let _ = app.state::<state::AppState>().watcher.set(watcher);
                }
                Err(err) => eprintln!("directory watcher unavailable: {err}"),
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    if !EXITING.load(std::sync::atomic::Ordering::SeqCst) {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building Finder-Rust");
    app.run(|app_handle, event| match event {
        tauri::RunEvent::ExitRequested { .. } => {
            EXITING.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen { .. } => {
            use tauri::Manager;
            if let Some(window) = app_handle.get_webview_window("main") {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            } else {
                let _ = commands::create_window(app_handle, "main");
            }
        }
        _ => {}
    });
}
