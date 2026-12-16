use crate::antigravity;
use crate::claude;
use crate::copilot;
use crate::cursor;
use crate::gemini_cli;
use crate::hooks_config;
use crate::kimi_code;
use crate::opencode;
use crate::panel;
use crate::paths;
use crate::pi;
use crate::qoder;
use crate::quota;
use crate::sources::{self, ReadSignal, SourceKind};
use crate::store::{SessionView, Store};
use crate::tray;
use crate::windsurf;
use crate::workbuddy;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Serialize)]
pub struct SourceStatusView {
    source: String,
    label: String,
    description: String,
    brand_color: String,
    enabled: bool,
    installed: bool,
    configured: bool,
    update_available: bool,
    access_verified: bool,
    verified_current: bool,
    runtime_ready: bool,
    issue: Option<String>,
    checked_at: i64,
    supports_completion: bool,
    supports_open: bool,
    supports_auto_read: bool,
    experimental: bool,
    visible_in_panel: bool,
    last_event_at: Option<i64>,
    rejected_count: usize,
    config_path: String,
}

#[derive(Serialize)]
pub struct AppStatusView {
    sources: Vec<SourceStatusView>,
    data_path: String,
    version: String,
}

#[derive(Serialize)]
pub struct PreferencesView {
    show_unread_count: bool,
    notifications_enabled: bool,
    notification_sound: bool,
    show_excerpt_in_notification: bool,
    compact_panel: bool,
    global_shortcut_enabled: bool,
    dnd_enabled: bool,
    theme: String,
    locale: String,
    quota_hover_mode: String,
    quota_columns: u8,
    hidden_panel_sources: Vec<String>,
    quota_source_order: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateCheckView {
    pub current_version: String,
    pub latest_version: Option<String>,
    pub has_update: bool,
    pub release_url: String,
}

#[derive(Serialize)]
pub struct OpenResultView {
    ok: bool,
    message: Option<String>,
}

#[tauri::command]
pub fn list_sessions(store: State<Store>) -> Result<Vec<SessionView>, String> {
    store.list_sessions()
}

#[tauri::command]
pub fn open_session(
    app: AppHandle,
    store: State<Store>,
    source: String,
    session_id: String,
) -> Result<OpenResultView, String> {
    let Some(identity) = store.session_identity(&source, &session_id)? else {
        return Ok(OpenResultView {
            ok: false,
            message: Some("会话不存在".to_string()),
        });
    };
    if !sources::supports_open(&identity.source) {
        return Ok(OpenResultView {
            ok: false,
            message: Some(format!(
                "{} 暂不支持回到原会话",
                sources::label(&identity.source)
            )),
        });
    }

    let result = match sources::kind(&identity.source) {
        SourceKind::Codex => {
            let url = sources::open_url(&identity.source, &identity.session_id)
                .ok_or_else(|| "缺少 Codex 会话地址".to_string())?;
            run_open(Command::new("/usr/bin/open").arg(&url))
        }
        SourceKind::KimiCode => run_open(Command::new("/usr/bin/open").args(["-a", "Kimi Code"])),
        SourceKind::WorkBuddy => run_open(Command::new("/usr/bin/open").args(["-a", "WorkBuddy"])),
        SourceKind::Antigravity => {
            let app_name = resolve_antigravity_host_app();
            run_open(Command::new("/usr/bin/open").args(["-a", app_name]))
        }
        SourceKind::Qoder => {
            let app_name = if Path::new("/Applications/Qoder CN.app").exists() {
                "Qoder CN"
            } else {
                "Qoder"
            };
            run_open(Command::new("/usr/bin/open").args(["-a", app_name]))
        }
        SourceKind::Claude => run_open(Command::new("/usr/bin/open").args(["-a", "Claude"])),
        SourceKind::Cursor => run_open(Command::new("/usr/bin/open").args(["-a", "Cursor"])),
        SourceKind::Windsurf => run_open(Command::new("/usr/bin/open").args(["-a", "Windsurf"])),
        kind @ (SourceKind::GeminiCli
        | SourceKind::Copilot
        | SourceKind::OpenCode
        | SourceKind::Pi) => match resolve_cli_host_app(kind) {
            Some(app_path) => run_open(Command::new("/usr/bin/open").args(["-a", &app_path])),
            None => OpenResultView {
                ok: false,
                message: Some(format!(
                    "未找到运行中的 {} 终端窗口",
                    sources::label(&identity.source)
                )),
            },
        },
        _ => OpenResultView {
            ok: false,
            message: Some("该来源暂不支持打开结果".to_string()),
        },
    };

    if result.ok {
        if sources::capabilities(&identity.source).read_sync_mode
            == sources::ReadSyncMode::ManualOnly
            && identity.state != "running"
            && store
                .dismiss_session(&identity.source, &identity.session_id)
                .unwrap_or(false)
        {
            tray::refresh(&app);
            let _ = app.emit("sessions-updated", ());
        }
        panel::hide(&app);
    }

    Ok(result)
}

fn is_cli_process_command(command: &str, kind: SourceKind) -> bool {
    let cmd = command.trim();
    match kind {
        SourceKind::OpenCode => {
            !cmd.contains("serve --service")
                && (cmd == "opencode"
                    || cmd.starts_with("opencode ")
                    || cmd.contains("/opencode ")
                    || cmd.ends_with("/opencode")
                    || cmd.contains("/opencode.exe"))
        }
        SourceKind::GeminiCli => {
            cmd.contains("@google/gemini-cli")
                || cmd.contains("/bin/gemini")
                || cmd.contains("gemini-cli")
                || cmd == "gemini"
                || cmd.starts_with("gemini ")
        }
        SourceKind::Copilot => {
            cmd.contains("github-copilot")
                || cmd.contains("copilot-cli")
                || cmd.contains("/bin/copilot")
                || cmd == "copilot"
                || cmd.starts_with("copilot ")
        }
        SourceKind::Pi => {
            cmd.contains("pi-coding-agent")
                || cmd.contains("/bin/pi")
                || cmd == "pi"
                || cmd.starts_with("pi ")
        }
        _ => false,
    }
}

fn extract_app_bundle_path(command: &str) -> Option<String> {
    let trimmed = command.trim();
    if let Some(idx) = trimmed.find(".app/") {
        return Some(trimmed[..idx + 4].to_string());
    }
    if trimmed.ends_with(".app") {
        return Some(trimmed.to_string());
    }
    None
}

fn resolve_cli_host_app_from_ps(ps_output: &str, kind: SourceKind) -> Option<String> {
    let mut tree: HashMap<u32, (u32, String)> = HashMap::new();
    let mut candidates = Vec::new();
    for line in ps_output.lines() {
        let trimmed = line.trim_start();
        if trimmed.is_empty() {
            continue;
        }
        let Some((pid_str, after_pid)) = trimmed.split_once(char::is_whitespace) else {
            continue;
        };
        let Ok(pid) = pid_str.parse::<u32>() else {
            continue;
        };
        let after_pid = after_pid.trim_start();
        let Some((ppid_str, cmd)) = after_pid.split_once(char::is_whitespace) else {
            continue;
        };
        let Ok(ppid) = ppid_str.parse::<u32>() else {
            continue;
        };
        let cmd = cmd.trim_start();
        if is_cli_process_command(cmd, kind) {
            candidates.push(pid);
        }
        tree.insert(pid, (ppid, cmd.to_string()));
    }

    for start_pid in candidates {
        let mut seen = HashSet::new();
        let mut cursor = start_pid;
        for _ in 0..20 {
            if !seen.insert(cursor) {
                break;
            }
            let Some((ppid, cmd)) = tree.get(&cursor) else {
                break;
            };
            if let Some(app_path) = extract_app_bundle_path(cmd) {
                return Some(app_path);
            }
            if *ppid <= 1 || *ppid == cursor {
                break;
            }
            cursor = *ppid;
        }
    }
    None
}

fn resolve_cli_host_app(kind: SourceKind) -> Option<String> {
    let output = Command::new("/bin/ps")
        .args(["-ww", "-axo", "pid=,ppid=,command="])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    resolve_cli_host_app_from_ps(&text, kind)
}

fn resolve_antigravity_host_app() -> &'static str {
    if let Ok(output) = Command::new("/bin/ps").args(["-ww", "-axo", "command="]).output() {
        if output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout);
            if text.contains("/Applications/Antigravity.app/") {
                return "Antigravity";
            }
            if text.contains("/Applications/Visual Studio Code - Insiders.app/") {
                return "Visual Studio Code - Insiders";
            }
            if text.contains("/Applications/Visual Studio Code.app/") {
                return "Visual Studio Code";
            }
        }
    }
    if Path::new("/Applications/Antigravity.app").exists() {
        "Antigravity"
    } else {
        "Visual Studio Code"
    }
}

