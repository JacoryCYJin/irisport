use super::schema::create_schema;
use super::*;

fn store() -> Store {
    Store::init(Connection::open_in_memory().unwrap()).unwrap()
}

fn event(kind: &str, session: &str, turn: &str, t: i64) -> HookEvent {
    source_event("desktop", kind, session, turn, t)
}

fn source_event(source: &str, kind: &str, session: &str, turn: &str, t: i64) -> HookEvent {
    HookEvent {
        t,
        event: kind.to_string(),
        session_id: session.to_string(),
        turn_id: turn.to_string(),
        source: source.to_string(),
        prompt: Some("帮我整理发布清单并且检查所有阻塞项".to_string()),
        session_title: Some("整理发布清单".to_string()),
        cwd: Some("/tmp/project".to_string()),
        client_type: Some("test".to_string()),
    }
}

fn seen(source: &str, session: &str) -> (String, String) {
    (source.to_string(), session.to_string())
}

fn set_opened_at(store: &Store, source: &str, session: &str, value: i64) {
    store
        .lock()
        .unwrap()
        .execute(
            "UPDATE sessions SET opened_at = ?1 WHERE source = ?2 AND session_id = ?3",
            params![value, source, session],
        )
        .unwrap();
}

#[test]
fn prompt_then_stop_shows_in_list() {
    let store = store();
    store
        .apply(&event("UserPromptSubmit", "s1", "t1", 100))
        .unwrap();
    let running = store.list_sessions().unwrap();
    assert_eq!(running.len(), 1);
    assert_eq!(running[0].state, "running");
    assert!(!running[0].unread);
    store.apply(&event("Stop", "s1", "t1", 200)).unwrap();
    let sessions = store.list_sessions().unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].result_seq, 1);
    assert_eq!(sessions[0].source, "codex");
    assert_eq!(sessions[0].session_title.as_deref(), Some("整理发布清单"));
}

#[test]
fn same_session_id_from_two_sources_stays_separate() {
    let store = store();
    store.apply(&event("Stop", "shared", "c1", 100)).unwrap();
    store
        .apply(&source_event("kimi-code", "Stop", "shared", "k1", 200))
        .unwrap();
    store.mark_external_unread("kimi-code", "shared").unwrap();
    let sessions = store.list_sessions().unwrap();
    assert_eq!(sessions.len(), 2);
    store
        .mark_seen_sessions(&[seen("kimi-code", "shared")])
        .unwrap();
    let remaining = store.list_sessions().unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].source, "codex");
}

#[test]
fn interrupted_session_stops_running_without_becoming_a_result() {
    let store = store();
    store
        .apply(&event("UserPromptSubmit", "s1", "t1", 100))
        .unwrap();
    store.apply(&event("Interrupt", "s1", "t1", 200)).unwrap();
    assert!(store.list_sessions().unwrap().is_empty());
    assert_eq!(store.count_unread().unwrap(), 0);
}

#[test]
fn running_session_cannot_be_marked_seen() {
    let store = store();
    store
        .apply(&event("UserPromptSubmit", "s1", "t1", 100))
        .unwrap();
    store
        .lock()
        .unwrap()
        .execute(
            "UPDATE sessions SET unread = 1 WHERE source = 'codex' AND session_id = 's1'",
            [],
        )
        .unwrap();
    assert_eq!(store.mark_seen_sessions(&[seen("codex", "s1")]).unwrap(), 0);
    let sessions = store.list_sessions().unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].state, "running");
    assert!(sessions[0].unread);
}

#[test]
fn model_failure_finalizes_only_after_grace() {
    let store = store();
    store
        .apply(&event("UserPromptSubmit", "s1", "t1", 100))
        .unwrap();
    store
        .apply(&event("ModelRequestFailed", "s1", "t1", 200))
        .unwrap();
    assert_eq!(store.finalize_model_failures(5_199).unwrap(), 0);
    assert_eq!(store.list_sessions().unwrap()[0].state, "running");
    assert_eq!(store.finalize_model_failures(5_200).unwrap(), 1);
    assert!(store.list_sessions().unwrap().is_empty());
    assert_eq!(store.count_unread().unwrap(), 0);
}

