#![forbid(unsafe_code)]
#![warn(clippy::all)]

use agent_desktop::app::TuzygentDesktopApp;
use agent_desktop::model::{ConnectionMode, DaemonConfig};
use agent_desktop::prefs::resolve_startup_workspace;
use clap::{Parser, ValueEnum};
use eframe::egui;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliMode {
    Local,
    Daemon,
}

#[derive(Parser, Debug)]
#[command(name = "tuzygent-desktop", about = "Tuzygent Pure-Rust Desktop Control Center")]
struct Cli {
    #[arg(short, long)]
    workspace: Option<PathBuf>,

    #[arg(short, long, value_enum, default_value_t = CliMode::Local)]
    mode: CliMode,

    #[arg(long, default_value = "http://127.0.0.1:8080")]
    server_url: String,

    #[arg(long, env = "TUZYGENT_API_TOKEN", default_value = "", hide_env_values = true)]
    api_token: String,
}

fn main() -> eframe::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let cli = Cli::parse();
    let workspace = resolve_startup_workspace(cli.workspace);
    let mode = match cli.mode {
        CliMode::Local => ConnectionMode::Local,
        CliMode::Daemon => ConnectionMode::Daemon,
    };
    let daemon = DaemonConfig {
        base_url: cli.server_url,
        api_token: cli.api_token,
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("tuzygent-desktop")
            .with_title("Tuzygent Desktop Control Center")
            .with_inner_size([1440.0, 920.0])
            .with_min_inner_size([980.0, 680.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Tuzygent Desktop",
        options,
        Box::new(move |cc| Ok(Box::new(TuzygentDesktopApp::new(cc, workspace, mode, daemon)))),
    )
}
