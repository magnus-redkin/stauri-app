---
name: interop-tests
description: Run slow, manually triggered interop acceptance tests with agent-desktop: launch Stauri and official Status Desktop or Logos Basecamp clients, exchange contact requests/messages, and verify the result in both real windows. Use before releases and after important UI/network/chat changes when the graphical environment allows.
---

# Interop tests with agent-desktop

This is a separate manual test group, not part of CI and not a replacement for
`tests/integration/` (headless protocol tests against `libstatus.so`),
Playwright E2E, or unit tests. See `tests/interop/README.md` and
`docs/en/tests.md` §8.

## When to use

- Before every release and after important changes to login/profile,
  contacts, chats/channels, network switching, or the Logos adapter.
- On explicit user request, when a graphical Linux session with AT-SPI and
  `agent-desktop` is available.

## Preconditions

1. Check the environment:
   ```bash
   ./tests/interop/run.sh --check
   ./tests/interop/run.sh --list
   ```
   `accessibility: granted` and a running graphical session are required.
   Status Desktop / Logos Basecamp are detected or can be passed through
   `STATUS_DESKTOP` / `LOGOS_BASECAMP`. Prefer a globally installed
   `agent-desktop` (`npm install -g agent-desktop`); `npx -y agent-desktop`
   is the automatic fallback, not a reason to keep an `ad` alias on `npx`
   when the global binary is available.
2. Isolate profiles. Never test with the developer's real Stauri profile or
   the user's real Status/Logos data. Use temporary `STAURI_DATA_DIR` /
   `STAURI_CONFIG_DIR` (or `scripts/clean-env.sh`), and a dedicated
   official-client test profile. `scripts/reset-test-clients.sh` is
   destructive; inspect with `--dry-run` and use only test targets.
   The dedicated Status Desktop test profile (`-d=interop` by default) is
   preserved between runs and may later hold test funds; do not reset or wipe
   it. Its password is supplied as `STATUS_INTEROP_PASSWORD` or prompted, never
   written into the repository or logs.
3. For the automated 1:1 scenario `tesseract` with English data is required
   (Status Desktop → Stauri messages are checked by OCR of the Stauri window
   screenshot). `./tests/interop/run.sh --check` reports missing tools and
   clients.
4. For Qt/QML official clients, set `QT_ACCESSIBILITY=1` in the client's
   environment; restart a client that was started before the accessibility bus.

## Workflow

1. Start the apps (Stauri with a temp profile; the official client with its
   test profile), or let the automated scenario start them. For a local
   Stauri-only smoke:
   ```bash
   # with Stauri already running (pnpm tauri dev or a release build)
   ./tests/interop/run.sh stauri-entry
   ```
   For the automated Status Desktop 1:1 check:
   ```bash
   STATUS_INTEROP_PASSWORD='...' ./tests/interop/run.sh status-desktop-1to1
   STATUS_INTEROP_PASSWORD='...' ./tests/interop/run.sh status-desktop-1to1 --keep
   ```
   It attaches to a running Status Desktop with `-d=$STATUS_PROFILE` or
   launches it from the AppImage directory, creates an isolated Stauri profile
   (or logs into `INTEROP_STAURI_DIR`), accepts the contact request and
   verifies a 1:1 message in both directions. `--keep` saves logs/screenshots;
   the temporary Stauri directory is removed on success. Pass
   `INTEROP_STAURI_NAME` when reusing a saved profile created before
   `profile-name` was recorded, so Status Desktop can open its chat.
2. List applications and windows:
   ```bash
   agent-desktop list-apps
   agent-desktop list-windows
   ```
   Use the application names printed there (`tauri-app` for the current Linux
   Stauri binary; the official Qt client's name may differ by version).
3. For manual flows or channels, follow the relevant playbook:
   - `tests/interop/scenarios/status-desktop-chat.md`
   - `tests/interop/scenarios/logos-basecamp-chat.md`
4. Use the observe/act/verify loop from the `desktop-e2e` skill:
   `snapshot --app <name> -i --compact --timeout-ms 10000` → `find`/`click` →
   `wait --text ...`/fresh snapshot to confirm the UI changed. A returned
   action is `delivered_unverified`; never treat it as proof.
5. Verify a unique message appears on the other side and a reply comes back.
   Record the exact text, both app names, client versions/revisions, and
   whether any step was blocked.
6. Close the apps you started (`close-app --app <name>`) and clean temporary
   directories. Do not stop unrelated processes.

## Reporting

- Report pass/fail per step with the evidence (snapshot/find result), not just
  "clicked".
- If the environment or an official client is unavailable, say exactly what
  was skipped and why; do not mark the interop group as passed.
- Update `docs/current/todo.md` and, for a release, note the interop result in
  the review record (`docs/reviews/v<VERSION>.md`).
