#!/usr/bin/env bash
# notes_community_spike.sh — a private community channel as the Notes log.
#
# The public-chat spike (notes_history_spike.sh) answered the transport question.
# This one asks the remaining one: does the same work for an encrypted community
# channel, which is what Notes will actually use?
#
#   1. Device A creates a community (auto-accept) with its `general` channel and
#      sends a message there.
#   2. Device B is restored from A's seed phrase afterwards, joins the community
#      and asks the store nodes for the channel history.
#   3. Live delivery and history are checked separately.
#
#   WARMUP=40 ./tests/integration/notes_community_spike.sh

source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

A_PORT=$BASE_PORT
B_PORT=$((BASE_PORT + 1))
TEXT="cnote-$RUN"
LIVE="clive-$RUN"

# chatMessages <port> <chat> <text> — the timeline contains the text.
chat_has() {
  local params; params="$(json_arg "['$2', '', 50]")"
  local res; res="$(call "$1" wakuext_chatMessages "$params")" || return 1
  python3 -c '
import json, sys
d = json.loads(sys.argv[1]) or {}
sys.exit(0 if any(sys.argv[2] in (m.get("text") or "") for m in (d.get("messages") or [])) else 1)
' "$res" "$3"
}

step "1. A: сообщество, канал general, сообщение"
new_profile "Comm-A" "$A_PORT"
MNEMONIC="$(call "$A_PORT" settings_getSettings | python3 -c 'import json,sys;print(json.load(sys.stdin).get("mnemonic") or "")')"
[[ -n "$MNEMONIC" ]] || fail "у A нет seed-фразы"

CREATE="$(json_arg "{
  'name': 'Notes $RUN', 'description': 'personal notes log', 'color': '#4360DF',
  'emoji': '', 'membership': 1, 'ensOnly': False, 'image': '',
  'imageAx': 0, 'imageAy': 0, 'imageBx': 0, 'imageBy': 0,
  'banner': {'imagePath': '', 'x': 0, 'y': 0, 'width': 0, 'height': 0}}")"
RES="$(call "$A_PORT" wakuext_createCommunity "[$CREATE]")"
COMMUNITY_ID="$(python3 -c '
import json, sys
d = json.loads(sys.argv[1]) or {}
c = (d.get("communities") or [{}])[0]
print(c.get("id") or "")' "$RES")"
CHAT_ID="$(python3 -c '
import json, sys
d = json.loads(sys.argv[1]) or {}
c = (d.get("chats") or [{}])[0]
print(c.get("id") or "")' "$RES")"
[[ -n "$COMMUNITY_ID" && -n "$CHAT_ID" ]] || fail "сообщество не создано: $RES"
ok "сообщество ${COMMUNITY_ID:0:12}…, канал ${CHAT_ID:0:34}…"

call "$A_PORT" wakuext_sendChatMessage \
  "[$(json_arg "{'id': '', 'chatId': '$CHAT_ID', 'text': '$TEXT', 'contentType': 1, 'communityId': '$COMMUNITY_ID', 'responseTo': ''}")]" >/dev/null \
  || fail "A не отправил сообщение"
chat_has "$A_PORT" "$CHAT_ID" "$TEXT" || fail "A не видит своё сообщение"
ok "A видит $TEXT"
echo "  ждём, пока сообщение попадёт в store-узел"
sleep 30

step "2. B: тот же профиль, поднят позже"
start_node "$B_PORT" "$WORK/Comm-B"
mkdir -p "$WORK/Comm-B/data"
direct "$B_PORT" InitializeApplication \
  "{\"dataDir\":\"$WORK/Comm-B/data\",\"rootDataDir\":\"$WORK/Comm-B/data\",\"networkId\":1}" >/dev/null
