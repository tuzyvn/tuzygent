//! Durable lifecycle events committed in the same transaction as a task write.
//!
//! Sequences come from SQLite `AUTOINCREMENT` and survive a process restart.
//! They are independent of the in-memory bus journal: bus cursors resume a live
//! stream, while this table is the record of task state transitions.

use crate::task_store::schema::acquire_conn;
use anyhow::{anyhow, Result};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Mutex;

pub const TASK_EVENT_SCHEMA_VERSION: i64 = 1;
/// Newest rows kept in `task_events`. Older rows are deleted in the same
/// transaction as the insert so the table cannot grow without bound.
pub const MAX_RETAINED_TASK_EVENTS: i64 = 10_000;

pub const EVENT_TASK_SUBMITTED: &str = "task.submitted";
pub const EVENT_TASK_CLAIMED: &str = "task.claimed";
pub const EVENT_TASK_CANCELED: &str = "task.canceled";
pub const EVENT_TASK_FINISHED: &str = "task.finished";
pub const EVENT_TASK_RESUMED: &str = "task.resumed";
pub const EVENT_TASK_RECOVERED: &str = "task.recovered";
pub const EVENT_TASK_RETRIED: &str = "task.retried";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskEventRecord {
    pub sequence: i64,
    pub task_id: String,
    pub event_type: String,
    pub schema_version: i64,
    pub payload: Value,
    pub created_at: DateTime<Utc>,
}

pub fn lifecycle_payload(task: &agent_domain::Task) -> Value {
    serde_json::json!({
        "task_id": task.id.0,
        "title": task.title,
        "status": task.status,
        "schema_version": TASK_EVENT_SCHEMA_VERSION,
    })
}

pub fn append_event(
    conn: &Connection,
    task_id: &str,
    event_type: &str,
    payload: &Value,
) -> Result<TaskEventRecord> {
    let created_at = Utc::now();
    conn.execute(
        "INSERT INTO task_events (task_id, event_type, schema_version, payload, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            task_id,
            event_type,
            TASK_EVENT_SCHEMA_VERSION,
            payload.to_string(),
            created_at.to_rfc3339()
        ],
    )?;
    let sequence = conn.last_insert_rowid();
    conn.execute(
        "DELETE FROM task_events WHERE sequence <= (
            SELECT sequence FROM task_events ORDER BY sequence DESC LIMIT 1 OFFSET ?1
         )",
        params![MAX_RETAINED_TASK_EVENTS],
    )?;
    Ok(TaskEventRecord {
        sequence,
        task_id: task_id.to_string(),
        event_type: event_type.to_string(),
        schema_version: TASK_EVENT_SCHEMA_VERSION,
        payload: payload.clone(),
        created_at,
    })
}

pub fn task_events_after(
    conn: &Mutex<Connection>,
    after_sequence: i64,
    task_id: Option<&str>,
    limit: usize,
) -> Result<Vec<TaskEventRecord>> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    let limit = limit.min(1_000);
    let conn = acquire_conn(conn);
    let mut records = Vec::new();
    if let Some(task_id) = task_id {
        let mut stmt = conn.prepare(
            "SELECT sequence, task_id, event_type, schema_version, payload, created_at
             FROM task_events
             WHERE sequence > ?1 AND task_id = ?2
             ORDER BY sequence ASC
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(
            params![after_sequence, task_id, limit as i64],
            map_event_row,
        )?;
        for row in rows {
            records.push(decode_event(row?)?);
        }
    } else {
        let mut stmt = conn.prepare(
            "SELECT sequence, task_id, event_type, schema_version, payload, created_at
             FROM task_events
             WHERE sequence > ?1
             ORDER BY sequence ASC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![after_sequence, limit as i64], map_event_row)?;
        for row in rows {
            records.push(decode_event(row?)?);
        }
    }
    Ok(records)
}

fn map_event_row(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<(i64, String, String, i64, String, String)> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
    ))
}

fn decode_event(
    (sequence, task_id, event_type, schema_version, payload, created_at): (
        i64,
        String,
        String,
        i64,
        String,
        String,
    ),
) -> Result<TaskEventRecord> {
    let created_at = DateTime::parse_from_rfc3339(&created_at)
        .map(|ts| ts.with_timezone(&Utc))
        .map_err(|err| anyhow!("Invalid task event timestamp: {err}"))?;
    let payload = serde_json::from_str(&payload)
        .map_err(|err| anyhow!("Invalid task event payload: {err}"))?;
    Ok(TaskEventRecord {
        sequence,
        task_id,
        event_type,
        schema_version,
        payload,
        created_at,
    })
}

pub fn save_task_with_event(
    conn: &Mutex<Connection>,
    task: &agent_domain::Task,
    event_type: &str,
    payload: &Value,
) -> Result<TaskEventRecord> {
    let mut conn = acquire_conn(conn);
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    crate::task_store::crud::upsert_task(&tx, task)?;
    let record = append_event(&tx, &task.id.0, event_type, payload)?;
    tx.commit()?;
    Ok(record)
}

pub fn delete_events_for_task(conn: &Connection, task_id: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM task_events WHERE task_id = ?1",
        params![task_id],
    )?;
    Ok(())
}

pub fn count_events(conn: &Connection) -> Result<i64> {
    conn.query_row("SELECT COUNT(*) FROM task_events", [], |row| row.get(0))
        .optional()?
        .ok_or_else(|| anyhow!("task_events count returned no row"))
}
