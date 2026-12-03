use super::TaskService;
use crate::task_store::events::{lifecycle_payload, EVENT_TASK_SUBMITTED};
use agent_domain::{Priority, Task, TaskId};
use anyhow::Result;
use tracing::info;

impl TaskService {
    /// Submit a new task, immediately recording it as Queued and returning the TaskId (HTTP 202 pattern)
    pub async fn submit_task(&self, title: &str, goal: &str, priority: Priority) -> Result<TaskId> {
        let task = Task::new(title, goal, priority);
        let id = task.id.clone();
        let payload = lifecycle_payload(&task);
        self.store
            .save_task_with_event(&task, EVENT_TASK_SUBMITTED, payload.clone())
            .await?;
        self.publish_lifecycle(EVENT_TASK_SUBMITTED, payload);
        info!("📥 [TaskService] Task {} queued: '{}'", id, title);
        Ok(id)
    }

    /// Submit multiple tasks in batch
    pub async fn submit_batch(
        &self,
        tasks: Vec<(String, String, Priority)>,
    ) -> Result<Vec<TaskId>> {
        let mut ids = Vec::with_capacity(tasks.len());
        for (title, goal, priority) in tasks {
            ids.push(self.submit_task(&title, &goal, priority).await?);
        }
        Ok(ids)
    }

    pub async fn submit_task_idempotent(
        &self,
        title: &str,
        goal: &str,
        priority: Priority,
        engine: &str,
        key: &str,
    ) -> Result<crate::task_store::IdempotentSubmission> {
        let request = serde_json::to_string(&(title, goal, &priority, engine))?;
        let mut task = Task::new(title, goal, priority);
        task.engine_name = Some(engine.to_string());
        let submission = self.store.submit_idempotent(&task, key, &request).await?;
        if let crate::task_store::IdempotentSubmission::Created(ref id) = submission {
            self.publish_lifecycle(
                EVENT_TASK_SUBMITTED,
                serde_json::json!({
                    "task_id": id.0,
                    "title": title,
                    "idempotency_key": key,
                    "schema_version": crate::task_store::events::TASK_EVENT_SCHEMA_VERSION,
                }),
            );
        }
        Ok(submission)
    }

    pub async fn submit_task_with_engine(
        &self,
        title: &str,
        goal: &str,
        priority: Priority,
        engine: &str,
    ) -> Result<TaskId> {
        let mut task = Task::new(title, goal, priority);
        task.engine_name = Some(engine.to_string());
        let payload = lifecycle_payload(&task);
        self.store
            .save_task_with_event(&task, EVENT_TASK_SUBMITTED, payload.clone())
            .await?;
        self.publish_lifecycle(EVENT_TASK_SUBMITTED, payload);
        Ok(task.id)
    }
}
