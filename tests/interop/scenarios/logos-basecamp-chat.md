# Playbook: Stauri ↔ Logos Basecamp / Logos Chat (agent-desktop)

Manual / agent-guided interop scenario for the Logos migration. It launches the
official Logos Basecamp (or another official Logos chat client) and Stauri,
sends messages in both directions, and verifies the visible result in both
windows with `agent-desktop`.

**Status:** Stauri has the built-in `logos-chat` adapter since 2026-12-29, so
the flow can be run against the real Basecamp window; see the run notes at the
end of this file. See `docs/ru/logos_migration.md` §7 for the plan.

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

## Run notes (Stauri ↔ Logos Basecamp, 2026-12-29)

Environment used: Stauri debug build (`pnpm dev` + `src-tauri/target/debug/tauri-app`
with `LD_LIBRARY_PATH=src-tauri/target/debug`, isolated `STAURI_DATA_DIR` /
`STAURI_CONFIG_DIR`, `STAURI_LOGOS_PRESET=logos.test`); Logos Basecamp 0.4.2
started through `distrobox enter logos-env -- env XDG_DATA_HOME=… XDG_CONFIG_HOME=…
LOGOS_USER_DIR=… QT_ACCESSIBILITY=1 /home/magnus/Admin/squashfs-root/AppRun`.
A fresh `LOGOS_USER_DIR` has no chat modules: copy `modules/` and `plugins/`
from the existing `~/.local/share/Logos/LogosBasecamp/` install (binaries only,
not `module_data/`), then open the Chat app in Basecamp once.

Addresses: a Logos address is 64 hex digits without `0x` (Ed25519 key).
Basecamp shows its own via **Copy my address** in the Chat app; Stauri shows
its own in the chat section, button **Мой адрес в сети** (the address is also
logged once at `logos chat opened` with `RUST_LOG=info`, never the password).

Observed steps and results:

- Stauri → Basecamp 1:1: paste the Basecamp address into **Подключить по
  приглашению** in Stauri; it creates a DirectV1 conversation and opens it.
  A message sent from the Stauri composer appears in Basecamp as the exact
  text (accessible `statictext` in the Basecamp window).
- Basecamp → Stauri 1:1: **New chat → Direct message** with the Stauri address
  creates a conversation in Basecamp, but on `logos.test` the official
  `chat_module` outbound failed every time with `NotPropagated: Unable to send
  within the delivery window` (logged ~90 s after `sent … bytes`); nothing
  reaches Stauri's `app.db` or window. Stauri's own outbound through the
  embedded client succeeded on the first attempt; incoming from Stauri arrives
  in Basecamp. Retry or run on `logos.dev` for the reverse direction.
- Logos channel (group): **+ New channel** in Stauri with the Logos format
  (default while the Logos client is open), a name, a description and the
  Basecamp address as a member. The group is GroupV3; `add_member` is
  asynchronous — until the commit merges (about two minutes) the log shows
  `groupv3.add_member … no members to add to mls::group, ignoring`, and a
  message sent before the merge is not decryptable for the new member. Once
  merged, Basecamp logs `Process V3 WelcomeMessage` and shows
  `Group <name>, 1 unread`; the next Stauri message appears in the group.
  The Basecamp reply hits the same outbound `NotPropagated` as for 1:1.
- `logos.dev` run (2026-12-29, after patch
  `0003-logos-dev-preset-current-fleet.patch` in `stauri-logos-chat`):
  Basecamp accepts the preset through `LOGOS_CHAT_DELIVERY_PRESET=logos.dev`
  (its `chat_ui_backend` passes it to `chat_module` as `delivery_preset`;
  default `logos.test`), Stauri uses `STAURI_LOGOS_PRESET=logos.dev`. Requires
  the `trace`/`edge` `liblogosdelivery` rebuilt with patch `0003`: without it
  the 0.39.1 `logos.dev` preset names old peer ids and mixed keys, and neither
  the embedded client nor `probe-rs` joins the network. With it, a fresh pair
  of profiles passed in both directions: 1:1 (`16c06d9e…`, Stauri → Basecamp
  visible in the Basecamp tree, Basecamp reply in Stauri's `app.db` and OCR)
  and a GroupV3 group with the Basecamp address as a member (`cf70c29c…`:
  `Process V3 WelcomeMessage` in Basecamp about 2 min after creation, messages
  in both directions). Basecamp replies went out on the first attempt on
  `logos.dev`; no send retries were needed. Send failures are invisible to
  the app: the embedded transport emits a `DeliveryReport` with
  `delivery_info: None` on a node send error and `logos-chat` ignores it, so
  automatic resends need an upstream event; retries in a run remain manual
  (fresh text per attempt, as in `probe_compat.py`).
- Basecamp restart caveats: `chat_ui_backend` sometimes fails with
  `chat_module: call to 'chat_module' rejected: token not recognized`;
  an existing profile's RLN wallet does not finish syncing within the delivery
  start window (`rln_lez_module … get_registry_bounds failed`), so delivery
  fails to start — resetting only `module_data/rln_lez_module` in the isolated
  profile gives a fresh wallet that starts; conversations come back as
  `from a previous session` (history only) after a restart.

Record the exact message texts, both addresses, the preset and the Basecamp
version with the result; the messages are verified in Basecamp via the
accessibility tree and in Stauri via OCR of the window screenshot (the
WebKitGTK tree exposes controls but not message text).
