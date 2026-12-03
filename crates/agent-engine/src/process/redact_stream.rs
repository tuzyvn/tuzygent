use std::future::Future;
use std::sync::OnceLock;

use agent_domain::redact_configured_secrets;

tokio::task_local! {
    static OUTPUT_SECRET_LITERALS: Vec<String>;
}

static PROCESS_SECRETS: OnceLock<Vec<String>> = OnceLock::new();

/// Install process-wide literals once. Later calls are ignored.
///
/// The server binary uses this so every task, including websocket forwarding,
/// masks the API token and configured secrets. Tests should prefer
/// [`scope_output_secrets`] so they do not leak values into other tests.
pub fn install_process_secrets(secrets: impl IntoIterator<Item = impl Into<String>>) {
    let values = secrets
        .into_iter()
        .map(Into::into)
        .filter(|secret| secret.chars().count() >= 8)
        .collect();
    let _ = PROCESS_SECRETS.set(values);
}

/// Mask known token shapes plus task-local and process-wide configured secrets.
pub fn redact_stream_text(text: &str) -> String {
    let local = OUTPUT_SECRET_LITERALS
        .try_with(|secrets| secrets.clone())
        .unwrap_or_default();
    let mut redacted = redact_configured_secrets(text, &local);
    if let Some(extra) = PROCESS_SECRETS.get() {
        redacted = redact_configured_secrets(&redacted, extra);
    }
    redacted
}

/// Make `secrets` visible to [`redact_stream_text`] while `future` is polled.
pub fn scope_output_secrets<F>(secrets: Vec<String>, future: F) -> impl Future<Output = F::Output>
where
    F: Future,
{
    OUTPUT_SECRET_LITERALS.scope(secrets, future)
}
