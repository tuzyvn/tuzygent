use clap::Parser;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt::init();

    let cli = match agent_cli::Cli::try_parse() {
        Ok(c) => c,
        Err(err) => {
            err.exit();
        }
    };

    // `run` controls its own reruns (`--max-retries`) and exit codes.
    if let Some(args) = agent_cli::commands::run::RunArgs::from_command(&cli.command) {
        if let Err(err) = cli.validate() {
            eprintln!("Error: {err}");
            std::process::exit(agent_cli::cli::exit_codes::USAGE_ERROR);
        }
        let code = agent_cli::commands::run::run_with_retries(args).await;
        std::process::exit(code);
    }

    let mut runner = agent_cli::ResilientCliRunner::default();
    runner
        .run_command_resilient(cli)
        .await
        .map_err(|e| anyhow::anyhow!(e))
}
