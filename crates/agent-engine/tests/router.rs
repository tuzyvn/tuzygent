use agent_engine::{
    configured_engine, configured_engine_with_registry, prepare_account_env, AccountProvider,
    AccountsRegistry, EngineInput, EngineKind, EngineRouter, EnginesConfig, MockEngine,
    SingleEngineConfig,
};
use std::collections::HashMap;
use std::sync::Arc;

#[tokio::test]
async fn register_adds_engine_for_dispatch_and_kind_name_resolution() {
    let mut router = EngineRouter::new(EngineKind::Mock);
    router.register(Arc::new(MockEngine::new("registered")));

    assert_eq!(router.resolve_kind(Some("MOCK")), EngineKind::Mock);

    let output = router
        .dispatch(None, &EngineInput::new("task", "."))
        .await
        .unwrap();
    assert_eq!(output.engine_used, EngineKind::Mock);
    assert_eq!(output.stdout_content, "registered: task");
}

#[tokio::test]
async fn dispatch_uses_explicitly_preferred_engine() {
    let mut router = EngineRouter::new(EngineKind::Codex);
    router.register(Arc::new(MockEngine::new("preferred")));

    let output = router
        .dispatch(Some(EngineKind::Mock), &EngineInput::new("task", "."))
        .await
        .unwrap();

    assert_eq!(output.engine_used, EngineKind::Mock);
    assert_eq!(output.stdout_content, "preferred: task");
}

#[tokio::test]
async fn register_named_allows_case_insensitive_name_dispatch() {
    let mut router = EngineRouter::new(EngineKind::Codex);
    router.register_named("my-agent", Arc::new(MockEngine::new("named")));

    assert_eq!(router.resolve_kind(Some("MY-AGENT")), EngineKind::Mock);

    let output = router
        .dispatch_by_name(Some("MY-AGENT"), &EngineInput::new("task", "."))
        .await
        .unwrap();
    assert_eq!(output.engine_used, EngineKind::Mock);
    assert_eq!(output.stdout_content, "named: task");
}

#[test]
fn resolve_kind_handles_default_alias_and_unknown_names() {
    let router = EngineRouter::new(EngineKind::Codex);

    assert_eq!(router.resolve_kind(None), EngineKind::Codex);
    assert_eq!(router.resolve_kind(Some("AGY")), EngineKind::Antigravity);
    assert_eq!(
        router.resolve_kind(Some("Custom_API")),
        EngineKind::CustomAgentApi
    );
    assert_eq!(
        router.resolve_kind(Some("future-engine")),
        EngineKind::Generic("future-engine".into())
    );
}

#[tokio::test]
async fn configured_engine_builds_the_engine_kind_declared_in_config() {
    let mut config = EnginesConfig::default();
    config.engines.insert(
        "test-agent".into(),
        SingleEngineConfig {
            kind: "mock".into(),
            binary_path: None,
            args: vec![],
            model: None,
            base_url: None,
            credential_profile: None,
            account: None,
            interactive_fallback: None,
            output_parser: None,
            env: HashMap::new(),
            permission_mode: None,
        },
    );

    let engine = configured_engine(&config, "test-agent", None).unwrap();
    let output = engine
        .execute(&EngineInput::new("configured task", "."))
        .await
        .unwrap();

    assert_eq!(output.engine_used, EngineKind::Mock);
    assert_eq!(
        output.stdout_content,
        "Mock completed task: configured task"
    );
}

#[test]
fn openai_compatible_resolves_alias_and_validates_settings() {
    let mut config = EnginesConfig::default();
    config
        .merge_toml(
            r#"
        [engines.team]
        kind = "openai_compatible"
        base_url = "http://127.0.0.1:8000/v1"
        "#,
        )
        .unwrap();

    assert!(configured_engine(&config, "team", None).is_err());
    let engine = configured_engine(&config, "team", Some("override")).unwrap();
    assert_eq!(engine.engine_kind(), EngineKind::CustomAgentApi);

    config.engines.get_mut("team").unwrap().model = Some("from-config".into());
    assert!(configured_engine(&config, "team", None).is_ok());
    config.engines.get_mut("team").unwrap().credential_profile = Some("TEAM".into());
    assert!(configured_engine(&config, "team", None).is_err());
}

