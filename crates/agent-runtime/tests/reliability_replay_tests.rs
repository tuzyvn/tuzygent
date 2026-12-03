//! Proofs for restart/resume, idempotent submission, and re-execution.

use agent_domain::{Priority, SubTask, Task, TaskStatus, VerificationSpec};
use agent_engine::{ComputeEngine, EngineError, EngineInput, EngineKind, EngineOutput};
use agent_runtime::{SqliteTaskStore, TaskService, TaskStore};
use async_trait::async_trait;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

fn unique_temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "reliability_replay_{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&dir).expect("create workspace");
    dir
}

struct CountingEngine {
    step1: Arc<AtomicUsize>,
    step2: Arc<AtomicUsize>,
}

#[async_trait]
impl ComputeEngine for CountingEngine {
    async fn execute(&self, input: &EngineInput) -> Result<EngineOutput, EngineError> {
        let workdir = std::path::Path::new(&input.working_dir);
        if input.prompt_or_command.contains("step1") {
            self.step1.fetch_add(1, Ordering::SeqCst);
            std::fs::write(workdir.join("step1.txt"), "step1").expect("write step1");
        } else if input.prompt_or_command.contains("step2") {
            self.step2.fetch_add(1, Ordering::SeqCst);
            std::fs::write(workdir.join("step2.txt"), "step2").expect("write step2");
        } else {
            self.step1.fetch_add(1, Ordering::SeqCst);
            std::fs::write(workdir.join("once.txt"), "once").expect("write once");
        }
        Ok(EngineOutput {
            stdout_content: "ok".into(),
            exit_code: 0,
            execution_duration_ms: 1,
            engine_used: EngineKind::Mock,
            session_id: None,
        })
    }

    fn engine_kind(&self) -> EngineKind {
        EngineKind::Mock
    }
}

