//! Chạy một mục tiêu OODA trên workspace của dự án khác, dùng cấu hình `tuzygent.toml`
//! của chính workspace đó (engine, sandbox, timeout).
//!
//! ```bash
//! cargo run -p agent-core --example run_goal -- /path/to/project "Chạy test và sửa lỗi đầu tiên"
//! ```

use agent_core::prelude::*;
use std::path::Path;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let workspace = args.next().unwrap_or_else(|| ".".to_string());
    let goal = args
        .next()
        .unwrap_or_else(|| "Tóm tắt cấu trúc dự án trong 3 câu".to_string());

    // Gộp mặc định trong code, ~/.tuzygent/engines.toml và tuzygent.toml của workspace.
    let config = EnginesConfig::load_hierarchical(Some(Path::new(&workspace)));
    let engine_name = config.defaults.engine.clone();
    let engine = agent_core::engine::configured_engine(&config, &engine_name, None)?;

    // Sandbox lấy từ [defaults] sandbox_driver. Driver `host` chỉ chạy khi workspace
    // đặt [security] allow_host_sandbox = true.
    let sandbox = SandboxConfig::from_engines_config(&config)?;
    sandbox.ensure_host_execution_allowed()?;

    let mut task = Task::new(&goal, &goal, Priority::Normal);
    task.assigned_agent = Some(AgentId::from_str("embedded-agent"));

    let ooda = AutonomousOodaLoop::new(
        engine,
        GuardrailPolicy::default_enterprise(),
        ScratchpadManager::for_task(&workspace, &task.id.0),
        DurableMemoryStore::new(&workspace),
        &workspace,
    )
    .with_timeout_seconds(config.defaults.timeout_seconds)
    .with_max_parallel_subtasks(config.defaults.max_parallel_subtasks)
    .with_sandbox_config(sandbox);

    let status = ooda.run_goal(&mut task).await.map_err(anyhow::Error::msg)?;
    println!("engine: {engine_name}");
    println!("task:   {}", task.id);
    println!("status: {status:?}");
    for subtask in &task.subtasks {
        println!("  - {} [{:?}]", subtask.title, subtask.status);
    }
    Ok(())
}
