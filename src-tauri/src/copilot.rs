use crate::hook_json::{self, MARKER};
use crate::paths;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const EVENTS: [&str; 3] = ["userPromptSubmitted", "agentStop", "sessionEnd"];

pub fn config_path() -> PathBuf {
    paths::copilot_home().join("hooks/irisport.json")
}

pub fn install(command: &str) -> Result<(), String> {
    install_at(&config_path(), command)
}

pub fn uninstall() -> Result<usize, String> {
    uninstall_at(&config_path())
}

pub fn uses_current_wrapper() -> Result<bool, String> {
    let path = config_path();
    if !path.exists() {
        return Ok(true);
    }
    let expected = paths::hook_wrapper().display().to_string();
    let root = hook_json::load_json(&path, "GitHub Copilot irisport.json")?;
    Ok(hook_json::value_uses_wrapper(&root, &expected))
}

pub fn expected_entries() -> usize {
    EVENTS.len()
}

pub fn configured() -> Result<(bool, usize), String> {
    configured_at(&config_path())
}

fn install_at(path: &Path, command: &str) -> Result<(), String> {
    let mode = hook_json::file_mode(path)?;
    let hooks: Vec<Value> = EVENTS
        .iter()
        .map(|trigger| {
            json!({
                "name": format!("Irisport {trigger}"),
                "trigger": trigger,
                "action": {
                    "type": "command",
                    "command": command
                }
            })
        })
        .collect();
    let root = json!({
        "version": "v1",
        "hooks": hooks
    });
    hook_json::write_atomic(path, &root, mode, "copilot-hooks")
}

fn uninstall_at(path: &Path) -> Result<usize, String> {
    if !path.exists() {
        return Ok(0);
    }
    let count = configured_at(path).map(|(_, count)| count).unwrap_or(1);
    fs::remove_file(path).map_err(|error| error.to_string())?;
    Ok(count)
}

fn configured_at(path: &Path) -> Result<(bool, usize), String> {
    if !path.exists() {
        return Ok((false, 0));
    }
    let root = hook_json::load_json(path, "GitHub Copilot irisport.json")?;
    let Some(hooks) = root.get("hooks").and_then(|value| value.as_array()) else {
        return Ok((false, 0));
    };
    let mut entries = 0;
    for trigger in EVENTS {
        let matched = hooks.iter().any(|hook| {
            hook.get("trigger").and_then(|v| v.as_str()) == Some(trigger)
                && hook
                    .pointer("/action/command")
                    .and_then(|v| v.as_str())
                    .map(|cmd| cmd.contains(MARKER))
                    .unwrap_or(false)
        });
        if matched {
            entries += 1;
        }
    }
    Ok((entries == EVENTS.len(), entries))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "irisport-copilot-{name}-{}-{}.json",
            std::process::id(),
            hook_json::now_secs()
        ))
    }

    #[test]
    fn install_writes_standalone_file_and_uninstall_removes_it() {
        let path = temp_path("install");
        let _ = fs::remove_file(&path);
        install_at(&path, "/bin/sh /tmp/irisport-hook.sh --source copilot").unwrap();
        assert_eq!(configured_at(&path).unwrap(), (true, 3));

        let root: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(root.get("version").and_then(Value::as_str), Some("v1"));

        assert_eq!(uninstall_at(&path).unwrap(), 3);
        assert!(!path.exists());
    }
}