#[test]
fn new_model_attempt_cancels_pending_failure() {
    let store = store();
    store
        .apply(&event("UserPromptSubmit", "s1", "t1", 100))
        .unwrap();
    store
        .apply(&event("ModelRequestFailed", "s1", "t1", 200))
        .unwrap();
    store
        .apply(&event("PreModelRequest", "s1", "t1", 300))
        .unwrap();
    assert_eq!(store.finalize_model_failures(6_000).unwrap(), 0);
    assert_eq!(store.list_sessions().unwrap()[0].state, "running");
}

#[test]
fn normal_stop_clears_pending_failure() {
    let store = store();
    store
        .apply(&event("UserPromptSubmit", "s1", "t1", 100))
        .unwrap();
    store
        .apply(&event("ModelRequestFailed", "s1", "t1", 200))
        .unwrap();
    store.apply(&event("Stop", "s1", "t1", 300)).unwrap();
    assert_eq!(store.finalize_model_failures(6_000).unwrap(), 0);
    let sessions = store.list_sessions().unwrap();
    assert_eq!(sessions[0].state, "completed");
    assert!(sessions[0].unread);
}

#[test]
fn delayed_retry_restores_a_finalized_failure() {
    let store = store();
    store
        .apply(&event("UserPromptSubmit", "s1", "t1", 100))
        .unwrap();
    store
        .apply(&event("ModelRequestFailed", "s1", "t1", 200))
        .unwrap();
    store.finalize_model_failures(5_200).unwrap();
    store
        .apply(&event("PreModelRequest", "s1", "t1", 5_300))
        .unwrap();
    assert_eq!(store.list_sessions().unwrap()[0].state, "running");
}

#[test]
fn previous_turn_failure_does_not_end_a_new_turn() {
    let store = store();
    store
        .apply(&event("UserPromptSubmit", "s1", "t1", 100))
        .unwrap();
    store
        .apply(&event("UserPromptSubmit", "s1", "t2", 200))
        .unwrap();
    store
        .apply(&event("ModelRequestFailed", "s1", "t1", 300))
        .unwrap();
    assert_eq!(store.finalize_model_failures(6_000).unwrap(), 0);
    assert_eq!(store.list_sessions().unwrap()[0].state, "running");
}

#[test]
fn previous_turn_stop_does_not_complete_the_new_turn() {
    let store = store();
    store
        .apply(&event("UserPromptSubmit", "s1", "t1", 100))
        .unwrap();
    store
        .apply(&event("UserPromptSubmit", "s1", "t2", 200))
        .unwrap();
    store.apply(&event("Stop", "s1", "t1", 300)).unwrap();
    assert_eq!(store.list_sessions().unwrap()[0].state, "running");
    store.apply(&event("Stop", "s1", "t2", 400)).unwrap();
    assert_eq!(store.list_sessions().unwrap()[0].state, "completed");
}

#[test]
fn previous_turn_interrupt_does_not_cancel_the_new_turn() {
    let store = store();
    store
        .apply(&event("UserPromptSubmit", "s1", "t1", 100))
        .unwrap();
    store
        .apply(&event("UserPromptSubmit", "s1", "t2", 200))
        .unwrap();
    store.apply(&event("Interrupt", "s1", "t1", 300)).unwrap();
    assert_eq!(store.list_sessions().unwrap()[0].state, "running");
}

#[test]
fn kimi_background_notification_does_not_complete_the_main_turn() {
    let store = store();
    store
        .apply(&source_event("kimi-code", "TurnStarted", "s1", "t1", 100))
        .unwrap();
    store
        .apply(&source_event(
            "kimi-code",
            "Notification",
            "s1",
            "task-1",
            200,
        ))
        .unwrap();
    let sessions = store.list_sessions().unwrap();
    assert_eq!(sessions[0].state, "running");
    assert_eq!(sessions[0].result_seq, 0);
    assert!(!sessions[0].unread);
}

