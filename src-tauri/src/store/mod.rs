use crate::sources;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};
mod schema;
#[cfg(test)]
mod tests;


pub type StoreResult<T> = Result<T, String>;

const SEEN_RETENTION_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const SEEN_LIMIT: i64 = 50;
const HANDLED_RETENTION_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const HANDLED_LIMIT: i64 = 500;
const MODEL_FAILURE_GRACE_MS: i64 = 5_000;
const MODEL_FAILURE_PREFIX: &str = "model_failure_pending:";

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
struct PendingModelFailure {
    turn_id: String,
    failed_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HookEvent {
    pub t: i64,
    pub event: String,
    pub session_id: String,
    pub turn_id: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub session_title: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub client_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SessionView {
    pub session_id: String,
    pub source: String,
    pub source_label: String,
    pub session_title: Option<String>,
    pub prompt_excerpt: Option<String>,
    pub last_prompt_at: Option<i64>,
    pub last_result_at: Option<i64>,
    pub result_seq: i64,
    pub unread: bool,
    pub pending: bool,
    pub supports_open: bool,
    pub can_dismiss: bool,
    pub state: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct SessionIdentity {
    pub source: String,
    pub session_id: String,
    pub state: String,
}

#[derive(Clone)]
pub struct Store {
    conn: Arc<Mutex<Connection>>,
}

impl Store {
    pub fn open(path: PathBuf) -> StoreResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let conn = Connection::open(path).map_err(|error| error.to_string())?;
        Self::init(conn)
    }

    fn init(mut conn: Connection) -> StoreResult<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;",
        )
        .map_err(|error| error.to_string())?;
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(|error| error.to_string())?;
        if version < 3 && schema::table_exists(&conn, "sessions")? {
            schema::migrate_v3(&mut conn)?;
        } else if version == 3 {
            schema::migrate_v4(&mut conn)?;
            schema::migrate_v5(&mut conn)?;
            schema::migrate_v6(&mut conn)?;
        } else if version == 4 {
            schema::migrate_v5(&mut conn)?;
            schema::migrate_v6(&mut conn)?;
        } else if version == 5 {
            schema::migrate_v6(&mut conn)?;
        } else {
            schema::create_schema(&conn)?;
        }
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    fn lock(&self) -> StoreResult<MutexGuard<'_, Connection>> {
        self.conn.lock().map_err(|_| "数据库锁不可用".to_string())
    }

