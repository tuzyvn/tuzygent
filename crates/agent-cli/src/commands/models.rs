use agent_engine::config::EnginesConfig;
use agent_engine::discover_models;
use std::path::{Path, PathBuf};

pub async fn handle(
    workspace: String,
    engines_config: Option<PathBuf>,
    engine: Option<String>,
    json: bool,
) -> anyhow::Result<()> {
    let config = match engines_config {
        Some(path) => EnginesConfig::load_with_file(&path).map_err(anyhow::Error::msg)?,
        None => EnginesConfig::load_hierarchical(Some(Path::new(&workspace))),
    };
    print_models(&config, engine.as_deref(), json).await
}

pub async fn print_models(
    config: &EnginesConfig,
    engine_filter: Option<&str>,
    json_output: bool,
) -> anyhow::Result<()> {
    let reports = discover_models(config, engine_filter).await;
    if json_output {
        println!("{}", serde_json::to_string_pretty(&reports)?);
        return Ok(());
    }

    println!(
        "\n🧠 Supported & Configured Models ({} engines):",
        reports.len()
    );
    for report in reports {
        let configured = report.configured_model.as_deref().unwrap_or("none");
        println!(
            "\n  • [{}] (kind: {}, configured: {})",
            report.engine, report.kind, configured
        );
        if report.models.is_empty() {
            println!("      (no pre-listed models)");
        } else {
            for model in &report.models {
                let default_tag = if model.is_default { " [default]" } else { "" };
                let label = model
                    .display_name
                    .as_deref()
                    .map(|d| format!(" — {d}"))
                    .unwrap_or_default();
                println!(
                    "      - {}{}{} ({})",
                    model.id, label, default_tag, model.source
                );
            }
        }
        for note in &report.notes {
            println!("      ℹ {note}");
        }
    }
    Ok(())
}
