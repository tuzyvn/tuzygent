use serde_json::Value;

use super::node_executor::NodeExecutionOutcome;
use super::types::{WorkflowNode, WorkflowPortType};

/// Enforce declared `JsonObject { required_keys }` output contract at runtime after node completion.
pub fn enforce_runtime_output_contract(
    node: &WorkflowNode,
    outcome: &mut NodeExecutionOutcome,
) -> Result<(), String> {
    if outcome.status != "completed" {
        return Ok(());
    }
    let Some(WorkflowPortType::JsonObject { required_keys }) = node.data.output_contract.as_ref()
    else {
        return Ok(());
    };
    if required_keys.is_empty() {
        return Ok(());
    }

    if let Some(obj) = outcome.node_output.as_object() {
        if has_all_keys(obj, required_keys) {
            return Ok(());
        }
        if let Some(inner) = obj
            .get("parsed_json")
            .or_else(|| obj.get("data"))
            .and_then(Value::as_object)
        {
            if has_all_keys(inner, required_keys) {
                return Ok(());
            }
        }
        if let Some(stdout) = obj.get("stdout").and_then(Value::as_str) {
            match parse_json_object_from_text(stdout) {
                Ok(parsed) => {
                    if let Some(parsed_obj) = parsed.as_object() {
                        let missing = missing_keys(parsed_obj, required_keys);
                        if missing.is_empty() {
                            if let Some(out_map) = outcome.node_output.as_object_mut() {
                                out_map.insert("parsed_json".to_string(), parsed);
                            }
                            return Ok(());
                        }
                        return fail_contract(
                            node,
                            outcome,
                            format!("missing required keys [{}]", missing.join(", ")),
                        );
                    }
                    return fail_contract(
                        node,
                        outcome,
                        "parsed stdout JSON is not an object".to_string(),
                    );
                }
                Err(parse_err) => {
                    return fail_contract(node, outcome, parse_err);
                }
            }
        }
        let missing = missing_keys(obj, required_keys);
        return fail_contract(
            node,
            outcome,
            format!("missing required keys [{}]", missing.join(", ")),
        );
    }

    fail_contract(
        node,
        outcome,
        "node output is not a JSON object matching output_contract".to_string(),
    )
}

fn has_all_keys(obj: &serde_json::Map<String, Value>, required_keys: &[String]) -> bool {
    required_keys.iter().all(|key| obj.contains_key(key))
}

fn missing_keys(obj: &serde_json::Map<String, Value>, required_keys: &[String]) -> Vec<String> {
    required_keys
        .iter()
        .filter(|key| !obj.contains_key(key.as_str()))
        .cloned()
        .collect()
}

fn fail_contract(
    node: &WorkflowNode,
    outcome: &mut NodeExecutionOutcome,
    detail: String,
) -> Result<(), String> {
    let err_msg = format!(
        "RuntimeContractViolation on node '{}': {}",
        node.id, detail
    );
    outcome.status = "failed".to_string();
    outcome.node_error = Some(err_msg.clone());
    Err(err_msg)
}

pub(crate) fn parse_json_object_from_text(raw: &str) -> Result<Value, String> {
    let slice = extract_json_slice(raw);
    let val: Value = serde_json::from_str(slice)
        .map_err(|e| format!("output is not valid JSON matching contract: {e}"))?;
    if !val.is_object() {
        return Err("expected a JSON object for JsonObject contract".to_string());
    }
    Ok(val)
}

fn extract_json_slice(raw: &str) -> &str {
    if let Some(start) = raw.find("```json") {
        let after = raw.get(start + 7..).unwrap_or("");
        let slice = match after.find("```") {
            Some(end) => after.get(..end).unwrap_or(after),
            None => after,
        };
        return slice.trim();
    }
    if let Some(start) = raw.find("```") {
        let after = raw.get(start + 3..).unwrap_or("");
        let slice = match after.find("```") {
            Some(end) => after.get(..end).unwrap_or(after),
            None => after,
        };
        return slice.trim();
    }
    if let (Some(start), Some(end)) = (raw.find('{'), raw.rfind('}')) {
        if end >= start {
            return raw.get(start..=end).unwrap_or(raw).trim();
        }
    }
    raw.trim()
}
