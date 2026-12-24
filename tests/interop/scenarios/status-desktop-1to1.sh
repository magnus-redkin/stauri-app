#!/usr/bin/env bash
# status-desktop-1to1.sh — Stauri Desktop ↔ official Status Desktop 1:1 message interop test.
#
# Usage (from stauri-app/):
#   STATUS_INTEROP_PASSWORD='...' ./tests/interop/run.sh status-desktop-1to1
#   ./tests/interop/run.sh status-desktop-1to1 --keep
#
# Manual invocation (terminal):
#   ./tests/interop/run.sh --check
#   STATUS_INTEROP_PASSWORD='...' ./tests/interop/run.sh status-desktop-1to1
#   STATUS_INTEROP_PASSWORD='...' ./tests/interop/run.sh status-desktop-1to1 --keep
#
# Invocation through the interop-tests skill (Claude Code):
#   /interop-tests run the status-desktop-1to1 scenario
#   /interop-tests run status-desktop-1to1 with --keep
# Export STATUS_INTEROP_PASSWORD in the environment before starting Claude
# Code, or run the scenario in a terminal where the script can prompt for the
# password; never paste the password into chat and never commit it.
#
# The script attaches to a running Status Desktop started with -d=<profile>, or
# launches it with that profile from the AppImage directory. It logs in when
# the login screen is shown, launches Stauri with isolated data/config
# directories, creates a fresh test profile, sends a contact request through
# the Status profile link, accepts it in Status Desktop, and exchanges a 1:1
# message in each direction:
#   - Stauri -> Status Desktop is verified in the Status Desktop tree;
#   - Status Desktop -> Stauri is verified by OCR of the Stauri window
#     screenshot, because Stauri's WebKitGTK tree exposes buttons and inputs
#     but not message text.
#
# Options:
#   --keep        keep the temporary directory with logs and screenshots
#   --help        print this help
#
# Environment:
#   STATUS_DESKTOP            path to StatusIm-Desktop AppImage (auto-detected)
#   STATUS_PROFILE            Status Desktop -d= profile directory (default: interop)
#   STATUS_INTEROP_PASSWORD   password of that profile (prompted if not set)
#   STAURI_BIN                Stauri binary/AppImage; default: release build if present,
#                             else debug build with `pnpm dev`
#   STAURI_DEV                1/0 override for the vite dev-server requirement
#   STAURI_APP                accessibility app name of the Stauri window (auto-detected)
#   INTEROP_TIMEOUT           seconds to wait for UI and delivery (default: 180)
#   INTEROP_STAURI_DIR        reuse this data/config directory (default: fresh temp dir)
#   STAURI_INTEROP_PIN        PIN for the temporary Stauri profile (default: Interop#2026)
#   INTEROP_STAURI_NAME       display name for the temporary Stauri profile
#   INTEROP_KEEP=1            same as --keep

set -uo pipefail

source "$(dirname "${BASH_SOURCE[0]}")/../lib.sh"
TREE="$INTEROP_DIR/tree.py"

KEEP="${INTEROP_KEEP:-0}"
for arg in "$@"; do
  case "$arg" in
    --keep) KEEP=1 ;;
    --help|-h)
      awk 'NR > 1 && /^#/ { sub(/^# ?/, ""); print; next } NR > 1 { exit }' "$0"
      exit 0
      ;;
    *)
      echo "неизвестный аргумент: $arg" >&2
      exit 2
      ;;
  esac
done

cd "$ROOT"

TIMEOUT="${INTEROP_TIMEOUT:-180}"
STATUS_PROFILE="${STATUS_PROFILE:-interop}"
STATUS_APP="${STATUS_APP:-nim_status_client}"
STAURI_PIN="${STAURI_INTEROP_PIN:-Interop#2026}"
RUN_ID="$(date +%H%M%S)"
STAURI_NAME="${INTEROP_STAURI_NAME:-}"
STATUS_PASSWORD="${STATUS_INTEROP_PASSWORD:-}"
STAURI_APP="${STAURI_APP:-}"
STAURI_BIN="${STAURI_BIN:-}"
STAURI_DEV="${STAURI_DEV:-}"

STATE=""
STATE_CREATED=0
STARTED_STATUS=0
STARTED_STAURI=0
STARTED_VITE=0
STATUS_PID=""
STAURI_PID=""
VITE_PID=""
SUCCESS=0
CLIPBOARD_ORIG=""
CLIPBOARD_HAS_TEXT=0
STAURI_DEV_BIN=0

# --- agent-desktop helpers -------------------------------------------------

# snap_app <app> [extra args...] — interactive snapshot of the app.
snap_app() {
  local app="$1"; shift
  ad snapshot --app "$app" -i --compact --max-depth 30 --timeout-ms 15000 "$@"
}

# find_now <app> <tree.py filter args...> — one snapshot, print first ref.
find_now() {
  local app="$1"; shift
  local out
  out="$(snap_app "$app" 2>/dev/null)" || return 1
  printf '%s\n' "$out" | python3 "$TREE" find --visible "$@"
}

