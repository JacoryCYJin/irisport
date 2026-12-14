use crate::commands;
use crate::panel;
use crate::store::Store;
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};

#[cfg(target_os = "macos")]
mod macos;

pub const TRAY_ID: &str = "main";

struct TrayCopy {
    open: &'static str,
    dnd: &'static str,
    settings: &'static str,
    quit: &'static str,
    tooltip_empty: &'static str,
    tooltip_prefix: &'static str,
    tooltip_suffix: &'static str,
}

fn tray_copy(locale: &str) -> TrayCopy {
    match locale {
        "zh-TW" => TrayCopy {
            open: "打開面板",
            dnd: "暫停通知",
            settings: "設定",
            quit: "退出 Irisport",
            tooltip_empty: "Irisport · 暫無待查看結果",
            tooltip_prefix: "Irisport · ",
            tooltip_suffix: " 筆待查看結果",
        },
        "en-US" => TrayCopy {
            open: "Open Panel",
            dnd: "Pause Notifications",
            settings: "Settings",
            quit: "Quit Irisport",
            tooltip_empty: "Irisport · No pending results",
            tooltip_prefix: "Irisport · ",
            tooltip_suffix: " pending",
        },
        _ => TrayCopy {
            open: "打开面板",
            dnd: "暂停通知",
            settings: "设置",
            quit: "退出 Irisport",
            tooltip_empty: "Irisport · 暂无待查看结果",
            tooltip_prefix: "Irisport · ",
            tooltip_suffix: " 个待查看结果",
        },
    }
}

fn build_menu(app: &AppHandle, locale: &str, dnd: bool) -> tauri::Result<Menu<tauri::Wry>> {
    let copy = tray_copy(locale);
    let open = MenuItem::with_id(app, "open", copy.open, true, None::<&str>)?;
    let dnd_item = CheckMenuItem::with_id(app, "dnd", copy.dnd, true, dnd, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", copy.settings, true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", copy.quit, true, None::<&str>)?;
    Menu::with_items(app, &[&open, &dnd_item, &settings, &sep, &quit])
}

pub fn create(app: &AppHandle, count: i64) -> tauri::Result<()> {
    let (locale, dnd) = app
        .try_state::<Store>()
        .map(|store| {
            (
                commands::saved_locale(&store),
                store.preference_bool("dnd_enabled", false),
            )
        })
        .unwrap_or_else(|| ("zh-CN".to_string(), false));
    let menu = build_menu(app, &locale, dnd)?;
    let tray = TrayIconBuilder::with_id(TRAY_ID)
        .icon(icon_for_count(count)?)
        .icon_as_template(true)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .tooltip("Irisport")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => panel::toggle(app, None),
            "dnd" => {
                if let Some(store) = app.try_state::<Store>() {
                    let next = !store.preference_bool("dnd_enabled", false);
                    let _ = store.meta_set("dnd_enabled", if next { "true" } else { "false" });
                    rebuild_menu(app);
                    let _ = app.emit("preferences-updated", ());
                }
            }
            "settings" => {
                panel::hide(app);
                let _ = commands::show_settings(app, None);
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } = event
            {
                panel::toggle(tray.app_handle(), Some(rect));
            }
        })
        .build(app)?;

    update_tray(app, &tray, count);
    Ok(())
}

pub fn rebuild_menu(app: &AppHandle) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let (locale, dnd) = app
        .try_state::<Store>()
        .map(|store| {
            (
                commands::saved_locale(&store),
                store.preference_bool("dnd_enabled", false),
            )
        })
        .unwrap_or_else(|| ("zh-CN".to_string(), false));
    if let Ok(menu) = build_menu(app, &locale, dnd) {
        let _ = tray.set_menu(Some(menu));
    }
    refresh(app);
}

fn icon_for_count(count: i64) -> tauri::Result<Image<'static>> {
    #[cfg(target_os = "macos")]
    let bytes = macos::template_bytes(count > 0);
    #[cfg(not(target_os = "macos"))]
    let bytes: &[u8] = if count <= 0 {
        include_bytes!("../icons/tray.png")
    } else {
        include_bytes!("../icons/tray-unread.png")
    };
    Image::from_bytes(bytes)
}

pub fn set_count(app: &AppHandle, count: i64) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    #[cfg(not(target_os = "macos"))]
    if let Ok(icon) = icon_for_count(count) {
        let _ = tray.set_icon(Some(icon));
    }
    update_tray(app, &tray, count);
}

pub fn refresh(app: &AppHandle) {
    if let Some(store) = app.try_state::<Store>() {
        if let Ok(count) = store.count_unread() {
            set_count(app, count);
        }
    }
}

fn update_tray(app: &AppHandle, tray: &TrayIcon, count: i64) {
    let store = app.try_state::<Store>();
    let show_count = store
        .as_ref()
        .map(|s| s.preference_bool("show_unread_count", false))
        .unwrap_or(false);
    let locale = store
        .as_ref()
        .map(|s| commands::saved_locale(s))
        .unwrap_or_else(|| "zh-CN".to_string());
    let copy = tray_copy(&locale);
    let title = if show_count && count > 0 {
        count.to_string()
    } else {
        String::new()
    };
    let _ = tray.set_title(Some(title.as_str()));
    let tooltip = if count > 0 {
        format!("{}{count}{}", copy.tooltip_prefix, copy.tooltip_suffix)
    } else {
        copy.tooltip_empty.to_string()
    };
    let _ = tray.set_tooltip(Some(tooltip.as_str()));
    #[cfg(target_os = "macos")]
    macos::set_unread_appearance(tray, count > 0);
}
