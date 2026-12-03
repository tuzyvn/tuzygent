use std::net::IpAddr;
use std::sync::Arc;

use axum::http::HeaderValue;

use crate::auth::AuthState;

/// Result of checking whether a listen address may start, and with which auth mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListenDecision {
    pub token: Option<String>,
    pub insecure_override: bool,
}

impl ListenDecision {
    pub fn insecure_warning(&self) -> Option<&'static str> {
        if self.insecure_override {
            Some(
                "binding a non-loopback address with no API token because --allow-unauthenticated-bind is set; every client will be unauthenticated",
            )
        } else if self.token.is_none() {
            Some("authentication is disabled because the server is bound to a loopback address with no API token")
        } else {
            None
        }
    }

    pub fn auth_state(&self, allowed_origins: Vec<HeaderValue>) -> AuthState {
        match &self.token {
            Some(token) => AuthState::new(Arc::new(token.clone()), allowed_origins),
            None => AuthState::anonymous(allowed_origins),
        }
    }
}

/// Refuse a non-loopback bind when no API token is configured, unless `allow_unauthenticated` is set.
pub fn decide_listen(
    host: &str,
    token: &str,
    allow_unauthenticated: bool,
) -> Result<ListenDecision, String> {
    let host = host.trim();
    if host.is_empty() {
        return Err("listen host must not be empty".to_string());
    }
    let token = token.trim();
    let token = if token.is_empty() {
        None
    } else {
        Some(token.to_string())
    };
    if token.is_some() || is_loopback_host(host) {
        return Ok(ListenDecision {
            token,
            insecure_override: false,
        });
    }
    if allow_unauthenticated {
        return Ok(ListenDecision {
            token: None,
            insecure_override: true,
        });
    }
    Err(format!(
        "refusing to bind non-loopback address '{host}' without an API token. Set TUZYGENT_API_TOKEN or pass --api-token. To override, pass --allow-unauthenticated-bind or set TUZYGENT_ALLOW_UNAUTHENTICATED_BIND=true."
    ))
}

pub fn is_loopback_host(host: &str) -> bool {
    let host = host.trim();
    let host = host
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(host);
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.parse::<IpAddr>()
        .is_ok_and(|address| address.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_without_a_token_disables_auth() {
        for host in [
            "127.0.0.1",
            "localhost",
            "LOCALHOST",
            "::1",
            "[::1]",
            "127.8.8.8",
        ] {
            let decision = decide_listen(host, "  ", false).unwrap();
            assert!(decision.token.is_none(), "{host}");
            assert!(!decision.insecure_override, "{host}");
            assert!(decision.insecure_warning().is_some());
            assert!(decision.auth_state(vec![]).disabled);
        }
    }

    #[test]
    fn non_loopback_without_a_token_is_refused() {
        for host in ["0.0.0.0", "::", "192.168.1.10", "example.com", "[::]"] {
            let error = decide_listen(host, "", false).unwrap_err();
            assert!(error.contains(host), "{error}");
            assert!(error.contains("TUZYGENT_API_TOKEN"));
        }
    }

    #[test]
    fn non_loopback_with_a_token_keeps_auth() {
        let decision = decide_listen("0.0.0.0", "  super-secret-token  ", false).unwrap();
        assert_eq!(decision.token.as_deref(), Some("super-secret-token"));
        assert!(!decision.insecure_override);
        assert!(decision.insecure_warning().is_none());
        assert!(!decision.auth_state(vec![]).disabled);
    }

    #[test]
    fn explicit_override_allows_an_open_non_loopback_bind() {
        let decision = decide_listen("0.0.0.0", "", true).unwrap();
        assert!(decision.token.is_none());
        assert!(decision.insecure_override);
        assert!(decision
            .insecure_warning()
            .unwrap()
            .contains("allow-unauthenticated-bind"));
    }

    #[test]
    fn empty_host_is_rejected() {
        assert!(decide_listen("   ", "token", true).is_err());
    }
}