# wait_for_ref <app> <timeout> <tree.py filter args...> — poll for a visible ref.
wait_for_ref() {
  local app="$1" timeout="$2"; shift 2
  local end=$((SECONDS + timeout)) out ref
  while (( SECONDS < end )); do
    out="$(snap_app "$app" 2>/dev/null)" || { sleep 1; continue; }
    if ref="$(printf '%s\n' "$out" | python3 "$TREE" find --visible "$@" 2>/dev/null)" && [[ -n "$ref" ]]; then
      printf '%s\n' "$ref"
      return 0
    fi
    sleep 1
  done
  return 1
}

# app_focus <app> — bring the window to front for physical key/clipboard input.
app_focus() {
  ad focus-window --headed --app "$1" >/dev/null 2>&1 || true
}

# --- cleanup ---------------------------------------------------------------

cleanup() {
  local rc=$?
  if (( CLIPBOARD_HAS_TEXT )); then
    ad clipboard-set --headed "$CLIPBOARD_ORIG" >/dev/null 2>&1 || true
  fi

  if (( STARTED_STAURI )); then
    ad close-app --app "${STAURI_APP:-tauri-app}" >/dev/null 2>&1 || true
    sleep 1
    if [[ -n "$STAURI_PID" ]] && kill -0 "$STAURI_PID" 2>/dev/null; then
      kill "$STAURI_PID" 2>/dev/null || true
    fi
  fi

  if (( STARTED_VITE )) && [[ -n "$VITE_PID" ]]; then
    kill -- -"$VITE_PID" 2>/dev/null || kill "$VITE_PID" 2>/dev/null || true
  fi

  if (( STARTED_STATUS )); then
    ad close-app --app "$STATUS_APP" >/dev/null 2>&1 || true
    sleep 1
    pkill -f "nim_status_client.*-d[= ]$STATUS_PROFILE" 2>/dev/null || true
    pkill -f "StatusIm-Desktop.*-d[= ]$STATUS_PROFILE" 2>/dev/null || true
    if [[ -n "$STATUS_PID" ]] && kill -0 "$STATUS_PID" 2>/dev/null; then
      kill "$STATUS_PID" 2>/dev/null || true
    fi
  fi

  if [[ -n "$STATE" ]]; then
    if (( SUCCESS == 0 || KEEP == 1 )); then
      echo "Каталог состояния сохранён: $STATE" >&2
    elif (( STATE_CREATED )); then
      rm -rf "$STATE"
    fi
  fi

  exit "$rc"
}
trap cleanup EXIT

# --- Status Desktop --------------------------------------------------------

# status_window_app — app name of the Status Desktop window, if any.
status_window_app() {
  local out
  out="$(ad list-windows 2>/dev/null)" || return 1
  printf '%s\n' "$out" | python3 -c '
import json, sys
d = json.load(sys.stdin)
for w in d.get("data") or []:
    if "Status Desktop" in (w.get("title") or "") or w.get("app_name") == "nim_status_client":
        print(w.get("app_name") or "nim_status_client")
        sys.exit(0)
sys.exit(1)
'
}

# status_profile_running — whether nim_status_client runs with the expected -d.
status_profile_running() {
  pgrep -af "nim_status_client.*-d[= ]$STATUS_PROFILE" >/dev/null 2>&1
}

# status_launch — launch Status Desktop with -d=<STATUS_PROFILE>.
status_launch() {
  local sd_path sd_dir
  sd_path="$(find_status_desktop || true)"
  if [[ -z "$sd_path" ]]; then
    fail "Status Desktop не найден (задайте STATUS_DESKTOP=/path/StatusIm-Desktop-....AppImage)"
  fi
  if [[ ! -x "$sd_path" ]]; then
    fail "Status Desktop не исполняемый: $sd_path"
  fi
  sd_dir="$(dirname "$sd_path")"
  step "Запуск Status Desktop с профилем -d=$STATUS_PROFILE"
  (
    cd "$sd_dir" || exit 1
    QT_ACCESSIBILITY=1 nohup "$sd_path" "-d=$STATUS_PROFILE" >"$STATE/status-desktop.log" 2>&1 &
    echo $! >"$STATE/status.pid"
  )
  STATUS_PID="$(cat "$STATE/status.pid" 2>/dev/null || true)"
  STARTED_STATUS=1
  echo "  ✓ запущен: $sd_path -d=$STATUS_PROFILE (pid ${STATUS_PID:-?})"
}

# status_header_is <name> — whether the open chat header shows <name>.
status_header_is() {
  local name="$1" out
  out="$(ad snapshot --app "$STATUS_APP" --compact --max-depth 40 --timeout-ms 15000 2>/dev/null)" || return 1
  # The header static text has no ref_id, so read its name attribute.
  [[ "$(printf '%s\n' "$out" | python3 "$TREE" find --visible --role statictext \
    --native-contains "chatInfoBtnInHeader" --name "$name" --attr name 2>/dev/null || true)" == "$name" ]]
}

