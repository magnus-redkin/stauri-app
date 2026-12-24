# Playbook: Stauri Desktop ↔ Status Desktop chat (agent-desktop)

Manual / agent-guided interop scenario. It launches the official Status
Desktop client and Stauri Desktop, exchanges a contact request and messages in
both directions, and verifies the user-visible result in both windows with
`agent-desktop`.

For the automated preliminary 1:1 check use
`tests/interop/run.sh status-desktop-1to1` (see `tests/interop/README.md`);
this playbook stays as the manual reference and the base for channel tests.

This is not a CI test. Run it before a release or after important changes to
contacts/chat/network code when the environment is available. Never use a real
profile.

## Participants

- **SD** — Stauri Desktop (`com.magnus.stauri-app`), started with temporary
  `STAURI_DATA_DIR` / `STAURI_CONFIG_DIR` (or `scripts/clean-env.sh` for a
  built binary).
- **STATUS (SIM)** — official Status Desktop, launched with a dedicated test
  profile (isolated data directory or `./scripts/reset-test-clients.sh SIM` for
  the test client, `SIM_DIR` override).

Check the environment first:

```bash
./tests/interop/run.sh --check
```

`QT_ACCESSIBILITY=1` must be in the environment of Status Desktop (Qt/QML).
The app names printed by `agent-desktop list-apps` may differ by version;
substitute them below instead of assuming `status-desktop`.

## How to run

Manually, from `stauri-app/`, run the environment check and follow the steps
below with `agent-desktop` commands in a terminal:

```bash
./tests/interop/run.sh --check
./tests/interop/run.sh --list
```

Through the `interop-tests` skill in Claude Code, point the skill at this
playbook, or ask for the automated preliminary 1:1 scenario instead:

```text
/interop-tests follow tests/interop/scenarios/status-desktop-chat.md
/interop-tests run the status-desktop-1to1 scenario
```

The skill uses the same observe/act/verify loop, keeps both clients on test
profiles, and records evidence for each step. The automated
`status-desktop-1to1` scenario needs `STATUS_INTEROP_PASSWORD` in the
environment (or a terminal prompt) and `tesseract`.

## Steps

1. Start Status Desktop and Stauri with empty test profiles. Log in to both
   (create one profile each).
2. Find both applications and window ids:
   ```bash
   agent-desktop list-apps
   agent-desktop list-windows
   ```
   Confirm both windows are present and accessible. Take a fresh snapshot of
   each app (`snapshot --app <name> -i --compact --timeout-ms 10000`).
3. Exchange contact requests. The original SD ↔ SIM flow is in
   `tests/scenarios/chat_sd_sim.md`; the console example below uses the
   verified direction: SIM shares its profile link, SD sends the request, SIM
   accepts. Use `find`/`click` on accessible refs and wait for the resulting
   text in the snapshot after each action.
4. Send a unique message from SD to STATUS (for example
   `interop-sd-status-<timestamp>`). Verify it appears in STATUS with a fresh
   snapshot/find; do not trust the `click` reply alone.
5. Send a reply from STATUS to SD. Verify it appears in SD.
6. Take final snapshots (or `find --text <message>`) from both windows and
   record the result. Close both apps (`close-app --app <name>`), and remove
   temporary Stauri directories if they were created for the run.

## Manual console example (SIM and Stauri already running)

Assumptions: **SIM** (official Status Desktop, application name
`nim_status_client` in Status Desktop 2.39.3) and **Stauri** (`tauri-app`) are
already started, logged in and on their Messages / Chat screens, with test
profiles. This example uses the request direction verified by
`status-desktop-1to1`: SIM shares its profile link, Stauri sends the contact
request, SIM accepts it. Commands are intended to be pasted into one terminal
session from the repository root.

```bash
cd /home/magnus/ETH/stauri/stauri-app

# Prefer the globally installed agent-desktop; fall back to npx if it is
# missing. unalias is needed because ~/.zshrc may already define `ad`.
unalias ad 2>/dev/null || true
ad() {
  if command -v agent-desktop >/dev/null 2>&1; then
    agent-desktop "$@"
  else
    npx -y agent-desktop "$@"
  fi
}

st_click() {
  local ref="$1"
  ad click "$ref" 2>/dev/null || {
    ad focus-window --headed --app "$ST"
    ad focus --headed "$ref"
    ad press --headed --app "$ST" Return
  }
  sleep 0.5
}
TREE=tests/interop/tree.py
SIM=nim_status_client
ST=tauri-app
ad status
```

