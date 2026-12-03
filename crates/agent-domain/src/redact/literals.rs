use super::{is_redaction_marker, mask_secret, redact_secrets_in_text};

const MIN_CONFIGURED_SECRET_CHARS: usize = 8;

/// Configured secret values that must be masked exactly, without appearing in `Debug`.
#[derive(Clone, Default)]
pub struct RedactLiterals {
    values: Vec<String>,
}

impl std::fmt::Debug for RedactLiterals {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "RedactLiterals({} configured)",
            self.values.len()
        )
    }
}

impl RedactLiterals {
    pub fn new(values: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        let mut literals = Self::default();
        for value in values {
            literals.push(value.as_ref());
        }
        literals
    }

    pub fn push(&mut self, value: &str) {
        let value = value.trim();
        if value.chars().count() < MIN_CONFIGURED_SECRET_CHARS || is_redaction_marker(value) {
            return;
        }
        if self.values.iter().any(|existing| existing == value) {
            return;
        }
        self.values.push(value.to_string());
    }

    pub fn values(&self) -> &[String] {
        &self.values
    }

    pub fn snapshot(&self) -> Vec<String> {
        self.values.clone()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
}

/// Mask known credential shapes and any configured secret values.
pub fn redact_configured_secrets(text: &str, secrets: &[String]) -> String {
    let mut redacted = redact_secrets_in_text(text);
    let mut ordered: Vec<&str> = secrets
        .iter()
        .map(String::as_str)
        .filter(|secret| secret.chars().count() >= MIN_CONFIGURED_SECRET_CHARS)
        .filter(|secret| !is_redaction_marker(secret))
        .collect();
    ordered.sort_by_key(|secret| std::cmp::Reverse(secret.chars().count()));
    ordered.dedup();
    for secret in ordered {
        if redacted.contains(secret) {
            let masked = mask_secret(secret);
            redacted = redacted.replace(secret, &masked);
        }
    }
    redacted
}
