#!/usr/bin/env bash
# notes_history_spike.sh — can a late device read the history of a chat?
#
# Scenario for a personal "Notes" log: one identity, two devices.
#   1. Device A creates a public chat and sends a message while B does not exist.
#   2. Device B is restored from A's seed phrase (same key) AFTER the message.
#   3. B joins the same chat and asks the store nodes for its history.
#   4. The check: does B see A's message?
#
# This is a spike: it answers whether store-node history is usable for our build.
# Public chat on purpose — the transport/history question does not depend on
# encryption; the community variant is a separate step.
#
#   WARMUP=45 ./tests/integration/notes_history_spike.sh

source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

A_PORT=$BASE_PORT
B_PORT=$((BASE_PORT + 1))
CHAT_ID="0x$(printf 'a1%.0s' {1..32})"
TEXT="note-$RUN"

step "1. Устройство A: профиль и сообщение в личном чате"
new_profile "Notes-A" "$A_PORT"
MNEMONIC="$(call "$A_PORT" settings_getSettings | python3 -c 'import json,sys;print(json.load(sys.stdin).get("mnemonic") or "")')"
[[ -n "$MNEMONIC" ]] || fail "у профиля A нет seed-фразы"
A_PUB="$(pubkey "$A_PORT")"
call "$A_PORT" wakuext_createPublicChat "[$(json_arg "{'id': '$CHAT_ID'}")]" >/dev/null \
  || fail "A не создал чат"
sleep 5
call "$A_PORT" wakuext_sendChatMessage \
  "[$(json_arg "{'id': '', 'chatId': '$CHAT_ID', 'text': '$TEXT', 'contentType': 1, 'communityId': '', 'responseTo': ''}")]" >/dev/null \
  || fail "A не отправил сообщение"
ok "A отправил $TEXT в $CHAT_ID (key ${A_PUB:0:12}…)"
params="$(json_arg "['$CHAT_ID', '', 20]")"
A_OWN="$(call "$A_PORT" wakuext_chatMessages "$params" 2>/dev/null | python3 -c '
import json, sys
d = json.loads(sys.stdin.read()) or {}
print(len([m for m in (d.get("messages") or []) if sys.argv[1] in (m.get("text") or "")]))' "$TEXT" | tail -1 || echo 0)"
[[ "$A_OWN" -ge 1 ]] || fail "A не видит собственное сообщение — отправка не удалась"
ok "A видит собственное сообщение"
echo "  ждём, пока сообщение уйдёт в сеть и попадёт в store-узел"
sleep 30

step "2. Устройство B: тот же профиль, поднят позже"
start_node "$B_PORT" "$WORK/Notes-B"
mkdir -p "$WORK/Notes-B/data"
direct "$B_PORT" InitializeApplication \
  "{\"dataDir\":\"$WORK/Notes-B/data\",\"rootDataDir\":\"$WORK/Notes-B/data\",\"networkId\":1}" >/dev/null
RBODY=$(json_arg "{
  'mnemonic': '$MNEMONIC',
  'rootDataDir': '$WORK/Notes-B/data', 'kdfIterations': 1024, 'displayName': 'Notes-B',
  'password': '$PASSWORD', 'customizationColor': 'primary',
  'thirdpartyServicesEnabled': True, 'statusProxyStageName': 'prod',
  'logFilePath': '$WORK/Notes-B/status.log', 'logLevel': 'ERROR'}")
RES="$(direct "$B_PORT" RestoreAccountAndLogin "$RBODY")"
RERR="$(python3 -c '
import json, sys
d = json.loads(sys.argv[1])
r = d.get("result") if isinstance(d.get("result"), dict) else d
print(r.get("error") or "")' "$RES")"
[[ -z "$RERR" ]] || fail "B не восстановлен: $RERR"
wait_until "$TIMEOUT" settings_key_ready "$B_PORT" || fail "B не вошёл"
call "$B_PORT" wakuext_startMessenger >/dev/null 2>&1 || true
wait_until 60 call "$B_PORT" wakuext_chats || fail "мессенджер B не запустился"
B_PUB="$(pubkey "$B_PORT")"
[[ "$A_PUB" == "$B_PUB" ]] || fail "ключи различаются: A=$A_PUB B=$B_PUB"
ok "B: тот же ключ ${B_PUB:0:12}…"
echo "  ждём подключения к relay"
sleep "$WARMUP"

step "3. B вступает в чат; живая доставка от A"
call "$B_PORT" wakuext_createPublicChat "[$(json_arg "{'id': '$CHAT_ID'}")]" >/dev/null \
  || fail "B не вступил в чат"
LIVE="live-$RUN"
call "$A_PORT" wakuext_sendChatMessage \
  "[$(json_arg "{'id': '', 'chatId': '$CHAT_ID', 'text': '$LIVE', 'contentType': 1, 'communityId': '', 'responseTo': ''}")]" >/dev/null \
  || fail "A не отправил живое сообщение"
live_seen() {
  local params; params="$(json_arg "['$CHAT_ID', '', 20]")"
  local res; res="$(call "$1" wakuext_chatMessages "$params")" || return 1
  python3 -c '
import json, sys
d = json.loads(sys.argv[1]) or {}
sys.exit(0 if any(sys.argv[2] in (m.get("text") or "") for m in (d.get("messages") or [])) else 1)
' "$res" "$LIVE"
}
if wait_until "$TIMEOUT" live_seen "$B_PORT"; then
  ok "живая доставка работает: B получил $LIVE"
else
  echo "  ✗ живая доставка не работает за $TIMEOUT с"
fi

HISTORY_ERR="$(call "$B_PORT" wakuext_fetchMessages "[$(json_arg "{'id': '$CHAT_ID'}")]" 2>&1)"
if [[ -n "$HISTORY_ERR" ]]; then
  echo "  запрос истории вернул: $HISTORY_ERR"
else
  ok "запрос истории принят"
fi

step "4. Видит ли B сообщение, отправленное до его появления (история)"
seen() {
  local params; params="$(json_arg "['$CHAT_ID', '', 20]")"
  local res; res="$(call "$1" wakuext_chatMessages "$params")" || return 1
  python3 -c '
import json, sys
d = json.loads(sys.argv[1]) or {}
sys.exit(0 if any(sys.argv[2] in (m.get("text") or "") for m in (d.get("messages") or [])) else 1)
' "$res" "$TEXT"
}
if wait_until "$TIMEOUT" seen "$B_PORT"; then
  ok "история работает: B видит $TEXT"
else
  echo "  ✗ B не увидел сообщение за $TIMEOUT с"
  echo "  сообщения B:"
  call "$B_PORT" wakuext_chatMessages "[$CHAT_ID, \"\", 20]" 2>/dev/null | head -c 600
  echo
  echo "РЕЗУЛЬТАТ: история через store-узлы недоступна на этом стенде"
fi
