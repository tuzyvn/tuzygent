use agent_engine::EngineOutput;

/// Redact secrets, then apply the guardrail output cap.
pub(crate) fn scrub_output(
    mut output: EngineOutput,
    max_bytes: usize,
    secrets: &[String],
) -> EngineOutput {
    output.stdout_content =
        agent_domain::redact_configured_secrets(&output.stdout_content, secrets);
    if output.stdout_content.len() > max_bytes {
        let mut end = max_bytes;
        while end > 0 && !output.stdout_content.is_char_boundary(end) {
            end -= 1;
        }
        let mut truncated = output.stdout_content[..end].to_string();
        truncated.push_str("\n[... output truncated by ExecutionService guardrail ...]");
        output.stdout_content = truncated;
    }
    output
}
