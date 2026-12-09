use agent_domain::{GuardrailPolicy, Priority, SubTask, Task, TaskStatus};
use agent_engine::{ComputeEngine, EngineError, EngineInput, EngineKind, EngineOutput};
use agent_memory::{DurableMemoryStore, ScratchpadManager};
use agent_runtime::AutonomousOodaLoop;
use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn unique_temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tuzygent_parallel_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Writes `<prompt>.out` after a short delay and records how many calls overlap.
#[derive(Default)]
struct OverlapEngine {
    in_flight: AtomicUsize,
    max_in_flight: AtomicUsize,
    log: Mutex<Vec<String>>,
}

#[async_trait]
impl ComputeEngine for OverlapEngine {
    async fn execute(&self, input: &EngineInput) -> Result<EngineOutput, EngineError> {
        let now = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_in_flight.fetch_max(now, Ordering::SeqCst);
        self.log
            .lock()
            .unwrap()
            .push(format!("start {}", input.prompt_or_command));
        tokio::time::sleep(Duration::from_millis(200)).await;
        std::fs::write(
            Path::new(&input.working_dir).join(format!("{}.out", input.prompt_or_command)),
            "ok",
        )
        .unwrap();
        self.log
            .lock()
            .unwrap()
            .push(format!("end {}", input.prompt_or_command));
        self.in_flight.fetch_sub(1, Ordering::SeqCst);
        Ok(EngineOutput {
            stdout_content: format!("{} done", input.prompt_or_command),
            exit_code: 0,
            execution_duration_ms: 200,
            engine_used: EngineKind::Mock,
            session_id: None,
        })
    }

    fn engine_kind(&self) -> EngineKind {
        EngineKind::Mock
    }
}

fn step(id: &str, depends_on: Option<&[&str]>) -> SubTask {
    let mut subtask = SubTask::new(id, id, id, &format!("file: {id}.out"));
    subtask.depends_on = depends_on.map(|ids| ids.iter().map(|id| id.to_string()).collect());
    subtask
}

async fn run(subtasks: Vec<SubTask>, max_parallel: Option<usize>) -> (Task, Arc<OverlapEngine>) {
    let ws = unique_temp_dir();
    let engine = Arc::new(OverlapEngine::default());
    let mut ooda = AutonomousOodaLoop::new(
        engine.clone(),
        GuardrailPolicy::default_enterprise(),
        ScratchpadManager::new(&ws),
        DurableMemoryStore::new(&ws),
        ws.to_str().unwrap(),
    );
    if let Some(limit) = max_parallel {
        ooda = ooda.with_max_parallel_subtasks(limit);
    }
    let mut task = Task::new("parallel", "independent steps", Priority::Normal);
    task.subtasks = subtasks;
    let status = ooda.run_goal(&mut task).await.unwrap();
    assert_eq!(
        status,
        TaskStatus::Completed,
        "subtasks: {:?}",
        task.subtasks
    );
    let _ = std::fs::remove_dir_all(ws);
    (task, engine)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn independent_subtasks_overlap_and_dependents_wait_for_them() {
    let (task, engine) = run(
        vec![
            step("a", Some(&[])),
            step("b", Some(&[])),
            step("c", Some(&["a", "b"])),
        ],
        None,
    )
    .await;

    assert_eq!(engine.max_in_flight.load(Ordering::SeqCst), 2);
    let log = engine.log.lock().unwrap().clone();
    let start_c = log.iter().position(|entry| entry == "start c").unwrap();
    for dependency in ["end a", "end b"] {
        let end = log.iter().position(|entry| entry == dependency).unwrap();
        assert!(end < start_c, "c started before its dependencies: {log:?}");
    }
    assert!(task
        .subtasks
        .iter()
        .all(|subtask| subtask.status == TaskStatus::Completed));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn subtasks_without_depends_on_keep_running_in_order() {
    let (_, engine) = run(vec![step("a", None), step("b", None)], None).await;
    assert_eq!(engine.max_in_flight.load(Ordering::SeqCst), 1);
    let log = engine.log.lock().unwrap().clone();
    assert_eq!(log, ["start a", "end a", "start b", "end b"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn parallel_limit_of_one_runs_independent_subtasks_in_order() {
    let (_, engine) = run(vec![step("a", Some(&[])), step("b", Some(&[]))], Some(1)).await;
    assert_eq!(engine.max_in_flight.load(Ordering::SeqCst), 1);
}
