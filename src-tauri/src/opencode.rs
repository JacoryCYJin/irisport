use crate::hook_json::{self, MARKER};
use crate::paths;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

const PLUGIN_SUBPATH: &str = "plugins/irisport.js";

pub fn config_path() -> PathBuf {
    plugin_path()
}

pub fn plugin_path() -> PathBuf {
    paths::opencode_home().join(PLUGIN_SUBPATH)
}

fn legacy_json_config_path() -> PathBuf {
    paths::opencode_home().join("opencode.json")
}

pub fn install(command: &str) -> Result<(), String> {
    install_at(&legacy_json_config_path(), &plugin_path(), command)
}

pub fn uninstall() -> Result<usize, String> {
    uninstall_at(&legacy_json_config_path(), &plugin_path())
}

pub fn uses_current_wrapper() -> Result<bool, String> {
    let plugin = plugin_path();
    if !plugin.exists() {
        return Ok(true);
    }
    let expected = paths::hook_wrapper().display().to_string();
    let content = fs::read_to_string(&plugin).map_err(|error| error.to_string())?;
    Ok(!content.contains(MARKER) || (content.contains(&expected) && content.contains("export default")))
}

pub fn expected_entries() -> usize {
    1
}

pub fn configured() -> Result<(bool, usize), String> {
    configured_at(&legacy_json_config_path(), &plugin_path())
}

fn render_plugin(command: &str) -> String {
    let escaped_cmd = serde_json::to_string(command).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        r#"import {{ spawnSync }} from "node:child_process";

const HOOK_CMD = {escaped_cmd};

function send(hook_event_name, props, location) {{
  try {{
    const session_id = props?.sessionID || props?.sessionId || props?.id || "default";
    const payload = JSON.stringify({{
      hook_event_name,
      session_id,
      cwd: location?.directory || props?.directory || props?.cwd,
    }});
    spawnSync("/bin/sh", ["-c", HOOK_CMD], {{
      input: payload,
      stdio: ["pipe", "ignore", "ignore"],
      timeout: 4000,
    }});
  }} catch {{}}
}}

function handleEvent(event) {{
  if (!event) return;
  const props = event.data ?? event.properties ?? event;
  const loc = event.location;
  if (event.type === "session.execution.started") {{
    send("session.busy", props, loc);
  }} else if (event.type === "session.execution.succeeded") {{
    send("session.idle", props, loc);
  }} else if (event.type === "session.execution.failed") {{
    send("session.error", props, loc);
  }} else if (event.type === "session.execution.interrupted") {{
    send("session.interrupted", props, loc);
  }} else if (event.type === "session.status") {{
    const statusType = props?.status?.type ?? props?.status;
    if (statusType === "busy") {{
      send("session.busy", props, loc);
    }} else if (statusType === "idle") {{
      send("session.idle", props, loc);
    }}
  }} else if (event.type === "session.idle") {{
    send("session.idle", props, loc);
  }} else if (event.type === "session.error") {{
    send("session.error", props, loc);
  }}
}}

export default {{
  id: "irisport",
  async setup(ctx) {{
    const ac = new AbortController();
    if (ctx?.event?.subscribe) {{
      void (async () => {{
        try {{
          for await (const event of ctx.event.subscribe({{
            types: [
              "session.execution.started",
              "session.execution.succeeded",
              "session.execution.failed",
              "session.execution.interrupted",
            ],
            signal: ac.signal,
          }})) {{
            handleEvent(event);
          }}
        }} catch {{}}
      }})();
    }}
    return () => {{
      ac.abort();
    }};
  }},
}};

export const IrisportPlugin = async () => {{
  return {{
    event: async ({{ event }}) => {{
      handleEvent(event);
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

    if config.exists() {
        let _ = hook_json::uninstall_string_array_entry(
            "OpenCode opencode.json",
            config,
            "plugin",
            PLUGIN_SUBPATH,
            "opencode",
        );
    }
    Ok(())
}

fn uninstall_at(config: &Path, plugin: &Path) -> Result<usize, String> {
    let mut removed = 0;
    if config.exists() {
        removed += hook_json::uninstall_string_array_entry(
            "OpenCode opencode.json",
            config,
            "plugin",
            PLUGIN_SUBPATH,
            "opencode",
        )?;
    }
    if plugin.exists() {
        fs::remove_file(plugin).map_err(|error| error.to_string())?;
        removed = removed.max(1);
    }
    Ok(removed)
}

fn configured_at(_config: &Path, plugin: &Path) -> Result<(bool, usize), String> {
    if !plugin.is_file() {
        return Ok((false, 0));
    }
    let content = fs::read_to_string(plugin).map_err(|error| error.to_string())?;
    let ok = content.contains(MARKER) && content.contains("export default");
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
    fn install_writes_v2_plugin_cleans_legacy_opencode_json_and_uninstalls() {
        let root = temp_dir("preserve");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let config = root.join("opencode.json");
        let plugin = root.join(PLUGIN_SUBPATH);
        let legacy_entry = format!("file://{}", plugin.display());
        fs::write(
            &config,
            format!(
                r#"{{"providers":{{"demo":true}},"plugin":["other-plugin","{legacy_entry}"]}}"#
            ),
        )
        .unwrap();

        install_at(&config, &plugin, "/bin/sh /tmp/irisport-hook.sh --source opencode").unwrap();
        assert_eq!(configured_at(&config, &plugin).unwrap(), (true, 1));
        let plugin_text = fs::read_to_string(&plugin).unwrap();
        assert!(plugin_text.contains("export default"));
        assert!(plugin_text.contains("id: \"irisport\""));
        assert!(plugin_text.contains("ctx.event.subscribe"));
        assert!(plugin_text.contains("session.execution.started"));
        assert!(plugin_text.contains("session.execution.succeeded"));
        assert!(plugin_text.contains("session.execution.failed"));
        assert!(plugin_text.contains("session.execution.interrupted"));
        assert!(plugin_text.contains("event.data ?? event.properties"));
        assert!(plugin_text.contains("location?.directory"));

        let cfg_text = fs::read_to_string(&config).unwrap();
        assert!(cfg_text.contains("other-plugin"));
        assert!(cfg_text.contains("\"providers\""));
        assert!(!cfg_text.contains(PLUGIN_SUBPATH));

        assert_eq!(uninstall_at(&config, &plugin).unwrap(), 1);
        assert!(!plugin.exists());
        assert_eq!(configured_at(&config, &plugin).unwrap(), (false, 0));
        let _ = fs::remove_dir_all(&root);
    }
}