#[tauri::command]
pub fn dismiss_session(
    app: AppHandle,
    store: State<Store>,
    source: String,
    session_id: String,
) -> Result<bool, String> {
    let dismissed = store.dismiss_session(&source, &session_id)?;
    if dismissed {
        if let Ok(count) = store.count_unread() {
            tray::set_count(&app, count);
        }
        let _ = app.emit("sessions-updated", ());
    }
    Ok(dismissed)
}

#[tauri::command]
pub fn dismiss_all_sessions(app: AppHandle, store: State<Store>) -> Result<usize, String> {
    let dismissed = store.dismiss_all_sessions()?;
    if dismissed > 0 {
        if let Ok(count) = store.count_unread() {
            tray::set_count(&app, count);
        }
        let _ = app.emit("sessions-updated", ());
    }
    Ok(dismissed)
}

#[tauri::command]
pub fn install_source(
    app: AppHandle,
    store: State<Store>,
    source: String,
) -> Result<AppStatusView, String> {
    let source = sources::canonical(&source);
    ensure_hook_binary(&app)?;
    let command = format!(
        "/bin/sh \"{}\" --source {source}",
        paths::hook_wrapper().display()
    );
    match sources::kind(source) {
        SourceKind::Codex => hooks_config::install(&command)?,
        SourceKind::KimiCode => kimi_code::install(&command)?,
        SourceKind::WorkBuddy => workbuddy::install(&command)?,
        SourceKind::Antigravity => antigravity::install(&command)?,
        SourceKind::Qoder => qoder::install(&command)?,
        SourceKind::Claude => claude::install(&command)?,
        SourceKind::Cursor => cursor::install(&command)?,
        SourceKind::Windsurf => windsurf::install(&command)?,
        SourceKind::GeminiCli => gemini_cli::install(&command)?,
        SourceKind::Copilot => copilot::install(&command)?,
        SourceKind::OpenCode => opencode::install(&command)?,
        SourceKind::Pi => pi::install(&command)?,
        _ => return Err("该来源不支持自动连接".to_string()),
    }
    if let Some(mut list) = store.enabled_sources()? {
        if !list.iter().any(|item| sources::canonical(item) == source) {
            list.push(source.to_string());
            store.set_enabled_sources(&list)?;
        }
    }
    store.meta_set(
        &format!("hooks_installed_at:{source}"),
        &now_ms().to_string(),
    )?;
    let _ = app.emit("source-status-updated", ());
    app_status(store)
}

