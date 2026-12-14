use crate::hook_json::{self, FlatHooksSpec};
use crate::paths;
use std::path::{Path, PathBuf};

const EVENTS: [&str; 2] = ["beforeSubmitPrompt", "stop"];

const SPEC: FlatHooksSpec = FlatHooksSpec {
    label: "Cursor",
    filename: "hooks.json",
    events: &EVENTS,
    include_version: true,
};

pub fn config_path() -> PathBuf {
    paths::cursor_home().join("hooks.json")
}

pub fn install(command: &str) -> Result<(), String> {
    install_at(&config_path(), command)
}

pub fn uninstall() -> Result<usize, String> {
    uninstall_at(&config_path())
}

pub fn uses_current_wrapper() -> Result<bool, String> {
    let expected = paths::hook_wrapper().display().to_string();
    let root = hook_json::load_json(&config_path(), "Cursor hooks.json")?;
    Ok(hook_json::value_uses_wrapper(&root, &expected))
}

pub fn expected_entries() -> usize {
    EVENTS.len()
}

pub fn configured() -> Result<(bool, usize), String> {
    configured_at(&config_path())
}

fn install_at(path: &Path, command: &str) -> Result<(), String> {
    hook_json::install_flat_hooks(&SPEC, path, command)
}

fn uninstall_at(path: &Path) -> Result<usize, String> {
    hook_json::uninstall_flat_hooks("Cursor hooks.json", path, "hooks")
}

fn configured_at(path: &Path) -> Result<(bool, usize), String> {
    hook_json::configured_flat_hooks(&SPEC, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "irisport-cursor-{name}-{}-{}.json",
            std::process::id(),
            hook_json::now_secs()
        ))
    }

    #[test]
    fn install_preserves_version_and_other_hooks() {
        let path = temp_path("preserve");
        fs::write(
            &path,
            r#"{
  "version": 1,
  "hooks": {
    "stop": [{"command": "echo existing"}]
  }
}"#,
        )
        .unwrap();
        install_at(&path, "/bin/sh /tmp/irisport-hook.sh --source cursor").unwrap();
        install_at(&path, "/bin/sh /tmp/irisport-hook.sh --source cursor").unwrap();
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(value.get("version").and_then(|v| v.as_i64()), Some(1));
        assert_eq!(configured_at(&path).unwrap(), (true, 2));
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text.matches("echo existing").count(), 1);
        assert_eq!(text.matches("beforeSubmitPrompt").count(), 1);

        assert_eq!(uninstall_at(&path).unwrap(), 2);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("echo existing"));
        assert!(!text.contains(hook_json::MARKER));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn install_from_missing_file_sets_version_one() {
        let path = temp_path("fresh");
        let _ = fs::remove_file(&path);
        install_at(&path, "/bin/sh /tmp/irisport-hook.sh --source cursor").unwrap();
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(value.get("version").and_then(|v| v.as_i64()), Some(1));
        assert_eq!(configured_at(&path).unwrap(), (true, 2));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn invalid_json_is_not_modified() {
        let path = temp_path("invalid");
        fs::write(&path, "{broken").unwrap();
        assert!(install_at(&path, "/bin/sh /tmp/irisport-hook.sh --source cursor").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{broken");
        let _ = fs::remove_file(path);
    }
}
