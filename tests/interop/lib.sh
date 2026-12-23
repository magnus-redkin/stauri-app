#!/usr/bin/env bash
# lib.sh — shared helpers for the agent-desktop interop tests.
#
# Sourced from scenarios: `source "$(dirname "$0")/../lib.sh"`.
# Uses the agent-desktop CLI (npm package agent-desktop); if it is not in PATH,
# falls back to `npx -y agent-desktop`.

set -uo pipefail

INTEROP_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$INTEROP_DIR/../.." && pwd)"
PASSED=0

if command -v agent-desktop >/dev/null 2>&1; then
  AD=(agent-desktop)
else
  AD=(npx -y agent-desktop)
fi

# ad <args...> — runs agent-desktop and prints its JSON envelope.
ad() {
  "${AD[@]}" "$@"
}

# ad_ok <args...> — runs agent-desktop and exits non-zero when ok is false.
ad_ok() {
  local out
  out="$(ad "$@")" || return 1
  printf '%s\n' "$out" | python3 -c '
import json, sys
d = json.load(sys.stdin)
sys.exit(0 if d.get("ok") else 1)
'
}

# json_get <python-expression over d> — reads a value from a JSON envelope on stdin.
json_get() {
  python3 -c '
import json, sys
d = json.load(sys.stdin)
print(eval(sys.argv[1], {"d": d}))
' "$1"
}

# wait_until <seconds> <command...> — retries the command until it succeeds.
wait_until() {
  local timeout="$1"; shift
  local end=$((SECONDS + timeout))
  until "$@" >/dev/null 2>&1; do
    if (( SECONDS >= end )); then
      return 1
    fi
    sleep 1
  done
}

step() { echo; echo "=== $* ==="; }
ok()   { echo "  ✓ $*"; PASSED=$((PASSED + 1)); }
fail() { echo "  ✗ $*" >&2; echo "FAILED"; exit 1; }

report_summary() {
  echo
  echo "Пройдено проверок: $PASSED"
}

# require_agent_desktop — checks the CLI and accessibility permission.
require_agent_desktop() {
  local out
  out="$(ad status 2>&1)" || fail "agent-desktop недоступен: $out"
  printf '%s\n' "$out" | python3 -c '
import json, sys
d = json.load(sys.stdin)
p = (d.get("data") or {}).get("permissions", {}).get("accessibility", {})
if d.get("ok") is not True or p.get("state") != "granted":
    raise SystemExit("accessibility: " + str(p.get("state")))
' || fail "agent-desktop: нет доступа к accessibility (см. agent-desktop status)"
}

# app_has_role <app> <role> — succeeds when a snapshot has at least one node of that role.
app_has_role() {
  local app="$1" role="$2"
  ad snapshot --app "$app" -i --compact --timeout-ms 10000 2>/dev/null | python3 -c '
import json, sys
d = json.load(sys.stdin)
if not d.get("ok"):
    sys.exit(1)
want = sys.argv[1]

def walk(node):
    if not isinstance(node, dict):
        return 0
    n = 1 if node.get("role") == want else 0
    for child in node.get("children") or []:
        n += walk(child)
    return n
tree = (d.get("data") or {}).get("tree") or {}
sys.exit(0 if walk(tree) > 0 else 1)
' "$role" >/dev/null 2>&1
}

# find_status_desktop — path to the official Status Desktop AppImage.
# STATUS_DESKTOP wins; otherwise search common locations and PATH.
find_status_desktop() {
  if [[ -n "${STATUS_DESKTOP:-}" ]]; then
    printf '%s\n' "$STATUS_DESKTOP"
  elif command -v status-desktop >/dev/null 2>&1; then
    command -v status-desktop
  else
    local f
    f="$(ls -1 "$HOME"/ETH/IMStatus/StatusIm-Desktop-*.AppImage 2>/dev/null | sort | tail -1 || true)"
    [[ -n "$f" ]] && printf '%s\n' "$f"
  fi
}

# find_logos_basecamp — path to the Logos Basecamp launcher.
# LOGOS_BASECAMP wins; otherwise search extracted and AppImage installs.
find_logos_basecamp() {
  if [[ -n "${LOGOS_BASECAMP:-}" ]]; then
    printf '%s\n' "$LOGOS_BASECAMP"
  elif [[ -x "$HOME/Admin/squashfs-root/usr/bin/.LogosBasecamp.elf" ]]; then
    printf '%s\n' "$HOME/Admin/squashfs-root/usr/bin/.LogosBasecamp.elf"
  elif command -v logos-basecamp >/dev/null 2>&1; then
    command -v logos-basecamp
  else
    local f
    f="$(ls -1 "$HOME"/Admin/LogosBasecamp-*.AppImage 2>/dev/null | sort | tail -1 || true)"
    [[ -n "$f" ]] && printf '%s\n' "$f"
  fi
}