#[tauri::command]
pub fn uninstall_source(
    app: AppHandle,
    store: State<Store>,
    source: String,
) -> Result<AppStatusView, String> {
    match sources::kind(sources::canonical(&source)) {
        SourceKind::Codex => {
            hooks_config::uninstall()?;
        }
        SourceKind::KimiCode => {
            kimi_code::uninstall()?;
        }
        SourceKind::WorkBuddy => {
            workbuddy::uninstall()?;
        }
        SourceKind::Antigravity => {
            antigravity::uninstall()?;
        }
        SourceKind::Qoder => {
            qoder::uninstall()?;
        }
        SourceKind::Claude => {
            claude::uninstall()?;
        }
        SourceKind::Cursor => {
            cursor::uninstall()?;
        }
        SourceKind::Windsurf => {
            windsurf::uninstall()?;
        }
        SourceKind::GeminiCli => {
            gemini_cli::uninstall()?;
        }
        SourceKind::Copilot => {
            copilot::uninstall()?;
        }
        SourceKind::OpenCode => {
            opencode::uninstall()?;
        }
        SourceKind::Pi => {
            pi::uninstall()?;
        }
        _ => return Err("该来源不支持断开连接".to_string()),
    }
    let _ = app.emit("source-status-updated", ());
    app_status(store)
}

#[tauri::command]
pub fn enable_source(
    app: AppHandle,
    store: State<Store>,
    source: String,
) -> Result<AppStatusView, String> {
    let source = sources::canonical(&source);
    if !sources::accepts_events(source) {
        return Err("该来源不支持启用".to_string());
    }
    let mut list = match store.enabled_sources()? {
        Some(existing) => existing,
        None => current_configured_sources(),
    };
    if !list.iter().any(|item| sources::canonical(item) == source) {
        list.push(source.to_string());
        store.set_enabled_sources(&list)?;
    }
    let _ = app.emit("source-status-updated", ());
    app_status(store)
}

#[tauri::command]
pub fn disable_source(
    app: AppHandle,
    store: State<Store>,
    source: String,
) -> Result<AppStatusView, String> {
    let source = sources::canonical(&source);
    match sources::kind(source) {
        SourceKind::Codex => {
            let _ = hooks_config::uninstall();
        }
        SourceKind::KimiCode => {
            let _ = kimi_code::uninstall();
        }
        SourceKind::WorkBuddy => {
            let _ = workbuddy::uninstall();
        }
        SourceKind::Antigravity => {
            let _ = antigravity::uninstall();
        }
        SourceKind::Qoder => {
            let _ = qoder::uninstall();
        }
        SourceKind::Claude => {
            let _ = claude::uninstall();
        }
        SourceKind::Cursor => {
            let _ = cursor::uninstall();
        }
        SourceKind::Windsurf => {
            let _ = windsurf::uninstall();
        }
        SourceKind::GeminiCli => {
            let _ = gemini_cli::uninstall();
        }
        SourceKind::Copilot => {
            let _ = copilot::uninstall();
        }
        SourceKind::OpenCode => {
            let _ = opencode::uninstall();
        }
        SourceKind::Pi => {
            let _ = pi::uninstall();
        }
        _ => return Err("该来源不支持移除".to_string()),
    }
    let mut list = match store.enabled_sources()? {
        Some(existing) => existing,
        None => current_configured_sources(),
    };
    list.retain(|item| sources::canonical(item) != source);
    store.set_enabled_sources(&list)?;
    let mut hidden = store.hidden_panel_sources()?;
    if hidden.iter().any(|item| item == source) {
        hidden.retain(|item| item != source);
        store.set_hidden_panel_sources(&hidden)?;
    }
    let _ = app.emit("source-status-updated", ());
    let _ = app.emit("preferences-updated", ());
    app_status(store)
}

#[tauri::command]
pub fn set_source_panel_visible(
    app: AppHandle,
    store: State<Store>,
    source: String,
    visible: bool,
) -> Result<AppStatusView, String> {
    let canonical = sources::canonical(&source).to_string();
    if !sources::ALL.contains(&canonical.as_str()) {
        return Err("未知来源".to_string());
    }
    let mut hidden = store.hidden_panel_sources()?;
    if visible {
        hidden.retain(|item| item != &canonical);
    } else if !hidden.iter().any(|item| item == &canonical) {
        hidden.push(canonical);
    }
    store.set_hidden_panel_sources(&hidden)?;
    let _ = app.emit("source-status-updated", ());
    let _ = app.emit("preferences-updated", ());
    app_status(store)
}

#[tauri::command]
pub fn list_quotas(app: AppHandle, store: State<Store>) -> Result<Vec<quota::QuotaItem>, String> {
    Ok(quota::list_quotas(Some(&app), &store))
}

#[tauri::command]
pub fn app_status(store: State<Store>) -> Result<AppStatusView, String> {
    build_status(&store)
}

pub fn saved_theme(store: &Store) -> String {
    match store
        .meta_get("theme")
        .ok()
        .flatten()
        .as_deref()
    {
        Some("light") => "light".to_string(),
        Some("dark") => "dark".to_string(),
        _ => "system".to_string(),
    }
}

pub fn parse_theme(value: &str) -> Option<tauri::Theme> {
    match value {
        "dark" => Some(tauri::Theme::Dark),
        "light" => Some(tauri::Theme::Light),
        _ => None,
    }
}

