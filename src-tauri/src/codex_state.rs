use crate::paths;
use crate::sources::{self, SourceKind};
use crate::store::{SessionView, Store};
use crate::tray;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

pub fn start(app: AppHandle, store: Store) {
    thread::spawn(move || {
        let mut sleep_ms = 500u64;
        let mut last_prune = Instant::now();
        loop {
            thread::sleep(Duration::from_millis(sleep_ms));
            if last_prune.elapsed() >= Duration::from_secs(600) {
                last_prune = Instant::now();
                let _ = store.prune_seen();
                let _ = store.prune_handled();
            }

            let running = store.codex_running_sessions().unwrap_or_default();
            let unread: Vec<(String, String)> = store
                .unread_sessions()
                .unwrap_or_default()
                .into_iter()
                .filter(|(source, _)| sources::kind(source) == SourceKind::Codex)
                .collect();
            if running.is_empty() && unread.is_empty() {
                sleep_ms = 2500;
                continue;
            }
            sleep_ms = 500;

            let Some(path) = paths::codex_state_path() else {
                continue;
            };
            let Ok(conn) = Connection::open_with_flags(
                &path,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            ) else {
                continue;
            };
            let _ = conn.busy_timeout(Duration::from_millis(200));

            let (mut changed, completed) =
                reconcile_running_sessions(&store, &conn, &running, now_ms());

            for view in completed {
                let _ = app.emit("task-completed", &view);
            }

            let mut seen = Vec::new();
            for (source, session_id) in unread {
                let receipt = conn
                    .query_row(
                        "SELECT first_unread_turn FROM thread_read_receipts WHERE thread_id = ?1",
                        params![session_id],
                        |row| row.get::<_, Option<String>>(0),
                    )
                    .optional();
                if matches!(receipt, Ok(Some(None))) {
                    seen.push((source, session_id));
                }
            }

            if !seen.is_empty() {
                if let Ok(updated) = store.mark_seen_sessions(&seen) {
                    changed |= updated > 0;
                }
            }

            if changed {
                let _ = store.prune_seen();
                let _ = store.prune_handled();
                if let Ok(count) = store.count_unread() {
                    tray::set_count(&app, count);
                }
                let _ = app.emit("sessions-updated", ());
            }
        }
    });
}

