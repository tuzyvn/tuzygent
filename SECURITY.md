# Security policy

## Reporting a vulnerability

Please report security issues privately through
[GitHub Security Advisories](https://github.com/tuzyvn/tuzygent/security/advisories/new)
on `tuzyvn/tuzygent`.

Include the version or commit, the component (`agent-ctl`, `agent-server`, or a
crate), and a way to reproduce the issue. Do not open a public issue or pull
request for an unfixed vulnerability. We will acknowledge the report and
coordinate a fix and an advisory.

## Threat model

Tuzygent runs model-generated commands and streams their output. The model, the
prompt, and anything the command prints are untrusted. A person who can call
the daemon API, or who can influence a goal, must not be able to:

- run those commands on the operator's machine without an explicit host-sandbox
  acknowledgement
- bypass a configured guardrail by reordering flags, quoting, `${IFS}`, or a
  one-level base64 blob
- have known token shapes or configured secret values copied into logs, the
  CLI stream, or the websocket
- reach the API from a non-loopback address when no API token is configured,
  unless that open bind was explicitly requested

The operator who sets `--dangerously-allow-host`,
`[security] allow_host_sandbox = true`, or
`--allow-unauthenticated-bind` is trusted. A host sandbox inherits the process
environment and has no container or namespace isolation. Guardrails are a
policy check, not a sandbox: an empty `red_lines` list allows the command, and
novel obfuscation can still miss. Redaction covers known credential shapes and
exact configured values of at least 8 characters; it does not detect every
secret a model might invent.

## Secure defaults

| Control | Default | Opt-out |
| --- | --- | --- |
| Host sandbox | Refused | `--dangerously-allow-host` or `[security] allow_host_sandbox = true` (logs a warning) |
| Guardrails | Shell-aware match of the configured patterns, plus stricter default enterprise rules | Replace `GuardrailPolicy::default_enterprise()` with your own `red_lines` |
| Streams and logs | Known token patterns and configured secrets are masked | Do not put a value in `[security] redact_secrets` or a secret environment variable if it must remain visible |
| Daemon bind | `127.0.0.1`. Non-loopback without a token is refused | `TUZYGENT_API_TOKEN` for an authenticated bind, or `--allow-unauthenticated-bind` |

`TUZYGENT_API_TOKEN` is never forwarded into a bubblewrap or Docker sandbox, even
if it is added to `allowed_env_vars`.
