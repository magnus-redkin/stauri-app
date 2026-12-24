# Playbook: Stauri ↔ Logos Basecamp / Logos Chat (agent-desktop)

Manual / agent-guided interop scenario for the Logos migration. It launches the
official Logos Basecamp (or another official Logos chat client) and Stauri,
sends messages in both directions, and verifies the visible result in both
windows with `agent-desktop`.

**Status:** the full flow is blocked until Stauri has a `logos-chat-module`
adapter. Current Stauri builds speak to status-go channels, while Logos
Basecamp uses the `logos-chat` transport and content topics. Use this
playbook to check compatibility as soon as the adapter and test application
`stauri-logos-chat` are ready; see `docs/ru/logos_migration.md` §7.

## Participants

- **STAURI** — Stauri build with the Logos chat adapter (or
  `stauri-logos-chat` probe application during the transition), with temporary
  data/config directories.
- **BASECAMP** — official Logos Basecamp, launched with a dedicated test
  profile (`LOGOS_BASECAMP` or auto-detected by
  `./tests/interop/run.sh --check`).

`QT_ACCESSIBILITY=1` must be set for QML/Qt clients. Check the environment:

```bash
./tests/interop/run.sh --check
agent-desktop status
agent-desktop list-apps
```

## How to run

Manually, from `stauri-app/`, check the environment and follow the steps below
by hand once Stauri has the Logos chat adapter:

```bash
./tests/interop/run.sh --check
./tests/interop/run.sh --list
```

Through the `interop-tests` skill in Claude Code:

```text
/interop-tests follow tests/interop/scenarios/logos-basecamp-chat.md
```

The skill drives the same observe/act/verify loop. If the Logos chat adapter
or the test profile is not ready yet, it records the blocker instead of
marking the scenario as passed.

## Steps

1. Start both clients with clean test profiles and log in / create profiles.
2. Find both windows with `agent-desktop list-windows`; take fresh snapshots
   (`snapshot --app <name> -i --compact --timeout-ms 10000`).
3. Establish a common chat:
   - add a contact via invite or join the same chat/community as described by
     the current Logos Basecamp UI;
   - if the module does not yet support an invite flow, use two profiles of
     the same test stack (see `stauri-logos-chat/probe.py` for the working
     handshake) and record the blocker.
4. Send a unique message from STAURI to BASECAMP; verify the exact text appears
   in BASECAMP via `find`/fresh snapshot.
5. Send a reply from BASECAMP to STAURI; verify it appears in STAURI.
6. Record which protocol/format was used (`DirectV1`/`GroupV1`/`GroupV3`),
   any `history_only` limitations, and the final snapshots. Close both apps.

## Pass criteria

- Both windows are visible in the accessibility tree.
- A message created in Stauri is visible in Logos Basecamp and vice versa,
  with the exact text verified through `agent-desktop`.
- The test profile is separate from any real profile.

## Known constraints

- Logos modules are research-grade and revisions change often; pin the
  revision and record it with the result.
- `logos-chat-module` currently may mark restored conversations
  `history_only`; check whether a fresh invite from a live participant makes
  the chat writable again.
- Waku delivery is asynchronous; wait with a timeout rather than sleeping.
- If the accessibility tree is empty or a QML popup cannot be operated
  headless, try `QT_ACCESSIBILITY=1` and `--headed`.
- Refs are snapshot-scoped; refresh after each UI change.