# status_open_chat <name> — open the chat with the contact <name>.
# Status Desktop exposes chat list rows without an accessible name; the contact
# name is part of the row's native_id (StatusDraggableListItem). Semantic clicks
# on QML list rows do nothing, so the row is clicked by its screen center.
status_open_chat() {
  local name="$1"
  local end=$((SECONDS + 30)) out center
  while (( SECONDS < end )); do
    out="$(ad snapshot --app "$STATUS_APP" --compact --max-depth 40 --timeout-ms 15000 --include-bounds 2>/dev/null)" || { sleep 1; continue; }
    center="$(printf '%s\n' "$out" | python3 "$TREE" center --visible --role button \
      --native-contains "StatusDraggableListItem" --native-contains "$name" 2>/dev/null || true)"
    if [[ -n "$center" ]]; then
      app_focus "$STATUS_APP"
      ad mouse-click --headed --xy "$center" >/dev/null 2>&1 || true
      sleep 1.5
      if status_header_is "$name"; then
        return 0
      fi
    fi
    sleep 1
  done
  return 1
}

# status_wait_window — wait for the Status Desktop window and its a11y tree.
status_wait_window() {
  local end=$((SECONDS + 120)) app out
  while (( SECONDS < end )); do
    if app="$(status_window_app 2>/dev/null)" && [[ -n "$app" ]]; then
      STATUS_APP="$app"
      break
    fi
    sleep 1
  done
  [[ -n "${STATUS_APP:-}" ]] || fail "окно Status Desktop не появилось"
  end=$((SECONDS + 60))
  while (( SECONDS < end )); do
    if out="$(snap_app "$STATUS_APP" 2>/dev/null)" && printf '%s\n' "$out" | python3 "$TREE" find --visible --role button >/dev/null 2>&1; then
      return 0
    fi
    sleep 2
  done
  fail "дерево accessibility Status Desktop пусто (нужен QT_ACCESSIBILITY=1 и графическая сессия)"
}

# status_find_messages_navbar — visible Messages nav button ref.
status_ids_login_screen() {
  find_now "$STATUS_APP" --role textfield --name "Password" >/dev/null 2>&1
}

# status_login — log in if the password screen is visible.
status_login() {
  local out pw_ref login_ref end
  end=$((SECONDS + 30))
  while (( SECONDS < end )); do
    if out="$(snap_app "$STATUS_APP" 2>/dev/null)" && printf '%s\n' "$out" | python3 "$TREE" find --visible --role textfield --name "Password" >/dev/null 2>&1; then
      break
    fi
    if find_now "$STATUS_APP" --role button --native-suffix "Messages-navbar" >/dev/null 2>&1; then
      return 0
    fi
    sleep 2
  done

  pw_ref="$(find_now "$STATUS_APP" --role textfield --name "Password" 2>/dev/null || true)"
  if [[ -z "$pw_ref" ]]; then
    # Already logged in.
    return 0
  fi

  if [[ -z "$STATUS_PASSWORD" ]]; then
    if [[ -t 0 ]]; then
      read -r -s -p "Пароль профиля Status Desktop ($STATUS_PROFILE): " STATUS_PASSWORD
      echo >&2
    else
      fail "не задан STATUS_INTEROP_PASSWORD для профиля Status Desktop «$STATUS_PROFILE»"
    fi
  fi
  [[ -n "$STATUS_PASSWORD" ]] || fail "пустой пароль профиля Status Desktop"

  step "Вход в Status Desktop"
  ad type "$pw_ref" "$STATUS_PASSWORD" >/dev/null 2>&1 || fail "не удалось ввести пароль Status Desktop"
  sleep 0.3
  login_ref="$(find_now "$STATUS_APP" --role button --name "Log In" 2>/dev/null || true)"
  [[ -n "$login_ref" ]] || fail "кнопка Log In не найдена"
  ad click "$login_ref" >/dev/null 2>&1 || fail "не удалось нажать Log In"

  end=$((SECONDS + 90))
  while (( SECONDS < end )); do
    if find_now "$STATUS_APP" --role button --native-suffix "Messages-navbar" >/dev/null 2>&1; then
      ok "вход выполнен"
      return 0
    fi
    sleep 2
  done
  fail "Status Desktop не вошёл в профиль (проверьте пароль)"
}

# status_dismiss_onboarding — click Skip on an introductory dialog, if shown.
status_dismiss_onboarding() {
  local try ref
  for try in 1 2 3; do
    ref="$(find_now "$STATUS_APP" --role button --name "Skip" --name "Skip for now" 2>/dev/null || true)"
    if [[ -z "$ref" ]]; then
      return 0
    fi
    ad click "$ref" >/dev/null 2>&1 || return 0
    sleep 0.7
  done
}