pub fn apply_theme(app: &AppHandle, theme: &str) {
    let resolved = parse_theme(theme);
    for label in ["panel", "settings"] {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.set_theme(resolved);
        }
    }
}

pub fn saved_locale(store: &Store) -> String {
    match store
        .meta_get("locale")
        .ok()
        .flatten()
        .as_deref()
    {
        Some("zh-TW") => "zh-TW".to_string(),
        Some("en-US") => "en-US".to_string(),
        _ => "zh-CN".to_string(),
    }
}

pub fn saved_quota_hover_mode(store: &Store) -> String {
    match store
        .meta_get("quota_hover_mode")
        .ok()
        .flatten()
        .as_deref()
    {
        Some("popover") => "popover".to_string(),
        _ => "inline".to_string(),
    }
}

pub fn saved_quota_columns(store: &Store) -> u8 {
    match store
        .meta_get("quota_columns")
        .ok()
        .flatten()
        .and_then(|value| value.parse::<u8>().ok())
    {
        Some(3) => 3,
        Some(5) => 5,
        _ => 4,
    }
}

pub fn panel_width_for_columns(columns: u8) -> f64 {
    match columns {
        3 => 204.0,
        5 => 332.0,
        _ => 268.0,
    }
}

#[tauri::command]
pub fn preferences(store: State<Store>) -> PreferencesView {
    PreferencesView {
        show_unread_count: store.preference_bool("show_unread_count", false),
        notifications_enabled: store.preference_bool("notifications_enabled", false),
        notification_sound: store.preference_bool("notification_sound", false),
        show_excerpt_in_notification: store.preference_bool("show_excerpt_in_notification", true),
        compact_panel: store.preference_bool("compact_panel", false),
        global_shortcut_enabled: store.preference_bool("global_shortcut_enabled", true),
        dnd_enabled: store.preference_bool("dnd_enabled", false),
        theme: saved_theme(&store),
        locale: saved_locale(&store),
        quota_hover_mode: saved_quota_hover_mode(&store),
        quota_columns: saved_quota_columns(&store),
        hidden_panel_sources: store.hidden_panel_sources().unwrap_or_default(),
        quota_source_order: store.quota_source_order().unwrap_or_default(),
    }
}

#[tauri::command]
pub fn set_quota_source_order(
    app: AppHandle,
    store: State<Store>,
    sources: Vec<String>,
) -> Result<(), String> {
    store.set_quota_source_order(&sources)?;
    let _ = app.emit("source-status-updated", ());
    let _ = app.emit("preferences-updated", ());
    Ok(())
}

#[tauri::command]
pub fn set_quota_columns(
    app: AppHandle,
    store: State<Store>,
    columns: u8,
) -> Result<(), String> {
    if !matches!(columns, 3 | 4 | 5) {
        return Err("无效的列数".to_string());
    }
    store.meta_set("quota_columns", &columns.to_string())?;
    if let Some(window) = app.get_webview_window("panel") {
        let scale = window.scale_factor().unwrap_or(1.0);
        let height = window
            .inner_size()
            .map(|size| size.height as f64 / scale)
            .unwrap_or(520.0)
            .clamp(96.0, 680.0);
        let _ = window.set_size(tauri::LogicalSize::new(
            panel_width_for_columns(columns),
            height,
        ));
    }
    let _ = app.emit("preferences-updated", ());
    Ok(())
}

#[tauri::command]
pub fn set_quota_hover_mode(app: AppHandle, store: State<Store>, mode: String) -> Result<(), String> {
    if !matches!(mode.as_str(), "inline" | "popover") {
        return Err("未知悬停展示模式".to_string());
    }
    store.meta_set("quota_hover_mode", &mode)?;
    let _ = app.emit("preferences-updated", ());
    Ok(())
}

#[tauri::command]
pub fn set_locale(app: AppHandle, store: State<Store>, locale: String) -> Result<(), String> {
    if !matches!(locale.as_str(), "zh-CN" | "zh-TW" | "en-US") {
        return Err("未知界面语言".to_string());
    }
    store.meta_set("locale", &locale)?;
    tray::rebuild_menu(&app);
    let _ = app.emit("preferences-updated", ());
    Ok(())
}

#[tauri::command]
pub fn set_theme(app: AppHandle, store: State<Store>, theme: String) -> Result<(), String> {
    if !matches!(theme.as_str(), "system" | "light" | "dark") {
        return Err("未知外观主题".to_string());
    }
    store.meta_set("theme", &theme)?;
    apply_theme(&app, &theme);
    let _ = app.emit("preferences-updated", ());
    Ok(())
}

pub fn sync_global_shortcut(app: &AppHandle, enabled: bool) {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut};
        let shortcut = Shortcut::new(Some(Modifiers::ALT), Code::KeyI);
        let manager = app.global_shortcut();
        if enabled {
            if !manager.is_registered(shortcut) {
                if let Err(error) = manager.register(shortcut) {
                    eprintln!("irisport: 注册全局快捷键 Option+I 失败: {error}");
                }
            }
        } else if manager.is_registered(shortcut) {
            let _ = manager.unregister(shortcut);
        }
    }
}

