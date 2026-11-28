#!/usr/bin/env bash
# notes_pointer_spike.sh — the full Notes chain on two devices.
#
# The community channel works (notes_community_spike.sh), but a second device
# cannot guess the community id: it is assigned at creation. This spike adds the
# missing link and checks the whole chain:
#
#   1. Device A derives a personal topic from its key, creates a chat there and
#      publishes the notes community id into it; the notes themselves go into the
#      community's `general` channel.
#   2. Device B (restored from the same seed, started later) derives the same
#      topic, reads the pointer from the chat history, fetches the community by
#      that id and reads the note from the channel history.
#
# Nothing here is a new mechanism: the chat history and the community history were
# both proven separately; this checks that they compose.
#
#   WARMUP=30 ./tests/integration/notes_pointer_spike.sh

source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

A_PORT=$BASE_PORT
B_PORT=$((BASE_PORT + 1))
NOTE="note-$RUN"

# The personal topic is derived from the profile key, so both devices compute the
# same chat without any exchange. In the product this will be HKDF with a label;
# a hash of the key is enough for the spike.
topic_for() {
  local key="$1"
  printf '%s' "$key" | sha256sum | cut -c1-64 | sed 's/^/0x/'
}

chat_has() {
  local params; params="$(json_arg "['$2', '', 50]")"
  local res; res="$(call "$1" wakuext_chatMessages "$params")" || return 1
  python3 -c '
import json, sys
d = json.loads(sys.argv[1]) or {}
sys.exit(0 if any(sys.argv[2] in (m.get("text") or "") for m in (d.get("messages") or [])) else 1)
' "$res" "$3"
}

chat_text() {
  local params; params="$(json_arg "['$2', '', 50]")"
  local res; res="$(call "$1" wakuext_chatMessages "$params")" || return 1
  python3 -c '
import json, sys
d = json.loads(sys.argv[1]) or {}
texts = [m.get("text") or "" for m in (d.get("messages") or [])]
print("\n".join(t for t in texts if sys.argv[2] in t))
' "$res" "$3"
}

step "1. A: личный топик, сообщество, указатель и заметка"
new_profile "Ptr-A" "$A_PORT"
MNEMONIC="$(call "$A_PORT" settings_getSettings | python3 -c 'import json,sys;print(json.load(sys.stdin).get("mnemonic") or "")')"
[[ -n "$MNEMONIC" ]] || fail "у A нет seed-фразы"
A_PUB="$(pubkey "$A_PORT")"
TOPIC="$(topic_for "$A_PUB")"
ok "топик из ключа: ${TOPIC:0:18}…"

call "$A_PORT" wakuext_createPublicChat "[$(json_arg "{'id': '$TOPIC'}")]" >/dev/null \
  || fail "A не создал личный чат"

CREATE="$(json_arg "{
  'name': 'Notes $RUN', 'description': 'personal notes log', 'color': '#4360DF',
  'emoji': '', 'membership': 1, 'ensOnly': False, 'image': '',
  'imageAx': 0, 'imageAy': 0, 'imageBx': 0, 'imageBy': 0,
  'banner': {'imagePath': '', 'x': 0, 'y': 0, 'width': 0, 'height': 0}}")"
RES="$(call "$A_PORT" wakuext_createCommunity "[$CREATE]")"
COMMUNITY_ID="$(python3 -c 'import json,sys; d=json.loads(sys.argv[1]) or {}; print((d.get("communities") or [{}])[0].get("id") or "")' "$RES")"
CHAT_ID="$(python3 -c 'import json,sys; d=json.loads(sys.argv[1]) or {}; print((d.get("chats") or [{}])[0].get("id") or "")' "$RES")"
[[ -n "$COMMUNITY_ID" && -n "$CHAT_ID" ]] || fail "сообщество не создано: $RES"
ok "сообщество ${COMMUNITY_ID:0:14}…, канал ${CHAT_ID:0:38}…"

POINTER="notes-community:$COMMUNITY_ID"
call "$A_PORT" wakuext_sendChatMessage \
  "[$(json_arg "{'id': '', 'chatId': '$TOPIC', 'text': '$POINTER', 'contentType': 1, 'communityId': '', 'responseTo': ''}")]" >/dev/null \
  || fail "A не опубликовал указатель"