async fn wait_terminal(
    service: &TaskService,
    id: &agent_domain::TaskId,
) -> agent_domain::TaskResult {
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            if let Some(result) = service.get_result(id).await.expect("read result") {
                if matches!(
                    result.status,
                    TaskStatus::Completed | TaskStatus::Failed { .. } | TaskStatus::Canceled { .. }
                ) {
                    return result;
                }
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .expect("task reaches a terminal status")
}

/// The on-disk state a kill -9 would leave: step 1 completed, step 2 in flight.
/// A new store connection must refuse to re-run step 1 and must run step 2 once.
#[tokio::test]
async fn reopen_after_inflight_checkpoint_resumes_without_rerunning_completed_step() {
    let ws = unique_temp_dir();
    let task_id = {
        let store = SqliteTaskStore::new(&ws).expect("open store");
        let mut task = Task::new(
            "Interrupted pipeline",
            "Finish the step that was in flight",
            Priority::High,
        );
        let mut step1 = SubTask::new("ST-1", "Step 1", "run step1", "file: step1.txt");
        step1.status = TaskStatus::Completed;
        step1.output_excerpt = Some("step1 already done".into());
        step1.verification_spec = Some(VerificationSpec::FileExists {
            path: "step1.txt".into(),
            min_bytes: None,
        });
        let mut step2 = SubTask::new("ST-2", "Step 2", "run step2", "file: step2.txt");
        step2.status = TaskStatus::Executing;
        step2.verification_spec = Some(VerificationSpec::FileExists {
            path: "step2.txt".into(),
            min_bytes: None,
        });
        task.subtasks = vec![step1, step2];
        task.status = TaskStatus::Executing;
        let task_id = task.id.clone();
        store.save_task(&task).await.expect("save killed task");
        store
            .save_checkpoint(&task_id, &task.subtasks)
            .await
            .expect("save in-flight checkpoint");
        drop(store);
        task_id
    };

    let store = Arc::new(SqliteTaskStore::new(&ws).expect("reopen store"));
    let service =
        Arc::new(TaskService::new(store.clone(), &ws, 2, None, None).with_auto_approve(true));
    service
        .recover_after_restart()
        .await
        .expect("recover interrupted task");
    let recovered = service
        .get_task(&task_id)
        .await
        .expect("read recovered task")
        .expect("task still stored");
    assert!(
        matches!(recovered.status, TaskStatus::WaitingApproval { .. }),
        "in-flight work stays blocked until an operator resumes it, got {:?}",
        recovered.status
    );
    let recovered_events = service
        .task_events_after(0, Some(&task_id.0), 20)
        .await
        .expect("read durable events");
    assert_eq!(
        recovered_events
            .iter()
            .filter(|event| event.event_type == "task.recovered")
            .count(),
        1
    );

    let step1 = Arc::new(AtomicUsize::new(0));
    let step2 = Arc::new(AtomicUsize::new(0));
    let resumed = service
        .resume_task_from_checkpoint(
            &task_id,
            Arc::new(CountingEngine {
                step1: Arc::clone(&step1),
                step2: Arc::clone(&step2),
            }),
        )
        .await
        .expect("resume");
    assert!(resumed);

    let result = wait_terminal(&service, &task_id).await;
    assert_eq!(result.status, TaskStatus::Completed);
    assert_eq!(
        step1.load(Ordering::SeqCst),
        0,
        "the completed step must not run again after restart"
    );
    assert_eq!(step2.load(Ordering::SeqCst), 1);

    drop(service);
    drop(store);
    let _ = std::fs::remove_dir_all(ws);
}

#[tokio::test]
async fn duplicate_idempotency_key_does_not_create_another_task_or_event() {
    let ws = unique_temp_dir();
    let store = Arc::new(SqliteTaskStore::new(&ws).expect("open store"));
    let service = TaskService::new(store.clone(), &ws, 1, None, None);

    let created = service
        .submit_task_idempotent("title", "goal", Priority::Normal, "mock", "request-7")
        .await
        .expect("first submit");
    let created_id = match created {
        agent_runtime::IdempotentSubmission::Created(id) => id,
        other => panic!("expected a new task, got {other:?}"),
    };
    let replayed = service
        .submit_task_idempotent("title", "goal", Priority::Normal, "mock", "request-7")
        .await
        .expect("duplicate submit");
    assert_eq!(
        replayed,
        agent_runtime::IdempotentSubmission::Existing(created_id.clone())
    );
    let conflict = service
        .submit_task_idempotent("title", "other goal", Priority::Normal, "mock", "request-7")
        .await
        .expect("conflicting submit");
    assert_eq!(conflict, agent_runtime::IdempotentSubmission::Conflict);

    let events = store
        .task_events_after(0, None, 20)
        .await
        .expect("events after submit");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event_type, "task.submitted");
    assert_eq!(
        events[0].payload["task_id"].as_str(),
        Some(created_id.0.as_str())
    );
    assert_eq!(store.list_tasks(10, 0).await.expect("list").len(), 1);

    drop(service);
    drop(store);
    let reopened = SqliteTaskStore::new(&ws).expect("reopen after submit");
    let events = reopened
        .task_events_after(0, None, 20)
        .await
        .expect("events after reopen");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event_type, "task.submitted");
    drop(reopened);
    let _ = std::fs::remove_dir_all(ws);
}

#[tokio::test]
async fn duplicate_dispatch_claims_the_task_once() {
    let ws = unique_temp_dir();
    let store = Arc::new(SqliteTaskStore::new(&ws).expect("open store"));
    let service =
        Arc::new(TaskService::new(store.clone(), &ws, 2, None, None).with_auto_approve(true));

    let mut task = Task::new("once", "run one step", Priority::Normal);
    let mut step = SubTask::new("ST-1", "Only step", "run step2", "file: step2.txt");
    step.verification_spec = Some(VerificationSpec::FileExists {
        path: "step2.txt".into(),
        min_bytes: None,
    });
    task.subtasks = vec![step];
    let task_id = task.id.clone();
    store.save_task(&task).await.expect("save queued task");

    let hits = Arc::new(AtomicUsize::new(0));
    let engine = Arc::new(CountingEngine {
        step1: Arc::new(AtomicUsize::new(0)),
        step2: Arc::clone(&hits),
    });
    service.dispatch(task_id.clone(), engine.clone());
    service.dispatch(task_id.clone(), engine);

    let result = wait_terminal(&service, &task_id).await;
    assert_eq!(result.status, TaskStatus::Completed);
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "a second dispatch must not execute the claimed task again"
    );

    let claims = service
        .task_events_after(0, Some(&task_id.0), 20)
        .await
        .expect("claim events");
    assert_eq!(
        claims
            .iter()
            .filter(|event| event.event_type == "task.claimed")
            .count(),
        1
    );

    drop(service);
    drop(store);
    let _ = std::fs::remove_dir_all(ws);
}
