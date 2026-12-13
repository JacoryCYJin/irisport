use crate::sources;
use crate::store::Store;
use crate::tray;
use std::process::Command;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

const HOST_DEAD_GRACE_MS: i64 = 15_000;
const POLL_INTERVAL: Duration = Duration::from_secs(5);

pub fn start(app: AppHandle, store: Store) {
    thread::spawn(move || loop {
        thread::sleep(POLL_INTERVAL);

        let running = store.running_sessions().unwrap_or_default();
        if running.is_empty() {
            continue;
        }
        let Some(commands) = running_commands() else {
            continue;
        };

        let changed = reconcile_dead_hosts(&store, &running, &commands, now_ms());
        if changed > 0 {
            let _ = store.prune_seen();
            let _ = store.prune_handled();
            if let Ok(count) = store.count_unread() {
                tray::set_count(&app, count);
            }
            let _ = app.emit("sessions-updated", ());
        }
    });
}

fn reconcile_dead_hosts(
    store: &Store,
    running: &[(String, String, i64)],
    commands: &[String],
    now: i64,
) -> usize {
    let mut changed = 0;
    for (source, session_id, started_at) in running {
        if now - started_at < HOST_DEAD_GRACE_MS {
            continue;
        }
        let markers = sources::capabilities(source).host_process_markers;
        if markers.is_empty() {
            continue;
        }
        let alive = commands
            .iter()
            .any(|command| markers.iter().any(|marker| command.contains(marker)));
        if alive {
            continue;
        }
        if store
            .mark_interrupted_session(source, session_id, now)
            .unwrap_or(false)
        {
            changed += 1;
        }
    }
    changed
}

fn running_commands() -> Option<Vec<String>> {
    let output = Command::new("/bin/ps")
        .args(["-ww", "-axo", "command="])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let commands: Vec<String> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToString::to_string)
        .collect();
    if commands.is_empty() {
        None
    } else {
        Some(commands)
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::HookEvent;
    use std::path::PathBuf;

    fn store(name: &str) -> (Store, PathBuf) {
        let path = std::env::temp_dir().join(format!(
            "irisport-watchdog-{name}-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        (Store::open(path.clone()).unwrap(), path)
    }

    fn start_event(source: &str, session_id: &str, t: i64) -> HookEvent {
        HookEvent {
            t,
            event: "UserPromptSubmit".to_string(),
            session_id: session_id.to_string(),
            turn_id: format!("turn-{t}"),
            source: source.to_string(),
            prompt: Some("测试任务".to_string()),
            session_title: None,
            cwd: None,
            client_type: None,
        }
    }

    #[test]
    fn alive_host_keeps_session_running() {
        let (store, path) = store("alive");
        store
            .apply(&start_event(sources::CODEX, "s1", 1_000))
            .unwrap();
        let running = store.running_sessions().unwrap();
        let commands = vec!["/Applications/ChatGPT.app/Contents/MacOS/ChatGPT".to_string()];
        assert_eq!(reconcile_dead_hosts(&store, &running, &commands, 30_000), 0);
        assert_eq!(store.list_sessions().unwrap()[0].state, "running");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn dead_host_inside_grace_keeps_session_running() {
        let (store, path) = store("grace");
        store
            .apply(&start_event(sources::WORKBUDDY, "s1", 10_000))
            .unwrap();
        let running = store.running_sessions().unwrap();
        let commands = vec!["/bin/zsh".to_string()];
        assert_eq!(reconcile_dead_hosts(&store, &running, &commands, 20_000), 0);
        assert_eq!(store.list_sessions().unwrap()[0].state, "running");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn dead_host_past_grace_marks_session_interrupted() {
        let (store, path) = store("dead");
        store
            .apply(&start_event(sources::WORKBUDDY, "s1", 1_000))
            .unwrap();
        let running = store.running_sessions().unwrap();
        let commands = vec!["/bin/zsh".to_string()];
        assert_eq!(reconcile_dead_hosts(&store, &running, &commands, 20_000), 1);
        assert!(store.list_sessions().unwrap().is_empty());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn unknown_source_without_markers_is_skipped() {
        let (store, path) = store("no-markers");
        let running = vec![("custom".to_string(), "s1".to_string(), 1_000)];
        let commands = vec!["/bin/zsh".to_string()];
        assert_eq!(reconcile_dead_hosts(&store, &running, &commands, 50_000), 0);
        let _ = std::fs::remove_file(path);
    }
}
