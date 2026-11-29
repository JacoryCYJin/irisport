use crate::paths;
use serde_json::{json, Value};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MARKER: &str = "irisport-hook.sh";
const HOOK_NAME: &str = "irisport";
const EVENTS: [&str; 2] = ["PreInvocation", "Stop"];

pub fn config_path() -> PathBuf {
    paths::antigravity_hooks_path()
}

pub fn install(command: &str) -> Result<(), String> {
    install_at(&config_path(), command)
}

pub fn uninstall() -> Result<usize, String> {
    uninstall_at(&config_path())
}

pub fn uses_current_wrapper() -> Result<bool, String> {
    let expected = paths::hook_wrapper().display().to_string();
    Ok(value_uses_wrapper(&load(&config_path())?, &expected))
}

fn value_uses_wrapper(value: &Value, expected: &str) -> bool {
    match value {
        Value::Object(object) => object.iter().all(|(key, value)| {
            if key == "command" {
                value
                    .as_str()
                    .map(|command| !command.contains(MARKER) || command.contains(expected))
                    .unwrap_or(true)
            } else {
                value_uses_wrapper(value, expected)
            }
        }),
        Value::Array(array) => array
            .iter()
            .all(|value| value_uses_wrapper(value, expected)),
        _ => true,
    }
}

pub fn expected_entries() -> usize {
    EVENTS.len()
}

pub fn configured() -> Result<(bool, usize), String> {
    configured_at(&config_path())
}

fn install_at(path: &Path, command: &str) -> Result<(), String> {
    let exists = path.exists();
    let mode = file_mode(path)?;
    let mut root = load(path)?;
    if exists {
        let backup = path.with_file_name(format!("hooks.json.irisport-backup-{}", now_secs()));
        fs::copy(path, backup)
            .map_err(|error| format!("备份 Antigravity hooks.json 失败: {error}"))?;
    }

    let object = root
        .as_object_mut()
        .ok_or_else(|| "Antigravity hooks.json 顶层不是对象".to_string())?;
    let hook_entry = object
        .entry(HOOK_NAME.to_string())
        .or_insert_with(|| json!({}));
    let hook_spec = hook_entry
        .as_object_mut()
        .ok_or_else(|| format!("Antigravity hooks.json 中 {HOOK_NAME} 不是对象"))?;

    let mut added = 0;
    for event in EVENTS {
        let entry = hook_spec
            .entry(event.to_string())
            .or_insert_with(|| Value::Array(Vec::new()));
        let handlers = entry
            .as_array_mut()
            .ok_or_else(|| format!("Antigravity {HOOK_NAME}.{event} 不是数组"))?;
        if count_marker(handlers) > 0 {
            continue;
        }
        handlers.push(json!({
            "type": "command",
            "command": command,
            "timeout": 5
        }));
        added += 1;
    }

    if added > 0 {
        write_atomic(path, &root, mode)?;
    }
    Ok(())
}

fn uninstall_at(path: &Path) -> Result<usize, String> {
    if !path.exists() {
        return Ok(0);
    }
    let mode = file_mode(path)?;
    let mut root = load(path)?;
    let Some(object) = root.as_object_mut() else {
        return Err("Antigravity hooks.json 顶层不是对象".to_string());
    };

    let mut removed = 0;
    let names: Vec<String> = object.keys().cloned().collect();
    for name in names {
        let Some(Value::Object(mut spec)) = object.remove(&name) else {
            continue;
        };
        let keys: Vec<String> = spec.keys().cloned().collect();
        for key in keys {
            if !EVENTS.contains(&key.as_str()) {
                continue;
            }
            let Some(Value::Array(mut handlers)) = spec.remove(&key) else {
                continue;
            };
            let before = handlers.len();
            handlers.retain(|handler| {
                !handler
                    .get("command")
                    .and_then(|value| value.as_str())
                    .map(|command| command.contains(MARKER))
                    .unwrap_or(false)
            });
            removed += before - handlers.len();
            if !handlers.is_empty() {
                spec.insert(key, Value::Array(handlers));
            }
        }
        let has_remaining_events = spec.keys().any(|key| key != "enabled");
        if has_remaining_events {
            object.insert(name, Value::Object(spec));
        }
    }

    if removed > 0 {
        write_atomic(path, &root, mode)?;
    }
    Ok(removed)
}

