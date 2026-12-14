use crate::hook_json;
use serde_json::{json, Value};
use std::path::PathBuf;

const BASE_EVENTS: [&str; 2] = ["UserPromptSubmit", "Stop"];
const EVENTS: [&str; 5] = [
    "UserPromptSubmit",
    "Stop",
    "Interrupt",
    "PreModelRequest",
    "PostModelRequest",
];

pub fn hooks_path() -> PathBuf {
    if let Some(home) = std::env::var_os("CODEX_HOME") {
        return PathBuf::from(home).join("hooks.json");
    }
    match std::env::var_os("HOME") {
        Some(home) => PathBuf::from(home).join(".codex/hooks.json"),
        None => PathBuf::from(".codex/hooks.json"),
    }
}

pub fn install(command: &str) -> Result<(), String> {
    let path = hooks_path();
    let exists = path.exists();
    let mode = hook_json::file_mode(&path)?;
    let mut root = hook_json::load_json(&path, "hooks.json")?;
    if exists {
        hook_json::backup_file(&path, "hooks.json", "hooks.json")?;
    }

    let object = root
        .as_object_mut()
        .ok_or_else(|| "hooks.json 顶层不是对象".to_string())?;
    let hooks_value = object
        .entry("hooks".to_string())
        .or_insert_with(|| json!({}));
    let hooks = hooks_value
        .as_object_mut()
        .ok_or_else(|| "hooks 不是对象".to_string())?;

    let mut added = 0;
    for event in EVENTS {
        let entry = hooks
            .entry(event.to_string())
            .or_insert_with(|| Value::Array(Vec::new()));
        let groups = entry
            .as_array_mut()
            .ok_or_else(|| format!("hooks.{event} 不是数组"))?;
        if hook_json::count_group_markers(groups) > 0 {
            continue;
        }
        groups.push(json!({
            "hooks": [{
                "type": "command",
                "command": command,
                "async": true,
                "timeout": 5
            }]
        }));
        added += 1;
    }

    if added > 0 {
        hook_json::write_atomic(&path, &root, mode, "hooks")?;
    }

    Ok(())
}

pub fn uninstall() -> Result<usize, String> {
    hook_json::uninstall_settings_hooks("hooks.json", &hooks_path(), "hooks")
}

pub fn uses_current_wrapper() -> Result<bool, String> {
    let expected = crate::paths::hook_wrapper().display().to_string();
    let root = hook_json::load_json(&hooks_path(), "hooks.json")?;
    Ok(hook_json::value_uses_wrapper(&root, &expected))
}

pub fn expected_entries() -> usize {
    EVENTS.len()
}

pub fn configured() -> Result<(bool, usize), String> {
    configuration_state(&hook_json::load_json(&hooks_path(), "hooks.json")?)
}

fn configuration_state(root: &Value) -> Result<(bool, usize), String> {
    let Some(hooks) = root.get("hooks").and_then(|value| value.as_object()) else {
        return Ok((false, 0));
    };
    let mut entries = 0;
    let mut base_entries = 0;
    for event in EVENTS {
        if let Some(groups) = hooks.get(event).and_then(|value| value.as_array()) {
            let count = hook_json::count_group_markers(groups);
            entries += count;
            if BASE_EVENTS.contains(&event) && count > 0 {
                base_entries += 1;
            }
        }
    }
    Ok((base_entries == BASE_EVENTS.len(), entries))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_rules_are_connected_without_optional_interrupt() {
        let root = json!({
            "hooks": {
                "UserPromptSubmit": [{"hooks": [{"command": "/tmp/irisport-hook.sh"}]}],
                "Stop": [{"hooks": [{"command": "/tmp/irisport-hook.sh"}]}]
            }
        });
        assert_eq!(configuration_state(&root).unwrap(), (true, 2));
    }

    #[test]
    fn irisport_commands_must_use_the_current_wrapper_path() {
        let root = json!({
            "hooks": {
                "Stop": [{"hooks": [{"command": "/tmp/irisport-hook.sh"}]}]
            }
        });
        assert!(!hook_json::value_uses_wrapper(&root, "/current/irisport-hook.sh"));
        assert!(hook_json::value_uses_wrapper(&root, "/tmp/irisport-hook.sh"));
        assert!(hook_json::value_uses_wrapper(
            &json!({"command": "echo other"}),
            "/tmp/irisport-hook.sh"
        ));
    }

    #[test]
    fn optional_interrupt_does_not_replace_a_base_rule() {
        let root = json!({
            "hooks": {
                "Stop": [{"hooks": [{"command": "/tmp/irisport-hook.sh"}]}],
                "Interrupt": [{"hooks": [{"command": "/tmp/irisport-hook.sh"}]}]
            }
        });
        assert_eq!(configuration_state(&root).unwrap(), (false, 2));
    }
}
