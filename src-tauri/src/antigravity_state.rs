use crate::paths;
use crate::sources;
use crate::store::Store;
use crate::tray;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use std::fs;
use std::path::Path;
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

pub fn start(app: AppHandle, store: Store) {
    thread::spawn(move || loop {
        thread::sleep(Duration::from_millis(500));

        let Ok(sessions) = store.antigravity_sync_sessions() else {
            continue;
        };
        if sessions.is_empty() {
            continue;
        }

        let home = paths::antigravity_home();
        let summaries_db = home.join("conversation_summaries.db");
        let annotations_dir = home.join("annotations");

        let mut children = Vec::new();
        let mut unread = Vec::new();
        for (session_id, pending, last_result_at) in sessions {
            if is_child_conversation_in_db(&summaries_db, &session_id) {
                children.push((sources::ANTIGRAVITY.to_string(), session_id));
            } else if !pending {
                unread.push((session_id, last_result_at));
            }
        }

        let mut changed = false;
        if !children.is_empty() {
            if let Ok(removed) = store.remove_sessions(&children) {
                changed |= removed > 0;
            }
        }

        if !unread.is_empty() && annotations_dir.is_dir() {
            let seen = collect_seen_sessions(&annotations_dir, &unread);
            if !seen.is_empty() {
                if let Ok(updated) = store.mark_seen_sessions(&seen) {
                    changed |= updated > 0;
                }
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
    });
}

pub fn is_child_conversation(session_id: &str) -> bool {
    let db_path = paths::antigravity_home().join("conversation_summaries.db");
    is_child_conversation_in_db(&db_path, session_id)
}

fn is_child_conversation_in_db(db_path: &Path, session_id: &str) -> bool {
    if !db_path.is_file() {
        return false;
    }
    let Ok(conn) = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return false;
    };
    let _ = conn.busy_timeout(Duration::from_millis(200));

    let from_summaries: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM conversation_summaries
             WHERE conversation_id = ?1
               AND (COALESCE(parent_conversation_id, '') != '' OR COALESCE(nesting_depth, 0) > 0)",
            params![session_id],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten();
    if from_summaries.is_some() {
        return true;
    }

    let from_parents: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM conversation_parents WHERE conversation_id = ?1",
            params![session_id],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten();
    from_parents.is_some()
}

fn collect_seen_sessions(
    annotations_dir: &Path,
    unread: &[(String, i64)],
) -> Vec<(String, String)> {
    let mut seen = Vec::new();
    for (session_id, last_result_at) in unread {
        let path = annotations_dir.join(format!("{session_id}.pbtxt"));
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        if let Some(view_ms) = parse_last_user_view_time_ms(&text) {
            if view_ms >= *last_result_at {
                seen.push((sources::ANTIGRAVITY.to_string(), session_id.clone()));
            }
        }
    }
    seen
}

fn parse_last_user_view_time_ms(text: &str) -> Option<i64> {
    let marker = "last_user_view_time";
    let start = text.find(marker)?;
    let rest = &text[start + marker.len()..];
    let open = rest.find('{')?;
    let after_open = &rest[open + 1..];
    let close = after_open.find('}')?;
    let block = &after_open[..close];

    let seconds = parse_pbtxt_int_field(block, "seconds")?;
    let nanos = parse_pbtxt_int_field(block, "nanos").unwrap_or(0);
    seconds
        .checked_mul(1_000)?
        .checked_add(nanos / 1_000_000)
}

fn parse_pbtxt_int_field(block: &str, field: &str) -> Option<i64> {
    let mut search = block;
    while let Some(pos) = search.find(field) {
        let before_ok = pos == 0
            || !search.as_bytes()[pos - 1].is_ascii_alphanumeric()
                && search.as_bytes()[pos - 1] != b'_';
        let after = &search[pos + field.len()..];
        if before_ok {
            let trimmed = after.trim_start();
            if let Some(rest) = trimmed.strip_prefix(':') {
                let digits = rest
                    .trim_start()
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || *c == '-')
                    .collect::<String>();
                if !digits.is_empty() {
                    return digits.parse::<i64>().ok();
                }
            }
        }
        search = after;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::HookEvent;
    use std::path::PathBuf;

    fn store(name: &str) -> (Store, PathBuf) {
        let path = std::env::temp_dir().join(format!(
            "irisport-antigravity-state-{name}-{}.sqlite3",
            std::process::id()
        ));
        let _ = fs::remove_file(&path);
        (Store::open(path.clone()).unwrap(), path)
    }

    fn stop(session_id: &str, turn_id: &str, t: i64) -> HookEvent {
        HookEvent {
            t,
            event: "Stop".to_string(),
            session_id: session_id.to_string(),
            turn_id: turn_id.to_string(),
            source: sources::ANTIGRAVITY.to_string(),
            prompt: None,
            session_title: None,
            cwd: None,
            client_type: Some("antigravity_desktop".to_string()),
        }
    }

    #[test]
    fn parses_single_line_and_multiline_last_user_view_time() {
        let single = r#"title:"添加反重力效果"  last_user_view_time:{seconds:1795925673  nanos:165000000}  permission_preset:AGENT_PERMISSION_PRESET_AUTO"#;
        assert_eq!(parse_last_user_view_time_ms(single), Some(1_795_925_673_165));

        let multi = "last_user_view_time: {\n  seconds: 1795884291\n  nanos: 492000000\n}\n";
        assert_eq!(parse_last_user_view_time_ms(multi), Some(1_795_884_291_492));

        let no_nanos = "last_user_view_time:{seconds:1700000000}";
        assert_eq!(parse_last_user_view_time_ms(no_nanos), Some(1_700_000_000_000));

        assert_eq!(parse_last_user_view_time_ms("title:\"empty\""), None);
    }

    #[test]
    fn view_time_before_result_keeps_session_unread_and_after_clears_it() {
        let (store, db_path) = store("view-time");
        let dir = std::env::temp_dir().join(format!(
            "irisport-antigravity-annotations-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let result_at = 1_795_925_673_500;
        store.apply(&stop("c1", "t1", result_at)).unwrap();
        assert_eq!(store.count_unread().unwrap(), 1);

        // Before result completed -> stays unread
        fs::write(
            dir.join("c1.pbtxt"),
            "last_user_view_time:{seconds:1795925673  nanos:100000000}",
        )
        .unwrap();
        let unread: Vec<(String, i64)> = store
            .antigravity_sync_sessions()
            .unwrap()
            .into_iter()
            .filter(|(_, pending, _)| !pending)
            .map(|(id, _, result_at)| (id, result_at))
            .collect();
        assert!(collect_seen_sessions(&dir, &unread).is_empty());

        // At or after result completed -> marked seen
        fs::write(
            dir.join("c1.pbtxt"),
            "last_user_view_time:{seconds:1795925673  nanos:500000000}",
        )
        .unwrap();
        let seen = collect_seen_sessions(&dir, &unread);
        assert_eq!(seen.len(), 1);
        assert_eq!(store.mark_seen_sessions(&seen).unwrap(), 1);
        assert_eq!(store.count_unread().unwrap(), 0);

        let _ = fs::remove_file(db_path);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_annotation_file_keeps_session_unread() {
        let dir = std::env::temp_dir().join(format!(
            "irisport-antigravity-missing-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let seen = collect_seen_sessions(&dir, &[("missing".to_string(), 1000)]);
        assert!(seen.is_empty());

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn child_conversations_are_detected_from_summaries_and_parents() {
        let db_path = std::env::temp_dir().join(format!(
            "irisport-antigravity-summaries-{}.db",
            std::process::id()
        ));
        let _ = fs::remove_file(&db_path);
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE conversation_summaries (
                conversation_id TEXT PRIMARY KEY,
                parent_conversation_id TEXT NOT NULL DEFAULT '',
                nesting_depth INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE conversation_parents (
                conversation_id TEXT PRIMARY KEY,
                parent_id TEXT NOT NULL
             );
             INSERT INTO conversation_summaries VALUES ('top', '', 0);
             INSERT INTO conversation_summaries VALUES ('sub-1', 'top', 1);
             INSERT INTO conversation_parents VALUES ('sub-2', 'top');",
        )
        .unwrap();
        drop(conn);

        assert!(!is_child_conversation_in_db(&db_path, "top"));
        assert!(!is_child_conversation_in_db(&db_path, "unknown"));
        assert!(is_child_conversation_in_db(&db_path, "sub-1"));
        assert!(is_child_conversation_in_db(&db_path, "sub-2"));

        let _ = fs::remove_file(&db_path);
    }
}