#[test]
fn workbuddy_stop_is_accepted_without_a_source_turn_id() {
    let store = store();
    store
        .apply(&source_event(
            "workbuddy",
            "UserPromptSubmit",
            "s1",
            "prompt-1",
            100,
        ))
        .unwrap();
    store
        .apply(&source_event("workbuddy", "Stop", "s1", "stop-1", 200))
        .unwrap();
    assert!(store.list_sessions().unwrap().is_empty());
    let sessions = store.workbuddy_sync_sessions().unwrap();
    assert_eq!(sessions.len(), 1);
    assert!(!sessions[0].1);
}

#[test]
fn kimi_stop_is_not_blocked_by_generated_turn_ids() {
    let store = store();
    store
        .apply(&source_event(
            "kimi-code",
            "TurnStarted",
            "s1",
            "turnstarted-100",
            100,
        ))
        .unwrap();
    store
        .apply(&source_event("kimi-code", "Stop", "s1", "stop-200", 200))
        .unwrap();
    assert!(store.list_sessions().unwrap().is_empty());
    assert_eq!(store.kimi_sync_sessions().unwrap().len(), 1);
}

#[test]
fn seen_session_hides_but_is_retained() {
    let store = store();
    store.apply(&event("Stop", "s1", "t1", 200)).unwrap();
    assert_eq!(store.mark_seen_sessions(&[seen("codex", "s1")]).unwrap(), 1);
    assert!(store.list_sessions().unwrap().is_empty());
    assert_eq!(store.session_count().unwrap(), 1);
    assert_eq!(store.count_unread().unwrap(), 0);
}

#[test]
fn duplicate_stop_after_seen_is_ignored() {
    let store = store();
    store.apply(&event("Stop", "s1", "t1", 200)).unwrap();
    store.mark_seen_sessions(&[seen("codex", "s1")]).unwrap();
    assert!(!store.apply(&event("Stop", "s1", "t1", 300)).unwrap());
    assert!(store.list_sessions().unwrap().is_empty());
}

#[test]
fn new_turn_after_seen_reappears() {
    let store = store();
    store.apply(&event("Stop", "s1", "t1", 200)).unwrap();
    store.mark_seen_sessions(&[seen("codex", "s1")]).unwrap();
    store
        .apply(&event("UserPromptSubmit", "s1", "t2", 300))
        .unwrap();
    let running = store.list_sessions().unwrap();
    assert_eq!(running.len(), 1);
    assert_eq!(running[0].state, "running");
    assert!(!running[0].unread);
    store.apply(&event("Stop", "s1", "t2", 400)).unwrap();
    let sessions = store.list_sessions().unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].result_seq, 2);
}

#[test]
fn new_prompt_clears_previous_unread_and_keeps_tray_unlit() {
    let store = store();
    store
        .apply(&event("UserPromptSubmit", "s1", "t1", 100))
        .unwrap();
    store.apply(&event("Stop", "s1", "t1", 200)).unwrap();
    assert_eq!(store.count_unread().unwrap(), 1);

    store
        .apply(&event("UserPromptSubmit", "s1", "t2", 300))
        .unwrap();
    let running = store.list_sessions().unwrap();
    assert_eq!(running.len(), 1);
    assert_eq!(running[0].state, "running");
    assert!(!running[0].unread);
    assert_eq!(store.count_unread().unwrap(), 0);

    store.apply(&event("Stop", "s1", "t2", 400)).unwrap();
    assert_eq!(store.count_unread().unwrap(), 1);
}

#[test]
fn prune_keeps_unread_and_pending() {
    let store = store();
    store.apply(&event("Stop", "unread", "t1", 200)).unwrap();
    store
        .apply(&event("UserPromptSubmit", "pending", "t2", 300))
        .unwrap();
    store.apply(&event("Stop", "pending", "t3", 400)).unwrap();
    store
        .apply(&event("UserPromptSubmit", "pending", "t4", 500))
        .unwrap();
    store
        .lock()
        .unwrap()
        .execute(
            "UPDATE sessions SET opened_at = 1 WHERE source = 'codex' AND session_id = 'pending'",
            [],
        )
        .unwrap();
    assert_eq!(store.prune_seen().unwrap(), 0);
    assert_eq!(store.session_count().unwrap(), 2);
}