fn configured_at(path: &Path) -> Result<(bool, usize), String> {
    let root = load(path)?;
    let Some(object) = root.as_object() else {
        return Ok((false, 0));
    };
    let mut entries = 0;
    let mut matched_events = 0;
    for event in EVENTS {
        let mut event_count = 0;
        for spec in object.values() {
            let Some(spec_obj) = spec.as_object() else {
                continue;
            };
            if spec_obj.get("enabled").and_then(Value::as_bool) == Some(false) {
                continue;
            }
            if let Some(handlers) = spec_obj.get(event).and_then(Value::as_array) {
                event_count += count_marker(handlers);
            }
        }
        entries += event_count;
        if event_count > 0 {
            matched_events += 1;
        }
    }
    Ok((matched_events == EVENTS.len(), entries))
}

fn count_marker(handlers: &[Value]) -> usize {
    handlers
        .iter()
        .filter(|handler| {
            handler
                .get("command")
                .and_then(|value| value.as_str())
                .map(|command| command.contains(MARKER))
                .unwrap_or(false)
        })
        .count()
}

fn load(path: &Path) -> Result<Value, String> {
    if !path.exists() {
        return Ok(json!({}));
    }
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| format!("Antigravity hooks.json 不是合法 JSON，已拒绝修改: {error}"))?;
    if !value.is_object() {
        return Err("Antigravity hooks.json 顶层不是对象".to_string());
    }
    Ok(value)
}

fn file_mode(path: &Path) -> Result<u32, String> {
    if !path.exists() {
        return Ok(0o600);
    }
    fs::metadata(path)
        .map(|meta| meta.permissions().mode() & 0o777)
        .map_err(|error| error.to_string())
}

fn write_atomic(path: &Path, value: &Value, mode: u32) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let temp = path.with_file_name(format!(".hooks-{}.json.tmp", std::process::id()));
    fs::write(&temp, format!("{text}\n")).map_err(|error| error.to_string())?;
    fs::set_permissions(&temp, fs::Permissions::from_mode(mode))
        .map_err(|error| error.to_string())?;
    fs::rename(&temp, path).map_err(|error| error.to_string())?;
    Ok(())
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "irisport-antigravity-{name}-{}-{}.json",
            std::process::id(),
            now_secs()
        ))
    }

    #[test]
    fn install_preserves_other_hooks_and_uninstalls_only_irisport() {
        let path = temp_path("preserve");
        fs::write(
            &path,
            r#"{
  "lint-checker": {
    "Stop": [{"type": "command", "command": "echo other"}]
  }
}"#,
        )
        .unwrap();
        install_at(
            &path,
            "/bin/sh \"/tmp/irisport-hook.sh\" --source antigravity",
        )
        .unwrap();
        install_at(
            &path,
            "/bin/sh \"/tmp/irisport-hook.sh\" --source antigravity",
        )
        .unwrap();
        assert_eq!(configured_at(&path).unwrap(), (true, 2));
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text.matches("echo other").count(), 1);
        assert_eq!(text.matches("PreInvocation").count(), 1);

        assert_eq!(uninstall_at(&path).unwrap(), 2);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("echo other"));
        assert!(!text.contains(MARKER));
        assert!(!text.contains("\"irisport\""));
        assert_eq!(configured_at(&path).unwrap(), (false, 0));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn irisport_commands_must_use_the_current_wrapper_path() {
        let root = json!({
            "irisport": {
                "Stop": [{"type": "command", "command": "/old/irisport-hook.sh --source antigravity"}]
            }
        });
        assert!(!value_uses_wrapper(&root, "/current/irisport-hook.sh"));
        assert!(value_uses_wrapper(&root, "/old/irisport-hook.sh"));
    }

    #[test]
    fn invalid_event_shape_is_not_modified() {
        let path = temp_path("invalid");
        fs::write(&path, r#"{"irisport":{"Stop":"invalid"}}"#).unwrap();
        assert!(install_at(&path, "/bin/sh /tmp/irisport-hook.sh").is_err());
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            r#"{"irisport":{"Stop":"invalid"}}"#
        );
        let _ = fs::remove_file(path);
    }
}
