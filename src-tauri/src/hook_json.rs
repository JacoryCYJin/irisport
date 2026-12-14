use serde_json::{json, Value};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MARKER: &str = "irisport-hook.sh";

pub struct SettingsHooksSpec {
    pub label: &'static str,
    pub events: &'static [&'static str],
    pub matcher: Option<&'static str>,
    pub async_hook: bool,
}

pub struct FlatHooksSpec {
    pub label: &'static str,
    pub filename: &'static str,
    pub events: &'static [&'static str],
    pub include_version: bool,
}

pub fn value_uses_wrapper(value: &Value, expected: &str) -> bool {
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

pub fn load_json(path: &Path, display_name: &str) -> Result<Value, String> {
    if !path.exists() {
        return Ok(json!({}));
    }
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| format!("{display_name} 不是合法 JSON，已拒绝修改: {error}"))?;
    if !value.is_object() {
        return Err(format!("{display_name} 顶层不是对象"));
    }
    Ok(value)
}

pub fn file_mode(path: &Path) -> Result<u32, String> {
    if !path.exists() {
        return Ok(0o600);
    }
    fs::metadata(path)
        .map(|meta| meta.permissions().mode() & 0o777)
        .map_err(|error| error.to_string())
}

pub fn backup_file(path: &Path, filename: &str, display_name: &str) -> Result<(), String> {
    let backup = path.with_file_name(format!("{filename}.irisport-backup-{}", now_secs()));
    fs::copy(path, backup)
        .map(|_| ())
        .map_err(|error| format!("备份 {display_name} 失败: {error}"))
}

pub fn write_atomic(
    path: &Path,
    value: &Value,
    mode: u32,
    temp_prefix: &str,
) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let temp = path.with_file_name(format!(".{temp_prefix}-{}.json.tmp", std::process::id()));
    fs::write(&temp, format!("{text}\n")).map_err(|error| error.to_string())?;
    fs::set_permissions(&temp, fs::Permissions::from_mode(mode))
        .map_err(|error| error.to_string())?;
    fs::rename(&temp, path).map_err(|error| error.to_string())?;
    Ok(())
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

