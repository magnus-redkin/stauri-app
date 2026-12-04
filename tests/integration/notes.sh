#!/usr/bin/env bash
# notes.sh — the Notes sync contract, end to end, on two devices of one profile.
#
# The spikes (notes_history_spike.sh, notes_community_spike.sh,
# notes_pointer_spike.sh) proved the transport pieces separately. This test walks
# the exact chain the application runs in `notes_sync::{push,pull}` and reads what
# `notes_sync::pull` reads — the record format from `notes.rs`:
#
#   1. Device A: profile, personal topic (sha256 of the public key), the pointer
#      message in that chat, a community with its `general` channel, and one
#      `NoteRecord` JSON in the channel — what a plugin's `notes.put` sends.
#   2. Device B: the same profile restored from the seed phrase, started after the
#      note exists. It derives the same topic, finds the pointer in the history,
#      resolves the community by that id and reads the record.
#   3. Live delivery: A edits the note after B is up; B's next pull sees the
#      update.
#
# What this does NOT cover: the merge rule (lamport, device) — it is pure and
# lives in `notes.rs` unit tests. What is checked here is that the records reach a
# second device at all, which is the part unit tests cannot show.
#
#   WARMUP=45 ./tests/integration/notes.sh
#
# Needs network (a Waku fleet) and time, like the other integration tests.

source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

A_PORT=$BASE_PORT
B_PORT=$((BASE_PORT + 1))
PAGE=200
POINTER_PREFIX="notes-community:"
NOTE_ID="$(python3 -c 'import secrets; print(secrets.token_hex(16))')"
DEVICE="$(python3 -c 'import secrets; print(secrets.token_hex(8))')"
TITLE="note-$RUN"
BODY="body-$RUN"
TITLE2="edited-$RUN"

# Same derivation as notes_sync::topic_for: sha256 of the key string, 0x-prefixed.
topic_for() {
  printf '%s' "$1" | sha256sum | cut -c1-64 | sed 's/^/0x/'
}

chat_has() {
  local params; params="$(json_arg "['$2', '', $PAGE]")"
  local res; res="$(call "$1" wakuext_chatMessages "$params")" || return 1
  python3 -c '
import json, sys
d = json.loads(sys.argv[1]) or {}
sys.exit(0 if any(sys.argv[2] in (m.get("text") or "") for m in (d.get("messages") or [])) else 1)
' "$res" "$3"
}

# chat_text <port> <chat> <prefix> — the last text starting with the prefix.
chat_text() {
  local params; params="$(json_arg "['$2', '', $PAGE]")"
  local res; res="$(call "$1" wakuext_chatMessages "$params")" || return 1
  python3 -c '
import json, sys
d = json.loads(sys.argv[1]) or {}
texts = [m.get("text") or "" for m in (d.get("messages") or [])]
print("\n".join(t for t in texts if t.startswith(sys.argv[2])))
' "$res" "$3"
}

# record_title <port> <chat> <id> — title of the newest supported record with the id.
#
# This is what `notes_sync::pull` does with a message: parse it as a NoteRecord
# and ignore anything that is not one. No merge here, just the parse.
record_title() {
  local params; params="$(json_arg "['$2', '', $PAGE]")"
  local res; res="$(call "$1" wakuext_chatMessages "$params")" || return 1
  python3 -c '
import json, sys
d = json.loads(sys.argv[1]) or {}
found = ""
for m in d.get("messages") or []:
    try:
        r = json.loads(m.get("text") or "")
    except Exception:
        continue
    if isinstance(r, dict) and r.get("v") == 1 and r.get("id") == sys.argv[2]:
        found = r.get("title") or ""
print(found)
' "$res" "$3"
}

# record_json <op> <title> <lamport> — one NoteRecord, byte for byte the shape of
# `notes::NoteRecord` (v, op, id, title, body, lamport, device, ts).
record_json() {
  python3 -c '
import json, sys
print(json.dumps({
    "v": 1,
    "op": sys.argv[1],
    "id": sys.argv[2],
    "title": sys.argv[3],
    "body": sys.argv[4],
    "lamport": int(sys.argv[5]),
    "device": sys.argv[6],
    "ts": int(sys.argv[7]),
}, separators=(",", ":")))
' "$1" "$NOTE_ID" "$2" "$BODY" "$3" "$DEVICE" "$(date +%s%3N)"
}

# channel_id <port> <community> — the app resolves the channel through
# wakuext_fetchCommunity and composes `<community><chat uuid>`.
channel_id() {
  local res; res="$(call "$1" wakuext_fetchCommunity \
    "[$(json_arg "{'communityKey': '$2', 'tryDatabase': True, 'waitForResponse': True}")]")" || return 1
  python3 -c '
import json, sys
d = json.loads(sys.argv[1]) or {}
chats = d.get("chats") or {}
chat = next(iter(chats.values())) if chats else {}
print(sys.argv[2] + (chat.get("id") or ""))
' "$res" "$2"
}

