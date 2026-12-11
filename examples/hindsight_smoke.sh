#!/usr/bin/env bash
set -euo pipefail

PROFILE="${HINDSIGHT_EMBED_PROFILE:-tuzygent}"
BANK_ID="${HINDSIGHT_BANK_ID:-tuzygent-smoke}"
API_URL="${HINDSIGHT_API_URL:-}"

if [[ -n "$API_URL" ]]; then
  echo "==> 1. Retain via HTTP ($API_URL/v1/default/banks/$BANK_ID/memories)"
  curl -fsS -X POST "$API_URL/v1/default/banks/$BANK_ID/memories" \
    -H "Content-Type: application/json" \
    -d '{"content":"Tuzygent uses bubblewrap as its default sandbox driver in tuzygent.toml and Rust MemoryService backed by SQLite FTS5."}'
  echo ""

  echo "==> 2. Recall via HTTP"
  curl -fsS -X POST "$API_URL/v1/default/banks/$BANK_ID/memories/recall" \
    -H "Content-Type: application/json" \
    -d '{"query":"What sandbox driver does Tuzygent use by default?"}'
  echo ""

  echo "==> 3. Reflect via HTTP"
  curl -fsS -X POST "$API_URL/v1/default/banks/$BANK_ID/reflect" \
    -H "Content-Type: application/json" \
    -d '{"query":"Summarize Tuzygent default sandbox and memory setup."}'
  echo ""
  exit 0
fi

if ! command -v hindsight-embed >/dev/null 2>&1; then
  echo "Missing 'hindsight-embed'. Run ./examples/hindsight_setup.sh first or set HINDSIGHT_API_URL." >&2
  exit 1
fi

echo "==> 1. Retain via hindsight-embed (profile=$PROFILE, bank=$BANK_ID)"
hindsight-embed --profile "$PROFILE" memory retain "$BANK_ID" \
  "Tuzygent uses bubblewrap as its default sandbox driver in tuzygent.toml and SQLite FTS5 in agent-memory."

echo ""
echo "==> 2. Recall via hindsight-embed"
hindsight-embed --profile "$PROFILE" -o json memory recall "$BANK_ID" \
  "What sandbox driver does Tuzygent use by default?"

echo ""
echo "==> 3. Reflect via hindsight-embed"
hindsight-embed --profile "$PROFILE" -o json memory reflect "$BANK_ID" \
  "Summarize Tuzygent default sandbox and memory setup."

echo ""
echo "==> 4. Daemon status"
hindsight-embed --profile "$PROFILE" daemon status