If the application names differ in your build, take them from `ad list-apps`
and set `SIM` / `ST` accordingly.

For everyday use, install the client once with
`npm install -g agent-desktop` and keep the same `ad()` function (or
`alias ad='agent-desktop'`) in `~/.zshrc`. Prefer the global binary over an
`npx -y agent-desktop` alias: `npx` does not reuse the global install and may
fetch another version on every call. The scripts in `tests/interop/` make the
same choice automatically (`lib.sh`: global `agent-desktop` in `PATH`, then
`npx` fallback).

### 1. Check the windows

```bash
ad list-windows --app "$ST"
ad list-windows --app "$SIM"
```

### 2. Read the SIM profile link

```bash
REF=$(ad snapshot --app "$SIM" -i --compact --max-depth 30 --timeout-ms 15000 |
  python3 "$TREE" find --visible --role button --native-suffix shareProfileButton)
ad click "$REF"
sleep 1

LINK=$(ad snapshot --app "$SIM" -i --compact --max-depth 30 --timeout-ms 15000 |
  python3 "$TREE" find --visible --native-suffix profileLinkInput --attr name)
echo "$LINK"    # expected: https://status.app/u/...#zQ3...

ad focus-window --headed --app "$SIM"
ad press --headed --app "$SIM" Escape
```

### 3. Send the contact request from Stauri

If Stauri is on the main screen, open the Chat section first:

```bash
REF=$(ad snapshot --app "$ST" -i --compact --max-depth 30 --timeout-ms 15000 |
  python3 "$TREE" find --visible --role button --name "Чат" --name "Chat")
[ -n "$REF" ] && st_click "$REF"
```

Open "Join by invite", paste the SIM link and connect. WebKitGTK text fields
need clipboard paste:

```bash
REF=$(ad snapshot --app "$ST" -i --compact --max-depth 30 --timeout-ms 15000 |
  python3 "$TREE" find --visible --role button \
    --name "Подключить по приглашению" --name "Join by invite")
st_click "$REF"

FIELD=$(ad snapshot --app "$ST" -i --compact --max-depth 30 --timeout-ms 15000 |
  python3 "$TREE" find --visible --role textfield \
    --name "Ссылка-приглашение" --name "Invite link")
ad focus-window --headed --app "$ST"
ad focus --headed "$FIELD"
ad clipboard-set --headed "$LINK"
ad press --headed --app "$ST" ctrl+v
sleep 0.5

REF=$(ad snapshot --app "$ST" -i --compact --max-depth 30 --timeout-ms 15000 |
  python3 "$TREE" find --visible --role button \
    --name "Подключиться" --name "Connect")
st_click "$REF"
```

### 4. Accept the request in SIM

Open the Activity Center (skip if it is already open) and physically click the
first Accept button. Accept buttons have identical accessible names, so a
semantic `click` can return `AMBIGUOUS_TARGET`; click at the screen centre
from `tree.py center` instead. Repeat the Accept block if SIM has more than
one pending request.

```bash
SNAP=$(ad snapshot --app "$SIM" -i --compact --max-depth 30 --timeout-ms 15000 --include-bounds)
if ! printf '%s\n' "$SNAP" |
  python3 "$TREE" find --visible --native-contains activityCenterGroupButton >/dev/null; then
  CENTER=$(printf '%s\n' "$SNAP" |
    python3 "$TREE" center --visible --role checkbox \
      --native-suffix "Activity Center-navbar")
  ad focus-window --headed --app "$SIM"
  ad mouse-click --headed --xy "$CENTER"
  sleep 1
fi

SNAP=$(ad snapshot --app "$SIM" -i --compact --max-depth 30 --timeout-ms 15000 --include-bounds)
CENTER=$(printf '%s\n' "$SNAP" |
  python3 "$TREE" center --visible --role button \
    --native-suffix notificationAcceptBtn)
ad focus-window --headed --app "$SIM"
ad mouse-click --headed --xy "$CENTER"
sleep 2
```

SIM opens the chat after Accept. Its header should show the Stauri display
name:

```bash
ad snapshot --app "$SIM" --compact --max-depth 30 --timeout-ms 15000 |
  python3 "$TREE" find --visible --role statictext \
    --native-contains chatInfoBtnInHeader --attr name
```

### 5. Open the chat in Stauri

