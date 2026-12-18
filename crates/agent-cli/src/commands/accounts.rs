use std::path::PathBuf;

use agent_engine::{
    build_login_command, build_logout_command, AccountProvider, AccountsRegistry,
    ProviderAccountsSnapshot,
};

use crate::cli::AccountAction;

pub async fn handle(action: AccountAction) -> anyhow::Result<()> {
    match action {
        AccountAction::List {
            provider,
            probe,
            json,
        } => handle_list(provider.as_deref(), probe, json).await,
        AccountAction::Add {
            provider,
            name,
            dir,
            label,
            activate,
        } => handle_add(&provider, &name, dir, label, activate),
        AccountAction::Use { provider, name } => handle_use(&provider, &name),
        AccountAction::Login {
            provider,
            name,
            device_auth,
            email,
            sso,
        } => handle_login(&provider, name.as_deref(), device_auth, email.as_deref(), sso),
        AccountAction::Logout { provider, name } => handle_logout(&provider, name.as_deref()),
        AccountAction::Status { provider, json } => {
            handle_list(provider.as_deref(), true, json).await
        }
        AccountAction::Remove {
            provider,
            name,
            purge,
        } => handle_remove(&provider, &name, purge),
    }
}

fn parse_provider_list(filter: Option<&str>) -> anyhow::Result<Vec<AccountProvider>> {
    match filter.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => Ok(vec![AccountProvider::parse(raw).map_err(anyhow::Error::msg)?]),
        None => Ok(AccountProvider::ALL.to_vec()),
    }
}

async fn handle_list(
    provider_filter: Option<&str>,
    probe: bool,
    json_output: bool,
) -> anyhow::Result<()> {
    let providers = parse_provider_list(provider_filter)?;
    let registry = AccountsRegistry::load_default();
    let mut snapshots: Vec<ProviderAccountsSnapshot> = Vec::with_capacity(providers.len());
    for provider in providers {
        snapshots.push(registry.snapshot_provider_async(provider, probe, None).await);
    }

    if json_output {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({ "providers": snapshots }))?
        );
        return Ok(());
    }

    for snap in &snapshots {
        println!("Provider: {}", snap.provider);
        println!(
            "  Active: {}",
            snap.active.as_deref().unwrap_or("(system default)")
        );
        if let Some(ref def_dir) = snap.default_dir {
            println!("  Default dir: {def_dir}");
        }
        if snap.accounts.is_empty() {
            println!("  Accounts: (none configured)");
        } else {
            for acc in &snap.accounts {
                let marker = if acc.is_active { "*" } else { " " };
                let cred_state = if acc.has_local_credentials {
                    "credentials-ready"
                } else {
                    "not-logged-in"
                };
                let label = acc
                    .label
                    .as_deref()
                    .map(|l| format!(" \"{l}\""))
                    .unwrap_or_default();
                let mut extra = vec![cred_state.to_string()];
                if let Some(ref email) = acc.email {
                    extra.push(email.clone());
                }
                if let Some(ref status) = acc.cli_status {
                    if !status.is_empty() {
                        extra.push(status.clone());
                    }
                }
                println!(
                    "  {marker} {}{} -> {} [{}]",
                    acc.name,
                    label,
                    acc.config_dir,
                    extra.join(" | ")
                );
            }
        }
    }
    Ok(())
}

fn handle_add(
    provider_raw: &str,
    name: &str,
    dir: Option<PathBuf>,
    label: Option<String>,
    activate: bool,
) -> anyhow::Result<()> {
    let provider = AccountProvider::parse(provider_raw).map_err(anyhow::Error::msg)?;
    let mut registry = AccountsRegistry::load_default();
    let profile = registry
        .add_account(provider, name, dir, label, activate)
        .map_err(anyhow::Error::msg)?;
    let reg_path = registry.save_default().map_err(anyhow::Error::msg)?;
    let canonical_name = agent_engine::validate_account_name(name).map_err(anyhow::Error::msg)?;
    println!(
        "Added {provider} account '{canonical_name}' -> {} (saved to {})",
        profile.config_dir,
        reg_path.display()
    );
    if activate {
        println!("Active {provider} account set to '{canonical_name}'.");
    } else {
        println!(
            "Next: run `agent-ctl accounts login {provider} {canonical_name}` to sign in, or `agent-ctl accounts use {provider} {canonical_name}` to activate."
        );
    }
    Ok(())
}

fn handle_use(provider_raw: &str, name: &str) -> anyhow::Result<()> {
    let provider = AccountProvider::parse(provider_raw).map_err(anyhow::Error::msg)?;
    let mut registry = AccountsRegistry::load_default();
    registry
        .set_active(provider, Some(name))
        .map_err(anyhow::Error::msg)?;
    registry.save_default().map_err(anyhow::Error::msg)?;
    if name.trim().eq_ignore_ascii_case("default") {
        println!("Cleared active {provider} account override (using system default).");
    } else {
        println!("Switched active {provider} account to '{}'.", name.trim());
    }
    Ok(())
}

fn handle_login(
    provider_raw: &str,
    name: Option<&str>,
    device_auth: bool,
    email: Option<&str>,
    sso: bool,
) -> anyhow::Result<()> {
    let provider = AccountProvider::parse(provider_raw).map_err(anyhow::Error::msg)?;
    let registry = AccountsRegistry::load_default();
    let resolved = registry
        .resolve(provider, name)
        .map_err(anyhow::Error::msg)?;
    let (account_label, dir) = match resolved {
        Some(acc) => (acc.name, acc.config_dir),
        None => {
            let def = provider.default_host_dir().ok_or_else(|| {
                anyhow::anyhow!("Cannot determine default directory for {provider}")
            })?;
            ("default".to_string(), def)
        }
    };
    println!(
        "Signing in to {provider} account '{account_label}' ({})...",
        dir.display()
    );
    let mut cmd = build_login_command(provider, &dir, None, device_auth, email, sso);
    let status = cmd.status()?;
    if !status.success() {
        anyhow::bail!("Login command exited with status {status}");
    }
    Ok(())
}

fn handle_logout(provider_raw: &str, name: Option<&str>) -> anyhow::Result<()> {
    let provider = AccountProvider::parse(provider_raw).map_err(anyhow::Error::msg)?;
    let registry = AccountsRegistry::load_default();
    let resolved = registry
        .resolve(provider, name)
        .map_err(anyhow::Error::msg)?;
    let (account_label, dir) = match resolved {
        Some(acc) => (acc.name, acc.config_dir),
        None => {
            let def = provider.default_host_dir().ok_or_else(|| {
                anyhow::anyhow!("Cannot determine default directory for {provider}")
            })?;
            ("default".to_string(), def)
        }
    };
    println!(
        "Logging out {provider} account '{account_label}' ({})...",
        dir.display()
    );
    let mut cmd = build_logout_command(provider, &dir, None);
    let status = cmd.status()?;
    if !status.success() {
        anyhow::bail!("Logout command exited with status {status}");
    }
    Ok(())
}

fn handle_remove(provider_raw: &str, name: &str, purge: bool) -> anyhow::Result<()> {
    let provider = AccountProvider::parse(provider_raw).map_err(anyhow::Error::msg)?;
    let mut registry = AccountsRegistry::load_default();
    let removed = registry
        .remove_account(provider, name, purge)
        .map_err(anyhow::Error::msg)?;
    registry.save_default().map_err(anyhow::Error::msg)?;
    println!(
        "Removed {provider} account '{}' ({}){}.",
        name.trim(),
        removed.config_dir,
        if purge { " and purged directory" } else { "" }
    );
    Ok(())
}
