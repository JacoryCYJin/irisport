use crate::hook_json::{self, SettingsHooksSpec};
use crate::paths;
use std::path::{Path, PathBuf};

const EVENTS: [&str; 5] = [
    "UserPromptSubmit",
    "Notification",
    "Stop",
    "StopFailure",
    "SessionEnd",
];

const SPEC: SettingsHooksSpec = SettingsHooksSpec {
    label: "Claude",
    events: &EVENTS,
    matcher: None,
    async_hook: false,
};

pub fn config_path() -> PathBuf {
    paths::claude_home().join("settings.json")
}

pub fn install(command: &str) -> Result<(), String> {
    install_at(&config_path(), command)
}

pub fn uninstall() -> Result<usize, String> {
    uninstall_at(&config_path())
}

pub fn uses_current_wrapper() -> Result<bool, String> {
    let expected = paths::hook_wrapper().display().to_string();
    let root = hook_json::load_json(&config_path(), "Claude settings.json")?;
    Ok(hook_json::value_uses_wrapper(&root, &expected))
}

pub fn expected_entries() -> usize {
    EVENTS.len()
}

pub fn configured() -> Result<(bool, usize), String> {
    configured_at(&config_path())
}

fn install_at(path: &Path, command: &str) -> Result<(), String> {
    hook_json::install_settings_hooks(&SPEC, path, command)
}

fn uninstall_at(path: &Path) -> Result<usize, String> {
    hook_json::uninstall_settings_hooks("Claude settings.json", path, "settings")
}

fn configured_at(path: &Path) -> Result<(bool, usize), String> {
    hook_json::configured_settings_hooks(&SPEC, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "irisport-claude-{name}-{}-{}.json",
            std::process::id(),
            hook_json::now_secs()
        ))
    }

    #[test]
    fn install_preserves_settings_and_other_hooks() {
        let path = temp_path("preserve");
        fs::write(
            &path,
            r#"{
  "model": "claude-sonnet-4-5",
  "hooks": {
    "Stop": [{"hooks": [{"type": "command", "command": "echo other"}]}]
  }
}"#,
        )
        .unwrap();
        install_at(&path, "/bin/sh /tmp/irisport-hook.sh --source claude").unwrap();
        install_at(&path, "/bin/sh /tmp/irisport-hook.sh --source claude").unwrap();
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            value.get("model").and_then(serde_json::Value::as_str),
            Some("claude-sonnet-4-5")
        );
        assert_eq!(configured_at(&path).unwrap(), (true, 5));
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text.matches("echo other").count(), 1);
        assert_eq!(text.matches("UserPromptSubmit").count(), 1);
        assert_eq!(text.matches("Notification").count(), 1);
        assert_eq!(text.matches("StopFailure").count(), 1);
        assert_eq!(text.matches("SessionEnd").count(), 1);

        assert_eq!(uninstall_at(&path).unwrap(), 5);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("echo other"));
        assert!(!text.contains(hook_json::MARKER));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn irisport_commands_must_use_the_current_wrapper_path() {
        let root = json!({
            "hooks": {
                "Stop": [{"hooks": [{"command": "/old/irisport-hook.sh"}]}]
            }
        });
        assert!(!hook_json::value_uses_wrapper(&root, "/current/irisport-hook.sh"));
        assert!(hook_json::value_uses_wrapper(&root, "/old/irisport-hook.sh"));
    }

    #[test]
    fn invalid_hooks_shape_is_not_modified() {
        let path = temp_path("invalid");
        fs::write(&path, r#"{"hooks":"invalid"}"#).unwrap();
        assert!(install_at(&path, "/bin/sh /tmp/irisport-hook.sh").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), r#"{"hooks":"invalid"}"#);
        let _ = fs::remove_file(path);
    }
}