RBODY=$(json_arg "{
  'mnemonic': '$MNEMONIC',
  'rootDataDir': '$WORK/Comm-B/data', 'kdfIterations': 1024, 'displayName': 'Comm-B',
  'password': '$PASSWORD', 'customizationColor': 'primary',
  'thirdpartyServicesEnabled': True, 'statusProxyStageName': 'prod',
  'logFilePath': '$WORK/Comm-B/status.log', 'logLevel': 'ERROR'}")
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
ok "B: восстановлен, ключ тот же"
sleep "$WARMUP"

step "3. B получает сообщество и вступает"
# Order matters: status-go's joinCommunity reads the community from the local
# database first and dereferences it without checking the error
# (messenger_communities.go), so joining an unknown id crashes the process.
# Spectating fetches it first; only then the join is safe.
# `fetchCommunity` is the API the app uses to learn a community by its id (the
# directory and invite links go through it); spectate crashed on an unknown id.
FETCH_ERR="$(call "$B_PORT" wakuext_fetchCommunity "[$(json_arg "{'communityKey': '$COMMUNITY_ID', 'tryDatabase': False, 'waitForResponse': True}")]" 2>&1)"
[[ -z "$FETCH_ERR" ]] && ok "сообщество получено (fetchCommunity)" || echo "  fetchCommunity: $FETCH_ERR"
sleep 10
JOIN_ERR="$(call "$B_PORT" wakuext_joinCommunity "[$(json_arg "'$COMMUNITY_ID'")]" 2>&1)"
case "$JOIN_ERR" in
  "")
    ok "joinCommunity принят" ;;
  *"already joined"*)
    # The same key is the owner: the fetched community already carries membership,
    # so there is nothing to join. This is the expected state for a second device.
    ok "сообщество уже доступно (владелец), вступление не нужно" ;;
  *)
    echo "  joinCommunity: $JOIN_ERR"
    REQ="$(json_arg "{'communityId': '$COMMUNITY_ID', 'ensName': '', 'addressesToReveal': [], 'signatures': [], 'airdropAddress': '', 'shareFutureAddresses': False}")"
    REQ_ERR="$(call "$B_PORT" wakuext_requestToJoinCommunity "[$REQ]" 2>&1)"
    [[ -z "$REQ_ERR" ]] || fail "B не подал заявку: $REQ_ERR"
    ok "заявка подана" ;;
esac

joined() {
  call "$1" wakuext_communities 2>/dev/null | python3 -c '
import json, sys
d = json.loads(sys.stdin.read()) or []
sys.exit(0 if any(c.get("id") == sys.argv[1] for c in d) else 1)' "$COMMUNITY_ID"
}
wait_until 60 joined "$B_PORT" && ok "B видит сообщество в списке" || echo "  ! сообщество не появилось в списке B"

step "4. Живая доставка и история"
call "$A_PORT" wakuext_sendChatMessage \
  "[$(json_arg "{'id': '', 'chatId': '$CHAT_ID', 'text': '$LIVE', 'contentType': 1, 'communityId': '$COMMUNITY_ID', 'responseTo': ''}")]" >/dev/null \
  || fail "A не отправил живое сообщение"
if wait_until "$TIMEOUT" chat_has "$B_PORT" "$CHAT_ID" "$LIVE"; then
  ok "живая доставка: B получил $LIVE"
else
  echo "  ✗ живая доставка не работает за $TIMEOUT с"
fi

HISTORY_ERR="$(call "$B_PORT" wakuext_fetchMessages "[$(json_arg "{'id': '$CHAT_ID'}")]" 2>&1)"
[[ -z "$HISTORY_ERR" ]] && ok "запрос истории принят" || echo "  запрос истории: $HISTORY_ERR"

if wait_until "$TIMEOUT" chat_has "$B_PORT" "$CHAT_ID" "$TEXT"; then
  ok "история: B видит $TEXT, отправленное до его появления"
else
  echo "  ✗ B не увидел историю за $TIMEOUT с"
  echo "  сообщения B:"
  params="$(json_arg "['$CHAT_ID', '', 20]")"
  call "$B_PORT" wakuext_chatMessages "$params" 2>/dev/null | head -c 500
  echo
fi
