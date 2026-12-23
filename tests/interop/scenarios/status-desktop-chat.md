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
- **STATUS** — official Status Desktop, launched with a dedicated test profile
  (isolated data directory or `./scripts/reset-test-clients.sh SIM` for the
  test client, `SIM_DIR` override).

Check the environment first:

```bash
./tests/interop/run.sh --check
```

`QT_ACCESSIBILITY=1` must be in the environment of Status Desktop (Qt/QML).
The app names printed by `agent-desktop list-apps` may differ by version;
substitute them below instead of assuming `status-desktop`.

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
3. Exchange contact requests, following `tests/scenarios/chat_sd_sim.md` as
   the source of truth for the flow: SD shows the invite, STATUS sends the
   contact request, SD accepts. Use `find`/`click` on accessible refs and wait
   for the resulting text in the snapshot after each action.
4. Send a unique message from SD to STATUS (for example
   `interop-sd-status-<timestamp>`). Verify it appears in STATUS with a fresh
   snapshot/find; do not trust the `click` reply alone.
5. Send a reply from STATUS to SD. Verify it appears in SD.
6. Take final snapshots (or `find --text <message>`) from both windows and
   record the result. Close both apps (`close-app --app <name>`), and remove
   temporary Stauri directories if they were created for the run.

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