#[tauri::command]
pub fn set_preference(
    app: AppHandle,
    store: State<Store>,
    key: String,
    value: bool,
) -> Result<(), String> {
    const KEYS: [&str; 7] = [
        "show_unread_count",
        "notifications_enabled",
        "notification_sound",
        "show_excerpt_in_notification",
        "compact_panel",
        "global_shortcut_enabled",
        "dnd_enabled",
    ];
    if !KEYS.contains(&key.as_str()) {
        return Err("未知偏好设置".to_string());
    }
    store.meta_set(&key, if value { "true" } else { "false" })?;
    match key.as_str() {
        "show_unread_count" => tray::refresh(&app),
        "dnd_enabled" => tray::rebuild_menu(&app),
        "global_shortcut_enabled" => sync_global_shortcut(&app, value),
        _ => {}
    }
    let _ = app.emit("preferences-updated", ());
    Ok(())
}

const REPO_RELEASES_URL: &str = "https://github.com/JacoryCYJin/irisport/releases";
const REPO_RELEASES_API: &str = "https://api.github.com/repos/JacoryCYJin/irisport/releases/latest";

fn parse_semver_tuple(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major: u64 = parts.next()?.parse().ok()?;
    let minor: u64 = parts.next().unwrap_or("0").parse().ok()?;
    let patch: u64 = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

fn is_newer_version(latest: &str, current: &str) -> bool {
    match (parse_semver_tuple(latest), parse_semver_tuple(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

#[tauri::command]
pub fn check_for_updates() -> Result<UpdateCheckView, String> {
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let output = Command::new("/usr/bin/curl")
        .args([
            "-sS",
            "-L",
            "--max-time",
            "6",
            "-w",
            "\n%{http_code}",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            "User-Agent: Irisport",
            REPO_RELEASES_API,
        ])
        .output()
        .map_err(|error| error.to_string())?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "请求 GitHub 失败".to_string()
        } else {
            stderr
        });
    }

    let raw = String::from_utf8_lossy(&output.stdout);
    let Some((body, code_str)) = raw.trim_end().rsplit_once('\n') else {
        return Err("无效响应".to_string());
    };
    let status_code = code_str.trim().parse::<u16>().unwrap_or(0);
    if status_code == 404 {
        return Ok(UpdateCheckView {
            current_version,
            latest_version: None,
            has_update: false,
            release_url: REPO_RELEASES_URL.to_string(),
        });
    }
    if status_code != 200 {
        return Err(format!("HTTP {status_code}"));
    }

    let json: serde_json::Value =
        serde_json::from_str(body).map_err(|error| error.to_string())?;
    let tag = json
        .get("tag_name")
        .and_then(|v| v.as_str())
        .map(ToString::to_string);
    let release_url = json
        .get("html_url")
        .and_then(|v| v.as_str())
        .filter(|u| u.starts_with("https://github.com/JacoryCYJin/irisport"))
        .unwrap_or(REPO_RELEASES_URL)
        .to_string();
    let has_update = tag
        .as_deref()
        .map(|latest| is_newer_version(latest, &current_version))
        .unwrap_or(false);

    Ok(UpdateCheckView {
        current_version,
        latest_version: tag,
        has_update,
        release_url,
    })
}

#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), String> {
    if !url.starts_with("https://github.com/JacoryCYJin/irisport") {
        return Err("不允许打开非官方仓库地址".to_string());
    }
    let output = Command::new("/usr/bin/open")
        .arg(&url)
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(if stderr.is_empty() {
            "打开链接失败".to_string()
        } else {
            stderr
        })
    }
}

#[tauri::command]
pub fn hide_panel(app: AppHandle) {
    panel::hide(&app);
}

#[tauri::command]
pub fn show_panel(app: AppHandle) {
    panel::show(&app);
}

