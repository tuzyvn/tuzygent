use clap::{CommandFactory, Parser};

use crate::ServerCli;

#[test]
fn cli_has_no_short_option_conflicts() -> Result<(), Box<dyn std::error::Error>> {
    ServerCli::command().debug_assert();
    Ok(())
}

#[test]
fn missing_token_parses_and_unauthenticated_bind_is_opt_in() {
    let cli = ServerCli::try_parse_from(["agent-server"]).expect("default cli");
    assert_eq!(cli.host, "127.0.0.1");
    assert!(cli.api_token.is_empty());
    assert!(!cli.allow_unauthenticated_bind);

    let open = ServerCli::try_parse_from([
        "agent-server",
        "--host",
        "0.0.0.0",
        "--allow-unauthenticated-bind",
    ])
    .expect("override cli");
    assert!(open.allow_unauthenticated_bind);
    assert!(open.api_token.is_empty());
}
