use crate::backend::mcp_helper::build_desktop_mcp_gateway;
use crate::messages::BackendEvent;
use crate::model::{GuardrailCheckResult, PersonaEntry};
use agent_domain::{
    holds_credential, redact_secrets_in_text, wrap_with_provenance, GuardrailPolicy,
    ProvenanceAuthority,
};
use agent_memory::PersonaLoader;
use std::path::Path;

pub async fn refresh_personas(workspace: &Path) -> BackendEvent {
    let personas_dir = workspace.join("personas");
    let mut entries = Vec::new();
    if let Ok(mut rd) = tokio::fs::read_dir(&personas_dir).await {
        while let Ok(Some(entry)) = rd.next_entry().await {
            if entry.path().is_dir() {
                if let Ok(profile) = PersonaLoader::load_from_dir(entry.path()).await {
                    let voice_summary = profile
                        .soul
                        .voice_profile
                        .as_ref()
                        .map(|v| format!("{:?} ({}, {})", v.engine, v.voice_id, v.language))
                        .unwrap_or_else(|| "Không cấu hình".to_string());
                    entries.push(PersonaEntry {
                        folder: entry.file_name().to_string_lossy().into_owned(),
                        id: profile.identity.id.0.clone(),
                        name: profile.identity.name.clone(),
                        title: profile.role.title.clone(),
                        domain: profile.role.primary_domain.clone(),
                        autonomy: format!("{:?}", profile.identity.autonomy_level),
                        voice_summary,
                        capabilities: profile.role.capabilities.clone(),
                        system_prompt: profile.build_system_prompt(),
                    });
                }
            }
        }
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    BackendEvent::PersonasLoaded(entries)
}

pub fn run_guardrail_check(
    command: &str,
    text_to_redact: &str,
    who: &str,
    what: &str,
    authority: &str,
) -> BackendEvent {
    let policy = GuardrailPolicy::default_enterprise();
    let (command_allowed, command_message) = match policy.check_command_safety(command) {
        Ok(()) => (true, "An toàn (Pass Enterprise Guardrail)".to_string()),
        Err(e) => (false, format!("Bị chặn: {e}")),
    };
    let auth = match authority.to_lowercase().as_str() {
        "own_request" => ProvenanceAuthority::OwnRequest,
        "on_behalf" => ProvenanceAuthority::OnBehalf,
        _ => ProvenanceAuthority::InformationOnly,
    };
    let redacted_text = redact_secrets_in_text(text_to_redact);
    let has_cred = holds_credential(text_to_redact);
    let provenance_wrapped = wrap_with_provenance(who, what, auth, None, &redacted_text);
    BackendEvent::GuardrailChecked(GuardrailCheckResult {
        command_allowed,
        command_message,
        redacted_text,
        holds_credential: has_cred,
        provenance_wrapped,
    })
}

pub fn handle_mcp_raw(workspace: &Path, json_rpc: &str) -> BackendEvent {
    let mut gateway = build_desktop_mcp_gateway(workspace);
    let resp = gateway.handle_jsonrpc_str(json_rpc);
    let tools_list = gateway
        .list_enabled_tools()
        .into_iter()
        .map(|t| format!("{} — {}", t.name, t.description))
        .collect();
    let response_json = serde_json::to_string_pretty(&resp).unwrap_or_else(|e| format!("Serialize error: {e}"));
    BackendEvent::McpResult { response_json, tools_list }
}