#[tauri::command]
pub fn set_panel_height(
    app: AppHandle,
    store: State<Store>,
    height: f64,
    width: Option<f64>,
) -> Result<(), String> {
    let Some(window) = app.get_webview_window("panel") else {
        return Ok(());
    };
    let width = width
        .unwrap_or_else(|| panel_width_for_columns(saved_quota_columns(&store)))
        .clamp(140.0, 360.0);
    let height = height.clamp(96.0, 680.0);
    window
        .set_size(tauri::LogicalSize::new(width, height))
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn open_settings(app: AppHandle, section: Option<String>) -> Result<(), String> {
    show_settings(&app, section)
}

#[tauri::command]
pub fn open_source(source: String) -> Result<(), String> {
    let result = match sources::kind(sources::canonical(&source)) {
        SourceKind::Codex => Command::new("/usr/bin/open")
            .arg("codex://settings")
            .status(),
        SourceKind::KimiCode => Command::new("/usr/bin/open")
            .args(["-a", "Kimi Code"])
            .status(),
        SourceKind::WorkBuddy => Command::new("/usr/bin/open")
            .args(["-a", "WorkBuddy"])
            .status(),
        SourceKind::Antigravity => Command::new("/usr/bin/open")
            .args(["-a", "Antigravity"])
            .status(),
        SourceKind::Qoder => {
            let app_name = if Path::new("/Applications/Qoder CN.app").exists() {
                "Qoder CN"
            } else {
                "Qoder"
            };
            Command::new("/usr/bin/open")
                .args(["-a", app_name])
                .status()
        }
        SourceKind::Claude => Command::new("/usr/bin/open")
            .args(["-a", "Claude"])
            .status(),
        SourceKind::Cursor => Command::new("/usr/bin/open")
            .args(["-a", "Cursor"])
            .status(),
        SourceKind::Windsurf => Command::new("/usr/bin/open")
            .args(["-a", "Windsurf"])
            .status(),
        kind @ (SourceKind::GeminiCli
        | SourceKind::Copilot
        | SourceKind::OpenCode
        | SourceKind::Pi) => {
            let Some(app_path) = resolve_cli_host_app(kind) else {
                return Err(format!(
                    "未找到运行中的 {} 终端窗口",
                    sources::label(&source)
                ));
            };
            Command::new("/usr/bin/open")
                .args(["-a", &app_path])
                .status()
        }
        _ => return Err("该来源没有可打开的应用".to_string()),
    };
    result
        .map(|status| {
            if status.success() {
                Ok(())
            } else {
                Err("系统未接受打开请求".to_string())
            }
        })
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub fn reveal_path(target: String) -> Result<(), String> {
    let path = match target.as_str() {
        "app-data" => paths::support_dir(),
        "codex-hooks" => hooks_config::hooks_path(),
        "kimi-config" => kimi_code::config_path(),
        "workbuddy-hooks" => workbuddy::config_path(),
        "antigravity-hooks" => antigravity::config_path(),
        "qoder-hooks" => qoder::config_path(),
        "claude-hooks" => claude::config_path(),
        "cursor-hooks" => cursor::config_path(),
        "windsurf-hooks" => windsurf::config_path(),
        "gemini-cli-hooks" => gemini_cli::config_path(),
        "copilot-hooks" => copilot::config_path(),
        "opencode-hooks" => opencode::config_path(),
        "pi-hooks" => pi::config_path(),
        _ => return Err("未知路径".to_string()),
    };
    let mut command = Command::new("/usr/bin/open");
    if path.is_dir() {
        command.arg(&path);
    } else {
        command.arg("-R").arg(&path);
    }
    command
        .status()
        .map_err(|error| error.to_string())?
        .success()
        .then_some(())
        .ok_or_else(|| "系统未接受打开请求".to_string())
}

fn configured_for(kind: SourceKind) -> Result<(bool, usize), String> {
    match kind {
        SourceKind::Codex => hooks_config::configured(),
        SourceKind::KimiCode => kimi_code::configured(),
        SourceKind::WorkBuddy => workbuddy::configured(),
        SourceKind::Antigravity => antigravity::configured(),
        SourceKind::Qoder => qoder::configured(),
        SourceKind::Claude => claude::configured(),
        SourceKind::Cursor => cursor::configured(),
        SourceKind::Windsurf => windsurf::configured(),
        SourceKind::GeminiCli => gemini_cli::configured(),
        SourceKind::Copilot => copilot::configured(),
        SourceKind::OpenCode => opencode::configured(),
        SourceKind::Pi => pi::configured(),
        _ => Ok((false, 0)),
    }
}

fn resolve_cli_binary(name: &str) -> bool {
    let mut candidates = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        candidates.push(home.join(".local/bin").join(name));
        candidates.push(home.join(".npm-global/bin").join(name));
        candidates.push(home.join(".opencode/bin").join(name));
        if let Ok(entries) = fs::read_dir(home.join(".nvm/versions/node")) {
            for entry in entries.flatten() {
                candidates.push(entry.path().join("bin").join(name));
            }
        }
    }
    candidates.push(PathBuf::from("/opt/homebrew/bin").join(name));
    candidates.push(PathBuf::from("/usr/local/bin").join(name));
    if candidates.into_iter().any(|path| path.is_file()) {
        return true;
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            if dir.join(name).is_file() {
                return true;
            }
        }
    }
    false
}

pub fn refresh_hook_binary(app: &AppHandle) -> Result<(), String> {
    let mut total_entries = 0;
    for source in sources::ALL {
        total_entries += configured_for(sources::kind(source))?.1;
    }
    if total_entries == 0 {
        return Ok(());
    }
    copy_hook_binary(app)
}

pub fn show_settings(app: &AppHandle, section: Option<String>) -> Result<(), String> {
    let section = match section.as_deref() {
        Some("general" | "notifications" | "sources") => section,
        _ => None,
    };
    if let Some(window) = app.get_webview_window("settings") {
        if let Some(section) = section {
            let _ = app.emit("settings-navigate", section);
        }
        #[cfg(target_os = "macos")]
        let _ = app.show();
        let _ = window.show();
        let _ = window.set_focus();
        return Ok(());
    }

    let query = section
        .map(|section| format!("index.html?view=settings&section={section}"))
        .unwrap_or_else(|| "index.html?view=settings".to_string());
    let theme = saved_theme(&app.state::<Store>());
    let window =
        tauri::WebviewWindowBuilder::new(app, "settings", tauri::WebviewUrl::App(query.into()))
            .title("")
            .theme(parse_theme(&theme))
            .inner_size(680.0, 560.0)
            .min_inner_size(600.0, 480.0)
            .resizable(true)
            .center()
            .build()
            .map_err(|error| error.to_string())?;

    #[cfg(target_os = "macos")]
    let _ = app.show();
    let _ = window.set_focus();
    Ok(())
}

fn ensure_hook_binary(app: &AppHandle) -> Result<(), String> {
    copy_hook_binary(app)?;
    let wrapper = paths::hook_wrapper();
    let script = format!(
        "#!/bin/sh\nBIN=\"{}\"\n[ -x \"$BIN\" ] || exit 0\n\"$BIN\" \"$@\" 2>/dev/null || exit 0\nexit 0\n",
        paths::hook_binary().display()
    );
    fs::write(&wrapper, script).map_err(|error| format!("写入 hook wrapper 失败: {error}"))?;
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755))
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn copy_hook_binary(app: &AppHandle) -> Result<(), String> {
    let source = hook_source(app)?;
    fs::create_dir_all(paths::hook_bin_dir()).map_err(|error| error.to_string())?;
    let binary = paths::hook_binary();
    let temp = paths::hook_bin_dir().join(format!(".irisport-hook-{}.tmp", std::process::id()));
    fs::copy(&source, &temp).map_err(|error| format!("安装 hook 二进制失败: {error}"))?;
    fs::set_permissions(&temp, fs::Permissions::from_mode(0o755))
        .map_err(|error| error.to_string())?;
    fs::rename(&temp, &binary).map_err(|error| error.to_string())?;
    Ok(())
}

