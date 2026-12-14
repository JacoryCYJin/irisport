use crate::hook_json::{self, MARKER};
use crate::paths;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

const EXTENSION_SUBPATH: &str = "extensions/irisport.ts";

pub fn config_path() -> PathBuf {
    paths::pi_home().join("settings.json")
}

pub fn extension_path() -> PathBuf {
    paths::pi_home().join(EXTENSION_SUBPATH)
}

pub fn install(command: &str) -> Result<(), String> {
    install_at(&config_path(), &extension_path(), command)
}

pub fn uninstall() -> Result<usize, String> {
    uninstall_at(&config_path(), &extension_path())
}

pub fn uses_current_wrapper() -> Result<bool, String> {
    let ext = extension_path();
    if !ext.exists() {
        return Ok(true);
    }
    let expected = paths::hook_wrapper().display().to_string();
    let content = fs::read_to_string(&ext).map_err(|error| error.to_string())?;
    Ok(!content.contains(MARKER) || content.contains(&expected))
}

pub fn expected_entries() -> usize {
    1
}

pub fn configured() -> Result<(bool, usize), String> {
    configured_at(&config_path(), &extension_path())
}

fn render_extension(command: &str) -> String {
    let escaped_cmd = serde_json::to_string(command).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        r#"import {{ spawnSync }} from "node:child_process";

const HOOK_CMD = {escaped_cmd};

function send(hook_event_name: string, ctx: any) {{
  try {{
    const session_id = ctx?.sessionManager?.getSessionId?.() || ctx?.sessionId || "default";
    const payload = JSON.stringify({{
      hook_event_name,
      session_id,
      cwd: ctx?.cwd,
    }});
    spawnSync("/bin/sh", ["-c", HOOK_CMD], {{
      input: payload,
      stdio: ["pipe", "ignore", "ignore"],
      timeout: 4000,
    }});
  }} catch {{}}
}}

export default function (pi: any) {{
  pi.on("turn_start", async (_event: any, ctx: any) => send("turn_start", ctx));
  pi.on("turn_end", async (_event: any, ctx: any) => send("turn_end", ctx));
  pi.on("session_shutdown", async (_event: any, ctx: any) => send("session_end", ctx));
}}
"#
    )
}

fn install_at(config: &Path, ext: &Path, command: &str) -> Result<(), String> {
    if let Some(parent) = ext.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let temp = ext.with_file_name(format!(".irisport-{}.ts.tmp", std::process::id()));
    fs::write(&temp, render_extension(command)).map_err(|error| error.to_string())?;
    fs::set_permissions(&temp, fs::Permissions::from_mode(0o644))
        .map_err(|error| error.to_string())?;
    fs::rename(&temp, ext).map_err(|error| error.to_string())?;

    let ext_value = ext.display().to_string();
    hook_json::install_string_array_entry(
        "Pi settings.json",
        config,
        "settings.json",
        "extensions",
        &ext_value,
        "pi-settings",
    )
}

fn uninstall_at(config: &Path, ext: &Path) -> Result<usize, String> {
    let removed = hook_json::uninstall_string_array_entry(
        "Pi settings.json",
        config,
        "extensions",
        EXTENSION_SUBPATH,
        "pi-settings",
    )?;
    if ext.exists() {
        let _ = fs::remove_file(ext);
    }
    Ok(removed)
}

fn configured_at(config: &Path, ext: &Path) -> Result<(bool, usize), String> {
    let ext_value = ext.display().to_string();
    let has_entry = hook_json::has_string_array_entry(
        "Pi settings.json",
        config,
        "extensions",
        &ext_value,
    )?;
    let ok = has_entry && ext.is_file();
    Ok((ok, usize::from(ok)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "irisport-pi-{name}-{}-{}",
            std::process::id(),
            hook_json::now_secs()
        ))
    }

    #[test]
    fn install_writes_extension_and_registers_settings_json() {
        let root = temp_dir("preserve");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let config = root.join("settings.json");
        let ext = root.join(EXTENSION_SUBPATH);
        fs::write(&config, r#"{"defaultModel":"claude","extensions":["/tmp/other.ts"]}"#).unwrap();

        install_at(&config, &ext, "/bin/sh /tmp/irisport-hook.sh --source pi").unwrap();
        install_at(&config, &ext, "/bin/sh /tmp/irisport-hook.sh --source pi").unwrap();
        assert_eq!(configured_at(&config, &ext).unwrap(), (true, 1));
        assert!(ext.is_file());
        let text = fs::read_to_string(&config).unwrap();
        assert!(text.contains("/tmp/other.ts"));
        assert!(text.contains("\"defaultModel\""));

        assert_eq!(uninstall_at(&config, &ext).unwrap(), 1);
        assert!(!ext.exists());
        let text = fs::read_to_string(&config).unwrap();
        assert!(text.contains("/tmp/other.ts"));
        assert!(!text.contains(EXTENSION_SUBPATH));
        let _ = fs::remove_dir_all(&root);
    }
}