#[test]
fn prune_seen_removes_old_and_excess() {
    let store = store();
    let recent = now_ms() - 100_000;
    for index in 0..55 {
        let session = format!("s{index}");
        store
            .apply(&event("Stop", &session, &format!("t{index}"), 1000 + index))
            .unwrap();
        store
            .mark_seen_sessions(&[seen("codex", &session)])
            .unwrap();
        set_opened_at(&store, "codex", &session, recent + index);
    }
    assert_eq!(store.prune_seen().unwrap(), 5);
    assert_eq!(store.session_count().unwrap(), 50);

    store.apply(&event("Stop", "old", "t-old", 10)).unwrap();
    store.mark_seen_sessions(&[seen("codex", "old")]).unwrap();
    set_opened_at(&store, "codex", "old", now_ms() - SEEN_RETENTION_MS - 1);
    assert_eq!(store.prune_seen().unwrap(), 1);
    assert!(!store
        .list_sessions()
        .unwrap()
        .iter()
        .any(|row| row.session_id == "old"));
}

#[test]
fn list_includes_more_than_fifty_unread() {
    let store = store();
    for index in 0..60 {
        store
            .apply(&event(
                "Stop",
                &format!("s{index}"),
                &format!("t{index}"),
                1000 + index,
            ))
            .unwrap();
    }
    assert_eq!(store.list_sessions().unwrap().len(), 60);
}

#[test]
fn handled_turns_are_capped() {
    let store = store();
    let recent = now_ms() - 100_000;
    {
        let conn = store.lock().unwrap();
        for index in 0..510 {
            conn.execute(
                "INSERT INTO handled_turns(source, session_id, turn_id, handled_at)
                 VALUES ('codex', ?1, ?2, ?3)",
                params![format!("s{index}"), format!("t{index}"), recent + index],
            )
            .unwrap();
        }
    }
    store.prune_handled().unwrap();
    let count: i64 = store
        .lock()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM handled_turns", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 500);
}

#[test]
fn legacy_codex_rows_survive_source_migration() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE sessions (
           session_id TEXT PRIMARY KEY,
           source TEXT NOT NULL,
           prompt_excerpt TEXT,
           last_prompt_at INTEGER,
           last_result_at INTEGER,
           result_seq INTEGER NOT NULL DEFAULT 0,
           unread INTEGER NOT NULL DEFAULT 0,
           opened_at INTEGER,
           updated_at INTEGER NOT NULL
         );
         CREATE TABLE events (
           id INTEGER PRIMARY KEY AUTOINCREMENT,
           session_id TEXT NOT NULL,
           turn_id TEXT NOT NULL,
           kind TEXT NOT NULL,
           processed_at INTEGER NOT NULL,
           UNIQUE(session_id, turn_id, kind)
         );
         CREATE TABLE handled_turns (
           session_id TEXT NOT NULL,
           turn_id TEXT NOT NULL,
           handled_at INTEGER NOT NULL,
           PRIMARY KEY(session_id, turn_id)
         );
         CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
         PRAGMA user_version = 2;
         INSERT INTO sessions(
           session_id, source, prompt_excerpt, last_result_at,
           result_seq, unread, updated_at
         ) VALUES ('legacy', 'desktop', '旧任务', 100, 1, 1, 100);
         INSERT INTO meta VALUES ('last_event_at', '100');",
    )
    .unwrap();
    let store = Store::init(conn).unwrap();
    let sessions = store.list_sessions().unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].source, "codex");
    assert_eq!(sessions[0].prompt_excerpt.as_deref(), Some("旧任务"));
    assert_eq!(
        store.source_meta_get("codex", "last_event_at").unwrap(),
        Some("100".to_string())
    );
}

