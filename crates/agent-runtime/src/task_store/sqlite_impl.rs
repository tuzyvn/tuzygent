use super::*;
use agent_domain::{SubTask, Task, TaskId, TaskResult, TaskScheduleRecord};
use anyhow::{anyhow, Result};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct SqliteTaskStore {
    pub(super) db_path: PathBuf,
    pub(super) conn: Arc<Mutex<Connection>>,
}

impl SqliteTaskStore {
    pub fn new(workspace_dir: impl AsRef<Path>) -> Result<Self> {
        Self::with_options(workspace_dir, 5000, true)
    }

    pub fn with_options(
        workspace_dir: impl AsRef<Path>,
        busy_timeout_ms: u32,
        wal_enabled: bool,
    ) -> Result<Self> {
        let (db_path, conn) =
            schema::open_resilient_sqlite(workspace_dir.as_ref(), busy_timeout_ms, wal_enabled)?;
        Ok(Self {
            db_path,
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn is_healthy(&self) -> bool {
        let conn = schema::acquire_conn(&self.conn);
        conn.query_row("SELECT 1", [], |_| Ok(())).is_ok()
    }

    pub fn check_integrity(&self) -> Result<bool> {
        let conn = schema::acquire_conn(&self.conn);
        match conn.query_row("PRAGMA integrity_check", [], |row| row.get::<_, String>(0)) {
            Ok(result) => Ok(result.eq_ignore_ascii_case("ok")),
            Err(_) => Ok(false),
        }
    }

    pub fn vacuum(&self) -> Result<()> {
        let conn = schema::acquire_conn(&self.conn);
        conn.execute("VACUUM", [])?;
        Ok(())
    }

    pub fn wal_checkpoint(&self) -> Result<()> {
        let conn = schema::acquire_conn(&self.conn);
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        Ok(())
    }

    pub fn count_tasks(&self) -> Result<usize> {
        crud::count_tasks(&self.conn)
    }
    pub fn count_tasks_by_status(&self, status_filter: &str) -> Result<usize> {
        crud::count_tasks_by_status(&self.conn, status_filter)
    }
    pub fn list_tasks_by_status(
        &self,
        filter: &str,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<Task>> {
        crud::list_tasks_by_status(&self.conn, filter, limit, offset)
    }
    pub fn claim_next_queued(&self) -> Result<Option<Task>> {
        lifecycle::claim_next_queued(&self.conn)
    }
    pub fn delete_task(&self, id: &TaskId) -> Result<bool> {
        crud::delete_task(&self.conn, id)
    }
    pub fn prune_finished_tasks(&self, older_than_rfc3339: &str) -> Result<usize> {
        crud::prune_finished_tasks(&self.conn, older_than_rfc3339)
    }
    pub fn clear_all(&self) -> Result<()> {
        crud::clear_all(&self.conn)
    }
    pub fn get_idempotent_task(&self, key: &str) -> Result<Option<TaskId>> {
        idempotency::get_idempotent_task(&self.conn, key)
    }
    pub fn delete_idempotent_key(&self, key: &str) -> Result<bool> {
        idempotency::delete_idempotent_key(&self.conn, key)
    }
    pub fn save_schedule(&self, record: &TaskScheduleRecord) -> Result<()> {
        schedule::save_schedule(&self.conn, record)
    }
    pub fn get_schedule(&self, schedule_id: &str) -> Result<Option<TaskScheduleRecord>> {
        schedule::get_schedule(&self.conn, schedule_id)
    }
    pub fn list_schedules(&self, limit: usize, offset: usize) -> Result<Vec<TaskScheduleRecord>> {
        schedule::list_schedules(&self.conn, limit, offset)
    }
    pub fn delete_schedule(&self, schedule_id: &str) -> Result<bool> {
        schedule::delete_schedule(&self.conn, schedule_id)
    }
    pub fn promote_due_delayed_tasks(&self, now: DateTime<Utc>) -> Result<Vec<Task>> {
        schedule::promote_due_delayed_tasks(&self.conn, now)
    }
    pub fn trigger_due_cron_schedules(
        &self,
        now: DateTime<Utc>,
    ) -> Result<Vec<(TaskScheduleRecord, Task)>> {
        schedule::trigger_due_cron_schedules(&self.conn, now)
    }

    pub fn repair_or_recreate(&self) -> Result<()> {
        let mut conn = schema::acquire_conn(&self.conn);
        if self.db_path.to_str() == Some(":memory:") {
            let fresh = Connection::open_in_memory()
                .map_err(|e| anyhow!("Failed to reopen in-memory db: {}", e))?;
            schema::init_sqlite_schema(&fresh, false)?;
            *conn = fresh;
            return Ok(());
        }
        if let Ok(temp) = Connection::open_in_memory() {
            *conn = temp;
        }
        let backup = self.db_path.with_extension(format!(
            "corrupted.{}",
            chrono::Utc::now().timestamp_millis()
        ));
        let _ = std::fs::rename(&self.db_path, &backup);
        let _ = std::fs::remove_file(&self.db_path);
        let wal_path = PathBuf::from(format!("{}-wal", self.db_path.display()));
        let shm_path = PathBuf::from(format!("{}-shm", self.db_path.display()));
        let _ = std::fs::remove_file(&wal_path);
        let _ = std::fs::remove_file(&shm_path);
        if let Some(parent) = self.db_path.parent() {
            let _ = std::fs::remove_file(parent.join("tasks.db-wal"));
            let _ = std::fs::remove_file(parent.join("tasks.db-shm"));
        }
        let fresh = Connection::open(&self.db_path)
            .map_err(|e| anyhow!("Failed to recreate db at {:?}: {}", self.db_path, e))?;
        schema::init_sqlite_schema_with_options(&fresh, true, 5000, true)?;
        *conn = fresh;
        Ok(())
    }

    pub fn from_raw_parts(db_path: PathBuf, conn: Connection) -> Self {
        Self {
            db_path,
            conn: Arc::new(Mutex::new(conn)),
        }
    }

    pub fn memory() -> Result<Self> {
        let conn = Connection::open_in_memory()
            .map_err(|e| anyhow!("Failed to open in-memory sqlite db: {}", e))?;
        schema::init_sqlite_schema(&conn, false)?;
        Ok(Self {
            db_path: PathBuf::from(":memory:"),
            conn: Arc::new(Mutex::new(conn)),
        })
    }
}

/// Run a synchronous SQLite call without stalling the async worker it was awaited on.
///
/// On the multi-thread runtime `block_in_place` hands this worker's other tasks to another
/// thread while the call holds the connection lock. A current-thread runtime cannot do that,
/// so the call runs inline there, as it did before.
fn run_blocking<T>(f: impl FnOnce() -> T) -> T {
    match tokio::runtime::Handle::try_current() {
        Ok(handle) if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread => {
            tokio::task::block_in_place(f)
        }
        _ => f(),
    }
}

#[async_trait]
impl TaskStore for SqliteTaskStore {
    async fn save_review(
        &self,
        exp: &Task,
        upd: &Task,
        res: &TaskResult,
        rev: &str,
        dec: &str,
        revis: &str,
    ) -> Result<bool> {
        run_blocking(|| review::save_review(&self.conn, exp, upd, res, rev, dec, revis))
    }
    async fn get_task_and_result(&self, id: &TaskId) -> Result<Option<(Task, Option<TaskResult>)>> {
        run_blocking(|| crud::get_task_and_result(&self.conn, id))
    }
    async fn cancel_task(&self, id: &TaskId) -> Result<bool> {
        run_blocking(|| lifecycle::cancel_task(&self.conn, id))
    }
    async fn finish_task(&self, task: &Task, result: &TaskResult, preserve: bool) -> Result<()> {
        run_blocking(|| lifecycle::finish_task(&self.conn, task, result, preserve))
    }
    async fn claim_queued(&self, id: &TaskId) -> Result<Option<Task>> {
        run_blocking(|| lifecycle::claim_queued(&self.conn, id))
    }
    async fn claim_next_queued(&self) -> Result<Option<Task>> {
        run_blocking(|| self.claim_next_queued())
    }
    async fn submit_idempotent(
        &self,
        task: &Task,
        key: &str,
        req: &str,
    ) -> Result<IdempotentSubmission> {
        run_blocking(|| lifecycle::submit_idempotent(&self.conn, task, key, req))
    }
    async fn save_task(&self, task: &Task) -> Result<()> {
        run_blocking(|| crud::save_task(&self.conn, task))
    }
    async fn save_task_with_event(
        &self,
        task: &Task,
        event_type: &str,
        payload: serde_json::Value,
    ) -> Result<crate::task_store::TaskEventRecord> {
        run_blocking(|| events::save_task_with_event(&self.conn, task, event_type, &payload))
    }
    async fn append_task_event(
        &self,
        task_id: &str,
        event_type: &str,
        payload: serde_json::Value,
    ) -> Result<crate::task_store::TaskEventRecord> {
        run_blocking(|| {
            let conn = schema::acquire_conn(&self.conn);
            events::append_event(&conn, task_id, event_type, &payload)
        })
    }
    async fn task_events_after(
        &self,
        after_sequence: i64,
        task_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<crate::task_store::TaskEventRecord>> {
        run_blocking(|| events::task_events_after(&self.conn, after_sequence, task_id, limit))
    }
    async fn get_task(&self, id: &TaskId) -> Result<Option<Task>> {
        run_blocking(|| crud::get_task(&self.conn, id))
    }
    async fn list_tasks(&self, limit: usize, offset: usize) -> Result<Vec<Task>> {
        run_blocking(|| crud::list_tasks(&self.conn, limit, offset))
    }
    async fn list_tasks_by_status(
        &self,
        filter: &str,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<Task>> {
        run_blocking(|| self.list_tasks_by_status(filter, limit, offset))
    }
    async fn count_tasks(&self) -> Result<usize> {
        run_blocking(|| self.count_tasks())
    }
    async fn count_tasks_by_status(&self, filter: &str) -> Result<usize> {
        run_blocking(|| self.count_tasks_by_status(filter))
    }
    async fn delete_task(&self, id: &TaskId) -> Result<bool> {
        run_blocking(|| self.delete_task(id))
    }
    async fn prune_finished_tasks(&self, older_than_rfc3339: &str) -> Result<usize> {
        run_blocking(|| self.prune_finished_tasks(older_than_rfc3339))
    }
    async fn check_integrity(&self) -> Result<bool> {
        run_blocking(|| self.check_integrity())
    }
    async fn is_healthy(&self) -> bool {
        run_blocking(|| self.is_healthy())
    }
    async fn wal_checkpoint(&self) -> Result<()> {
        run_blocking(|| self.wal_checkpoint())
    }
    async fn get_idempotent_task(&self, key: &str) -> Result<Option<TaskId>> {
        run_blocking(|| self.get_idempotent_task(key))
    }
    async fn delete_idempotent_key(&self, key: &str) -> Result<bool> {
        run_blocking(|| self.delete_idempotent_key(key))
    }
    async fn clear_all(&self) -> Result<()> {
        run_blocking(|| self.clear_all())
    }
    async fn vacuum(&self) -> Result<()> {
        run_blocking(|| self.vacuum())
    }
    async fn repair_or_recreate(&self) -> Result<()> {
        run_blocking(|| self.repair_or_recreate())
    }
    async fn save_checkpoint(&self, task_id: &TaskId, subtasks: &[SubTask]) -> Result<()> {
        run_blocking(|| crud::save_checkpoint(&self.conn, task_id, subtasks))
    }
    async fn get_checkpoint(&self, task_id: &TaskId) -> Result<Option<Vec<SubTask>>> {
        run_blocking(|| crud::get_checkpoint(&self.conn, task_id))
    }
    async fn get_checkpoint_metadata(
        &self,
        task_id: &TaskId,
    ) -> Result<Option<agent_domain::CheckpointMetadata>> {
        run_blocking(|| crud::get_checkpoint_metadata(&self.conn, task_id))
    }
    async fn get_task_checkpoint(
        &self,
        task_id: &TaskId,
    ) -> Result<Option<agent_domain::TaskCheckpoint>> {
        run_blocking(|| crud::get_task_checkpoint(&self.conn, task_id))
    }
    async fn save_result(&self, result: &TaskResult) -> Result<()> {
        run_blocking(|| results::save_result(&self.conn, result))
    }
    async fn get_result(&self, task_id: &TaskId) -> Result<Option<TaskResult>> {
        run_blocking(|| results::get_result(&self.conn, task_id))
    }
    async fn save_schedule(&self, record: &TaskScheduleRecord) -> Result<()> {
        run_blocking(|| self.save_schedule(record))
    }
    async fn get_schedule(&self, schedule_id: &str) -> Result<Option<TaskScheduleRecord>> {
        run_blocking(|| self.get_schedule(schedule_id))
    }
    async fn list_schedules(&self, limit: usize, offset: usize) -> Result<Vec<TaskScheduleRecord>> {
        run_blocking(|| self.list_schedules(limit, offset))
    }
    async fn delete_schedule(&self, schedule_id: &str) -> Result<bool> {
        run_blocking(|| self.delete_schedule(schedule_id))
    }
    async fn promote_due_delayed_tasks(&self, now: DateTime<Utc>) -> Result<Vec<Task>> {
        run_blocking(|| self.promote_due_delayed_tasks(now))
    }
    async fn trigger_due_cron_schedules(
        &self,
        now: DateTime<Utc>,
    ) -> Result<Vec<(TaskScheduleRecord, Task)>> {
        run_blocking(|| self.trigger_due_cron_schedules(now))
    }
}