#[test]
fn configured_engine_with_registry_resolves_accounts_and_precedence() {
    let base = std::env::temp_dir().join(format!("tz_router_acc_{}", uuid::Uuid::new_v4().simple()));
    let codex_active = base.join("codex-active");
    let codex_cfg = base.join("codex-cfg");
    let codex_cli = base.join("codex-cli");
    let claude_active = base.join("claude-active");

    let mut reg = AccountsRegistry::default();
    reg.add_account(AccountProvider::Codex, "active-sub", Some(codex_active.clone()), None, true)
        .unwrap();
    reg.add_account(AccountProvider::Codex, "cfg-sub", Some(codex_cfg.clone()), None, false)
        .unwrap();
    reg.add_account(AccountProvider::Codex, "cli-sub", Some(codex_cli.clone()), None, false)
        .unwrap();
    reg.add_account(AccountProvider::Claude, "claude-sub", Some(claude_active.clone()), None, true)
        .unwrap();

    let mut config = EnginesConfig::default();
    config
        .engines
        .get_mut("claude")
        .unwrap()
        .env
        .insert("CUSTOM_FLAG".into(), "1".into());

    // 1. Active account from registry
    let codex_from_active =
        configured_engine_with_registry(&config, "codex", None, None, &reg).unwrap();
    assert_eq!(codex_from_active.account_name(), Some("active-sub"));
    assert_eq!(
        codex_from_active.account_credential_dir().as_deref(),
        Some(codex_active.as_path())
    );

    // 2. SingleEngineConfig.account beats registry active
    config.engines.get_mut("codex").unwrap().account = Some("cfg-sub".into());
    let codex_from_cfg =
        configured_engine_with_registry(&config, "codex", None, None, &reg).unwrap();
    assert_eq!(codex_from_cfg.account_name(), Some("cfg-sub"));
    assert_eq!(
        codex_from_cfg.account_credential_dir().as_deref(),
        Some(codex_cfg.as_path())
    );

    // 3. Explicit override beats SingleEngineConfig.account
    let codex_from_override =
        configured_engine_with_registry(&config, "codex", None, Some("cli-sub"), &reg).unwrap();
    assert_eq!(codex_from_override.account_name(), Some("cli-sub"));
    assert_eq!(
        codex_from_override.account_credential_dir().as_deref(),
        Some(codex_cli.as_path())
    );

    // 4. "default" override bypasses both config and registry active
    let codex_default =
        configured_engine_with_registry(&config, "codex", None, Some("default"), &reg).unwrap();
    assert_eq!(codex_default.account_name(), None);
    assert_eq!(codex_default.account_credential_dir(), None);

    // 5. Claude resolves active account and retains configured env
    let claude = configured_engine_with_registry(&config, "claude", None, None, &reg).unwrap();
    assert_eq!(claude.account_name(), Some("claude-sub"));
    assert_eq!(
        claude.account_credential_dir().as_deref(),
        Some(claude_active.as_path())
    );

    // 6. Antigravity rejects account override
    assert!(configured_engine_with_registry(&config, "antigravity", None, Some("work"), &reg).is_err());

    // 7. Subscription env protection strips ambient API keys unless explicitly in engine.env
    let (host_env, host_removes) = prepare_account_env(
        AccountProvider::Claude,
        Some(claude_active.as_path()),
        &config.engines["claude"].env,
        false,
    );
    assert_eq!(
        host_env.get("CLAUDE_CONFIG_DIR").map(String::as_str),
        Some(claude_active.to_string_lossy().as_ref())
    );
    assert_eq!(host_env.get("CUSTOM_FLAG").map(String::as_str), Some("1"));
    assert!(host_removes.contains(&"ANTHROPIC_API_KEY"));

    let (sandbox_env, sandbox_removes) = prepare_account_env(
        AccountProvider::Codex,
        Some(codex_active.as_path()),
        &HashMap::new(),
        true,
    );
    assert!(!sandbox_env.contains_key("CODEX_HOME"));
    assert!(sandbox_removes.contains(&"CODEX_HOME"));
    assert!(sandbox_removes.contains(&"OPENAI_API_KEY"));
    assert!(sandbox_removes.contains(&"CODEX_API_KEY"));

    let _ = std::fs::remove_dir_all(&base);
}
