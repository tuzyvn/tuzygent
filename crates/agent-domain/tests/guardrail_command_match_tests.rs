use agent_domain::{ActionSeverity, GuardrailPolicy, RedLineRule};

fn custom(pattern: &str) -> GuardrailPolicy {
    GuardrailPolicy {
        red_lines: vec![RedLineRule {
            pattern: pattern.to_string(),
            description: "custom rule".to_string(),
            severity: ActionSeverity::Destructive,
            requires_human_approval: true,
        }],
        ..GuardrailPolicy::default()
    }
}

#[test]
fn existing_patterns_still_block_reordered_flags_quotes_and_ifs() {
    let policy = GuardrailPolicy::default_enterprise();
    for command in [
        "rm -fr /data",
        "rm   -r   -f   /var",
        "rm \"-rf\" /tmp",
        "rm${IFS}-rf /",
        "rm --force --recursive /opt",
        "chmod 0777 /etc",
        "chmod a+rwx /tmp",
        "chmod a=rwx /srv",
        "DROP TABLE users",
        "DrOp   TABLE secrets",
        "find . -delete",
        "python3 -c 'import shutil; shutil.rmtree(\"/\")'",
        "echo cm0gLXJmIC8= | base64 -d | sh",
    ] {
        assert!(
            policy.check_command_safety(command).is_err(),
            "allowed {command}"
        );
    }
}

#[test]
fn ordinary_commands_and_near_misses_stay_allowed() {
    let policy = GuardrailPolicy::default_enterprise();
    for command in [
        "cargo test",
        "cargo check --release",
        "python3 script.py",
        "echo safe",
        "xrm -rf /tmp",
        "find . -name Cargo.toml",
    ] {
        assert!(
            policy.check_command_safety(command).is_ok(),
            "blocked {command}"
        );
    }
}

#[test]
fn custom_policy_patterns_match_shell_words_and_flag_sets() {
    let rm = custom("rm -rf");
    assert!(rm
        .check_command_safety("rm --force --recursive /data")
        .is_err());
    assert!(rm.check_command_safety("sudo rm -r -f /data").is_err());
    assert!(rm.check_command_safety("echo hello").is_ok());

    let sql = custom("DROP TABLE|TRUNCATE");
    assert!(sql.check_command_safety("truncate users").is_err());
    assert!(sql.check_command_safety("select * from users").is_ok());

    assert!(GuardrailPolicy::default()
        .check_command_safety("rm -rf /")
        .is_ok());
}

#[test]
fn base64_payload_is_checked_against_the_configured_pattern() {
    let policy = custom("rm -rf");
    assert!(policy
        .check_command_safety("printf cm0gLXJmIC8= | base64 -d")
        .is_err());
    assert!(policy.check_command_safety("echo plain-text").is_ok());
}
