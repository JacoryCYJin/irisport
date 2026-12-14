use super::StoreResult;
use rusqlite::{params, Connection};

pub(super) fn table_exists(conn: &Connection, name: &str) -> StoreResult<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        params![name],
        |row| row.get(0),
    )
    .map_err(|error| error.to_string())
}

pub(super) fn create_schema(conn: &Connection) -> StoreResult<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS sessions (
           source TEXT NOT NULL,
           session_id TEXT NOT NULL,
           session_title TEXT,
           prompt_excerpt TEXT,
           cwd TEXT,
           client_type TEXT,
           last_prompt_at INTEGER,
           last_result_at INTEGER,
           result_seq INTEGER NOT NULL DEFAULT 0,
           unread INTEGER NOT NULL DEFAULT 0,
           opened_at INTEGER,
           dismissed_at INTEGER,
           state TEXT NOT NULL DEFAULT 'completed',
           active_turn_id TEXT,
           activity TEXT,
           updated_at INTEGER NOT NULL,
           PRIMARY KEY(source, session_id)
         );
         CREATE TABLE IF NOT EXISTS events (
           id INTEGER PRIMARY KEY AUTOINCREMENT,
           source TEXT NOT NULL,
           session_id TEXT NOT NULL,
           turn_id TEXT NOT NULL,
           kind TEXT NOT NULL,
           processed_at INTEGER NOT NULL,
           UNIQUE(source, session_id, turn_id, kind)
         );
         CREATE TABLE IF NOT EXISTS handled_turns (
           source TEXT NOT NULL,
           session_id TEXT NOT NULL,
           turn_id TEXT NOT NULL,
           handled_at INTEGER NOT NULL,
           PRIMARY KEY(source, session_id, turn_id)
         );
         CREATE INDEX IF NOT EXISTS idx_handled_turns_at
           ON handled_turns(handled_at);
         CREATE TABLE IF NOT EXISTS meta (
           key TEXT PRIMARY KEY,
           value TEXT NOT NULL
         );
         PRAGMA user_version = 6;",
    )
    .map_err(|error| error.to_string())
}

pub(super) fn migrate_v3(conn: &mut Connection) -> StoreResult<()> {
    let tx = conn.transaction().map_err(|error| error.to_string())?;
    tx.execute_batch(
        "ALTER TABLE sessions RENAME TO sessions_v2;
         ALTER TABLE events RENAME TO events_v2;
         ALTER TABLE handled_turns RENAME TO handled_turns_v2;",
    )
    .map_err(|error| error.to_string())?;
    create_schema(&tx)?;
    tx.execute_batch(
        "INSERT INTO sessions(
           source, session_id, prompt_excerpt, last_prompt_at, last_result_at,
           result_seq, unread, opened_at, updated_at
         )
         SELECT CASE WHEN source = 'desktop' THEN 'codex' ELSE source END,
                session_id, prompt_excerpt, last_prompt_at, last_result_at,
                result_seq, unread, opened_at, updated_at
         FROM sessions_v2;
         INSERT INTO events(source, session_id, turn_id, kind, processed_at)
         SELECT 'codex', session_id, turn_id, kind, processed_at FROM events_v2;
         INSERT INTO handled_turns(source, session_id, turn_id, handled_at)
         SELECT 'codex', session_id, turn_id, handled_at FROM handled_turns_v2;
         INSERT OR REPLACE INTO meta(key, value)
         SELECT 'last_event_at:codex', value FROM meta WHERE key = 'last_event_at';
         INSERT OR REPLACE INTO meta(key, value)
         SELECT 'access_verified_at:codex', value FROM meta WHERE key = 'access_verified_at';
         INSERT OR REPLACE INTO meta(key, value)
         SELECT 'rejected_count:codex', value FROM meta WHERE key = 'rejected_count';
         UPDATE sessions SET state = 'running', activity = '正在处理当前请求'
         WHERE COALESCE(last_prompt_at, 0) > COALESCE(last_result_at, 0);
         DROP TABLE sessions_v2;
         DROP TABLE events_v2;
         DROP TABLE handled_turns_v2;",
    )
    .map_err(|error| error.to_string())?;
    tx.commit().map_err(|error| error.to_string())?;
    Ok(())
}

pub(super) fn migrate_v4(conn: &mut Connection) -> StoreResult<()> {
    let tx = conn.transaction().map_err(|error| error.to_string())?;
    tx.execute_batch(
        "ALTER TABLE sessions ADD COLUMN state TEXT NOT NULL DEFAULT 'completed';
         ALTER TABLE sessions ADD COLUMN activity TEXT;
         UPDATE sessions SET state = 'running', activity = '正在处理当前请求'
         WHERE COALESCE(last_prompt_at, 0) > COALESCE(last_result_at, 0);
         PRAGMA user_version = 4;",
    )
    .map_err(|error| error.to_string())?;
    tx.commit().map_err(|error| error.to_string())?;
    Ok(())
}

pub(super) fn migrate_v5(conn: &mut Connection) -> StoreResult<()> {
    let tx = conn.transaction().map_err(|error| error.to_string())?;
    tx.execute_batch(
        "ALTER TABLE sessions ADD COLUMN dismissed_at INTEGER;
         PRAGMA user_version = 5;",
    )
    .map_err(|error| error.to_string())?;
    tx.commit().map_err(|error| error.to_string())?;
    Ok(())
}

pub(super) fn migrate_v6(conn: &mut Connection) -> StoreResult<()> {
    let tx = conn.transaction().map_err(|error| error.to_string())?;
    tx.execute_batch(
        "ALTER TABLE sessions ADD COLUMN active_turn_id TEXT;
         UPDATE sessions SET active_turn_id = (
           SELECT turn_id FROM events
           WHERE events.source = sessions.source
             AND events.session_id = sessions.session_id
             AND kind = 'prompt'
           ORDER BY processed_at DESC, rowid DESC LIMIT 1
         );
         PRAGMA user_version = 6;",
    )
    .map_err(|error| error.to_string())?;
    tx.commit().map_err(|error| error.to_string())?;
    Ok(())
}