    pub fn apply(&self, event: &HookEvent) -> StoreResult<bool> {
        let kind = match event.event.as_str() {
            "UserPromptSubmit" | "TurnStarted" => "prompt",
            "Waiting" => "waiting",
            "Stop" => "stop",
            "Notification" => "background",
            "StopFailure" | "Interrupt" => "end",
            "PreModelRequest" => "model_start",
            "ModelRequestFailed" => "model_failure",
            _ => return Ok(false),
        };
        let source = sources::canonical(&event.source).to_string();
        let caps = sources::capabilities(&source);
        let allow_any_turn: i64 = i64::from(!caps.has_real_turn_id);
        let preserve_running_start: i64 = i64::from(caps.preserve_start_on_running_prompt);

        let mut conn = self.lock()?;
        let tx = conn.transaction().map_err(|error| error.to_string())?;

        if matches!(kind, "stop" | "end") {
            let handled: Option<i64> = tx
                .query_row(
                    "SELECT 1 FROM handled_turns
                     WHERE source = ?1 AND session_id = ?2 AND turn_id = ?3",
                    params![source, event.session_id, event.turn_id],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|error| error.to_string())?;
            if handled.is_some() {
                tx.commit().map_err(|error| error.to_string())?;
                return Ok(false);
            }
        }

        if !matches!(kind, "model_start" | "model_failure") {
            let inserted = tx
                .execute(
                    "INSERT OR IGNORE INTO events(source, session_id, turn_id, kind, processed_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![source, event.session_id, event.turn_id, kind, now_ms()],
                )
                .map_err(|error| error.to_string())?;

            if inserted == 0 {
                tx.commit().map_err(|error| error.to_string())?;
                return Ok(false);
            }
        }

        match kind {
            "prompt" => {
                tx.execute(
                    "INSERT INTO sessions(
                       source, session_id, session_title, prompt_excerpt, cwd, client_type,
                       last_prompt_at, last_result_at, result_seq, unread, state, active_turn_id, updated_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, 0, 0, 'running', ?8, ?7)
                     ON CONFLICT(source, session_id) DO UPDATE SET
                       session_title = COALESCE(excluded.session_title, sessions.session_title),
                       prompt_excerpt = COALESCE(excluded.prompt_excerpt, sessions.prompt_excerpt),
                       cwd = COALESCE(excluded.cwd, sessions.cwd),
                       client_type = COALESCE(excluded.client_type, sessions.client_type),
                       last_prompt_at = CASE
                         WHEN ?9 = 1 AND sessions.state IN ('running', 'waiting')
                           THEN COALESCE(sessions.last_prompt_at, excluded.last_prompt_at)
                         ELSE excluded.last_prompt_at
                       END,
                       state = 'running',
                       unread = 0,
                       opened_at = NULL,
                       active_turn_id = excluded.active_turn_id,
                       updated_at = excluded.updated_at",
                    params![
                        source,
                        event.session_id,
                        event.session_title,
                        event.prompt,
                        event.cwd,
                        event.client_type,
                        event.t,
                        event.turn_id,
                        preserve_running_start
                    ],
                )
                .map_err(|error| error.to_string())?;
                if caps.defer_unread_until_external_observed {
                    tx.execute(
                        "UPDATE sessions SET unread = 0, opened_at = NULL
                         WHERE source = ?1 AND session_id = ?2 AND state = 'running'",
                        params![source, event.session_id],
                    )
                    .map_err(|error| error.to_string())?;
                    tx.execute(
                        "INSERT OR REPLACE INTO meta(key, value) VALUES (?1, '0')",
                        params![external_unread_key(&source, &event.session_id)],
                    )
                    .map_err(|error| error.to_string())?;
                }
            }
            "waiting" => {
                let updated = tx
                    .execute(
                        "UPDATE sessions SET
                           state = 'waiting',
                           unread = 0,
                           updated_at = ?3
                         WHERE source = ?1 AND session_id = ?2
                           AND state = 'running'
                           AND (?4 = 1 OR sessions.active_turn_id IS NULL OR sessions.active_turn_id = ?5)",
                        params![
                            source,
                            event.session_id,
                            event.t,
                            allow_any_turn,
                            event.turn_id
                        ],
                    )
                    .map_err(|error| error.to_string())?;
                if updated == 0 {
                    tx.commit().map_err(|error| error.to_string())?;
                    return Ok(false);
                }
            }
            "stop" => {
                let changed = tx.execute(
                    "INSERT INTO sessions(
                       source, session_id, session_title, prompt_excerpt, cwd, client_type,
                       last_prompt_at, last_result_at, result_seq, unread, opened_at, state, active_turn_id, updated_at
                     ) VALUES (?1, ?2, ?3, NULL, ?4, ?5, NULL, ?6, 1, 1, NULL, 'completed', ?7, ?6)
                     ON CONFLICT(source, session_id) DO UPDATE SET
                       session_title = COALESCE(excluded.session_title, sessions.session_title),
                       cwd = COALESCE(excluded.cwd, sessions.cwd),
                       client_type = COALESCE(excluded.client_type, sessions.client_type),
                       last_result_at = excluded.last_result_at,
                       result_seq = sessions.result_seq + 1,
                       unread = 1,
                       opened_at = NULL,
                       state = 'completed',
                       active_turn_id = excluded.active_turn_id,
                       updated_at = excluded.updated_at
                     WHERE sessions.state IN ('running', 'waiting')
                       AND (sessions.active_turn_id IS NULL
                            OR sessions.active_turn_id = excluded.active_turn_id
                            OR ?8 = 1)",
                    params![
                        source,
                        event.session_id,
                        event.session_title,
                        event.cwd,
                        event.client_type,
                        event.t,
                        event.turn_id,
                        allow_any_turn
                    ],
                )
                .map_err(|error| error.to_string())?;
                if caps.defer_unread_until_external_observed && changed > 0 {
                    tx.execute(
                        "UPDATE sessions SET unread = 0, opened_at = NULL
                         WHERE source = ?1 AND session_id = ?2",
                        params![source, event.session_id],
                    )
                    .map_err(|error| error.to_string())?;
                    tx.execute(
                        "INSERT OR REPLACE INTO meta(key, value) VALUES (?1, '0')",
                        params![external_unread_key(&source, &event.session_id)],
                    )
                    .map_err(|error| error.to_string())?;
                }
            }
            "end" => {
                let state = if event.event == "Interrupt" {
                    "interrupted"
                } else {
                    "failed"
                };
                tx.execute(
                    "INSERT INTO sessions(
                       source, session_id, session_title, cwd, client_type, state, active_turn_id, updated_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?8, ?7)
                     ON CONFLICT(source, session_id) DO UPDATE SET
                       state = excluded.state,
                       active_turn_id = excluded.active_turn_id,
                       updated_at = excluded.updated_at
                     WHERE sessions.state IN ('running', 'waiting')
                       AND (sessions.active_turn_id IS NULL
                            OR sessions.active_turn_id = excluded.active_turn_id
                            OR ?9 = 1)",
                    params![
                        source,
                        event.session_id,
                        event.session_title,
                        event.cwd,
                        event.client_type,
                        state,
                        event.t,
                        event.turn_id,
                        allow_any_turn
                    ],
                )
                .map_err(|error| error.to_string())?;
            }
            "model_start" => {
                let turn_matches = !caps.has_real_turn_id
                    || current_turn_id(&tx, &source, &event.session_id)?
                        == Some(event.turn_id.clone());
                if turn_matches {
                    tx.execute(
                        "DELETE FROM meta WHERE key = ?1",
                        params![model_failure_key(&source, &event.session_id)],
                    )
                    .map_err(|error| error.to_string())?;
                    tx.execute(
                        "UPDATE sessions SET state = 'running', updated_at = ?1
                         WHERE source = ?2 AND session_id = ?3
                           AND state IN ('running', 'waiting', 'failed')",
                        params![event.t, source, event.session_id],
                    )
                    .map_err(|error| error.to_string())?;
                }
            }
            "model_failure" => {
                let running: Option<i64> = tx
                    .query_row(
                        "SELECT 1 FROM sessions
                         WHERE source = ?1 AND session_id = ?2 AND state IN ('running', 'waiting')",
                        params![source, event.session_id],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(|error| error.to_string())?;
                let turn_matches = !caps.has_real_turn_id
                    || current_turn_id(&tx, &source, &event.session_id)?
                        == Some(event.turn_id.clone());
                if running.is_some() && turn_matches {
                    let pending = PendingModelFailure {
                        turn_id: event.turn_id.clone(),
                        failed_at: event.t,
                    };
                    tx.execute(
                        "INSERT OR REPLACE INTO meta(key, value) VALUES (?1, ?2)",
                        params![
                            model_failure_key(&source, &event.session_id),
                            serde_json::to_string(&pending).map_err(|error| error.to_string())?
                        ],
                    )
                    .map_err(|error| error.to_string())?;
                }
            }
            _ => {}
        }

        if matches!(kind, "prompt" | "waiting" | "stop" | "end") {
            tx.execute(
                "DELETE FROM meta WHERE key = ?1",
                params![model_failure_key(&source, &event.session_id)],
            )
            .map_err(|error| error.to_string())?;
        }

        tx.execute(
            "INSERT OR REPLACE INTO meta(key, value) VALUES (?1, ?2)",
            params![format!("last_event_at:{source}"), event.t.to_string()],
        )
        .map_err(|error| error.to_string())?;

        let verified_key = format!("access_verified_at:{source}");
        let verified: Option<String> = tx
            .query_row(
                "SELECT value FROM meta WHERE key = ?1",
                params![verified_key],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| error.to_string())?;
        if verified.is_none() {
            tx.execute(
                "INSERT INTO meta(key, value) VALUES (?1, ?2)",
                params![verified_key, now_ms().to_string()],
            )
            .map_err(|error| error.to_string())?;
        }

        tx.commit().map_err(|error| error.to_string())?;
        Ok(true)
    }

    pub fn list_sessions(&self) -> StoreResult<Vec<SessionView>> {
        let conn = self.lock()?;
        let mut statement = conn
            .prepare(
                "SELECT source, session_id, session_title, prompt_excerpt, last_prompt_at,
                        last_result_at, result_seq, unread, state, updated_at
                 FROM sessions
                 WHERE state IN ('running', 'waiting')
                    OR (unread = 1 AND state NOT IN ('running', 'waiting'))
                 ORDER BY updated_at DESC",
            )
            .map_err(|error| error.to_string())?;

        let rows = statement
            .query_map([], |row| {
                let last_prompt_at: Option<i64> = row.get(4)?;
                let last_result_at: Option<i64> = row.get(5)?;
                let state: String = row.get(8)?;
                let source: String = row.get(0)?;
                let source_label = sources::label(&source).to_string();
                Ok(SessionView {
                    supports_open: sources::supports_open(&source),
                    can_dismiss: true,
                    source,
                    session_id: row.get(1)?,
                    source_label,
                    session_title: row.get(2)?,
                    prompt_excerpt: row.get(3)?,
                    last_prompt_at,
                    last_result_at,
                    result_seq: row.get(6)?,
                    unread: row.get::<_, i64>(7)? != 0,
                    pending: matches!(state.as_str(), "running" | "waiting"),
                    state,
                    updated_at: row.get(9)?,
                })
            })
            .map_err(|error| error.to_string())?;

        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())
    }

    pub fn count_unread(&self) -> StoreResult<i64> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT COUNT(*) FROM sessions
             WHERE (unread = 1 AND state NOT IN ('running', 'waiting'))
                OR state = 'waiting'",
            [],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())
    }

    pub fn unread_sessions(&self) -> StoreResult<Vec<(String, String)>> {
        let conn = self.lock()?;
        let mut statement = conn
            .prepare("SELECT source, session_id FROM sessions WHERE unread = 1")
            .map_err(|error| error.to_string())?;
        let rows = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|error| error.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())
    }

    pub fn running_sessions(&self) -> StoreResult<Vec<(String, String, i64)>> {
        let conn = self.lock()?;
        let mut statement = conn
            .prepare(
                "SELECT source, session_id, COALESCE(last_prompt_at, updated_at)
                 FROM sessions
                 WHERE state IN ('running', 'waiting')",
            )
            .map_err(|error| error.to_string())?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })
            .map_err(|error| error.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())
    }

    pub fn codex_running_sessions(&self) -> StoreResult<Vec<(String, String, i64)>> {
        let conn = self.lock()?;
        let mut statement = conn
            .prepare(
                "SELECT session_id, active_turn_id, COALESCE(last_prompt_at, updated_at)
                 FROM sessions
                 WHERE source = 'codex' AND state = 'running' AND active_turn_id IS NOT NULL",
            )
            .map_err(|error| error.to_string())?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })
            .map_err(|error| error.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())
    }

    pub fn workbuddy_sync_sessions(&self) -> StoreResult<Vec<(String, bool)>> {
        let conn = self.lock()?;
        let mut statement = conn
            .prepare(
                "SELECT session_id, state FROM sessions
                 WHERE source = 'workbuddy' AND (state = 'running' OR opened_at IS NULL)",
            )
            .map_err(|error| error.to_string())?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)? == "running",
                ))
            })
            .map_err(|error| error.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())
    }

    pub fn kimi_sync_sessions(&self) -> StoreResult<Vec<String>> {
        let conn = self.lock()?;
        let mut statement = conn
            .prepare(
                "SELECT session_id FROM sessions
                 WHERE source = 'kimi-code' AND (state = 'running' OR opened_at IS NULL)",
            )
            .map_err(|error| error.to_string())?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|error| error.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())
    }

    pub fn antigravity_sync_sessions(&self) -> StoreResult<Vec<(String, bool, i64, i64)>> {
        let conn = self.lock()?;
        let mut statement = conn
            .prepare(
                "SELECT session_id, state, COALESCE(last_prompt_at, updated_at),
                        COALESCE(last_result_at, updated_at)
                 FROM sessions
                 WHERE source = 'antigravity'
                   AND (state IN ('running', 'waiting') OR unread = 1)",
            )
            .map_err(|error| error.to_string())?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    matches!(row.get::<_, String>(1)?.as_str(), "running" | "waiting"),
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })
            .map_err(|error| error.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())
    }

    pub fn qoder_sync_sessions(&self) -> StoreResult<Vec<(String, bool, i64)>> {
        let conn = self.lock()?;
        let mut statement = conn
            .prepare(
                "SELECT session_id, state, COALESCE(last_prompt_at, updated_at)
                 FROM sessions
                 WHERE source = 'qoder' AND (state = 'running' OR opened_at IS NULL)",
            )
            .map_err(|error| error.to_string())?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)? == "running",
                    row.get::<_, i64>(2)?,
                ))
            })
            .map_err(|error| error.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())
    }

    pub fn remove_sessions(&self, sessions: &[(String, String)]) -> StoreResult<usize> {
        if sessions.is_empty() {
            return Ok(0);
        }
        let mut conn = self.lock()?;
        let tx = conn.transaction().map_err(|error| error.to_string())?;
        let mut removed = 0;
        for (source, session_id) in sessions {
            let source = sources::canonical(source);
            tx.execute(
                "DELETE FROM events WHERE source = ?1 AND session_id = ?2",
                params![source, session_id],
            )
            .map_err(|error| error.to_string())?;
            tx.execute(
                "DELETE FROM handled_turns WHERE source = ?1 AND session_id = ?2",
                params![source, session_id],
            )
            .map_err(|error| error.to_string())?;
            removed += tx
                .execute(
                    "DELETE FROM sessions WHERE source = ?1 AND session_id = ?2",
                    params![source, session_id],
                )
                .map_err(|error| error.to_string())?;
        }
        tx.commit().map_err(|error| error.to_string())?;
        Ok(removed)
    }

    fn session_view_any(&self, source: &str, session_id: &str) -> StoreResult<Option<SessionView>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT source, session_id, session_title, prompt_excerpt, last_prompt_at,
                    last_result_at, result_seq, unread, state, updated_at
             FROM sessions WHERE source = ?1 AND session_id = ?2",
            params![source, session_id],
            |row| {
                let source: String = row.get(0)?;
                let last_prompt_at: Option<i64> = row.get(4)?;
                let last_result_at: Option<i64> = row.get(5)?;
                let state: String = row.get(8)?;
                Ok(SessionView {
                    source_label: sources::label(&source).to_string(),
                    supports_open: sources::supports_open(&source),
                    can_dismiss: true,
                    source,
                    session_id: row.get(1)?,
                    session_title: row.get(2)?,
                    prompt_excerpt: row.get(3)?,
                    last_prompt_at,
                    last_result_at,
                    result_seq: row.get(6)?,
                    unread: row.get::<_, i64>(7)? != 0,
                    pending: matches!(state.as_str(), "running" | "waiting"),
                    state,
                    updated_at: row.get(9)?,
                })
            },
        )
        .optional()
        .map_err(|error| error.to_string())
    }

    pub fn session_identity(
        &self,
        source: &str,
        session_id: &str,
    ) -> StoreResult<Option<SessionIdentity>> {
        let source = sources::canonical(source);
        let conn = self.lock()?;
        conn.query_row(
            "SELECT state FROM sessions WHERE source = ?1 AND session_id = ?2",
            params![source, session_id],
            |row| {
                Ok(SessionIdentity {
                    source: source.to_string(),
                    session_id: session_id.to_string(),
                    state: row.get(0)?,
                })
            },
        )
        .optional()
        .map_err(|error| error.to_string())
    }

    pub fn set_session_waiting(
        &self,
        source: &str,
        session_id: &str,
        now: i64,
    ) -> StoreResult<Option<SessionView>> {
        let source = sources::canonical(source).to_string();
        let updated = {
            let conn = self.lock()?;
            conn.execute(
                "UPDATE sessions SET state = 'waiting', updated_at = ?1
                 WHERE source = ?2 AND session_id = ?3 AND state = 'running'",
                params![now, source, session_id],
            )
            .map_err(|error| error.to_string())?
        };
        if updated == 0 {
            return Ok(None);
        }
        self.session_view_any(&source, session_id)
    }

    pub fn resume_waiting_session(
        &self,
        source: &str,
        session_id: &str,
        now: i64,
    ) -> StoreResult<bool> {
        let conn = self.lock()?;
        let updated = conn
            .execute(
                "UPDATE sessions SET state = 'running', updated_at = ?1
                 WHERE source = ?2 AND session_id = ?3 AND state = 'waiting'",
                params![now, sources::canonical(source), session_id],
            )
            .map_err(|error| error.to_string())?;
        Ok(updated > 0)
    }

    pub fn mark_interrupted_session(
        &self,
        source: &str,
        session_id: &str,
        ended_at: i64,
    ) -> StoreResult<bool> {
        let conn = self.lock()?;
        let updated = conn
            .execute(
                "UPDATE sessions SET state = 'interrupted', updated_at = ?1
                 WHERE source = ?2 AND session_id = ?3 AND state IN ('running', 'waiting')
                   AND COALESCE(last_prompt_at, 0) <= ?1",
                params![ended_at, sources::canonical(source), session_id],
            )
            .map_err(|error| error.to_string())?;
        Ok(updated > 0)
    }

    pub fn complete_running_session_from_external(
        &self,
        source: &str,
        session_id: &str,
        ended_at: i64,
    ) -> StoreResult<Option<SessionView>> {
        let source = sources::canonical(source).to_string();
        let defer_unread = sources::capabilities(&source).defer_unread_until_external_observed;
        let unread = if defer_unread { 0 } else { 1 };
        let mut conn = self.lock()?;
        let tx = conn.transaction().map_err(|error| error.to_string())?;
        let updated = tx
            .execute(
                "UPDATE sessions SET
                   state = 'completed', last_result_at = ?1, result_seq = result_seq + 1,
                   unread = ?4, opened_at = NULL, updated_at = ?1
                 WHERE source = ?2 AND session_id = ?3 AND state IN ('running', 'waiting')
                   AND COALESCE(last_prompt_at, 0) <= ?1",
                params![ended_at, source, session_id, unread],
            )
            .map_err(|error| error.to_string())?;
        if updated > 0 && defer_unread {
            tx.execute(
                "INSERT OR REPLACE INTO meta(key, value) VALUES (?1, '0')",
                params![external_unread_key(&source, session_id)],
            )
            .map_err(|error| error.to_string())?;
        }
        tx.commit().map_err(|error| error.to_string())?;
        if updated == 0 {
            return Ok(None);
        }
        drop(conn);
        self.session_view_any(&source, session_id)
    }

    pub fn mark_external_unread(&self, source: &str, session_id: &str) -> StoreResult<bool> {
        let source = sources::canonical(source);
        let mut conn = self.lock()?;
        let tx = conn.transaction().map_err(|error| error.to_string())?;
        let changed = tx
            .execute(
                "UPDATE sessions SET unread = 1, opened_at = NULL, updated_at = ?1
                 WHERE source = ?2 AND session_id = ?3
                   AND unread = 0 AND state NOT IN ('running', 'waiting')",
                params![now_ms(), source, session_id],
            )
            .map_err(|error| error.to_string())?;
        tx.execute(
            "INSERT OR REPLACE INTO meta(key, value) VALUES (?1, '1')",
            params![external_unread_key(source, session_id)],
        )
        .map_err(|error| error.to_string())?;
        tx.commit().map_err(|error| error.to_string())?;
        Ok(changed > 0)
    }

    pub fn mark_seen_sessions(&self, sessions: &[(String, String)]) -> StoreResult<usize> {
        self.mark_seen_sessions_inner(sessions, false, None)
    }

    pub fn mark_observed_session(&self, source: &str, session_id: &str) -> StoreResult<bool> {
        let sessions = vec![(source.to_string(), session_id.to_string())];
        Ok(self.mark_seen_sessions_inner(&sessions, true, None)? == 1)
    }

    pub fn mark_observed_session_turn(
        &self,
        source: &str,
        session_id: &str,
        started_at: i64,
    ) -> StoreResult<bool> {
        let sessions = vec![(source.to_string(), session_id.to_string())];
        Ok(self.mark_seen_sessions_inner(&sessions, true, Some(started_at))? == 1)
    }

    pub fn dismiss_session(&self, source: &str, session_id: &str) -> StoreResult<bool> {
        let source = sources::canonical(source).to_string();
        let row: Option<(String, i64)> = {
            let conn = self.lock()?;
            conn.query_row(
                "SELECT state, unread FROM sessions WHERE source = ?1 AND session_id = ?2",
                params![source, session_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(|error| error.to_string())?
        };
        let Some((state, unread)) = row else {
            return Ok(false);
        };

        if matches!(state.as_str(), "running" | "waiting") {
            let now = now_ms();
            let mut conn = self.lock()?;
            let tx = conn.transaction().map_err(|error| error.to_string())?;
            let updated = tx
                .execute(
                    "UPDATE sessions
                     SET state = 'interrupted', unread = 0, opened_at = ?1,
                         dismissed_at = ?1, updated_at = ?1
                     WHERE source = ?2 AND session_id = ?3 AND state IN ('running', 'waiting')",
                    params![now, source, session_id],
                )
                .map_err(|error| error.to_string())?;
            tx.execute(
                "DELETE FROM meta WHERE key = ?1 OR key = ?2",
                params![
                    model_failure_key(&source, session_id),
                    external_unread_key(&source, session_id)
                ],
            )
            .map_err(|error| error.to_string())?;
            tx.commit().map_err(|error| error.to_string())?;
            return Ok(updated > 0);
        }

        if unread != 0 {
            let updated = self.mark_seen_sessions(&[(source.clone(), session_id.to_string())])?;
            if updated > 0 {
                let now = now_ms();
                let conn = self.lock()?;
                conn.execute(
                    "UPDATE sessions SET dismissed_at = ?1 WHERE source = ?2 AND session_id = ?3",
                    params![now, source, session_id],
                )
                .map_err(|error| error.to_string())?;
                conn.execute(
                    "DELETE FROM meta WHERE key = ?1",
                    params![external_unread_key(&source, session_id)],
                )
                .map_err(|error| error.to_string())?;
                return Ok(true);
            }
        }

        Ok(false)
    }

    pub fn dismiss_all_sessions(&self) -> StoreResult<usize> {
        let sessions = self.list_sessions()?;
        let mut count = 0;
        for session in sessions {
            if self.dismiss_session(&session.source, &session.session_id)? {
                count += 1;
            }
        }
        Ok(count)
    }

    fn mark_seen_sessions_inner(
        &self,
        sessions: &[(String, String)],
        require_observed_unread: bool,
        expected_started_at: Option<i64>,
    ) -> StoreResult<usize> {
        if sessions.is_empty() {
            return Ok(0);
        }
        let mut conn = self.lock()?;
        let tx = conn.transaction().map_err(|error| error.to_string())?;
        let now = now_ms();
        let mut updated = 0;
        for (source, session_id) in sessions {
            let source = sources::canonical(source);
            if require_observed_unread {
                let observed: Option<String> = tx
                    .query_row(
                        "SELECT value FROM meta WHERE key = ?1",
                        params![external_unread_key(source, session_id)],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(|error| error.to_string())?;
                if observed.as_deref() != Some("1") {
                    continue;
                }
                let ready: Option<i64> = tx
                    .query_row(
                        "SELECT 1 FROM sessions
                         WHERE source = ?1 AND session_id = ?2
                           AND unread = 1 AND state NOT IN ('running', 'waiting')",
                        params![source, session_id],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(|error| error.to_string())?;
                if ready.is_none() {
                    continue;
                }
                if let Some(expected) = expected_started_at {
                    let matches_turn: Option<i64> = tx
                        .query_row(
                            "SELECT 1 FROM sessions
                             WHERE source = ?1 AND session_id = ?2 AND last_prompt_at = ?3",
                            params![source, session_id, expected],
                            |row| row.get(0),
                        )
                        .optional()
                        .map_err(|error| error.to_string())?;
                    if matches_turn.is_none() {
                        continue;
                    }
                }
            }
            let mut turn_ids = Vec::new();
            {
                let mut statement = tx
                    .prepare(
                        "SELECT turn_id FROM events
                         WHERE source = ?1 AND session_id = ?2 AND kind = 'stop'",
                    )
                    .map_err(|error| error.to_string())?;
                let rows = statement
                    .query_map(params![source, session_id], |row| row.get::<_, String>(0))
                    .map_err(|error| error.to_string())?;
                for row in rows {
                    turn_ids.push(row.map_err(|error| error.to_string())?);
                }
            }
            for turn_id in turn_ids {
                tx.execute(
                    "INSERT OR IGNORE INTO handled_turns(source, session_id, turn_id, handled_at)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![source, session_id, turn_id, now],
                )
                .map_err(|error| error.to_string())?;
            }
            tx.execute(
                "DELETE FROM events WHERE source = ?1 AND session_id = ?2",
                params![source, session_id],
            )
            .map_err(|error| error.to_string())?;
            let changed = tx
                .execute(
                    "UPDATE sessions SET unread = 0, opened_at = ?1
                     WHERE source = ?2 AND session_id = ?3
                       AND unread = 1 AND state NOT IN ('running', 'waiting')",
                    params![now, source, session_id],
                )
                .map_err(|error| error.to_string())?;
            if require_observed_unread && changed > 0 {
                tx.execute(
                    "DELETE FROM meta WHERE key = ?1",
                    params![external_unread_key(source, session_id)],
                )
                .map_err(|error| error.to_string())?;
            }
            updated += changed;
        }
        tx.commit().map_err(|error| error.to_string())?;
        Ok(updated)
    }

    pub fn finalize_model_failures(&self, now: i64) -> StoreResult<usize> {
        let candidates = {
            let conn = self.lock()?;
            let mut statement = conn
                .prepare("SELECT key, value FROM meta WHERE key LIKE ?1")
                .map_err(|error| error.to_string())?;
            let rows = statement
                .query_map(params![format!("{MODEL_FAILURE_PREFIX}%")], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .map_err(|error| error.to_string())?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|error| error.to_string())?
        };

        let mut finalized = 0;
        for (key, raw) in candidates {
            let Ok(pending) = serde_json::from_str::<PendingModelFailure>(&raw) else {
                continue;
            };
            if now - pending.failed_at < MODEL_FAILURE_GRACE_MS {
                continue;
            }
            let Some(rest) = key.strip_prefix(MODEL_FAILURE_PREFIX) else {
                continue;
            };
            let Some((source, session_id)) = rest.split_once(':') else {
                continue;
            };
            let has_real_turn_id = sources::capabilities(source).has_real_turn_id;

            let mut conn = self.lock()?;
            let tx = conn.transaction().map_err(|error| error.to_string())?;
            let current: Option<String> = tx
                .query_row(
                    "SELECT value FROM meta WHERE key = ?1",
                    params![key],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|error| error.to_string())?;
            let turn_matches = !has_real_turn_id
                || current_turn_id(&tx, source, session_id)? == Some(pending.turn_id.clone());
            if current.as_deref() != Some(raw.as_str()) || !turn_matches {
                tx.commit().map_err(|error| error.to_string())?;
                continue;
            }
            let updated = tx
                .execute(
                    "UPDATE sessions SET state = 'failed', updated_at = ?1
                     WHERE source = ?2 AND session_id = ?3 AND state IN ('running', 'waiting')",
                    params![pending.failed_at, source, session_id],
                )
                .map_err(|error| error.to_string())?;
            if updated > 0 {
                tx.execute("DELETE FROM meta WHERE key = ?1", params![key])
                    .map_err(|error| error.to_string())?;
                finalized += 1;
            }
            tx.commit().map_err(|error| error.to_string())?;
        }
        Ok(finalized)
    }

    pub fn repair_unobserved_external_unread(&self) -> StoreResult<usize> {
        let mut conn = self.lock()?;
        let tx = conn.transaction().map_err(|error| error.to_string())?;
        let candidates = {
            let mut statement = tx
                .prepare(
                    "SELECT source, session_id FROM sessions
                     WHERE unread = 1 AND state != 'running'
                       AND COALESCE((
                         SELECT value FROM meta
                         WHERE key = 'external_unread_observed:' || sessions.source || ':' || sessions.session_id
                       ), '0') != '1'",
                )
                .map_err(|error| error.to_string())?;
            let rows = statement
                .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
                .map_err(|error| error.to_string())?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|error| error.to_string())?
        };
        let mut repaired = 0;
        for (source, session_id) in candidates {
            if !sources::capabilities(&source).defer_unread_until_external_observed {
                continue;
            }
            repaired += tx
                .execute(
                    "UPDATE sessions SET unread = 0, opened_at = NULL
                     WHERE source = ?1 AND session_id = ?2",
                    params![source, session_id],
                )
                .map_err(|error| error.to_string())?;
        }
        tx.commit().map_err(|error| error.to_string())?;
        Ok(repaired)
    }

    pub fn prune_seen(&self) -> StoreResult<usize> {
        let mut conn = self.lock()?;
        let tx = conn.transaction().map_err(|error| error.to_string())?;
        let cutoff = now_ms() - SEEN_RETENTION_MS;
        let mut ids = HashSet::new();

        {
            let mut statement = tx
                .prepare(
                    "SELECT source, session_id, opened_at FROM sessions
                     WHERE unread = 0
                       AND last_result_at IS NOT NULL
                       AND COALESCE(last_prompt_at, 0) <= COALESCE(last_result_at, 0)
                       AND COALESCE(opened_at, 0) < ?1",
                )
                .map_err(|error| error.to_string())?;
            let rows = statement
                .query_map(params![cutoff], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<i64>>(2)?,
                    ))
                })
                .map_err(|error| error.to_string())?;
            for row in rows {
                let (source, session_id, opened_at) = row.map_err(|error| error.to_string())?;
                if sources::capabilities(&source).defer_unread_until_external_observed
                    && opened_at.is_none()
                {
                    continue;
                }
                ids.insert((source, session_id));
            }
        }

        {
            let mut statement = tx
                .prepare(
                    "SELECT source, session_id, opened_at FROM sessions
                     WHERE unread = 0
                       AND last_result_at IS NOT NULL
                       AND COALESCE(last_prompt_at, 0) <= COALESCE(last_result_at, 0)
                     ORDER BY COALESCE(opened_at, 0) DESC",
                )
                .map_err(|error| error.to_string())?;
            let rows = statement
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<i64>>(2)?,
                    ))
                })
                .map_err(|error| error.to_string())?;
            let mut seen_rank = 0i64;
            for row in rows {
                let (source, session_id, opened_at) = row.map_err(|error| error.to_string())?;
                if sources::capabilities(&source).defer_unread_until_external_observed
                    && opened_at.is_none()
                {
                    continue;
                }
                if seen_rank >= SEEN_LIMIT {
                    ids.insert((source, session_id));
                }
                seen_rank += 1;
            }
        }

        for (source, session_id) in &ids {
            tx.execute(
                "DELETE FROM events WHERE source = ?1 AND session_id = ?2",
                params![source, session_id],
            )
            .map_err(|error| error.to_string())?;
            tx.execute(
                "DELETE FROM sessions WHERE source = ?1 AND session_id = ?2",
                params![source, session_id],
            )
            .map_err(|error| error.to_string())?;
        }

        tx.commit().map_err(|error| error.to_string())?;
        Ok(ids.len())
    }

    pub fn prune_handled(&self) -> StoreResult<usize> {
        let mut conn = self.lock()?;
        let tx = conn.transaction().map_err(|error| error.to_string())?;
        let cutoff = now_ms() - HANDLED_RETENTION_MS;
        let mut removed = tx
            .execute(
                "DELETE FROM handled_turns WHERE handled_at < ?1",
                params![cutoff],
            )
            .map_err(|error| error.to_string())?;
        removed += tx
            .execute(
                "DELETE FROM handled_turns WHERE rowid IN (
                   SELECT rowid FROM handled_turns
                   ORDER BY handled_at DESC
                   LIMIT -1 OFFSET ?1
                 )",
                params![HANDLED_LIMIT],
            )
            .map_err(|error| error.to_string())?;
        tx.commit().map_err(|error| error.to_string())?;
        Ok(removed)
    }

    pub fn migrate_seen_events(&self) -> StoreResult<()> {
        let mut conn = self.lock()?;
        let tx = conn.transaction().map_err(|error| error.to_string())?;
        let now = now_ms();

        tx.execute(
            "UPDATE sessions SET opened_at = ?1
             WHERE unread = 0 AND last_result_at IS NOT NULL AND opened_at IS NULL",
            params![now],
        )
        .map_err(|error| error.to_string())?;

        let mut seen_ids = Vec::new();
        {
            let mut statement = tx
                .prepare(
                    "SELECT source, session_id FROM sessions
                     WHERE unread = 0 AND last_result_at IS NOT NULL
                       AND COALESCE(last_prompt_at, 0) <= COALESCE(last_result_at, 0)",
                )
                .map_err(|error| error.to_string())?;
            let rows = statement
                .query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .map_err(|error| error.to_string())?;
            for row in rows {
                seen_ids.push(row.map_err(|error| error.to_string())?);
            }
        }

        for (source, session_id) in seen_ids {
            let mut turn_ids = Vec::new();
            {
                let mut statement = tx
                    .prepare(
                        "SELECT turn_id FROM events
                         WHERE source = ?1 AND session_id = ?2 AND kind = 'stop'",
                    )
                    .map_err(|error| error.to_string())?;
                let rows = statement
                    .query_map(params![source, session_id], |row| row.get::<_, String>(0))
                    .map_err(|error| error.to_string())?;
                for row in rows {
                    turn_ids.push(row.map_err(|error| error.to_string())?);
                }
            }
            for turn_id in turn_ids {
                tx.execute(
                    "INSERT OR IGNORE INTO handled_turns(source, session_id, turn_id, handled_at)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![source, session_id, turn_id, now],
                )
                .map_err(|error| error.to_string())?;
            }
            tx.execute(
                "DELETE FROM events WHERE source = ?1 AND session_id = ?2",
                params![source, session_id],
            )
            .map_err(|error| error.to_string())?;
        }

        tx.commit().map_err(|error| error.to_string())?;
        Ok(())
    }

    pub fn storage_version(&self) -> StoreResult<i64> {
        Ok(self
            .meta_get("storage_version")?
            .and_then(|value| value.parse::<i64>().ok())
            .unwrap_or(1))
    }

    pub fn set_storage_version(&self, version: i64) -> StoreResult<()> {
        self.meta_set("storage_version", &version.to_string())
    }

    pub fn increment_rejected(&self, source: &str) -> StoreResult<()> {
        let source = sources::canonical(source);
        let key = format!("rejected_count:{source}");
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO meta(key, value) VALUES (?1, '1')
             ON CONFLICT(key) DO UPDATE SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT)",
            params![key],
        )
        .map_err(|error| error.to_string())?;
        Ok(())
    }

    #[cfg(test)]
    pub fn session_count(&self) -> StoreResult<i64> {
        let conn = self.lock()?;
        conn.query_row("SELECT COUNT(*) FROM sessions", [], |row| row.get(0))
            .map_err(|error| error.to_string())
    }

    pub fn source_meta_get(&self, source: &str, key: &str) -> StoreResult<Option<String>> {
        let source = sources::canonical(source);
        let value = self.meta_get(&format!("{key}:{source}"))?;
        if value.is_none() && source == sources::CODEX {
            return self.meta_get(key);
        }
        Ok(value)
    }

    pub fn meta_get(&self, key: &str) -> StoreResult<Option<String>> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT value FROM meta WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| error.to_string())
    }

    pub fn meta_set(&self, key: &str, value: &str) -> StoreResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR REPLACE INTO meta(key, value) VALUES (?1, ?2)",
            params![key, value],
        )
        .map_err(|error| error.to_string())?;
        Ok(())
    }

    pub fn meta_remove(&self, key: &str) -> StoreResult<()> {
        let conn = self.lock()?;
        conn.execute("DELETE FROM meta WHERE key = ?1", params![key])
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    pub fn enabled_sources(&self) -> StoreResult<Option<Vec<String>>> {
        let Some(raw) = self.meta_get("enabled_sources")? else {
            return Ok(None);
        };
        let list: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
        Ok(Some(list))
    }

    pub fn set_enabled_sources(&self, sources: &[String]) -> StoreResult<()> {
        let serialized = serde_json::to_string(sources).map_err(|error| error.to_string())?;
        self.meta_set("enabled_sources", &serialized)
    }

    pub fn hidden_panel_sources(&self) -> StoreResult<Vec<String>> {
        let Some(raw) = self.meta_get("hidden_panel_sources")? else {
            return Ok(Vec::new());
        };
        let list: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
        Ok(list
            .into_iter()
            .map(|source| sources::canonical(&source).to_string())
            .collect())
    }

    pub fn set_hidden_panel_sources(&self, sources: &[String]) -> StoreResult<()> {
        let canonical: Vec<String> = sources
            .iter()
            .map(|source| sources::canonical(source).to_string())
            .collect();
        let serialized = serde_json::to_string(&canonical).map_err(|error| error.to_string())?;
        self.meta_set("hidden_panel_sources", &serialized)
    }

    pub fn quota_source_order(&self) -> StoreResult<Vec<String>> {
        let Some(raw) = self.meta_get("quota_source_order")? else {
            return Ok(Vec::new());
        };
        let list: Vec<String> = serde_json::from_str(&raw).unwrap_or_default();
        let mut clean = Vec::new();
        for source in list {
            let canonical = sources::canonical(&source);
            if sources::ALL.contains(&canonical) && !clean.iter().any(|item| item == canonical) {
                clean.push(canonical.to_string());
            }
        }
        Ok(clean)
    }

    pub fn set_quota_source_order(&self, sources: &[String]) -> StoreResult<()> {
        let mut clean = Vec::new();
        for source in sources {
            let canonical = sources::canonical(source);
            if sources::ALL.contains(&canonical) && !clean.iter().any(|item| item == canonical) {
                clean.push(canonical.to_string());
            }
        }
        let serialized = serde_json::to_string(&clean).map_err(|error| error.to_string())?;
        self.meta_set("quota_source_order", &serialized)
    }

    pub fn preference_bool(&self, key: &str, default: bool) -> bool {
        self.meta_get(key)
            .ok()
            .flatten()
            .map(|value| value == "true")
            .unwrap_or(default)
    }

    pub fn compact_database(&self) -> StoreResult<()> {
        let conn = self.lock()?;
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;")
            .map_err(|error| error.to_string())?;
        Ok(())
    }
}

fn model_failure_key(source: &str, session_id: &str) -> String {
    format!(
        "model_failure_pending:{}:{session_id}",
        sources::canonical(source)
    )
}

fn current_turn_id(
    tx: &rusqlite::Transaction,
    source: &str,
    session_id: &str,
) -> StoreResult<Option<String>> {
    tx.query_row(
        "SELECT active_turn_id FROM sessions WHERE source = ?1 AND session_id = ?2",
        params![source, session_id],
        |row| row.get(0),
    )
    .optional()
    .map_err(|error| error.to_string())
}

pub fn external_unread_key(source: &str, session_id: &str) -> String {
    format!(
        "external_unread_observed:{}:{session_id}",
        sources::canonical(source)
    )
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}
