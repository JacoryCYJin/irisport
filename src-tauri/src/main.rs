#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod antigravity;
mod antigravity_state;
mod claude;
mod codex;
mod codex_state;
mod commands;
mod copilot;
mod cursor;
mod gemini_cli;
mod hook_json;
mod hooks_config;
mod kimi_code;
mod kimi_code_state;
mod migration;
mod opencode;
mod panel;
mod paths;
mod pi;
mod process_watchdog;
mod qoder;
mod qoder_state;
mod quota;
mod sources;
mod store;
mod tray;
mod windsurf;
mod workbuddy;
mod workbuddy_state;

use store::Store;
use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            panel::toggle(app, None);
        }))
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        panel::toggle(app, None);
                    }
                })
                .build(),
        )
        .setup(|app| {
            setup(app).map_err(|error| {
                Box::new(std::io::Error::other(error)) as Box<dyn std::error::Error>
            })
        })
        .on_window_event(|window, event| {
            if window.label() == "panel" {
                if let tauri::WindowEvent::Focused(false) = event {
                    panel::hide(window.app_handle());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_sessions,
            commands::open_session,
            commands::dismiss_session,
            commands::dismiss_all_sessions,
            commands::install_source,
            commands::uninstall_source,
            commands::enable_source,
            commands::disable_source,
            commands::set_source_panel_visible,
            commands::list_quotas,
            commands::app_status,
            commands::preferences,
            commands::set_preference,
            commands::set_theme,
            commands::set_locale,
            commands::set_quota_hover_mode,
            commands::set_quota_columns,
            commands::set_quota_source_order,
            commands::hide_panel,
            commands::show_panel,
            commands::set_panel_height,
            commands::open_settings,
            commands::open_source,
            commands::reveal_path,
            commands::check_for_updates,
            commands::open_external_url
        ])
        .run(tauri::generate_context!())
        .expect("无法启动 Irisport");
}

fn setup(app: &mut tauri::App) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
    }

    paths::ensure_dirs().map_err(|error| error.to_string())?;
    let store = Store::open(paths::db_path())?;

    if let Err(error) = commands::refresh_hook_binary(app.handle()) {
        eprintln!("irisport: 更新 hook 二进制失败: {error}");
    }
    if let Err(error) = migration::run(&store) {
        eprintln!("irisport: 数据迁移未完成: {error}");
    }

    let count = store.count_unread().unwrap_or(0);

    if let Some(window) = app.get_webview_window("panel") {
        let _ = window.set_theme(commands::parse_theme(&commands::saved_theme(&store)));
        let _ = window.set_size(tauri::LogicalSize::new(
            commands::panel_width_for_columns(commands::saved_quota_columns(&store)),
            520.0,
        ));
        #[cfg(target_os = "macos")]
        {
            use window_vibrancy::{apply_vibrancy, NSVisualEffectMaterial};
            let _ = apply_vibrancy(&window, NSVisualEffectMaterial::Menu, None, Some(14.0));
        }
    }

    app.manage(store.clone());
    tray::create(app.handle(), count).map_err(|error| error.to_string())?;
    codex::start(app.handle().clone(), store.clone());
    codex_state::start(app.handle().clone(), store.clone());
    workbuddy_state::start(app.handle().clone(), store.clone());
    kimi_code_state::start(app.handle().clone(), store.clone());
    antigravity_state::start(app.handle().clone(), store.clone());
    qoder_state::start(app.handle().clone(), store.clone());
    process_watchdog::start(app.handle().clone(), store.clone());
    let shortcut_enabled = store.preference_bool("global_shortcut_enabled", true);
    quota::warm_background(app.handle().clone(), store);
    commands::sync_global_shortcut(app.handle(), shortcut_enabled);

    Ok(())
}