#[test]
fn v5_running_session_gets_its_turn_id_during_migration() {
    let conn = Connection::open_in_memory().unwrap();
    create_schema(&conn).unwrap();
    conn.execute_batch(
        "ALTER TABLE sessions DROP COLUMN active_turn_id;
         PRAGMA user_version = 5;
         INSERT INTO sessions(
           source, session_id, last_prompt_at, state, updated_at
         ) VALUES ('codex', 's1', 100, 'running', 100);
         INSERT INTO events(source, session_id, turn_id, kind, processed_at)
         VALUES ('codex', 's1', 't1', 'prompt', 100);",
    )
    .unwrap();
    let store = Store::init(conn).unwrap();
    let active: Option<String> = store
        .lock()
        .unwrap()
        .query_row(
            "SELECT active_turn_id FROM sessions WHERE source = 'codex' AND session_id = 's1'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(active.as_deref(), Some("t1"));
}

#[test]
fn source_status_uses_namespaced_metadata() {
    let store = store();
    store.apply(&event("Stop", "s1", "t1", 200)).unwrap();
    store
        .apply(&source_event("kimi-code", "Stop", "s2", "k1", 400))
        .unwrap();
    assert_eq!(
        store.source_meta_get("codex", "last_event_at").unwrap(),
        Some("200".to_string())
    );
    assert_eq!(
        store.source_meta_get("kimi-code", "last_event_at").unwrap(),
        Some("400".to_string())
    );
}

#[test]
fn antigravity_repeated_pre_invocation_preserves_start_time_and_allows_stop() {
    let store = store();
    store
        .apply(&source_event("antigravity", "UserPromptSubmit", "c1", "p1", 100))
        .unwrap();
    store
        .apply(&source_event("antigravity", "UserPromptSubmit", "c1", "p2", 250))
        .unwrap();

    let running = store.list_sessions().unwrap();
    assert_eq!(running.len(), 1);
    assert_eq!(running[0].last_prompt_at, Some(100));
    assert_eq!(running[0].state, "running");

    store
        .apply(&source_event("antigravity", "Stop", "c1", "s1", 500))
        .unwrap();
    let done = store.list_sessions().unwrap();
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].state, "completed");
    assert_eq!(done[0].last_prompt_at, Some(100));
    assert_eq!(done[0].last_result_at, Some(500));
    assert!(done[0].unread);
    assert_eq!(
        store.antigravity_sync_sessions().unwrap(),
        vec![("c1".to_string(), false, 100, 500)]
    );

    // Next turn resets last_prompt_at
    store
        .apply(&source_event("antigravity", "UserPromptSubmit", "c1", "p3", 800))
        .unwrap();
    let next = store.list_sessions().unwrap();
    assert_eq!(next[0].last_prompt_at, Some(800));
    assert_eq!(next[0].state, "running");

    // Interrupt ends running turn without leaving stale unread from the prior turn
    store
        .apply(&source_event("antigravity", "Interrupt", "c1", "i1", 900))
        .unwrap();
    assert!(store.list_sessions().unwrap().is_empty());
    assert_eq!(store.count_unread().unwrap(), 0);
    let stored_state: String = store
        .lock()
        .unwrap()
        .query_row(
            "SELECT state FROM sessions WHERE source = 'antigravity' AND session_id = 'c1'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(stored_state, "interrupted");
}

#[test]
fn dismiss_session_clears_running_and_completed_unread_tasks() {
    let store = store();
    store
        .apply(&source_event("antigravity", "UserPromptSubmit", "r1", "p1", 100))
        .unwrap();
    assert_eq!(store.list_sessions().unwrap().len(), 1);
    assert!(store.dismiss_session("antigravity", "r1").unwrap());
    assert!(store.list_sessions().unwrap().is_empty());
    assert!(!store.dismiss_session("antigravity", "r1").unwrap());

    store
        .apply(&source_event("antigravity", "UserPromptSubmit", "c1", "p1", 200))
        .unwrap();
    store
        .apply(&source_event("antigravity", "Stop", "c1", "s1", 300))
        .unwrap();
    assert_eq!(store.count_unread().unwrap(), 1);
    assert!(store.dismiss_session("antigravity", "c1").unwrap());
    assert_eq!(store.count_unread().unwrap(), 0);
    assert!(store.list_sessions().unwrap().is_empty());
    assert!(!store.apply(&source_event("antigravity", "Stop", "c1", "s1", 400)).unwrap());
}