fn current_configured_sources() -> Vec<String> {
    sources::ALL
        .iter()
        .copied()
        .filter(|source| {
            configured_for(sources::kind(source))
                .map(|(ok, _)| ok)
                .unwrap_or(false)
        })
        .map(ToString::to_string)
        .collect()
}

fn build_status(store: &Store) -> Result<AppStatusView, String> {
    let mut source_statuses = Vec::new();
    let runtime_ready = hook_runtime_ready();
    let checked_at = now_ms();
    let explicit_enabled = store.enabled_sources()?;
    let hidden_panel = store.hidden_panel_sources()?;
    for source in sources::ALL {
        let kind = sources::kind(source);
        let mut issue = None;
        let (configured, entries) = match configured_for(kind) {
            Ok(result) => result,
            Err(error) => {
                issue = Some(format!("配置无法读取：{error}"));
                (false, 0)
            }
        };
        if configured && !runtime_ready {
            issue = Some("Hook 执行文件缺失或不可执行".to_string());
        }
        if configured && issue.is_none() {
            match match kind {
                SourceKind::Codex => hooks_config::uses_current_wrapper(),
                SourceKind::KimiCode => kimi_code::uses_current_wrapper(),
                SourceKind::WorkBuddy => workbuddy::uses_current_wrapper(),
                SourceKind::Antigravity => antigravity::uses_current_wrapper(),
                SourceKind::Qoder => qoder::uses_current_wrapper(),
                SourceKind::Claude => claude::uses_current_wrapper(),
                SourceKind::Cursor => cursor::uses_current_wrapper(),
                SourceKind::Windsurf => windsurf::uses_current_wrapper(),
                SourceKind::GeminiCli => gemini_cli::uses_current_wrapper(),
                SourceKind::Copilot => copilot::uses_current_wrapper(),
                SourceKind::OpenCode => opencode::uses_current_wrapper(),
                SourceKind::Pi => pi::uses_current_wrapper(),
                _ => Ok(true),
            } {
                Ok(true) => {}
                Ok(false) => issue = Some("Hook 配置指向了旧路径".to_string()),
                Err(error) => issue = Some(format!("Hook 路径检查失败：{error}")),
            }
        }
        let expected_entries = match kind {
            SourceKind::Codex => hooks_config::expected_entries(),
            SourceKind::KimiCode => kimi_code::expected_entries(),
            SourceKind::WorkBuddy => workbuddy::expected_entries(),
            SourceKind::Antigravity => antigravity::expected_entries(),
            SourceKind::Qoder => qoder::expected_entries(),
            SourceKind::Claude => claude::expected_entries(),
            SourceKind::Cursor => cursor::expected_entries(),
            SourceKind::Windsurf => windsurf::expected_entries(),
            SourceKind::GeminiCli => gemini_cli::expected_entries(),
            SourceKind::Copilot => copilot::expected_entries(),
            SourceKind::OpenCode => opencode::expected_entries(),
            SourceKind::Pi => pi::expected_entries(),
            _ => 0,
        };
        let installed = match kind {
            SourceKind::Codex => Path::new("/Applications/ChatGPT.app").exists(),
            SourceKind::KimiCode => Path::new("/Applications/Kimi Code.app").exists(),
            SourceKind::WorkBuddy => Path::new("/Applications/WorkBuddy.app").exists(),
            SourceKind::Antigravity => Path::new("/Applications/Antigravity.app").exists(),
            SourceKind::Qoder => {
                Path::new("/Applications/Qoder CN.app").exists()
                    || Path::new("/Applications/Qoder.app").exists()
            }
            SourceKind::Claude => {
                Path::new("/Applications/Claude.app").exists() || paths::claude_home().is_dir()
            }
            SourceKind::Cursor => {
                Path::new("/Applications/Cursor.app").exists()
                    || cursor::config_path().is_file()
            }
            SourceKind::Windsurf => {
                Path::new("/Applications/Windsurf.app").exists()
                    || windsurf::config_path().is_file()
            }
            SourceKind::GeminiCli => {
                resolve_cli_binary("gemini") || gemini_cli::config_path().is_file()
            }
            SourceKind::Copilot => {
                resolve_cli_binary("copilot") || paths::copilot_home().is_dir()
            }
            SourceKind::OpenCode => {
                resolve_cli_binary("opencode") || paths::opencode_home().is_dir()
            }
            SourceKind::Pi => resolve_cli_binary("pi") || paths::pi_home().is_dir(),
            _ => false,
        };
        let config_path = match kind {
            SourceKind::Codex => hooks_config::hooks_path(),
            SourceKind::KimiCode => kimi_code::config_path(),
            SourceKind::WorkBuddy => workbuddy::config_path(),
            SourceKind::Antigravity => antigravity::config_path(),
            SourceKind::Qoder => qoder::config_path(),
            SourceKind::Claude => claude::config_path(),
            SourceKind::Cursor => cursor::config_path(),
            SourceKind::Windsurf => windsurf::config_path(),
            SourceKind::GeminiCli => gemini_cli::config_path(),
            SourceKind::Copilot => copilot::config_path(),
            SourceKind::OpenCode => opencode::config_path(),
            SourceKind::Pi => pi::config_path(),
            _ => PathBuf::new(),
        };
        let enabled = match &explicit_enabled {
            Some(list) => list.iter().any(|item| sources::canonical(item) == source),
            None => configured,
        };
        let last_event_at = store
            .source_meta_get(source, "last_event_at")?
            .and_then(|value| value.parse::<i64>().ok());
        let hooks_installed_at = store
            .source_meta_get(source, "hooks_installed_at")?
            .and_then(|value| value.parse::<i64>().ok());
        let access_verified = store
            .source_meta_get(source, "access_verified_at")?
            .is_some();
        let verified_current =
            current_config_verified(access_verified, last_event_at, hooks_installed_at);
        let rejected_count = store
            .source_meta_get(source, "rejected_count")?
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(0);
        source_statuses.push(SourceStatusView {
            source: source.to_string(),
            label: sources::label(source).to_string(),
            description: sources::description(source).to_string(),
            brand_color: sources::brand_color(source).to_string(),
            enabled,
            installed,
            configured,
            update_available: configured && entries < expected_entries,
            access_verified,
            verified_current,
            runtime_ready,
            issue,
            checked_at,
            supports_completion: sources::accepts_events(source),
            supports_open: sources::supports_open(source),
            supports_auto_read: sources::read_signal(source) == ReadSignal::Trusted,
            experimental: sources::is_experimental(source),
            visible_in_panel: !hidden_panel.iter().any(|item| item == source),
            last_event_at,
            rejected_count,
            config_path: config_path.display().to_string(),
        });
    }

    Ok(AppStatusView {
        sources: source_statuses,
        data_path: paths::support_dir().display().to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    })
}

