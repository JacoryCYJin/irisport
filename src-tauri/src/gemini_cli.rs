use crate::hook_json::{self, SettingsHooksSpec};
use crate::paths;
use std::path::{Path, PathBuf};

const EVENTS: [&str; 3] = ["BeforeAgent", "AfterAgent", "SessionEnd"];

const SPEC: SettingsHooksSpec = SettingsHooksSpec {
    label: "Gemini CLI",
    events: &EVENTS,
    matcher: Some("*"),
    async_hook: false,
};

pub fn config_path() -> PathBuf {
    paths::gemini_cli_home().join("settings.json")
}

pub fn install(command: &str) -> Result<(), String> {
    install_at(&config_path(), command)
}

pub fn uninstall() -> Result<usize, String> {
    uninstall_at(&config_path())
}

pub fn uses_current_wrapper() -> Result<bool, String> {
    let expected = paths::hook_wrapper().display().to_string();
    let root = hook_json::load_json(&config_path(), "Gemini CLI settings.json")?;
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
    hook_json::uninstall_settings_hooks("Gemini CLI settings.json", path, "settings")
}

fn configured_at(path: &Path) -> Result<(bool, usize), String> {
    hook_json::configured_settings_hooks(&SPEC, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "irisport-gemini-cli-{name}-{}-{}.json",
            std::process::id(),
            hook_json::now_secs()
        ))
    }

    #[test]
    fn install_writes_wildcard_matcher_and_preserves_settings() {
        let path = temp_path("preserve");
        fs::write(
            &path,
            r#"{
  "theme": "Default",
  "hooks": {
    "BeforeAgent": [{"matcher": "*", "hooks": [{"type": "command", "command": "echo keep"}]}]
  }
}"#,
        )
        .unwrap();
        install_at(&path, "/bin/sh /tmp/irisport-hook.sh --source gemini-cli").unwrap();
        install_at(&path, "/bin/sh /tmp/irisport-hook.sh --source gemini-cli").unwrap();
        assert_eq!(configured_at(&path).unwrap(), (true, 3));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"theme\": \"Default\""));
        assert!(text.contains("echo keep"));
        assert!(text.contains("\"matcher\": \"*\""));

        assert_eq!(uninstall_at(&path).unwrap(), 3);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("echo keep"));
        assert!(!text.contains(hook_json::MARKER));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn invalid_json_is_not_modified() {
        let path = temp_path("invalid");
        fs::write(&path, "not json").unwrap();
        assert!(install_at(&path, "/bin/sh /tmp/irisport-hook.sh --source gemini-cli").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "not json");
        let _ = fs::remove_file(path);
    }
}
