use agent_engine::config::EnginesConfig;
use agent_engine::{EngineInput, EngineRouter};
use agent_runtime::SandboxConfig;
use std::path::{Path, PathBuf};
use std::time::Instant;

pub async fn handle(
    workspace: String,
    test: Option<String>,
    model: Option<String>,
    show_models: bool,
    engines_config: Option<PathBuf>,
    account: Option<String>,
) -> anyhow::Result<()> {
    let config = match engines_config {
        Some(path) => EnginesConfig::load_with_file(&path).map_err(anyhow::Error::msg)?,
        None => EnginesConfig::load_hierarchical(Some(Path::new(&workspace))),
    };
    let detected_driver = SandboxConfig::detect_best_driver();

    println!("============================================================");
    println!("🛠️  TUZYGENT OS AI CORE ENGINES & SANDBOX CONFIGURATION");
    println!("============================================================");
    println!("📌 Default Engine:        {}", config.defaults.engine);
    println!(
        "⏱️  Default Timeout:       {}s",
        config.defaults.timeout_seconds
    );
    println!(
        "🛡️  Configured Sandbox:   {}",
        config.defaults.sandbox_driver
    );
    println!("🔍 Detected OS Sandbox:   {}", detected_driver);
    println!("\n📦 Registered Engines ({}):", config.engines.len());
    for (id, eng) in &config.engines {
        println!("  • [{}] (kind: {})", id, eng.kind);
        if let Some(ref bin) = eng.binary_path {
            println!("      Binary: {}", bin);
        }
        println!("      Args:   {:?}", eng.args);
        if let Some(ref m) = eng.model {
            println!("      Model:  {}", m);
        }
        if let Some(ref fb) = eng.interactive_fallback {
            println!("      Interactive Fallback: {}", fb);
        }
    }

    println!("\n🔐 Allowed Credential Passthrough:");
    for cred in &config.security.mount_credentials {
        let scope: Vec<String> = [
            agent_engine::EngineKind::ClaudeCode,
            agent_engine::EngineKind::Codex,
            agent_engine::EngineKind::Antigravity,
        ]
        .iter()
        .filter(|kind| agent_engine::policy::mount_applies_to(cred, Some(kind)))
        .map(ToString::to_string)
        .collect();
        let scope = if agent_engine::policy::mount_applies_to(cred, None) {
            "all engines".to_string()
        } else if scope.is_empty() {
            cred.engines.join(", ")
        } else {
            scope.join(", ")
        };
        println!(
            "  • {} -> {} (ro: {}, engines: {})",
            cred.source, cred.target, cred.readonly, scope
        );
    }
    println!("  Env Whitelist: {:?}", config.security.allowed_env_vars);

    let accounts = agent_engine::AccountsRegistry::load_default();
    println!("\n👤 Subscription Accounts:");
    for provider in agent_engine::AccountProvider::ALL {
        let snap = accounts.snapshot_provider(provider);
        println!(
            "  • {}: active={}, registered={}",
            snap.provider,
            snap.active.as_deref().unwrap_or("(system default)"),
            snap.accounts.len()
        );
    }

    if show_models {
        crate::commands::models::print_models(&config, None, false).await?;
    }

    if let Some(target_engine) = test {
        println!("\n🧪 Testing execution on engine [{}]...", target_engine);
        let test_input = EngineInput {
            prompt_or_command: "Respond with 'Hello from Tuzygent OS AI Core' in one line"
                .to_string(),
            system_context: String::new(),
            working_dir: workspace.clone(),
            timeout_seconds: 15,
            on_stream_chunk: None,
            command_sandbox: None,
            on_event: None,
            temperature: None,
            max_tokens: None,
            max_output_bytes: None,
        };

        let start = Instant::now();
        let outcome = if model.is_some() || account.is_some() {
            let engine = agent_engine::configured_engine_with_account(
                &config,
                &target_engine,
                model.as_deref(),
                account.as_deref(),
            )
            .map_err(|e| anyhow::anyhow!(e.to_string()))?;
            engine.execute(&test_input).await
        } else {
            let router = EngineRouter::from_config(&config);
            router
                .dispatch_by_name(Some(&target_engine), &test_input)
                .await
        };
        match outcome {
            Ok(out) => {
                if out.exit_code != 0 {
                    return Err(anyhow::anyhow!(
                        "Engine [{}] returned code {} after {}ms: {}",
                        target_engine,
                        out.exit_code,
                        out.execution_duration_ms,
                        out.stdout_content.trim()
                    ));
                }
                println!(
                    "  ✅ Success in {}ms (exit code: {})",
                    out.execution_duration_ms, out.exit_code
                );
                println!("  📄 Output:\n{}", out.stdout_content.trim());
            }
            Err(e) => {
                return Err(anyhow::anyhow!(
                    "Engine [{}] test failed in {}ms: {}",
                    target_engine,
                    start.elapsed().as_millis(),
                    e
                ));
            }
        }
    }
    println!("============================================================");

    Ok(())
}