fn hook_runtime_ready() -> bool {
    [&paths::hook_binary(), &paths::hook_wrapper()]
        .into_iter()
        .all(|path| executable_file(path))
}

fn executable_file(path: &Path) -> bool {
    fs::metadata(path)
        .map(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

fn current_config_verified(
    access_verified: bool,
    last_event_at: Option<i64>,
    hooks_installed_at: Option<i64>,
) -> bool {
    access_verified
        && hooks_installed_at
            .map(|installed_at| {
                last_event_at
                    .map(|last_event| last_event >= installed_at)
                    .unwrap_or(false)
            })
            .unwrap_or(true)
}

fn run_open(command: &mut Command) -> OpenResultView {
    match command.output() {
        Ok(output) if output.status.success() => OpenResultView {
            ok: true,
            message: None,
        },
        Ok(output) => {
            let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
            OpenResultView {
                ok: false,
                message: Some(if detail.is_empty() {
                    "系统未接受打开请求，提醒已保留。".to_string()
                } else {
                    format!("无法打开结果：{detail}。提醒已保留。")
                }),
            }
        }
        Err(error) => OpenResultView {
            ok: false,
            message: Some(format!("无法发起打开请求：{error}。提醒已保留。")),
        },
    }
}

fn hook_source(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    if let Ok(resource_dir) = app.path().resource_dir() {
        let candidate = resource_dir.join("bin/irisport-hook");
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    let candidate = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("bin/irisport-hook");
    if candidate.is_file() {
        return Ok(candidate);
    }
    Err("找不到 irisport-hook 二进制，请先运行 scripts/prepare-hook.sh".to_string())
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updated_hooks_require_a_new_real_event() {
        assert!(current_config_verified(true, Some(200), Some(100)));
        assert!(!current_config_verified(true, Some(100), Some(200)));
        assert!(!current_config_verified(true, None, Some(200)));
        assert!(current_config_verified(true, Some(100), None));
        assert!(!current_config_verified(false, Some(200), None));
    }

    #[test]
    fn newer_version_compares_semver_tuples() {
        assert!(is_newer_version("v0.2.0", "0.1.0"));
        assert!(is_newer_version("0.1.1", "0.1.0"));
        assert!(!is_newer_version("v0.1.0", "0.1.0"));
        assert!(!is_newer_version("v0.0.9", "0.1.0"));
    }

    #[test]
    fn executable_check_requires_a_file_and_execute_permission() {
        let path =
            std::env::temp_dir().join(format!("irisport-health-executable-{}", std::process::id()));
        fs::write(&path, "test").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(!executable_file(&path));
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(executable_file(&path));
        let _ = fs::remove_file(&path);
        assert!(!executable_file(&path));
    }

    #[test]
    fn quota_columns_maps_to_expected_panel_widths() {
        assert_eq!(panel_width_for_columns(3), 204.0);
        assert_eq!(panel_width_for_columns(4), 268.0);
        assert_eq!(panel_width_for_columns(5), 332.0);
        assert_eq!(panel_width_for_columns(9), 268.0);
    }

    #[test]
    fn resolve_cli_host_app_walks_ancestors_and_ignores_background_serve() {
        let ps = "\
80204     1 /Users/test/.npm-global/lib/node_modules/@opencode/cli/bin/opencode.exe serve --service
 2170 26116 opencode
26116 77081 /bin/zsh -il
77081 76917 /Applications/Visual Studio Code.app/Contents/Frameworks/Code Helper (Plugin).app/Contents/MacOS/Code Helper
76917     1 /Applications/Visual Studio Code.app/Contents/MacOS/Code
";
        assert_eq!(
            resolve_cli_host_app_from_ps(ps, SourceKind::OpenCode).as_deref(),
            Some("/Applications/Visual Studio Code.app")
        );

        let daemon_only = "80204     1 /Users/test/opencode.exe serve --service\n";
        assert_eq!(resolve_cli_host_app_from_ps(daemon_only, SourceKind::OpenCode), None);
    }
}