pub fn count_handler_markers(handlers: &[Value]) -> usize {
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

pub fn count_group_markers(groups: &[Value]) -> usize {
    groups
        .iter()
        .filter_map(|group| group.get("hooks").and_then(|value| value.as_array()))
        .map(|handlers| count_handler_markers(handlers))
        .sum()
}

pub fn install_settings_hooks(
    spec: &SettingsHooksSpec,
    path: &Path,
    command: &str,
) -> Result<(), String> {
    let display_name = format!("{} settings.json", spec.label);
    let exists = path.exists();
    let mode = file_mode(path)?;
    let mut root = load_json(path, &display_name)?;
    if exists {
        backup_file(path, "settings.json", &display_name)?;
    }

    let object = root
        .as_object_mut()
        .ok_or_else(|| format!("{display_name} 顶层不是对象"))?;
    let hooks_value = object
        .entry("hooks".to_string())
        .or_insert_with(|| json!({}));
    let hooks = hooks_value
        .as_object_mut()
        .ok_or_else(|| format!("{display_name} 中 hooks 不是对象"))?;

    let mut added = 0;
    for event in spec.events {
        let entry = hooks
            .entry((*event).to_string())
            .or_insert_with(|| Value::Array(Vec::new()));
        let groups = entry
            .as_array_mut()
            .ok_or_else(|| format!("{} hooks.{event} 不是数组", spec.label))?;
        if count_group_markers(groups) > 0 {
            continue;
        }
        let handler = if spec.async_hook {
            json!({
                "type": "command",
                "command": command,
                "async": true,
                "timeout": 5
            })
        } else {
            json!({
                "type": "command",
                "command": command,
                "timeout": 5
            })
        };
        let group = if let Some(matcher) = spec.matcher {
            json!({ "matcher": matcher, "hooks": [handler] })
        } else {
            json!({ "hooks": [handler] })
        };
        groups.push(group);
        added += 1;
    }

    if added > 0 {
        write_atomic(path, &root, mode, "settings")?;
    }
    Ok(())
}

pub fn uninstall_settings_hooks(display_name: &str, path: &Path, temp_prefix: &str) -> Result<usize, String> {
    if !path.exists() {
        return Ok(0);
    }
    let mode = file_mode(path)?;
    let mut root = load_json(path, display_name)?;
    let Some(object) = root.as_object_mut() else {
        return Err(format!("{display_name} 顶层不是对象"));
    };
    let Some(Value::Object(mut hooks)) = object.remove("hooks") else {
        return Ok(0);
    };

    let mut removed = 0;
    let keys: Vec<String> = hooks.keys().cloned().collect();
    for key in keys {
        let Some(Value::Array(groups)) = hooks.remove(&key) else {
            continue;
        };
        let mut kept_groups = Vec::new();
        for mut group in groups {
            let Some(handlers) = group
                .get_mut("hooks")
                .and_then(|value| value.as_array_mut())
            else {
                kept_groups.push(group);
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
                kept_groups.push(group);
            }
        }
        if !kept_groups.is_empty() {
            hooks.insert(key, Value::Array(kept_groups));
        }
    }

    if removed > 0 {
        if !hooks.is_empty() {
            object.insert("hooks".to_string(), Value::Object(hooks));
        }
        write_atomic(path, &root, mode, temp_prefix)?;
    }
    Ok(removed)
}

pub fn configured_settings_hooks(
    spec: &SettingsHooksSpec,
    path: &Path,
) -> Result<(bool, usize), String> {
    let display_name = format!("{} settings.json", spec.label);
    let root = load_json(path, &display_name)?;
    let Some(hooks) = root.get("hooks").and_then(|value| value.as_object()) else {
        return Ok((false, 0));
    };
    let mut entries = 0;
    for event in spec.events {
        if let Some(groups) = hooks.get(*event).and_then(|value| value.as_array()) {
            entries += count_group_markers(groups);
        }
    }
    Ok((entries == spec.events.len(), entries))
}

pub fn install_flat_hooks(
    spec: &FlatHooksSpec,
    path: &Path,
    command: &str,
) -> Result<(), String> {
    let display_name = format!("{} {}", spec.label, spec.filename);
    let exists = path.exists();
    let mode = file_mode(path)?;
    let mut root = load_json(path, &display_name)?;
    if exists {
        backup_file(path, spec.filename, &display_name)?;
    }

    let object = root
        .as_object_mut()
        .ok_or_else(|| format!("{display_name} 顶层不是对象"))?;
    if spec.include_version && !object.contains_key("version") {
        object.insert("version".to_string(), json!(1));
    }
    let hooks_value = object
        .entry("hooks".to_string())
        .or_insert_with(|| json!({}));
    let hooks = hooks_value
        .as_object_mut()
        .ok_or_else(|| format!("{display_name} 中 hooks 不是对象"))?;

    let mut added = 0;
    for event in spec.events {
        let entry = hooks
            .entry((*event).to_string())
            .or_insert_with(|| Value::Array(Vec::new()));
        let handlers = entry
            .as_array_mut()
            .ok_or_else(|| format!("{} hooks.{event} 不是数组", spec.label))?;
        if count_handler_markers(handlers) > 0 {
            continue;
        }
        handlers.push(json!({ "command": command }));
        added += 1;
    }

    if added > 0 {
        write_atomic(path, &root, mode, "hooks")?;
    }
    Ok(())
}

pub fn uninstall_flat_hooks(
    display_name: &str,
    path: &Path,
    temp_prefix: &str,
) -> Result<usize, String> {
    if !path.exists() {
        return Ok(0);
    }
    let mode = file_mode(path)?;
    let mut root = load_json(path, display_name)?;
    let Some(object) = root.as_object_mut() else {
        return Err(format!("{display_name} 顶层不是对象"));
    };
    let Some(Value::Object(mut hooks)) = object.remove("hooks") else {
        return Ok(0);
    };

    let mut removed = 0;
    let keys: Vec<String> = hooks.keys().cloned().collect();
    for key in keys {
        let Some(Value::Array(mut handlers)) = hooks.remove(&key) else {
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
            hooks.insert(key, Value::Array(handlers));
        }
    }

    if removed > 0 {
        if !hooks.is_empty() {
            object.insert("hooks".to_string(), Value::Object(hooks));
        }
        write_atomic(path, &root, mode, temp_prefix)?;
    }
    Ok(removed)
}

pub fn configured_flat_hooks(
    spec: &FlatHooksSpec,
    path: &Path,
) -> Result<(bool, usize), String> {
    let display_name = format!("{} {}", spec.label, spec.filename);
    let root = load_json(path, &display_name)?;
    let Some(hooks) = root.get("hooks").and_then(|value| value.as_object()) else {
        return Ok((false, 0));
    };
    let mut entries = 0;
    for event in spec.events {
        if let Some(handlers) = hooks.get(*event).and_then(|value| value.as_array()) {
            entries += count_handler_markers(handlers);
        }
    }
    Ok((entries == spec.events.len(), entries))
}

pub fn install_string_array_entry(
    display_name: &str,
    path: &Path,
    filename: &str,
    field: &str,
    entry_value: &str,
    temp_prefix: &str,
) -> Result<(), String> {
    let exists = path.exists();
    let mode = file_mode(path)?;
    let mut root = load_json(path, display_name)?;
    if exists {
        backup_file(path, filename, display_name)?;
    }

    let object = root
        .as_object_mut()
        .ok_or_else(|| format!("{display_name} 顶层不是对象"))?;
    let list_value = object
        .entry(field.to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    let list = list_value
        .as_array_mut()
        .ok_or_else(|| format!("{display_name} 中 {field} 不是数组"))?;

    if list.iter().any(|item| item.as_str() == Some(entry_value)) {
        return Ok(());
    }
    list.push(json!(entry_value));
    write_atomic(path, &root, mode, temp_prefix)?;
    Ok(())
}

pub fn uninstall_string_array_entry(
    display_name: &str,
    path: &Path,
    field: &str,
    match_substring: &str,
    temp_prefix: &str,
) -> Result<usize, String> {
    if !path.exists() {
        return Ok(0);
    }
    let mode = file_mode(path)?;
    let mut root = load_json(path, display_name)?;
    let Some(object) = root.as_object_mut() else {
        return Err(format!("{display_name} 顶层不是对象"));
    };
    let Some(Value::Array(mut list)) = object.remove(field) else {
        return Ok(0);
    };
    let before = list.len();
    list.retain(|item| {
        !item
            .as_str()
            .map(|value| value.contains(match_substring))
            .unwrap_or(false)
    });
    let removed = before - list.len();
    if !list.is_empty() {
        object.insert(field.to_string(), Value::Array(list));
    }
    if removed > 0 {
        write_atomic(path, &root, mode, temp_prefix)?;
    }
    Ok(removed)
}

pub fn has_string_array_entry(
    display_name: &str,
    path: &Path,
    field: &str,
    entry_value: &str,
) -> Result<bool, String> {
    let root = load_json(path, display_name)?;
    let Some(list) = root.get(field).and_then(|value| value.as_array()) else {
        return Ok(false);
    };
    Ok(list.iter().any(|item| item.as_str() == Some(entry_value)))
}