# status_profile_link — open Share profile, read the link, close the dialog.
status_profile_link() {
  local share out link end
  step "Ссылка профиля Status Desktop"
  share="$(wait_for_ref "$STATUS_APP" "$TIMEOUT" --role button --native-suffix "shareProfileButton")" \
    || fail "кнопка Share profile в Status Desktop не найдена"
  ad click "$share" >/dev/null 2>&1 || fail "не удалось открыть Share profile"
  sleep 0.7

  end=$((SECONDS + 30))
  while (( SECONDS < end )); do
    out="$(snap_app "$STATUS_APP" 2>/dev/null)" || { sleep 1; continue; }
    link="$(printf '%s\n' "$out" | python3 "$TREE" find --visible --native-suffix "profileLinkInput" --attr name 2>/dev/null || true)"
    if [[ "$link" =~ ^https://status\.app/u/[^[:space:]]+#[1-9A-Za-z]+$ ]]; then
      app_focus "$STATUS_APP"
      ad press --headed --app "$STATUS_APP" Escape >/dev/null 2>&1 || true
      sleep 0.7
      printf '%s\n' "$link"
      return 0
    fi
    sleep 1
  done
  fail "не удалось прочитать ссылку профиля Status Desktop"
}

# status_activity_open — open Activity Center with a physical click on its nav button.
status_activity_open() {
  local out center
  out="$(snap_app "$STATUS_APP" --include-bounds 2>/dev/null)" || return 1
  if printf '%s\n' "$out" | python3 "$TREE" find --visible --native-contains "activityCenterGroupButton" >/dev/null 2>&1; then
    return 0
  fi
  center="$(printf '%s\n' "$out" | python3 "$TREE" center --visible --role checkbox --native-suffix "Activity Center-navbar" 2>/dev/null || true)"
  [[ -n "$center" ]] || return 1
  app_focus "$STATUS_APP"
  ad mouse-click --headed --xy "$center" >/dev/null 2>&1 || return 1
  sleep 1
  out="$(snap_app "$STATUS_APP" 2>/dev/null)" || return 1
  printf '%s\n' "$out" | python3 "$TREE" find --visible --native-contains "activityCenterGroupButton" >/dev/null 2>&1
}

# status_accept_until_chat <name> <timeout> — accept pending contact requests
# until the chat with the given display name opens. Accept buttons have
# identical accessibility names, so agent-desktop refuses to click a ref when
# several notification cards exist; the button is clicked by its screen center
# instead. Older pending requests left in the test profile are accepted too,
# so one stale notification cannot hide the request from the current run.
status_accept_until_chat() {
  local name="$1" timeout="$2"
  local end=$((SECONDS + timeout)) out center
  status_activity_open || fail "не удалось открыть Activity Center Status Desktop"
  while (( SECONDS < end )); do
    if status_has_text "$name"; then
      return 0
    fi
    out="$(snap_app "$STATUS_APP" --include-bounds 2>/dev/null)" || { sleep 2; continue; }
    if ! printf '%s\n' "$out" | python3 "$TREE" find --visible --native-contains "activityCenterGroupButton" >/dev/null 2>&1; then
      status_activity_open || true
      sleep 1
      continue
    fi
    center="$(printf '%s\n' "$out" | python3 "$TREE" center --visible --role button --native-suffix "notificationAcceptBtn" 2>/dev/null || true)"
    if [[ -n "$center" ]]; then
      app_focus "$STATUS_APP"
      ad mouse-click --headed --xy "$center" >/dev/null 2>&1 || true
      sleep 1.5
      continue
    fi
    sleep 2
  done
  return 1
}

# status_has_text <text> — check the Status a11y tree for a text.
# Uses a full snapshot (not interactive-only): chat names and message bodies are
# static text nodes, which `-i` drops.
status_has_text() {
  local text="$1" out
  out="$(ad snapshot --app "$STATUS_APP" --compact --max-depth 30 --timeout-ms 15000 2>/dev/null)" || return 1
  printf '%s\n' "$out" | python3 "$TREE" has-text "$text" --exclude-native-suffix messageInputField >/dev/null 2>&1
}

# status_wait_text <text> <timeout> — wait until the message appears in Status Desktop.
status_wait_text() {
  local text="$1" timeout="$2"
  local end=$((SECONDS + timeout))
  while (( SECONDS < end )); do
    if status_has_text "$text"; then
      return 0
    fi
    sleep 2
  done
  return 1
}

# status_send_message <text> — type into the open chat and press Return.
status_send_message() {
  local text="$1" field
  field="$(find_now "$STATUS_APP" --role textfield --native-suffix "messageInputField" 2>/dev/null || true)"
  [[ -n "$field" ]] || return 1
  app_focus "$STATUS_APP"
  ad type "$field" "$text" >/dev/null 2>&1 || return 1
  sleep 0.3
  ad focus --headed "$field" >/dev/null 2>&1 || true
  app_focus "$STATUS_APP"
  ad press --headed --app "$STATUS_APP" Return >/dev/null 2>&1
}

# --- Stauri Desktop --------------------------------------------------------

# find_stauri_bin — choose the binary to launch.
find_stauri_bin() {
  if [[ -n "$STAURI_BIN" ]]; then
    printf '%s\n' "$STAURI_BIN"
    return 0
  fi
  local release="$ROOT/src-tauri/target/release/tauri-app"
  local debug="$ROOT/src-tauri/target/debug/tauri-app"
  local appimage
  if [[ -x "$release" ]]; then
    printf '%s\n' "$release"
    return 0
  fi
  appimage="$(ls -1 "$ROOT"/src-tauri/target/release/bundle/appimage/*.AppImage 2>/dev/null | sort | tail -1 || true)"
  if [[ -n "$appimage" && -x "$appimage" ]]; then
    printf '%s\n' "$appimage"
    return 0
  fi
  if [[ -x "$debug" ]]; then
    printf '%s\n' "$debug"
    return 0
  fi
  return 1
}

# port_open <port> — whether a TCP listener is already accepting connections.
port_open() {
  python3 - "$1" <<'PY'
import socket, sys
s = socket.socket()
s.settimeout(0.5)
try:
    s.connect(("127.0.0.1", int(sys.argv[1])))
    sys.exit(0)
except OSError:
    sys.exit(1)
PY
}

# stauri_wait_window — wait for Stauri window and set STAURI_APP.
stauri_wait_window() {
  local end=$((SECONDS + 120)) out app
  while (( SECONDS < end )); do
    out="$(ad list-windows 2>/dev/null || true)"
    app="$(printf '%s\n' "$out" | python3 -c '
import json, sys
d = json.load(sys.stdin)
wanted = sys.argv[1]
for w in d.get("data") or []:
    title = w.get("title") or ""
    name = w.get("app_name") or ""
    if wanted:
        if name == wanted:
            print(name); sys.exit(0)
    elif "Stauri" in title:
        print(name); sys.exit(0)
sys.exit(1)
' "${STAURI_APP:-}" 2>/dev/null || true)"
    if [[ -n "$app" ]]; then
      STAURI_APP="$app"
      return 0
    fi
    sleep 1
  done
  return 1
}

# stauri_ready — wait until the Stauri webview exposes buttons.
stauri_ready() {
  local end=$((SECONDS + 120))
  while (( SECONDS < end )); do
    if find_now "$STAURI_APP" --role button >/dev/null 2>&1; then
      return 0
    fi
    sleep 1
  done
  return 1
}

# stauri_click <ref> — headless semantic click, then focus+Return fallback.
stauri_click() {
  local ref="$1"
  if ad click "$ref" >/dev/null 2>&1; then
    sleep 0.4
    return 0
  fi
  app_focus "$STAURI_APP"
  ad focus --headed "$ref" >/dev/null 2>&1 || true
  ad press --headed --app "$STAURI_APP" Return >/dev/null 2>&1
  sleep 0.4
}

# stauri_paste <ref> <text> — paste text into a focused WebKit field via clipboard.
stauri_paste() {
  local ref="$1" text="$2"
  app_focus "$STAURI_APP"
  ad focus --headed "$ref" >/dev/null 2>&1 || true
  ad clipboard-set --headed "$text" >/dev/null 2>&1 || return 1
  ad press --headed --app "$STAURI_APP" ctrl+v >/dev/null 2>&1
  sleep 0.5
}

# stauri_click_label <timeout> <labels...> — find a button by exact name and click it.
stauri_click_label() {
  local timeout="$1"; shift
  local args=() label ref
  for label in "$@"; do
    args+=(--name "$label")
  done
  ref="$(wait_for_ref "$STAURI_APP" "$timeout" --role button "${args[@]}")" || return 1
  stauri_click "$ref"
}

# stauri_click_create — start profile creation from a clean profile.
stauri_click_create() {
  local ref
  ref="$(find_now "$STAURI_APP" --role button --name "Создать профиль" --name "Create Profile" 2>/dev/null || true)"
  [[ -n "$ref" ]] || return 1
  stauri_click "$ref"
}

# stauri_create_profile — full fresh-profile flow (PIN twice, skip seed, name).
stauri_create_profile() {
  local field continue_ref value
  step "Создание тестового профиля Stauri"

  step "  PIN (1/2)"
  field="$(wait_for_ref "$STAURI_APP" 30 --role textfield --name-contains "PIN")" \
    || fail "не найдено поле PIN при создании профиля"
  stauri_paste "$field" "$STAURI_PIN" || fail "не удалось ввести PIN"
  wait_for_ref "$STAURI_APP" 10 --role option --name-contains "✓" >/dev/null \
    || fail "PIN не принят (правила пароля не отмечены)"
  stauri_click_label 10 "Продолжить" "Continue" || fail "кнопка Продолжить не найдена"

  step "  PIN (2/2)"
  field="$(wait_for_ref "$STAURI_APP" 30 --role textfield --name "Повторите PIN" --name "Repeat the PIN")" \
    || fail "не найдено поле повтора PIN"
  stauri_paste "$field" "$STAURI_PIN" || fail "не удалось повторить PIN"
  wait_for_ref "$STAURI_APP" 10 --role option --name-contains "✓" >/dev/null \
    || fail "повтор PIN не принят"
  stauri_click_label 10 "Продолжить" "Continue" || fail "кнопка Продолжить не найдена"

  step "  Сид-фраза (пропуск)"
  stauri_click_label "$TIMEOUT" "Пропустить пока" "Skip for now" \
    || fail "не найдена кнопка пропуска сид-фразы"

  step "  Отображаемое имя"
  field="$(wait_for_ref "$STAURI_APP" "$TIMEOUT" --role textfield --name "Отображаемое имя" --name "Display name")" \
    || fail "не найдено поле отображаемого имени"
  stauri_paste "$field" "$STAURI_NAME" || fail "не удалось ввести имя профиля"
  value="$(find_now "$STAURI_APP" --role textfield --name "Отображаемое имя" --name "Display name" --attr value 2>/dev/null || true)"
  [[ "$value" == "$STAURI_NAME" ]] || fail "имя профиля не попало в поле: '$value'"
  stauri_click_label 10 "Продолжить" "Continue" || fail "кнопка Продолжить не найдена"

  ok "профиль Stauri создан: $STAURI_NAME"
  printf '%s\n' "$STAURI_NAME" >"$STATE/profile-name"
}

# stauri_login_existing — open a saved test profile with STAURI_PIN.
stauri_login_existing() {
  local ref field
  step "Вход в сохранённый профиль Stauri"
  ref="$(wait_for_ref "$STAURI_APP" "$TIMEOUT" --role button --name-contains "0x")" \
    || fail "сохранённый профиль Stauri не найден в списке"
  stauri_click "$ref"
  field="$(wait_for_ref "$STAURI_APP" 30 --role textfield --name-contains "PIN")" \
    || fail "не найдено поле PIN для сохранённого профиля"
  stauri_paste "$field" "$STAURI_PIN" || fail "не удалось ввести PIN"
  stauri_click_label 10 "Продолжить" "Continue" || fail "кнопка Продолжить не найдена"
  ok "профиль Stauri открыт"
}

# stauri_launch — start Vite when needed and launch Stauri with isolated dirs.
stauri_launch() {
  local end
  if [[ -z "$STAURI_BIN" ]]; then
    STAURI_BIN="$(find_stauri_bin || true)"
  fi
  [[ -n "$STAURI_BIN" ]] || fail "не найден бинарник Stauri (задайте STAURI_BIN=...)"
  [[ -x "$STAURI_BIN" ]] || fail "бинарник Stauri не исполняемый: $STAURI_BIN"

  if [[ -z "$STAURI_DEV" ]]; then
    if [[ "$STAURI_BIN" == *"/debug/"* ]]; then
      STAURI_DEV_BIN=1
    else
      STAURI_DEV_BIN=0
    fi
  else
    STAURI_DEV_BIN="$STAURI_DEV"
  fi

  if (( STAURI_DEV_BIN )) && ! port_open 1420; then
    step "Запуск Vite dev server (localhost:1420)"
    setsid bash -c "cd '$ROOT' && exec pnpm dev" >"$STATE/vite.log" 2>&1 &
    VITE_PID=$!
    STARTED_VITE=1
    end=$((SECONDS + 60))
    while (( SECONDS < end )); do
      if port_open 1420; then
        break
      fi
      sleep 1
    done
    port_open 1420 || fail "Vite не поднялся на localhost:1420 (см. $STATE/vite.log)"
    echo "  ✓ Vite запущен"
  fi

  step "Запуск Stauri"
  STAURI_DATA_DIR="$DATA" STAURI_CONFIG_DIR="$CONFIG" RUST_LOG=info \
    nohup "$STAURI_BIN" >"$STATE/app.log" 2>&1 &
  STAURI_PID=$!
  STARTED_STAURI=1
  echo "  ✓ запущен: $STAURI_BIN (pid $STAURI_PID)"
  stauri_wait_window || fail "окно Stauri не появилось"
  stauri_ready || fail "дерево accessibility Stauri не готово (webview не загрузился?)"
  echo "  ✓ окно Stauri: app=$STAURI_APP"
}

# stauri_open_chat — go from the main screen to the chat screen.
stauri_open_chat() {
  step "Открытие раздела Чат"
  stauri_click_label "$TIMEOUT" "Чат" "Chat" || fail "кнопка Чат не найдена"
  wait_for_ref "$STAURI_APP" "$TIMEOUT" --role button --name "Подключить по приглашению" --name "Join by invite" >/dev/null \
    || fail "экран чата не открылся"
}

# stauri_send_contact_request <link> — paste the invite link and connect.
stauri_send_contact_request() {
  local link="$1" ref field value
  step "Запрос в контакты из Stauri"
  stauri_click_label 30 "Подключить по приглашению" "Join by invite" \
    || fail "кнопка подключения по приглашению не найдена"
  field="$(wait_for_ref "$STAURI_APP" 30 --role textfield --name "Ссылка-приглашение" --name "Invite link")" \
    || fail "не найдено поле ссылки-приглашения"
  stauri_paste "$field" "$link" || fail "не удалось вставить ссылку-приглашение"
  value="$(find_now "$STAURI_APP" --role textfield --name "Ссылка-приглашение" --name "Invite link" --attr value 2>/dev/null || true)"
  [[ "$value" == "$link" ]] || fail "ссылка не попала в поле приглашения"
  stauri_click_label 30 "Подключиться" "Connect" || fail "кнопка Подключиться не найдена"
  echo "  ✓ запрос отправлен"
}

# stauri_find_chat_row — one snapshot, print the 1:1 chat row ref.
# Stauri renders each chat row as a button sharing a parent with its "Remove
# from list" button. External RSS rows are excluded by the arrow in the name.
stauri_find_chat_row() {
  local out
  out="$(snap_app "$STAURI_APP" 2>/dev/null)" || return 1
  printf '%s\n' "$out" | python3 "$TREE" sibling --visible --role button \
    --sibling-name "Убрать из списка" --sibling-name "Remove from list" \
    --name-not-contains "↗" 2>/dev/null
}

# stauri_wait_chat_row <timeout> — poll for the 1:1 chat row in the list.
stauri_wait_chat_row() {
  local timeout="$1"
  local end=$((SECONDS + timeout)) ref
  while (( SECONDS < end )); do
    if ref="$(stauri_find_chat_row)" && [[ -n "$ref" ]]; then
      printf '%s\n' "$ref"
      return 0
    fi
    sleep 1
  done
  return 1
}

# stauri_open_contact_chat — activate the 1:1 chat item and wait for the composer.
# If the row is clicked while it still carries the outgoing request, the selected
# chat copy can stay in `isRequestSent` after acceptance; re-clicking re-selects
# the refreshed row and reveals the composer.
stauri_open_contact_chat() {
  local end=$((SECONDS + TIMEOUT)) ref wait_end
  while (( SECONDS < end )); do
    ref="$(stauri_find_chat_row 2>/dev/null || true)"
    if [[ -n "$ref" ]]; then
      stauri_click "$ref"
      wait_end=$((SECONDS + 8))
      while (( SECONDS < wait_end )); do
        if find_now "$STAURI_APP" --role textfield --name "Type a message..." >/dev/null 2>&1; then
          return 0
        fi
        sleep 1
      done
    fi
    sleep 2
  done
  fail "поле ввода сообщения Stauri не появилось"
}

# stauri_send_message <text> — paste and send a message in the open Stauri chat.
stauri_send_message() {
  local text="$1" field
  field="$(find_now "$STAURI_APP" --role textfield --name "Type a message..." 2>/dev/null || true)"
  [[ -n "$field" ]] || return 1
  stauri_paste "$field" "$text" || return 1
  stauri_click_label 10 "Отправить" "Send" || return 1
}

# stauri_ocr_has_text <text> <png> — check the Stauri window screenshot via tesseract.
stauri_ocr_has_text() {
  local text="$1" png="$2" out
  ad screenshot --app "$STAURI_APP" "$png" >/dev/null 2>&1 || return 1
  out="$(tesseract "$png" stdout --psm 11 -l eng 2>/dev/null || true)"
  if printf '%s\n' "$out" | grep -Fq -- "$text"; then
    return 0
  fi
  out="$(tesseract "$png" stdout --psm 6 -l eng 2>/dev/null || true)"
  printf '%s\n' "$out" | grep -Fq -- "$text"
}

# stauri_wait_text <text> <timeout> — wait for the message to appear in Stauri.
stauri_wait_text() {
  local text="$1" timeout="$2"
  local end=$((SECONDS + timeout))
  while (( SECONDS < end )); do
    if stauri_ocr_has_text "$text" "$STATE/stauri-last.png"; then
      return 0
    fi
    sleep 2
  done
  return 1
}

# --- main ------------------------------------------------------------------

step "Проверка окружения"
require_agent_desktop
ok "agent-desktop accessibility granted"
command -v python3 >/dev/null 2>&1 || fail "нужен python3"
command -v tesseract >/dev/null 2>&1 || fail "нужен tesseract (проверка сообщений в окне Stauri по скриншоту)"
command -v setsid >/dev/null 2>&1 || fail "нужен setsid"

# Remember the clipboard so the test does not leave a password or link in it.
orig_clip="$(ad clipboard-get 2>/dev/null || true)"
if [[ -n "$orig_clip" ]]; then
  CLIPBOARD_ORIG="$(printf '%s\n' "$orig_clip" | python3 -c '
import json, sys
try:
    d = json.load(sys.stdin)
except Exception:
    sys.exit(1)
t = (d.get("data") or {})
if d.get("ok") and t.get("type") == "text" and t.get("text"):
    sys.stdout.write(t.get("text"))
else:
    sys.exit(1)
' 2>/dev/null || true)"
  [[ -n "$CLIPBOARD_ORIG" ]] && CLIPBOARD_HAS_TEXT=1
fi

if [[ -n "${INTEROP_STAURI_DIR:-}" ]]; then
  STATE="$INTEROP_STAURI_DIR"
  mkdir -p "$STATE"
else
  STATE="$(mktemp -d "${TMPDIR:-/tmp}/stauri-interop-1to1.XXXXXX")"
  STATE_CREATED=1
fi
DATA="$STATE/data"
CONFIG="$STATE/config"
mkdir -p "$DATA" "$CONFIG"

# A reused state directory remembers the display name of its Stauri profile.
if [[ -z "$STAURI_NAME" ]]; then
  if [[ -f "$STATE/profile-name" ]]; then
    STAURI_NAME="$(cat "$STATE/profile-name")"
  else
    STAURI_NAME="Interop Stauri $RUN_ID"
  fi
fi

step "Статус Status Desktop"
if status_window_app >/dev/null 2>&1; then
  if ! status_profile_running; then
    fail "Status Desktop уже запущен, но не с профилем -d=$STATUS_PROFILE; закройте его"
  fi
  STATUS_APP="$(status_window_app)"
  echo "  ✓ используется уже запущенный Status Desktop (app=$STATUS_APP, профиль $STATUS_PROFILE)"
else
  status_launch
fi
status_wait_window
status_login
status_dismiss_onboarding
STATUS_LINK="$(status_profile_link)" || fail "ссылка профиля Status Desktop не получена"
ok "ссылка профиля Status Desktop получена"

step "Статус Stauri"
stauri_launch

# Fresh directory -> create a profile. Reused directory -> log in with the PIN.
if [[ "$(find_now "$STAURI_APP" --role button --name-contains "0x" 2>/dev/null || true)" != "" ]]; then
  stauri_login_existing
else
  stauri_click_create || fail "кнопка создания профиля не найдена"
  stauri_create_profile
fi

wait_for_ref "$STAURI_APP" "$TIMEOUT" --role button --name "Чат" --name "Chat" >/dev/null \
  || fail "главный экран Stauri не открылся"
stauri_open_chat

# Reused Stauri profile may already have the chat with Status Desktop.
# status-go can take a while to load chats after start, so wait for it instead
# of sending a duplicate contact request from an already-connected profile.
EXISTING_CHAT=""
if (( STATE_CREATED == 0 )); then
  EXISTING_CHAT="$(stauri_wait_chat_row "$TIMEOUT" 2>/dev/null || true)"
fi

if [[ -z "$EXISTING_CHAT" ]]; then
  stauri_send_contact_request "$STATUS_LINK"

  step "Принятие запроса в Status Desktop"
  status_accept_until_chat "$STAURI_NAME" "$TIMEOUT" \
    || fail "Status Desktop не открыл чат с $STAURI_NAME после принятия запроса"
  ok "запрос принят в Status Desktop"
else
  echo "  ✓ используется существующий чат с контактом"
  step "Открытие чата в Status Desktop"
  status_open_chat "$STAURI_NAME" \
    || fail "Status Desktop не открыл чат с $STAURI_NAME (для сохранённого каталога задайте INTEROP_STAURI_NAME с именем профиля Stauri)"
  ok "чат с $STAURI_NAME открыт в Status Desktop"
fi

stauri_open_contact_chat
ok "чат 1:1 открыт в Stauri"

# Message Stauri -> Status Desktop.
MSG_ST2SD="interop-1to1-stauri2sd-$RUN_ID"
step "Сообщение Stauri → Status Desktop"
stauri_send_message "$MSG_ST2SD" || fail "не удалось отправить сообщение из Stauri"
if status_wait_text "$MSG_ST2SD" "$TIMEOUT"; then
  ok "Status Desktop получил: $MSG_ST2SD"
else
  fail "Status Desktop не получил сообщение $MSG_ST2SD"
fi

# Message Status Desktop -> Stauri.
MSG_SD2ST="interop-1to1-sd2stauri-$RUN_ID"
step "Сообщение Status Desktop → Stauri"
status_send_message "$MSG_SD2ST" || fail "не удалось отправить сообщение из Status Desktop"
if stauri_wait_text "$MSG_SD2ST" "$TIMEOUT"; then
  ok "Stauri получил: $MSG_SD2ST (OCR скриншота)"
else
  fail "Stauri не получил сообщение $MSG_SD2ST (см. $STATE/stauri-last.png)"
fi

SUCCESS=1
report_summary
echo "PASSED"