Chat rows are identified by their sibling "Remove from list" button; external
RSS rows are excluded by the `↗` arrow. Re-click the row in the loop until the
composer appears: a click made before acceptance is processed can leave the
selected chat in the "request sent" state.

```bash
for i in $(seq 1 60); do
  REF=$(ad snapshot --app "$ST" -i --compact --max-depth 30 --timeout-ms 15000 |
    python3 "$TREE" sibling --visible --role button \
      --sibling-name "Убрать из списка" --sibling-name "Remove from list" \
      --name-not-contains "↗")
  [ -n "$REF" ] && st_click "$REF"
  FIELD=$(ad snapshot --app "$ST" -i --compact --max-depth 30 --timeout-ms 15000 |
    python3 "$TREE" find --visible --role textfield --name "Type a message...")
  [ -n "$FIELD" ] && break
  sleep 2
done
echo "composer: $FIELD"
```

### 6. Message Stauri → SIM

Paste the text into the Stauri composer and press Send:

```bash
ST2SIM="interop-stauri2sim-$(date +%H%M%S)"
ad focus-window --headed --app "$ST"
ad focus --headed "$FIELD"
ad clipboard-set --headed "$ST2SIM"
ad press --headed --app "$ST" ctrl+v
sleep 0.5

REF=$(ad snapshot --app "$ST" -i --compact --max-depth 30 --timeout-ms 15000 |
  python3 "$TREE" find --visible --role button \
    --name "Отправить" --name "Send")
st_click "$REF"
```

Verify the exact text in SIM. Message bodies are static text, so take a full
snapshot (without `-i`):

```bash
for i in $(seq 1 60); do
  if ad snapshot --app "$SIM" --compact --max-depth 30 --timeout-ms 15000 |
    python3 "$TREE" has-text "$ST2SIM" --exclude-native-suffix messageInputField >/dev/null; then
    echo "SIM received: $ST2SIM"
    break
  fi
  sleep 2
done
```

### 7. Message SIM → Stauri

Type into SIM's message field and press Return:

```bash
SIM2ST="interop-sim2stauri-$(date +%H%M%S)"
FIELD=$(ad snapshot --app "$SIM" -i --compact --max-depth 30 --timeout-ms 15000 |
  python3 "$TREE" find --visible --role textfield --native-suffix messageInputField)
ad focus-window --headed --app "$SIM"
ad type "$FIELD" "$SIM2ST"
sleep 0.3
ad focus --headed "$FIELD"
ad focus-window --headed --app "$SIM"
ad press --headed --app "$SIM" Return
```

Stauri's WebKitGTK tree does not expose message text, so verify the incoming
message by OCR of the Stauri window screenshot (`tesseract` with English
data). Both `--psm 11` and `--psm 6` are tried because layout affects OCR:

```bash
for i in $(seq 1 60); do
  ad screenshot --app "$ST" /tmp/stauri-interop.png >/dev/null 2>&1
  if tesseract /tmp/stauri-interop.png stdout --psm 11 -l eng 2>/dev/null | grep -Fq "$SIM2ST" ||
     tesseract /tmp/stauri-interop.png stdout --psm 6 -l eng 2>/dev/null | grep -Fq "$SIM2ST"; then
    echo "Stauri received: $SIM2ST"
    break
  fi
  sleep 2
done
```

### 8. Finish

Save the final evidence if needed:

```bash
ad snapshot --app "$SIM" --compact --max-depth 30 --timeout-ms 15000 > /tmp/sim-final.json
ad snapshot --app "$ST" --compact --max-depth 30 --timeout-ms 15000 > /tmp/stauri-final.json
```

Because both applications in this example were already running, leave them
running; close only clients you started yourself (`ad close-app --app ...`).

## Pass criteria

- Both applications expose their main window through the accessibility tree.
- The contact request reaches both sides and is accepted.
- A message sent from SD is visible in STATUS and a reply from STATUS is
  visible in SD, with the exact text verified via `find`/snapshot.
- No client was pointed at a real profile.

## Known constraints

- Status Desktop is Qt/QML: without `QT_ACCESSIBILITY=1` the tree may be
  empty. Some Qt popups/selects require `--headed`.
- Waiting for Waku delivery takes seconds to minutes; use generous
  `wait --text ... --timeout-ms`/`--wait-timeout` rather than a fixed sleep.
- If the app was started before the accessibility bus, restart it.
- Refs are snapshot-scoped; take a fresh snapshot after any UI change.
- Screenshots are not the primary check; read the accessibility tree.