#[test]
fn model_failure_finalizes_for_non_codex_sources() {
    let store = store();
    store
        .apply(&source_event("kimi-code", "TurnStarted", "k1", "t1", 100))
        .unwrap();
    store
        .apply(&source_event("kimi-code", "ModelRequestFailed", "k1", "t2", 200))
        .unwrap();
    assert_eq!(store.finalize_model_failures(5_199).unwrap(), 0);
    assert_eq!(store.finalize_model_failures(5_200).unwrap(), 1);
    assert!(store.list_sessions().unwrap().is_empty());
}

#[test]
fn waiting_state_lights_tray_and_resumes_or_completes() {
    let store = store();
    store
        .apply(&source_event("claude", "UserPromptSubmit", "w1", "p1", 100))
        .unwrap();
    assert_eq!(store.count_unread().unwrap(), 0);

    assert!(store
        .apply(&source_event("claude", "Waiting", "w1", "wait-1", 200))
        .unwrap());
    assert_eq!(store.count_unread().unwrap(), 1);
    let items = store.list_sessions().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].state, "waiting");
    assert!(items[0].pending);
    assert!(!items[0].unread);

    // Duplicate Waiting returns false without noise
    assert!(!store
        .apply(&source_event("claude", "Waiting", "w1", "wait-2", 250))
        .unwrap());

    // Resuming via external reconciler turns waiting back into running and extinguishes tray
    assert!(store.resume_waiting_session("claude", "w1", 300).unwrap());
    assert_eq!(store.count_unread().unwrap(), 0);
    assert_eq!(store.list_sessions().unwrap()[0].state, "running");

    // Waiting can also complete directly via Stop
    assert!(store
        .apply(&source_event("claude", "Waiting", "w1", "wait-3", 350))
        .unwrap());
    assert!(store
        .apply(&source_event("claude", "Stop", "w1", "stop-1", 400))
        .unwrap());
    assert_eq!(store.count_unread().unwrap(), 1);
    let done = store.list_sessions().unwrap();
    assert_eq!(done[0].state, "completed");
    assert!(done[0].unread);
}

#[test]
fn dismiss_all_sessions_clears_active_and_unread() {
    let store = store();
    store
        .apply(&source_event("claude", "UserPromptSubmit", "s1", "p1", 100))
        .unwrap();
    store
        .apply(&source_event("antigravity", "UserPromptSubmit", "s2", "p2", 150))
        .unwrap();
    store
        .apply(&source_event("claude", "Stop", "s3", "p3", 120))
        .unwrap();
    store
        .apply(&source_event("claude", "Stop", "s3", "s3-stop", 200))
        .unwrap();
    assert_eq!(store.list_sessions().unwrap().len(), 3);
    assert_eq!(store.dismiss_all_sessions().unwrap(), 3);
    assert!(store.list_sessions().unwrap().is_empty());
    assert_eq!(store.count_unread().unwrap(), 0);
}

#[test]
fn hidden_panel_sources_roundtrips_with_canonical_names() {
    let store = store();
    assert!(store.hidden_panel_sources().unwrap().is_empty());
    store
        .set_hidden_panel_sources(&["desktop".to_string(), "cursor".to_string()])
        .unwrap();
    assert_eq!(
        store.hidden_panel_sources().unwrap(),
        vec!["codex".to_string(), "cursor".to_string()]
    );
}

#[test]
fn quota_source_order_canonicalizes_deduplicates_and_filters_unknown() {
    let store = store();
    assert!(store.quota_source_order().unwrap().is_empty());
    store
        .set_quota_source_order(&[
            "opencode".to_string(),
            "desktop".to_string(),
            "codex".to_string(),
            "unknown-source".to_string(),
            "qoder".to_string(),
        ])
        .unwrap();
    assert_eq!(
        store.quota_source_order().unwrap(),
        vec![
            "opencode".to_string(),
            "codex".to_string(),
            "qoder".to_string()
        ]
    );
}
