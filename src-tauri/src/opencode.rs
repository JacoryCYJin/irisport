use crate::hook_json::{self, MARKER};
use crate::paths;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

const PLUGIN_SUBPATH: &str = "plugins/irisport.js";

pub fn config_path() -> PathBuf {
    paths::opencode_home().join("opencode.json")
}

pub fn plugin_path() -> PathBuf {
    paths::opencode_home().join(PLUGIN_SUBPATH)
}

fn plugin_specifier(plugin: &Path) -> String {
    format!("file://{}", plugin.display())
}

pub fn install(command: &str) -> Result<(), String> {
    install_at(&config_path(), &plugin_path(), command)
}

pub fn uninstall() -> Result<usize, String> {
    uninstall_at(&config_path(), &plugin_path())
}

pub fn uses_current_wrapper() -> Result<bool, String> {
    let plugin = plugin_path();
    if !plugin.exists() {
        return Ok(true);
    }
    let expected = paths::hook_wrapper().display().to_string();
    let content = fs::read_to_string(&plugin).map_err(|error| error.to_string())?;
    Ok(!content.contains(MARKER) || content.contains(&expected))
}

pub fn expected_entries() -> usize {
    1
}

pub fn configured() -> Result<(bool, usize), String> {
    configured_at(&config_path(), &plugin_path())
}

fn render_plugin(command: &str) -> String {
    let escaped_cmd = serde_json::to_string(command).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        r#"import {{ spawnSync }} from "node:child_process";

const HOOK_CMD = {escaped_cmd};

function send(hook_event_name, props) {{
  try {{
    const session_id = props?.sessionID || props?.sessionId || props?.id || "default";
    const payload = JSON.stringify({{
      hook_event_name,
      session_id,
      cwd: props?.directory || props?.cwd,
    }});
    spawnSync("/bin/sh", ["-c", HOOK_CMD], {{
      input: payload,
      stdio: ["pipe", "ignore", "ignore"],
      timeout: 4000,
    }});
  }} catch {{}}
}}

export const IrisportPlugin = async () => {{
  return {{
    event: async ({{ event }}) => {{
      if (!event) return;
      if (event.type === "session.status" && event.properties?.status?.type === "busy") {{
        send("session.busy", event.properties);
      }} else if (event.type === "session.idle") {{
        send("session.idle", event.properties);
      }} else if (event.type === "session.error") {{
        send("session.error", event.properties);
      }}
    }},
  }};
}};
"#
    )
}

fn install_at(config: &Path, plugin: &Path, command: &str) -> Result<(), String> {
    if let Some(parent) = plugin.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let temp = plugin.with_file_name(format!(".irisport-{}.js.tmp", std::process::id()));
    fs::write(&temp, render_plugin(command)).map_err(|error| error.to_string())?;
    fs::set_permissions(&temp, fs::Permissions::from_mode(0o644))
        .map_err(|error| error.to_string())?;
    fs::rename(&temp, plugin).map_err(|error| error.to_string())?;

    let spec = plugin_specifier(plugin);
    hook_json::install_string_array_entry(
        "OpenCode opencode.json",
        config,
        "opencode.json",
        "plugin",
        &spec,
        "opencode",
    )
}

fn uninstall_at(config: &Path, plugin: &Path) -> Result<usize, String> {
    let removed = hook_json::uninstall_string_array_entry(
        "OpenCode opencode.json",
        config,
        "plugin",
        PLUGIN_SUBPATH,
        "opencode",
    )?;
    if plugin.exists() {
        let _ = fs::remove_file(plugin);
    }
    Ok(removed)
}

fn configured_at(config: &Path, plugin: &Path) -> Result<(bool, usize), String> {
    let spec = plugin_specifier(plugin);
    let has_entry = hook_json::has_string_array_entry(
        "OpenCode opencode.json",
        config,
        "plugin",
        &spec,
    )?;
    let ok = has_entry && plugin.is_file();
    Ok((ok, usize::from(ok)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "irisport-opencode-{name}-{}-{}",
            std::process::id(),
            hook_json::now_secs()
        ))
    }

    #[test]
    fn install_writes_plugin_and_registers_opencode_json() {
        let root = temp_dir("preserve");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let config = root.join("opencode.json");
        let plugin = root.join(PLUGIN_SUBPATH);
        fs::write(&config, r#"{"model":"anthropic/claude","plugin":["other-plugin"]}"#).unwrap();

        install_at(&config, &plugin, "/bin/sh /tmp/irisport-hook.sh --source opencode").unwrap();
        install_at(&config, &plugin, "/bin/sh /tmp/irisport-hook.sh --source opencode").unwrap();
        assert_eq!(configured_at(&config, &plugin).unwrap(), (true, 1));
        assert!(plugin.is_file());
        let text = fs::read_to_string(&config).unwrap();
        assert!(text.contains("other-plugin"));
        assert!(text.contains("anthropic/claude"));

        assert_eq!(uninstall_at(&config, &plugin).unwrap(), 1);
        assert!(!plugin.exists());
        let text = fs::read_to_string(&config).unwrap();
        assert!(text.contains("other-plugin"));
        assert!(!text.contains(PLUGIN_SUBPATH));
        let _ = fs::remove_dir_all(&root);
    }
}