call "$A_PORT" wakuext_sendChatMessage \
  "[$(json_arg "{'id': '', 'chatId': '$CHAT_ID', 'text': '$NOTE', 'contentType': 1, 'communityId': '$COMMUNITY_ID', 'responseTo': ''}")]" >/dev/null \
  || fail "A не отправил заметку"
chat_has "$A_PORT" "$TOPIC" "$POINTER" || fail "A не видит указатель"
chat_has "$A_PORT" "$CHAT_ID" "$NOTE" || fail "A не видит заметку"
ok "A: указатель и заметка на месте"
echo "  ждём, пока оба сообщения попадут в store-узлы"
sleep 30

step "2. B: тот же профиль, поднят позже"
start_node "$B_PORT" "$WORK/Ptr-B"
mkdir -p "$WORK/Ptr-B/data"
direct "$B_PORT" InitializeApplication \
  "{\"dataDir\":\"$WORK/Ptr-B/data\",\"rootDataDir\":\"$WORK/Ptr-B/data\",\"networkId\":1}" >/dev/null
RBODY=$(json_arg "{
  'mnemonic': '$MNEMONIC',
  'rootDataDir': '$WORK/Ptr-B/data', 'kdfIterations': 1024, 'displayName': 'Ptr-B',
  'password': '$PASSWORD', 'customizationColor': 'primary',
  'thirdpartyServicesEnabled': True, 'statusProxyStageName': 'prod',
  'logFilePath': '$WORK/Ptr-B/status.log', 'logLevel': 'ERROR'}")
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
[[ "$A_PUB" == "$B_PUB" ]] || fail "ключи различаются"
ok "B: тот же ключ, тот же топик ${TOPIC:0:18}…"
sleep "$WARMUP"

step "3. B читает указатель из личного чата"
call "$B_PORT" wakuext_createPublicChat "[$(json_arg "{'id': '$TOPIC'}")]" >/dev/null \
  || fail "B не вступил в личный чат"
call "$B_PORT" wakuext_fetchMessages "[$(json_arg "{'id': '$TOPIC'}")]" >/dev/null 2>&1 || true
if wait_until "$TIMEOUT" chat_has "$B_PORT" "$TOPIC" "$POINTER"; then
  ok "указатель получен из истории"
else
  fail "B не получил указатель за $TIMEOUT с"
fi
FOUND_ID="$(chat_text "$B_PORT" "$TOPIC" 'notes-community:' | sed -n 's/^notes-community:\(0x[0-9a-fA-F]*\).*/\1/p' | tail -1)"
[[ -n "$FOUND_ID" ]] || fail "id сообщества не разобран из указателя"
[[ "$FOUND_ID" == "$COMMUNITY_ID" ]] || fail "id из указателя не совпадает: $FOUND_ID ≠ $COMMUNITY_ID"
ok "id сообщества: ${FOUND_ID:0:14}…"

step "4. B получает сообщество по указателю и читает заметку"
FETCH="$(call "$B_PORT" wakuext_fetchCommunity "[$(json_arg "{'communityKey': '$FOUND_ID', 'tryDatabase': False, 'waitForResponse': True}")]" 2>&1)"
[[ -n "$FETCH" ]] || fail "fetchCommunity вернул пусто"
B_CHAT="$(python3 -c '
import json, sys
d = json.loads(sys.argv[1]) or {}
chats = d.get("chats") or {}
chat = next(iter(chats.values())) if chats else {}
print(sys.argv[2] + (chat.get("id") or ""))' "$FETCH" "$FOUND_ID")"
[[ -n "$B_CHAT" ]] || fail "канал сообщества не найден в ответе"
ok "сообщество получено, канал ${B_CHAT:0:38}…"

call "$B_PORT" wakuext_fetchMessages "[$(json_arg "{'id': '$B_CHAT'}")]" >/dev/null 2>&1 || true
if wait_until "$TIMEOUT" chat_has "$B_PORT" "$B_CHAT" "$NOTE"; then
  ok "заметка из истории канала: $NOTE"
  echo
  echo "ЦЕПОЧКА РАБОТАЕТ: личный чат → указатель → сообщество → заметки"
else
  echo "  ✗ B не увидел заметку за $TIMEOUT с"
  params="$(json_arg "['$B_CHAT', '', 20]")"
  call "$B_PORT" wakuext_chatMessages "$params" 2>/dev/null | head -c 400
  echo
fi
