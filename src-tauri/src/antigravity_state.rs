use crate::paths;
use crate::sources;
use crate::store::{SessionView, Store};
use crate::tray;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

const STALE_RUNNING_GRACE_MS: i64 = 10_000;
const PBTXT_CACHE_MAX_ENTRIES: usize = 512;

static PBTXT_VIEW_CACHE: OnceLock<Mutex<HashMap<PathBuf, (u128, u64, Option<i64>)>>> =
    OnceLock::new();

fn pbtxt_view_cache() -> &'static Mutex<HashMap<PathBuf, (u128, u64, Option<i64>)>> {
    PBTXT_VIEW_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Debug, PartialEq, Eq)]
enum ExternalSummary {
    Missing,
    Child,
    TopLevel {
        status: String,
        not_fully_idle: bool,
        killed: bool,
    },
}

pub fn start(app: AppHandle, store: Store) {
    thread::spawn(move || {
        let mut sleep_ms = 500u64;
        loop {
            thread::sleep(Duration::from_millis(sleep_ms));

            let sessions = store.antigravity_sync_sessions().unwrap_or_default();
            if sessions.is_empty() {
                sleep_ms = 2500;
                continue;
            }
            sleep_ms = 500;

            let frontmost_is_host = is_antigravity_host_bundle(frontmost_bundle_id().as_deref());
            let (changed, completed, waiting) = reconcile_sessions_list(
                &store,
                &paths::antigravity_home(),
                now_ms(),
                frontmost_is_host,
                sessions,
            );

            for view in completed {
                let _ = app.emit("task-completed", &view);
            }
            for view in waiting {
                let _ = app.emit("task-waiting", &view);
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

#[allow(dead_code)]
fn reconcile_sessions(store: &Store, home: &Path, now: i64) -> (bool, Vec<SessionView>) {
    let (changed, completed, _) = reconcile_sessions_with_focus(store, home, now, false);
    (changed, completed)
}

fn reconcile_sessions_with_focus(
    store: &Store,
    home: &Path,
    now: i64,
    frontmost_is_host: bool,
) -> (bool, Vec<SessionView>, Vec<SessionView>) {
    let Ok(sessions) = store.antigravity_sync_sessions() else {
        return (false, Vec::new(), Vec::new());
    };
    if sessions.is_empty() {
        return (false, Vec::new(), Vec::new());
    }
    reconcile_sessions_list(store, home, now, frontmost_is_host, sessions)
}

fn reconcile_sessions_list(
    store: &Store,
    home: &Path,
    now: i64,
    frontmost_is_host: bool,
    sessions: Vec<(String, bool, i64, i64)>,
) -> (bool, Vec<SessionView>, Vec<SessionView>) {

    let summaries_db = home.join("conversation_summaries.db");
    let annotations_dir = home.join("annotations");
    let conversations_dir = home.join("conversations");

    let mut to_remove = Vec::new();
    let mut unread = Vec::new();
    let mut completed = Vec::new();
    let mut waiting = Vec::new();
    let mut changed = false;

    for (session_id, pending, started_at, result_at) in sessions {
        match inspect_conversation(&summaries_db, &session_id) {
            Some(ExternalSummary::Child) => {
                to_remove.push((sources::ANTIGRAVITY.to_string(), session_id));
            }
            Some(ExternalSummary::Missing) => {
                if pending
                    && now - started_at >= STALE_RUNNING_GRACE_MS
                    && !conversations_dir.join(format!("{session_id}.pb")).exists()
                {
                    to_remove.push((sources::ANTIGRAVITY.to_string(), session_id));
                } else if !pending {
                    unread.push((session_id, result_at));
                }
            }
            Some(ExternalSummary::TopLevel {
                status,
                not_fully_idle,
                killed,
            }) => {
                if pending && now - started_at >= STALE_RUNNING_GRACE_MS {
                    if killed || is_terminal_error_or_cancel_status(&status) {
                        if store
                            .mark_interrupted_session(sources::ANTIGRAVITY, &session_id, now)
                            .unwrap_or(false)
                        {
                            changed = true;
                        }
                    } else if is_waiting_status(&status) {
                        if let Ok(Some(view)) =
                            store.set_session_waiting(sources::ANTIGRAVITY, &session_id, now)
                        {
                            changed = true;
                            waiting.push(view);
                        }
                    } else if status == "CASCADE_RUN_STATUS_RUNNING" {
                        if store
                            .resume_waiting_session(sources::ANTIGRAVITY, &session_id, now)
                            .unwrap_or(false)
                        {
                            changed = true;
                        }
                    } else if status == "CASCADE_RUN_STATUS_IDLE" && !not_fully_idle {
                        if let Ok(Some(view)) = store.complete_running_session_from_external(
                            sources::ANTIGRAVITY,
                            &session_id,
                            now,
                        ) {
                            changed = true;
                            completed.push(view);
                            unread.push((session_id, now));
                        }
                    }
                } else if !pending {
                    unread.push((session_id, result_at));
                }
            }
            None => {
                if !pending {
                    unread.push((session_id, result_at));
                }
            }
        }
    }

    if !to_remove.is_empty() {
        if let Ok(removed) = store.remove_sessions(&to_remove) {
            changed |= removed > 0;
        }
    }

    if !unread.is_empty() && annotations_dir.is_dir() {
        let seen = collect_seen_sessions(&annotations_dir, &unread, frontmost_is_host);
        if !seen.is_empty() {
            if let Ok(updated) = store.mark_seen_sessions(&seen) {
                changed |= updated > 0;
            }
        }
    }

    (changed, completed, waiting)
}

pub fn is_child_conversation(session_id: &str) -> bool {
    let db_path = paths::antigravity_home().join("conversation_summaries.db");
    is_child_conversation_in_db(&db_path, session_id)
}

fn is_child_conversation_in_db(db_path: &Path, session_id: &str) -> bool {
    matches!(
        inspect_conversation(db_path, session_id),
        Some(ExternalSummary::Child)
    )
}

fn inspect_conversation(db_path: &Path, session_id: &str) -> Option<ExternalSummary> {
    if !db_path.is_file() {
        return None;
    }
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let _ = conn.busy_timeout(Duration::from_millis(200));

    let summary = conn
        .query_row(
            "SELECT COALESCE(parent_conversation_id, ''),
                    COALESCE(nesting_depth, 0),
                    COALESCE(status, ''),
                    COALESCE(not_fully_idle, 0),
                    COALESCE(killed, 0)
             FROM conversation_summaries
             WHERE conversation_id = ?1",
            params![session_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(4)?,
                ))
            },
        )
        .optional()
        .ok()?;

    if let Some((parent_id, nesting_depth, status, not_fully_idle, killed)) = summary {
        if !parent_id.is_empty() || nesting_depth > 0 {
            return Some(ExternalSummary::Child);
        }
        return Some(ExternalSummary::TopLevel {
            status,
            not_fully_idle: not_fully_idle != 0,
            killed: killed != 0,
        });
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
    if from_parents.is_some() {
        Some(ExternalSummary::Child)
    } else {
        Some(ExternalSummary::Missing)
    }
}

fn is_waiting_status(status: &str) -> bool {
    let upper = status.to_ascii_uppercase();
    upper.contains("WAIT")
        || upper.contains("CONFIRM")
        || upper.contains("APPROV")
        || upper.contains("INPUT")
}

fn is_terminal_error_or_cancel_status(status: &str) -> bool {
    let upper = status.to_ascii_uppercase();
    upper.contains("ERROR") || upper.contains("FAILED") || upper.contains("CANCEL")
}

#[cfg(target_os = "macos")]
fn frontmost_bundle_id() -> Option<String> {
    use objc2_app_kit::NSWorkspace;
    let workspace = NSWorkspace::sharedWorkspace();
    let app = workspace.frontmostApplication()?;
    let identifier = app.bundleIdentifier()?;
    Some(identifier.to_string())
}

#[cfg(not(target_os = "macos"))]
fn frontmost_bundle_id() -> Option<String> {
    None
}

fn is_antigravity_host_bundle(bundle_id: Option<&str>) -> bool {
    matches!(
        bundle_id,
        Some(
            "com.google.antigravity"
                | "com.microsoft.VSCode"
                | "com.microsoft.VSCodeInsiders"
        )
    )
}

fn cached_pbtxt_view_ms(path: &Path, mtime_ns: u128, len: u64) -> Option<i64> {
    if mtime_ns > 0 {
        if let Ok(guard) = pbtxt_view_cache().lock() {
            if let Some((cached_mtime, cached_len, cached_view)) = guard.get(path) {
                if *cached_mtime == mtime_ns && *cached_len == len {
                    return *cached_view;
                }
            }
        }
    }

    let text = fs::read_to_string(path).ok()?;
    let view_ms = parse_last_user_view_time_ms(&text);

    if mtime_ns > 0 {
        if let Ok(mut guard) = pbtxt_view_cache().lock() {
            if guard.len() > PBTXT_CACHE_MAX_ENTRIES {
                guard.clear();
            }
            guard.insert(path.to_path_buf(), (mtime_ns, len, view_ms));
        }
    }

    view_ms
}

fn latest_viewed_session_id(annotations_dir: &Path) -> Option<String> {
    let entries = fs::read_dir(annotations_dir).ok()?;
    let mut best: Option<(i64, String)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("pbtxt") {
            continue;
        }
        let Some(session_id) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        let meta = entry.metadata().ok();
        let mtime_ns = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let len = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let Some(view_ms) = cached_pbtxt_view_ms(&path, mtime_ns, len) else {
            continue;
        };
        if best
            .as_ref()
            .is_none_or(|(best_ms, _)| view_ms > *best_ms)
        {
            best = Some((view_ms, session_id.to_string()));
        }
    }
    best.map(|(_, session_id)| session_id)
}

fn collect_seen_sessions(
    annotations_dir: &Path,
    unread: &[(String, i64)],
    frontmost_is_host: bool,
) -> Vec<(String, String)> {
    let latest_viewed = if frontmost_is_host {
        latest_viewed_session_id(annotations_dir)
    } else {
        None
    };
    let mut seen = Vec::new();
    for (session_id, last_result_at) in unread {
        if frontmost_is_host && latest_viewed.as_deref() == Some(session_id.as_str()) {
            seen.push((sources::ANTIGRAVITY.to_string(), session_id.clone()));
            continue;
        }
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

    fn start(session_id: &str, turn_id: &str, t: i64) -> HookEvent {
        HookEvent {
            event: "UserPromptSubmit".to_string(),
            prompt: Some("测试任务".to_string()),
            ..stop(session_id, turn_id, t)
        }
    }

    fn setup_summaries_db(db_path: &Path) -> Connection {
        let conn = Connection::open(db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE conversation_summaries (
                conversation_id TEXT PRIMARY KEY,
                parent_conversation_id TEXT NOT NULL DEFAULT '',
                nesting_depth INTEGER NOT NULL DEFAULT 0,
                status TEXT NOT NULL DEFAULT '',
                not_fully_idle INTEGER NOT NULL DEFAULT 0,
                killed INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE conversation_parents (
                conversation_id TEXT PRIMARY KEY,
                parent_id TEXT NOT NULL
             );",
        )
        .unwrap();
        conn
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
            .filter(|(_, pending, _, _)| !pending)
            .map(|(id, _, _, result_at)| (id, result_at))
            .collect();
        assert!(collect_seen_sessions(&dir, &unread, false).is_empty());

        // At or after result completed -> marked seen
        fs::write(
            dir.join("c1.pbtxt"),
            "last_user_view_time:{seconds:1795925673  nanos:500000000}",
        )
        .unwrap();
        let seen = collect_seen_sessions(&dir, &unread, false);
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

        let seen = collect_seen_sessions(&dir, &[("missing".to_string(), 1000)], false);
        assert!(seen.is_empty());

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn foreground_host_clears_currently_open_conversation_even_without_new_view_time() {
        let dir = std::env::temp_dir().join(format!(
            "irisport-antigravity-fg-open-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        fs::write(
            dir.join("c1.pbtxt"),
            "last_user_view_time:{seconds:1795925670  nanos:0}",
        )
        .unwrap();
        let unread = vec![("c1".to_string(), 1_795_925_680_000)];

        // Background app -> stays unread
        assert!(collect_seen_sessions(&dir, &unread, false).is_empty());
        // Host app is frontmost and c1 is the latest viewed conversation -> marked seen
        assert_eq!(
            collect_seen_sessions(&dir, &unread, true),
            vec![(sources::ANTIGRAVITY.to_string(), "c1".to_string())]
        );
        assert!(is_antigravity_host_bundle(Some("com.google.antigravity")));
        assert!(is_antigravity_host_bundle(Some("com.microsoft.VSCode")));
        assert!(!is_antigravity_host_bundle(Some("com.google.Chrome")));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn foreground_host_does_not_clear_background_conversation_when_another_is_newer() {
        let dir = std::env::temp_dir().join(format!(
            "irisport-antigravity-fg-other-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        fs::write(
            dir.join("c1.pbtxt"),
            "last_user_view_time:{seconds:1795925670  nanos:0}",
        )
        .unwrap();
        fs::write(
            dir.join("c2.pbtxt"),
            "last_user_view_time:{seconds:1795925690  nanos:0}",
        )
        .unwrap();
        let unread = vec![("c1".to_string(), 1_795_925_680_000)];

        assert!(collect_seen_sessions(&dir, &unread, true).is_empty());

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn child_conversations_are_detected_from_summaries_and_parents() {
        let db_path = std::env::temp_dir().join(format!(
            "irisport-antigravity-summaries-{}.db",
            std::process::id()
        ));
        let _ = fs::remove_file(&db_path);
        let conn = setup_summaries_db(&db_path);
        conn.execute_batch(
            "INSERT INTO conversation_summaries VALUES ('top', '', 0, 'CASCADE_RUN_STATUS_RUNNING', 0, 0);
             INSERT INTO conversation_summaries VALUES ('sub-1', 'top', 1, 'CASCADE_RUN_STATUS_IDLE', 0, 0);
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

    #[test]
    fn deleted_running_conversation_is_removed_after_grace() {
        let (store, db_path) = store("deleted-running");
        let home = std::env::temp_dir().join(format!(
            "irisport-antigravity-deleted-home-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(home.join("conversations")).unwrap();
        let conn = setup_summaries_db(&home.join("conversation_summaries.db"));
        drop(conn);

        store.apply(&start("deleted-1", "p1", 1_000)).unwrap();

        // Within grace window -> keep running
        let (changed, _) = reconcile_sessions(&store, &home, 5_000);
        assert!(!changed);
        assert_eq!(store.list_sessions().unwrap().len(), 1);

        // If .pb file still exists -> keep running
        fs::write(home.join("conversations/deleted-1.pb"), b"pb").unwrap();
        let (changed, _) = reconcile_sessions(&store, &home, 20_000);
        assert!(!changed);
        assert_eq!(store.list_sessions().unwrap().len(), 1);

        // Once .pb is also gone past grace -> removed
        fs::remove_file(home.join("conversations/deleted-1.pb")).unwrap();
        let (changed, _) = reconcile_sessions(&store, &home, 20_000);
        assert!(changed);
        assert!(store.list_sessions().unwrap().is_empty());

        let _ = fs::remove_file(db_path);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn idle_and_killed_running_conversations_are_reconciled_after_grace() {
        let (store, db_path) = store("idle-killed");
        let home = std::env::temp_dir().join(format!(
            "irisport-antigravity-reconcile-home-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(home.join("annotations")).unwrap();
        let conn = setup_summaries_db(&home.join("conversation_summaries.db"));
        conn.execute_batch(
            "INSERT INTO conversation_summaries VALUES ('idle-1', '', 0, 'CASCADE_RUN_STATUS_IDLE', 0, 0);
             INSERT INTO conversation_summaries VALUES ('sub-wait', '', 0, 'CASCADE_RUN_STATUS_IDLE', 1, 0);
             INSERT INTO conversation_summaries VALUES ('killed-1', '', 0, 'CASCADE_RUN_STATUS_RUNNING', 0, 1);",
        )
        .unwrap();
        drop(conn);

        store.apply(&start("idle-1", "p1", 1_000)).unwrap();
        store.apply(&start("sub-wait", "p2", 1_000)).unwrap();
        store.apply(&start("killed-1", "p3", 1_000)).unwrap();

        // Within grace window -> nothing changes
        let (changed, completed) = reconcile_sessions(&store, &home, 5_000);
        assert!(!changed);
        assert!(completed.is_empty());

        // Past grace window -> idle-1 completes, killed-1 interrupts, sub-wait stays running
        let (changed, completed) = reconcile_sessions(&store, &home, 20_000);
        assert!(changed);
        assert_eq!(completed.len(), 1);
        assert_eq!(completed[0].session_id, "idle-1");
        assert_eq!(completed[0].state, "completed");

        let remaining = store.list_sessions().unwrap();
        assert_eq!(remaining.len(), 2);
        let idle = remaining.iter().find(|s| s.session_id == "idle-1").unwrap();
        assert_eq!(idle.state, "completed");
        assert!(idle.unread);
        let waiting = remaining.iter().find(|s| s.session_id == "sub-wait").unwrap();
        assert_eq!(waiting.state, "running");

        let _ = fs::remove_file(db_path);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn error_and_cancel_statuses_are_reconciled_as_interrupted_after_grace() {
        let (store, db_path) = store("error-status");
        let home = std::env::temp_dir().join(format!(
            "irisport-antigravity-error-home-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(home.join("annotations")).unwrap();
        let conn = setup_summaries_db(&home.join("conversation_summaries.db"));
        conn.execute_batch(
            "INSERT INTO conversation_summaries VALUES ('err-1', '', 0, 'CASCADE_RUN_STATUS_ERROR', 0, 0);
             INSERT INTO conversation_summaries VALUES ('cancel-1', '', 0, 'CASCADE_RUN_STATUS_CANCELED', 0, 0);",
        )
        .unwrap();
        drop(conn);

        store.apply(&start("err-1", "p1", 1_000)).unwrap();
        store.apply(&start("cancel-1", "p2", 1_000)).unwrap();

        let (changed, completed) = reconcile_sessions(&store, &home, 20_000);
        assert!(changed);
        assert!(completed.is_empty());
        assert!(store.list_sessions().unwrap().is_empty());

        let _ = fs::remove_file(db_path);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn waiting_status_transitions_to_waiting_and_resumes_on_running() {
        let (store, db_path) = store("waiting-status");
        let home = std::env::temp_dir().join(format!(
            "irisport-antigravity-wait-home-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(home.join("annotations")).unwrap();
        let conn = setup_summaries_db(&home.join("conversation_summaries.db"));
        conn.execute_batch(
            "INSERT INTO conversation_summaries VALUES ('w1', '', 0, 'CASCADE_RUN_STATUS_WAITING_FOR_USER', 0, 0);",
        )
        .unwrap();

        store.apply(&start("w1", "p1", 1_000)).unwrap();
        assert_eq!(store.count_unread().unwrap(), 0);

        let (changed, _, waiting) = reconcile_sessions_with_focus(&store, &home, 20_000, false);
        assert!(changed);
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].state, "waiting");
        assert_eq!(store.count_unread().unwrap(), 1);

        conn.execute(
            "UPDATE conversation_summaries SET status = 'CASCADE_RUN_STATUS_RUNNING' WHERE conversation_id = 'w1'",
            [],
        )
        .unwrap();
        drop(conn);

        let (changed, _, waiting2) = reconcile_sessions_with_focus(&store, &home, 21_000, false);
        assert!(changed);
        assert!(waiting2.is_empty());
        assert_eq!(store.list_sessions().unwrap()[0].state, "running");
        assert_eq!(store.count_unread().unwrap(), 0);

        let _ = fs::remove_file(db_path);
        let _ = fs::remove_dir_all(&home);
    }
}
