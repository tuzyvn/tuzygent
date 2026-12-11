#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TOML_FILE="${TUZYGENT_CONFIG:-$ROOT_DIR/tuzygent.toml}"
PROFILE="${HINDSIGHT_EMBED_PROFILE:-tuzygent}"
UPGRADE="${HINDSIGHT_UPGRADE:-0}"
PROVIDER_OVERRIDE=""

for arg in "$@"; do
  case "$arg" in
    --upgrade) UPGRADE=1 ;;
    --provider=*) PROVIDER_OVERRIDE="${arg#--provider=}" ;;
    *) [[ -z "$PROVIDER_OVERRIDE" ]] && PROVIDER_OVERRIDE="$arg" ;;
  esac
done
PROVIDER_OVERRIDE="${PROVIDER_OVERRIDE:-${HINDSIGHT_API_LLM_PROVIDER:-}}"

map_engine_to_provider() {
  local raw="${1,,}"
  case "$raw" in
    antigravity|agy) echo "antigravity" ;;
    claude|claude_code|claudecode|claude-code) echo "claude-code" ;;
    codex|openai-codex) echo "openai-codex" ;;
    *ollama*) echo "ollama" ;;
    *) echo "none" ;;
  esac
}

detect_default_engine() {
  if [[ -f "$TOML_FILE" ]]; then
    python3 - "$TOML_FILE" <<'PY'
import sys, tomllib
with open(sys.argv[1], "rb") as f:
    data = tomllib.load(f)
print(data.get("defaults", {}).get("engine", "antigravity"))
PY
  else
    echo "antigravity"
  fi
}

if ! command -v hindsight-embed >/dev/null 2>&1; then
  if ! command -v uv >/dev/null 2>&1; then
    echo "Missing both 'hindsight-embed' and 'uv'. Install uv first: https://docs.astral.sh/uv/" >&2
    exit 1
  fi
  echo "==> Installing hindsight-embed via uv tool..."
  uv tool install hindsight-embed
elif [[ "$UPGRADE" == "1" ]] && command -v uv >/dev/null 2>&1; then
  echo "==> Upgrading hindsight-embed via uv tool..."
  uv tool upgrade hindsight-embed || echo "Warning: hindsight-embed upgrade failed; keeping existing version." >&2
fi

if [[ -n "$PROVIDER_OVERRIDE" ]]; then
  PROVIDER="$(map_engine_to_provider "$PROVIDER_OVERRIDE")"
  if [[ "$PROVIDER" == "none" && "$PROVIDER_OVERRIDE" != "none" ]]; then
    PROVIDER="$PROVIDER_OVERRIDE"
  fi
else
  ENGINE_NAME="$(detect_default_engine)"
  PROVIDER="$(map_engine_to_provider "$ENGINE_NAME")"
  echo "==> Detected default engine '$ENGINE_NAME' in $TOML_FILE -> provider '$PROVIDER'"
fi

echo "==> Configuring hindsight-embed profile '$PROFILE' (HINDSIGHT_API_LLM_PROVIDER=$PROVIDER)..."
hindsight-embed configure --profile "$PROFILE" --env "HINDSIGHT_API_LLM_PROVIDER=$PROVIDER"

echo ""
echo "Done! Hindsight is configured for profile '$PROFILE' and is automatically used by Tuzygent."
echo "Next steps (optional):"
echo "  1. Check daemon/profile: hindsight-embed profile list"
echo "  2. Run smoke test:       ./examples/hindsight_smoke.sh"
echo "  3. Disable if needed:    TUZYGENT_HINDSIGHT=0 agent-ctl run --workspace . --goal \"...\""