fn reconcile_running_sessions(
    store: &Store,
    conn: &Connection,
    running: &[(String, String, i64)],
    now: i64,
) -> (bool, Vec<SessionView>) {
    let mut changed = false;
    let mut completed = Vec::new();

    for (session_id, active_turn_id, started_at) in running {
        let receipt = conn
            .query_row(
                "SELECT first_unread_turn, last_published_turn
                 FROM thread_read_receipts WHERE thread_id = ?1",
                params![session_id],
                |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, Option<String>>(1)?)),
            )
            .optional();

        let Ok(Some((first_unread_turn, Some(last_published_turn)))) = receipt else {
            continue;
        };
        if last_published_turn != *active_turn_id {
            continue;
        }

        let thread_updated_ms = conn
            .query_row(
                "SELECT updated_at FROM threads WHERE id = ?1",
                params![session_id],
                |row| row.get::<_, i64>(0),
            )
            .optional()
            .ok()
            .flatten()
            .map(|secs| secs.saturating_mul(1_000));
        let ended_at = match thread_updated_ms {
            Some(ms) if ms >= *started_at => ms,
            _ => now,
        };

        if let Ok(Some(view)) =
            store.complete_running_session_from_external(sources::CODEX, session_id, ended_at)
        {
            changed = true;
            if first_unread_turn.is_none() {
                let _ = store.mark_seen_sessions(&[(sources::CODEX.to_string(), session_id.clone())]);
            } else {
                completed.push(view);
            }
        }
    }

    (changed, completed)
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
    use std::path::{Path, PathBuf};

    fn store(name: &str) -> (Store, PathBuf) {
        let path = std::env::temp_dir().join(format!(
            "irisport-codex-state-{name}-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        (Store::open(path.clone()).unwrap(), path)
    }

    fn setup_codex_db(path: &Path) -> Connection {
        let _ = std::fs::remove_file(path);
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(
            "CREATE TABLE threads (
                id TEXT PRIMARY KEY NOT NULL,
                updated_at INTEGER NOT NULL
             );
             CREATE TABLE thread_read_receipts (
                thread_id TEXT PRIMARY KEY NOT NULL,
                first_unread_turn TEXT,
                revision TEXT NOT NULL,
                last_published_turn TEXT
             );",
        )
        .unwrap();
        conn
    }

    fn prompt(session_id: &str, turn_id: &str, t: i64) -> HookEvent {
        HookEvent {
            t,
            event: "UserPromptSubmit".to_string(),
            session_id: session_id.to_string(),
            turn_id: turn_id.to_string(),
            source: sources::CODEX.to_string(),
            prompt: Some("测试问题".to_string()),
            session_title: None,
            cwd: None,
            client_type: None,
        }
    }

    #[test]
    fn published_running_turn_with_unread_receipt_completes_the_session() {
        let (store, db_path) = store("unread");
        let codex_path = std::env::temp_dir().join(format!(
            "irisport-codex-ext-unread-{}.sqlite3",
            std::process::id()
        ));
        let conn = setup_codex_db(&codex_path);
        conn.execute("INSERT INTO threads VALUES ('s1', 200)", [])
            .unwrap();
        conn.execute(
            "INSERT INTO thread_read_receipts VALUES ('s1', 't1', 'rev-1', 't1')",
            [],
        )
        .unwrap();

        store.apply(&prompt("s1", "t1", 100_000)).unwrap();
        let running = store.codex_running_sessions().unwrap();
        let (changed, completed) = reconcile_running_sessions(&store, &conn, &running, 250_000);
        assert!(changed);
        assert_eq!(completed.len(), 1);
        assert_eq!(completed[0].state, "completed");
        assert_eq!(completed[0].last_result_at, Some(200_000));
        assert!(completed[0].unread);
        assert_eq!(store.count_unread().unwrap(), 1);

        drop(conn);
        let _ = std::fs::remove_file(db_path);
        let _ = std::fs::remove_file(codex_path);
    }

    #[test]
    fn published_running_turn_with_read_receipt_completes_and_clears_without_notification() {
        let (store, db_path) = store("read");
        let codex_path = std::env::temp_dir().join(format!(
            "irisport-codex-ext-read-{}.sqlite3",
            std::process::id()
        ));
        let conn = setup_codex_db(&codex_path);
        conn.execute("INSERT INTO threads VALUES ('s1', 200)", [])
            .unwrap();
        conn.execute(
            "INSERT INTO thread_read_receipts VALUES ('s1', NULL, 'rev-1', 't1')",
            [],
        )
        .unwrap();

        store.apply(&prompt("s1", "t1", 100_000)).unwrap();
        let running = store.codex_running_sessions().unwrap();
        let (changed, completed) = reconcile_running_sessions(&store, &conn, &running, 250_000);
        assert!(changed);
        assert!(completed.is_empty());
        assert_eq!(store.count_unread().unwrap(), 0);
        assert!(store.list_sessions().unwrap().is_empty());

        drop(conn);
        let _ = std::fs::remove_file(db_path);
        let _ = std::fs::remove_file(codex_path);
    }

    #[test]
    fn different_last_published_turn_keeps_session_running() {
        let (store, db_path) = store("mismatch");
        let codex_path = std::env::temp_dir().join(format!(
            "irisport-codex-ext-mismatch-{}.sqlite3",
            std::process::id()
        ));
        let conn = setup_codex_db(&codex_path);
        conn.execute("INSERT INTO threads VALUES ('s1', 200)", [])
            .unwrap();
        conn.execute(
            "INSERT INTO thread_read_receipts VALUES ('s1', NULL, 'rev-1', 'old-turn')",
            [],
        )
        .unwrap();

        store.apply(&prompt("s1", "t2", 100_000)).unwrap();
        let running = store.codex_running_sessions().unwrap();
        let (changed, completed) = reconcile_running_sessions(&store, &conn, &running, 250_000);
        assert!(!changed);
        assert!(completed.is_empty());
        assert_eq!(store.list_sessions().unwrap()[0].state, "running");

        drop(conn);
        let _ = std::fs::remove_file(db_path);
        let _ = std::fs::remove_file(codex_path);
    }
}
