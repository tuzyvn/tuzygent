//! Usage rules that agent products put on their own harness.
//!
//! Antigravity's additional terms (<https://antigravity.google/terms>, FAQ at
//! <https://antigravity.google/docs/faq/>) allow another harness to run the unmodified
//! `agy` CLI headless (`agy -p`) as a tool or subagent. They forbid:
//! - using Antigravity credentials (OAuth tokens) inside other software,
//! - modifying or bypassing the Antigravity runtime,
//! - repurposing the harness as a raw model proxy for an external agent loop,
//! - sharing, pooling or reselling one entitlement across users.
//!
//! Tuzygent follows this by giving Antigravity only whole tasks, never the text-only
//! calls that drive its own loop, and by keeping Antigravity login files and keys out of
//! every other engine's sandbox.

use crate::config::CredentialMount;
use crate::traits::EngineKind;

pub const ANTIGRAVITY_TERMS_URL: &str = "https://antigravity.google/terms";

/// Whether Tuzygent may send this engine text-only calls that steer its own loop:
/// planner JSON, remediation JSON, critic scores and artifact rewrites.
///
/// Such calls use the engine as a model behind Tuzygent's agent loop, which Antigravity's
/// terms forbid. Antigravity only receives whole tasks it carries out as a subagent.
pub fn allows_text_only_calls(kind: &EngineKind) -> bool {
    !matches!(kind, EngineKind::Antigravity)
}

/// Error text for a text-only call that the engine's terms do not allow.
pub fn text_only_call_refused(kind: &EngineKind, purpose: &str) -> String {
    format!(
        "{purpose} is not sent to the {kind} engine: its terms forbid using the harness as a raw \
         model proxy for another agent loop ({ANTIGRAVITY_TERMS_URL}). Use another engine for this role."
    )
}

/// Engines whose login files live under this path, or `None` when the path belongs to no
/// known engine.
fn engines_for_source(source: &str) -> Option<Vec<EngineKind>> {
    let lower = source.to_ascii_lowercase();
    if lower.contains(".gemini") || lower.contains("antigravity") {
        Some(vec![EngineKind::Antigravity])
    } else if lower.contains(".claude") {
        Some(vec![EngineKind::ClaudeCode])
    } else if lower.contains(".codex") {
        Some(vec![EngineKind::Codex])
    } else {
        None
    }
}

/// Whether a credential mount may enter the sandbox of `engine`.
///
/// `engine` is `None` for commands Tuzygent runs itself, such as verification checks;
/// they only receive mounts that belong to no engine.
/// An explicit `engines` list wins; `"*"` allows every engine. Otherwise the engine is
/// inferred from the source path (`~/.gemini` → antigravity, `~/.claude` → claude,
/// `~/.codex` → codex) and other paths go to every sandbox.
pub fn mount_applies_to(mount: &CredentialMount, engine: Option<&EngineKind>) -> bool {
    if !mount.engines.is_empty() {
        return mount.engines.iter().any(|name| {
            name == "*" || engine.is_some_and(|kind| EngineKind::from_name(name) == *kind)
        });
    }
    match engines_for_source(&mount.source) {
        Some(owners) => engine.is_some_and(|kind| owners.contains(kind)),
        None => true,
    }
}

/// Whether an allowed environment variable may enter the sandbox of `engine`.
///
/// Antigravity and Gemini variables (`ANTIGRAVITY_*`, `AGY_*`, `GEMINI_*`) only reach the
/// antigravity engine and a generic engine named `gemini`. Other variables are unchanged.
pub fn env_var_applies_to(name: &str, engine: Option<&EngineKind>) -> bool {
    let upper = name.to_ascii_uppercase();
    let scoped = ["ANTIGRAVITY_", "AGY_", "GEMINI_"]
        .iter()
        .any(|prefix| upper.starts_with(prefix));
    if !scoped {
        return true;
    }
    match engine {
        Some(EngineKind::Antigravity) => true,
        Some(EngineKind::Generic(name)) => name.eq_ignore_ascii_case("gemini"),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mount(source: &str, engines: &[&str]) -> CredentialMount {
        CredentialMount {
            source: source.into(),
            target: "/root/x".into(),
            readonly: true,
            engines: engines.iter().map(|e| e.to_string()).collect(),
        }
    }

    #[test]
    fn antigravity_gets_no_text_only_calls() {
        assert!(!allows_text_only_calls(&EngineKind::Antigravity));
        assert!(allows_text_only_calls(&EngineKind::ClaudeCode));
        assert!(allows_text_only_calls(&EngineKind::Codex));
    }

    #[test]
    fn gemini_login_only_reaches_antigravity() {
        let gemini = mount("~/.gemini", &[]);
        assert!(mount_applies_to(&gemini, Some(&EngineKind::Antigravity)));
        assert!(!mount_applies_to(&gemini, Some(&EngineKind::ClaudeCode)));
        assert!(!mount_applies_to(&gemini, Some(&EngineKind::Codex)));
        assert!(!mount_applies_to(
            &gemini,
            Some(&EngineKind::Generic("probe".into()))
        ));
        assert!(!mount_applies_to(&gemini, None));
        let config = mount("~/.config/antigravity", &[]);
        assert!(!mount_applies_to(&config, Some(&EngineKind::ClaudeCode)));
    }

    #[test]
    fn login_dirs_follow_their_engine() {
        assert!(mount_applies_to(
            &mount("~/.claude", &[]),
            Some(&EngineKind::ClaudeCode)
        ));
        assert!(!mount_applies_to(
            &mount("~/.claude", &[]),
            Some(&EngineKind::Codex)
        ));
        assert!(mount_applies_to(
            &mount("~/.codex/auth.json", &[]),
            Some(&EngineKind::Codex)
        ));
        let other = mount("~/.npmrc", &[]);
        assert!(mount_applies_to(&other, Some(&EngineKind::ClaudeCode)));
        assert!(mount_applies_to(&other, None));
    }

    #[test]
    fn explicit_engines_win() {
        let shared = mount("~/.gemini", &["antigravity", "gemini"]);
        assert!(mount_applies_to(
            &shared,
            Some(&EngineKind::Generic("gemini".into()))
        ));
        assert!(!mount_applies_to(&shared, Some(&EngineKind::ClaudeCode)));
        let all = mount("~/.claude", &["*"]);
        assert!(mount_applies_to(&all, Some(&EngineKind::Codex)));
        assert!(mount_applies_to(&all, None));
    }

    #[test]
    fn antigravity_env_vars_stay_with_antigravity() {
        for name in ["ANTIGRAVITY_API_KEY", "AGY_BIN", "GEMINI_API_KEY"] {
            assert!(env_var_applies_to(name, Some(&EngineKind::Antigravity)));
            assert!(!env_var_applies_to(name, Some(&EngineKind::ClaudeCode)));
            assert!(!env_var_applies_to(name, None));
        }
        assert!(env_var_applies_to(
            "GEMINI_API_KEY",
            Some(&EngineKind::Generic("gemini".into()))
        ));
        assert!(env_var_applies_to(
            "ANTHROPIC_API_KEY",
            Some(&EngineKind::ClaudeCode)
        ));
        assert!(env_var_applies_to("OPENAI_API_KEY", None));
    }
}
