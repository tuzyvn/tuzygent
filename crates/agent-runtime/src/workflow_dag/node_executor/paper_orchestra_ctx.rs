use serde_json::Value;
use std::collections::HashMap;

use crate::workflow_dag::contract::parse_json_object_from_text;
use crate::workflow_dag::types::{WorkflowDefinition, WorkflowNode};
use agent_domain::{CandidateReference, EvidenceItem, EvidenceRegistry, VerificationMatchPolicy};

pub(super) fn extract_artifact_text(
    workflow: &WorkflowDefinition,
    node: &WorkflowNode,
    current_id: &str,
    context_state: &HashMap<String, Value>,
) -> Option<String> {
    if let Some(src_id) = node
        .data
        .source_node
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return context_state.get(src_id).and_then(extract_text_from_value);
    }

    let preds: Vec<&str> = workflow
        .edges
        .iter()
        .filter(|e| e.target == current_id)
        .map(|e| e.source.as_str())
        .collect();

    for pred_id in preds.iter().rev() {
        if let Some(text) = context_state.get(*pred_id).and_then(extract_text_from_value) {
            return Some(text);
        }
    }

    context_state
        .get("trigger_payload")
        .and_then(extract_text_from_value)
        .or_else(|| {
            context_state
                .get("trigger")
                .and_then(extract_text_from_value)
        })
}

fn extract_text_from_value(val: &Value) -> Option<String> {
    match val {
        Value::String(s) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        Value::Object(map) => {
            for key in ["artifact", "stdout", "text", "content", "operator_synthesis"] {
                if let Some(s) = map.get(key).and_then(Value::as_str) {
                    let trimmed = s.trim();
                    if !trimmed.is_empty() {
                        return Some(trimmed.to_string());
                    }
                }
            }
            None
        }
        _ => None,
    }
}

pub(super) fn resolve_evidence_registry(
    node: &WorkflowNode,
    context_state: &HashMap<String, Value>,
) -> Result<Option<EvidenceRegistry>, String> {
    if let Some(reg_node) = node
        .data
        .registry_node
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let Some(val) = context_state.get(reg_node) else {
            return Err(format!(
                "Referenced registry_node '{reg_node}' was not found in context_state"
            ));
        };
        return parse_registry_from_value(val).map(Some).ok_or_else(|| {
            format!("Output of registry_node '{reg_node}' did not contain a valid EvidenceRegistry or catalog/candidates")
        });
    }

    if let Some(reg) = context_state
        .get("evidence_registry")
        .and_then(parse_registry_from_value)
    {
        return Ok(Some(reg));
    }
    if let Some(reg) = context_state
        .get("trigger_payload")
        .and_then(parse_registry_from_value)
    {
        return Ok(Some(reg));
    }
    if let Some(reg) = context_state
        .get("trigger")
        .and_then(parse_registry_from_value)
    {
        return Ok(Some(reg));
    }
    Ok(None)
}

fn parse_registry_from_value(val: &Value) -> Option<EvidenceRegistry> {
    if let Some(inner) = val.get("evidence_registry") {
        if let Ok(reg) = serde_json::from_value::<EvidenceRegistry>(inner.clone()) {
            return Some(reg);
        }
    }
    if val.get("entries").is_some() {
        if let Ok(reg) = serde_json::from_value::<EvidenceRegistry>(val.clone()) {
            return Some(reg);
        }
    }
    if let (Some(catalog_val), Some(cand_val)) = (val.get("catalog"), val.get("candidates")) {
        if let (Ok(catalog), Ok(candidates)) = (
            serde_json::from_value::<Vec<EvidenceItem>>(catalog_val.clone()),
            serde_json::from_value::<Vec<CandidateReference>>(cand_val.clone()),
        ) {
            let policy = val
                .get("match_policy")
                .and_then(|p| serde_json::from_value::<VerificationMatchPolicy>(p.clone()).ok())
                .unwrap_or_default();
            let (reg, _) = EvidenceRegistry::verify_candidates(&candidates, &catalog, &policy);
            return Some(reg);
        }
    }
    if let Some(parsed) = val.get("parsed_json").or_else(|| val.get("data")) {
        if let Some(reg) = parse_registry_from_value(parsed) {
            return Some(reg);
        }
    }
    if let Some(stdout) = val.get("stdout").and_then(Value::as_str) {
        if let Ok(parsed) = parse_json_object_from_text(stdout) {
            return parse_registry_from_value(&parsed);
        }
    }
    None
}
