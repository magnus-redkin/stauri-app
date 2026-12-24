#!/usr/bin/env bash
# stauri-entry.sh — smoke-check the running Stauri desktop window via agent-desktop.
#
# Usage (from stauri-app/):
#   ./tests/interop/scenarios/stauri-entry.sh [app-name]
#
# Manual invocation (terminal):
#   ./tests/interop/run.sh stauri-entry
#   ./tests/interop/scenarios/stauri-entry.sh [app-name]
#
# Invocation through the interop-tests skill (Claude Code):
#   /interop-tests run the stauri-entry smoke check
#
# The app must already be running (for example `pnpm tauri dev` or a release
# binary launched through scripts/clean-env.sh). The window is not touched
# beyond read-only snapshots; no clicks are performed.
#
# Checks:
#   - agent-desktop accessibility is granted;
#   - an application window named by app-name is listed with title "Stauri Web3";
#   - the WebKitGTK accessibility tree exposes a webarea and at least one button.

source "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"

APP="${1:-${INTEROP_APP:-tauri-app}}"

step "1. agent-desktop"
require_agent_desktop
ok "accessibility granted"

step "2. Окно приложения"
WINDOWS="$(ad list-windows)" || fail "list-windows не выполнился"
printf '%s\n' "$WINDOWS" | python3 -c '
import json, sys
d = json.load(sys.stdin)
app = sys.argv[1]
wins = [w for w in (d.get("data") or []) if w.get("app_name") == app]
if not wins:
    raise SystemExit("нет окна приложения " + app)
w = wins[0]
if "Stauri" not in (w.get("title") or ""):
    raise SystemExit("окно " + app + " имеет заголовок " + repr(w.get("title")))
print("  ✓ окно:", w.get("title"), "id=", w.get("id"))
' "$APP" || fail "окно Stauri ($APP) не найдено"
ok "окно Stauri найдено"

step "3. Дерево доступности WebKitGTK"
found=0
for _ in $(seq 1 15); do
  if app_has_role "$APP" webarea && app_has_role "$APP" button; then
    found=1
    break
  fi
  sleep 1
done
if (( found == 0 )); then
  fail "в дереве $APP нет webarea/кнопок (приложение ещё загружается или accessibility не работает)"
fi
ok "webarea и кнопки видны в дереве доступности"

report_summary
echo "PASSED"
