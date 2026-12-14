use crate::hook_json::{self, FlatHooksSpec};
use crate::paths;
use std::path::{Path, PathBuf};

const EVENTS: [&str; 2] = ["pre_user_prompt", "post_cascade_response"];

const SPEC: FlatHooksSpec = FlatHooksSpec {
    label: "Windsurf",
    filename: "hooks.json",
    events: &EVENTS,
    include_version: false,
};

pub fn config_path() -> PathBuf {
    paths::windsurf_home().join("hooks.json")
}

pub fn install(command: &str) -> Result<(), String> {
    install_at(&config_path(), command)
}

pub fn uninstall() -> Result<usize, String> {
    uninstall_at(&config_path())
}

pub fn uses_current_wrapper() -> Result<bool, String> {
    let expected = paths::hook_wrapper().display().to_string();
    let root = hook_json::load_json(&config_path(), "Windsurf hooks.json")?;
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
    hook_json::uninstall_flat_hooks("Windsurf hooks.json", path, "hooks")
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
            "irisport-windsurf-{name}-{}-{}.json",
            std::process::id(),
            hook_json::now_secs()
        ))
    }

    #[test]
    fn install_preserves_existing_hooks_and_uninstalls_cleanly() {
        let path = temp_path("preserve");
        fs::write(
            &path,
            r#"{
  "hooks": {
    "post_write_code": [{"command": "npx prettier --write"}]
  }
}"#,
        )
        .unwrap();
        install_at(&path, "/bin/sh /tmp/irisport-hook.sh --source windsurf").unwrap();
        install_at(&path, "/bin/sh /tmp/irisport-hook.sh --source windsurf").unwrap();
        assert_eq!(configured_at(&path).unwrap(), (true, 2));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("prettier"));
        assert!(!text.contains("\"version\""));

        assert_eq!(uninstall_at(&path).unwrap(), 2);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("prettier"));
        assert!(!text.contains(hook_json::MARKER));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn invalid_json_is_not_modified() {
        let path = temp_path("invalid");
        fs::write(&path, "[]").unwrap();
        assert!(install_at(&path, "/bin/sh /tmp/irisport-hook.sh --source windsurf").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "[]");
        let _ = fs::remove_file(path);
    }
}
