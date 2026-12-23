#!/usr/bin/env bash
# run.sh — dispatcher for the manual agent-desktop interop tests.
#
# Usage (from stauri-app/):
#   ./tests/interop/run.sh --check          # environment and client detection
#   ./tests/interop/run.sh --list           # available scenarios
#   ./tests/interop/run.sh stauri-entry     # run scenarios/stauri-entry.sh
#   ./tests/interop/run.sh status-desktop-1to1  # automated 1:1 (needs password)
#   ./tests/interop/run.sh --help
#
# `--check` never starts a client and changes nothing.
# Scenarios/*.md are agent/manual playbooks, not runnable scripts; they are
# listed by --list.

set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
cd "$ROOT"

source "$HERE/lib.sh"

check_env() {
  local fail=0
  echo "=== Проверка окружения interop-тестов ==="

  if command -v agent-desktop >/dev/null 2>&1; then
    echo "  ✓ agent-desktop: $(command -v agent-desktop) ($(agent-desktop version 2>/dev/null | python3 -c 'import json,sys; d=json.load(sys.stdin); print(d.get("data",{}).get("version","?"))' 2>/dev/null || echo '?'))"
  else
    echo "  ! agent-desktop не в PATH — будет использован npx -y agent-desktop"
  fi

  local out
  if out="$(npx -y agent-desktop status 2>&1)"; then
    printf '%s\n' "$out" | python3 -c '
import json, sys
d = json.load(sys.stdin)
p = (d.get("data") or {}).get("permissions", {}).get("accessibility", {}).get("state")
print("  ✓ accessibility:", p)
sys.exit(0 if p == "granted" else 1)
' || fail=1
  else
    echo "  ✗ agent-desktop status не выполнился: $out" >&2
    fail=1
  fi

  if command -v python3 >/dev/null 2>&1; then
    echo "  ✓ python3: $(command -v python3)"
  else
    echo "  ✗ нет python3" >&2
    fail=1
  fi

  if command -v tesseract >/dev/null 2>&1; then
    echo "  ✓ tesseract: $(command -v tesseract)"
  else
    echo "  ! tesseract не найден (нужен для status-desktop-1to1)"
  fi

  if [[ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]]; then
    echo "  ✓ графическая сессия: display=${DISPLAY:-} wayland=${WAYLAND_DISPLAY:-}"
  else
    echo "  ✗ нет DISPLAY/WAYLAND_DISPLAY — нужна графическая сессия" >&2
    fail=1
  fi

  local sd lb
  sd="$(find_status_desktop || true)"
  if [[ -n "$sd" ]]; then
    echo "  ✓ Status Desktop: $sd"
  else
    echo "  ! Status Desktop не найден (STATUS_DESKTOP=...)"
  fi
  lb="$(find_logos_basecamp || true)"
  if [[ -n "$lb" ]]; then
    echo "  ✓ Logos Basecamp: $lb"
  else
    echo "  ! Logos Basecamp не найден (LOGOS_BASECAMP=...)"
  fi
  echo "  Qt/QML клиентам нужен QT_ACCESSIBILITY=1."
  echo
  if (( fail )); then
    echo "Окружение не готово." >&2
    return 1
  fi
  echo "Окружение готово."
}

case "${1:-}" in
  --help|-h)
    awk 'NR > 1 && /^#/ { sub(/^# ?/, ""); print; next } NR > 1 { exit }' "$0"
    ;;
  --check)
    check_env
    ;;
  --list)
    echo "Runnable scenarios (agent-desktop):"
    for f in "$HERE"/scenarios/*.sh; do
      [[ -f "$f" ]] || continue
      echo "  $(basename "$f" .sh)"
    done
    echo
    echo "Official-client playbooks (manual / agent-guided):"
    for f in "$HERE"/scenarios/*.md; do
      [[ -f "$f" ]] || continue
      echo "  $(basename "$f" .md)"
    done
    ;;
  "")
    echo "Использование: $0 {--check|--list|<scenario>}" >&2
    exit 2
    ;;
  *)
    if [[ -f "$HERE/scenarios/$1.sh" ]]; then
      exec bash "$HERE/scenarios/$1.sh" "${@:2}"
    elif [[ -f "$HERE/scenarios/$1.md" ]]; then
      echo "Сценарий $1 — playbook для агента/человека:"
      echo "  $HERE/scenarios/$1.md"
      echo "Запустите его через skill interop-tests или выполните шаги вручную."
      exit 0
    else
      echo "Нет сценария $1 (см. $0 --list)" >&2
      exit 2
    fi
    ;;
esac
