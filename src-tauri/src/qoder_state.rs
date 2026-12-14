use crate::paths;
use crate::sources;
use crate::store::{SessionView, Store};
use crate::tray;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

const STALE_RUNNING_GRACE_MS: i64 = 10_000;

pub fn start(app: AppHandle, store: Store) {
    thread::spawn(move || {
        let mut sleep_ms = 500u64;
        loop {
            thread::sleep(Duration::from_millis(sleep_ms));

            let sessions = store.qoder_sync_sessions().unwrap_or_default();
            if sessions.is_empty() {
                sleep_ms = 2500;
                continue;
            }
            sleep_ms = 500;

        let path = paths::qoder_app_db_path();
        if !path.is_file() {
            continue;
        }
        let Ok(conn) = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        ) else {
            continue;
        };
        let _ = conn.busy_timeout(Duration::from_millis(200));

        let (changed, completed) = reconcile_qoder_sessions(&store, &conn, &sessions, now_ms());
        for view in completed {
            let _ = app.emit("task-completed", &view);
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

fn reconcile_qoder_sessions(
    store: &Store,
    conn: &Connection,
    sessions: &[(String, bool, i64)],
    now: i64,
) -> (bool, Vec<SessionView>) {
    let mut changed = false;
    let mut completed = Vec::new();
    let mut to_remove = Vec::new();

    for (session_id, pending, started_at) in sessions {
        let row = conn
            .query_row(
                "SELECT unread, deleted_at, archived FROM chat_sessions WHERE session_id = ?1",
                params![session_id],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional();

        let Ok(session_opt) = row else {
            continue;
        };

        let Some((external_unread, deleted_at, _archived)) = session_opt else {
            if *pending && now - *started_at >= STALE_RUNNING_GRACE_MS {
                to_remove.push((sources::QODER.to_string(), session_id.clone()));
            }
            continue;
        };

        if deleted_at.is_some() {
            if *pending && now - *started_at >= STALE_RUNNING_GRACE_MS {
                to_remove.push((sources::QODER.to_string(), session_id.clone()));
            }
            continue;
        }

        if *pending && now - *started_at >= STALE_RUNNING_GRACE_MS {
            let active_turn: Option<i64> = conn
                .query_row(
                    "SELECT 1 FROM chat_session_active_turns WHERE session_id = ?1",
                    params![session_id],
                    |row| row.get(0),
                )
                .optional()
                .ok()
                .flatten();

            if active_turn.is_none() {
                if let Ok(Some(view)) =
                    store.complete_running_session_from_external(sources::QODER, session_id, now)
                {
                    changed = true;
                    if external_unread == 1 {
                        let _ = store.mark_external_unread(sources::QODER, session_id);
                        if let Ok(Some(refreshed)) = store
                            .list_sessions()
                            .map(|list| list.into_iter().find(|s| s.source == sources::QODER && s.session_id == *session_id))
                        {
                            completed.push(refreshed);
                        } else {
                            completed.push(view);
                        }
                    }
                }
            }
        }

        changed |= match external_unread {
            1 => store
                .mark_external_unread(sources::QODER, session_id)
                .unwrap_or(false),
            0 => store
                .mark_observed_session(sources::QODER, session_id)
                .unwrap_or(false),
            _ => false,
        };
    }

    if !to_remove.is_empty() {
        if let Ok(removed) = store.remove_sessions(&to_remove) {
            changed |= removed > 0;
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
            "irisport-qoder-state-{name}-{}.sqlite3",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        (Store::open(path.clone()).unwrap(), path)
    }

    fn setup_qoder_db(path: &Path) -> Connection {
        let _ = std::fs::remove_file(path);
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(
            "CREATE TABLE chat_sessions (
                session_id TEXT PRIMARY KEY,
                unread INTEGER NOT NULL DEFAULT 0,
                archived INTEGER NOT NULL DEFAULT 0,
                deleted_at TEXT
             );
             CREATE TABLE chat_session_active_turns (
                session_id TEXT PRIMARY KEY,
                turn_id TEXT NOT NULL
             );",
        )
        .unwrap();
        conn
    }

    fn prompt(session_id: &str, t: i64) -> HookEvent {
        HookEvent {
            t,
            event: "UserPromptSubmit".to_string(),
            session_id: session_id.to_string(),
            turn_id: format!("p-{t}"),
            source: sources::QODER.to_string(),
            prompt: Some("Qoder 任务".to_string()),
            session_title: None,
            cwd: None,
            client_type: Some("qoder_desktop".to_string()),
        }
    }

    fn stop(session_id: &str, t: i64) -> HookEvent {
        HookEvent {
            t,
            event: "Stop".to_string(),
            session_id: session_id.to_string(),
            turn_id: format!("s-{t}"),
            source: sources::QODER.to_string(),
            prompt: None,
            session_title: None,
            cwd: None,
            client_type: Some("qoder_desktop".to_string()),
        }
    }

    #[test]
    fn missing_stop_completes_when_active_turns_table_is_empty_past_grace() {
        let (store, db_path) = store("missing-stop");
        let qoder_path = std::env::temp_dir().join(format!(
            "irisport-qoder-ext-missing-{}.sqlite3",
            std::process::id()
        ));
        let conn = setup_qoder_db(&qoder_path);
        conn.execute("INSERT INTO chat_sessions VALUES ('q1', 1, 0, NULL)", [])
            .unwrap();

        store.apply(&prompt("q1", 1_000)).unwrap();
        let sessions = store.qoder_sync_sessions().unwrap();
        let (changed, completed) = reconcile_qoder_sessions(&store, &conn, &sessions, 20_000);
        assert!(changed);
        assert_eq!(completed.len(), 1);
        assert_eq!(store.count_unread().unwrap(), 1);

        drop(conn);
        let _ = std::fs::remove_file(db_path);
        let _ = std::fs::remove_file(qoder_path);
    }

    #[test]
    fn observed_unread_then_read_clears_qoder_session() {
        let (store, db_path) = store("read-transition");
        let qoder_path = std::env::temp_dir().join(format!(
            "irisport-qoder-ext-read-{}.sqlite3",
            std::process::id()
        ));
        let conn = setup_qoder_db(&qoder_path);
        conn.execute("INSERT INTO chat_sessions VALUES ('q1', 1, 0, NULL)", [])
            .unwrap();

        store.apply(&prompt("q1", 1_000)).unwrap();
        store.apply(&stop("q1", 2_000)).unwrap();

        let sessions = store.qoder_sync_sessions().unwrap();
        let (changed, _) = reconcile_qoder_sessions(&store, &conn, &sessions, 3_000);
        assert!(changed);
        assert_eq!(store.count_unread().unwrap(), 1);

        conn.execute("UPDATE chat_sessions SET unread = 0 WHERE session_id = 'q1'", [])
            .unwrap();
        let sessions = store.qoder_sync_sessions().unwrap();
        let (changed, _) = reconcile_qoder_sessions(&store, &conn, &sessions, 4_000);
        assert!(changed);
        assert_eq!(store.count_unread().unwrap(), 0);
        assert!(store.list_sessions().unwrap().is_empty());

        drop(conn);
        let _ = std::fs::remove_file(db_path);
        let _ = std::fs::remove_file(qoder_path);
    }

    #[test]
    fn deleted_running_session_is_removed_after_grace() {
        let (store, db_path) = store("deleted");
        let qoder_path = std::env::temp_dir().join(format!(
            "irisport-qoder-ext-deleted-{}.sqlite3",
            std::process::id()
        ));
        let conn = setup_qoder_db(&qoder_path);
        conn.execute(
            "INSERT INTO chat_sessions VALUES ('q1', 0, 0, '2026-12-13T00:00:00Z')",
            [],
        )
        .unwrap();

        store.apply(&prompt("q1", 1_000)).unwrap();
        let sessions = store.qoder_sync_sessions().unwrap();
        let (changed, _) = reconcile_qoder_sessions(&store, &conn, &sessions, 20_000);
        assert!(changed);
        assert!(store.list_sessions().unwrap().is_empty());

        drop(conn);
        let _ = std::fs::remove_file(db_path);
        let _ = std::fs::remove_file(qoder_path);
    }
}