step "1. A: профиль, топик, указатель, сообщество и запись"
new_profile "Notes-A" "$A_PORT"
A_PUB="$(pubkey "$A_PORT")"
[[ -n "$A_PUB" ]] || fail "у профиля A нет ключа"
MNEMONIC="$(call "$A_PORT" settings_getSettings | python3 -c 'import json,sys;print(json.load(sys.stdin).get("mnemonic") or "")')"
[[ -n "$MNEMONIC" ]] || fail "у профиля A нет seed-фразы"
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
[[ -n "$COMMUNITY_ID" ]] || fail "сообщество не создано: $RES"
ok "сообщество ${COMMUNITY_ID:0:14}…"

POINTER="$POINTER_PREFIX$COMMUNITY_ID"
call "$A_PORT" wakuext_sendChatMessage \
  "[$(json_arg "{'id': '', 'chatId': '$TOPIC', 'text': '$POINTER', 'contentType': 1, 'communityId': '', 'responseTo': ''}")]" >/dev/null \
  || fail "A не опубликовал указатель"

A_CHAT="$(channel_id "$A_PORT" "$COMMUNITY_ID")"
[[ -n "$A_CHAT" ]] || fail "канал сообщества не найден"
ok "канал ${A_CHAT:0:38}…"

call "$A_PORT" wakuext_sendChatMessage \
  "[$(json_arg "{'id': '', 'chatId': '$A_CHAT', 'text': '$(record_json add "$TITLE" 1)', 'contentType': 1, 'communityId': '$COMMUNITY_ID', 'responseTo': ''}")]" >/dev/null \
  || fail "A не отправил запись"

wait_until "$TIMEOUT" chat_has "$A_PORT" "$A_CHAT" "$TITLE" || fail "A не видит собственную запись"
ok "A: запись $TITLE на месте"

echo "  ждём, пока указатель и запись попадут в store-узлы"
sleep 30

step "2. B: тот же профиль, поднят позже"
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
[[ "$A_PUB" == "$B_PUB" ]] || fail "ключи различаются: $A_PUB ≠ $B_PUB"
ok "B: тот же ключ и тот же топик"
sleep "$WARMUP"

step "3. B читает указатель из личного чата"
call "$B_PORT" wakuext_createPublicChat "[$(json_arg "{'id': '$TOPIC'}")]" >/dev/null \
  || fail "B не вступил в личный чат"
call "$B_PORT" wakuext_fetchMessages "[$(json_arg "{'id': '$TOPIC'}")]" >/dev/null 2>&1 || true
wait_until "$TIMEOUT" chat_has "$B_PORT" "$TOPIC" "$POINTER" || fail "B не получил указатель за $TIMEOUT с"
FOUND_ID="$(chat_text "$B_PORT" "$TOPIC" "$POINTER_PREFIX" | sed -n "s/^$POINTER_PREFIX\(0x[0-9a-fA-F]*\).*/\1/p" | tail -1)"
[[ "$FOUND_ID" == "$COMMUNITY_ID" ]] || fail "id из указателя не совпадает: $FOUND_ID ≠ $COMMUNITY_ID"
ok "указатель получен: ${FOUND_ID:0:14}…"

step "4. B получает сообщество и запись"
B_CHAT="$(channel_id "$B_PORT" "$FOUND_ID")"
[[ -n "$B_CHAT" ]] || fail "B не нашёл канал сообщества"
call "$B_PORT" wakuext_fetchMessages "[$(json_arg "{'id': '$B_CHAT'}")]" >/dev/null 2>&1 || true
if ! wait_until "$TIMEOUT" chat_has "$B_PORT" "$B_CHAT" "$TITLE"; then
  fail "B не увидел запись за $TIMEOUT с"
fi
GOT_TITLE="$(record_title "$B_PORT" "$B_CHAT" "$NOTE_ID")"
[[ "$GOT_TITLE" == "$TITLE" ]] || fail "запись не разобралась: '$GOT_TITLE' ≠ '$TITLE'"
ok "B: запись $TITLE получена и разобрана как NoteRecord"

step "5. живая доставка: A правит запись после входа B"
call "$A_PORT" wakuext_sendChatMessage \
  "[$(json_arg "{'id': '', 'chatId': '$A_CHAT', 'text': '$(record_json update "$TITLE2" 2)', 'contentType': 1, 'communityId': '$COMMUNITY_ID', 'responseTo': ''}")]" >/dev/null \
  || fail "A не отправил правку"
call "$B_PORT" wakuext_fetchMessages "[$(json_arg "{'id': '$B_CHAT'}")]" >/dev/null 2>&1 || true
if wait_until "$TIMEOUT" chat_has "$B_PORT" "$B_CHAT" "$TITLE2"; then
  ok "B: правка $TITLE2 дошла"
else
  fail "B не увидел правку за $TIMEOUT с"
fi

echo
echo "СИНХРОНИЗАЦИЯ РАБОТАЕТ: A → (топик, указатель) → сообщество → запись → B, история и live"
report_summary
