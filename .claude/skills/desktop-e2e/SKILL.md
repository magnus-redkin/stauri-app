---
name: desktop-e2e
description: Verify the real Stauri desktop window on Linux with agent-desktop (npm package agent-desktop, AT-SPI). Use for smoke checks of the desktop entry, login window, and release builds when Playwright (which drives Chromium at localhost:1420) is not enough.
---

# Real-window desktop checks with agent-desktop

`agent-desktop` (https://agent-browser.dev/desktop, npm package `agent-desktop`,
Apache-2.0) automates native desktop applications through the OS accessibility
tree. On Linux it uses AT-SPI, which WebKitGTK/Tauri exposes, so it can see and
operate the actual Stauri window — unlike the Playwright E2E, which drives
Chromium at `http://localhost:1420`.

Use it as an additional smoke level, not as a replacement for Vitest, Rust unit
tests, integration tests or Playwright: it checks rendering and basic input in
the real window, not business logic.

## Requirements

- A graphical session of the same user (X11 or Wayland), a running AT-SPI bus
  and a window manager. Headless TTY/SSH sessions see no apps.
- A recent `at-spi2-core` bridge (with fix `dc0dc33`; Ubuntu 24.04+ is the
  documented target, ALT Linux with at-spi2-core 2.56.x works).
- `agent-desktop` in `PATH`:
  ```bash
  npm install -g agent-desktop   # or use: npx -y agent-desktop ...
  ```
- Verify the environment before using it:
  ```bash
  agent-desktop status
  agent-desktop version
  agent-desktop list-apps
  ```
  `permissions.accessibility` must be `granted` and `supported_surfaces`
  non-empty. If the app was started before the accessibility bus, restart it.

## Safe launch

Never point the smoke check at the developer's real profile. Start Stauri with
separate data/config directories, or use `scripts/clean-env.sh` for a built
binary/AppImage (it sets `STAURI_DATA_DIR` and `STAURI_CONFIG_DIR`):

```bash
scripts/clean-env.sh path/to/Stauri.AppImage --keep-dir /tmp/stauri-desktop-smoke &
# or, during development:
STAURI_DATA_DIR=/tmp/stauri-desktop-smoke/data \
STAURI_CONFIG_DIR=/tmp/stauri-desktop-smoke/config \
pnpm tauri dev
```

Wait for the window to appear, then find the app name printed by
`agent-desktop list-apps` (for the debug/current Linux binary it is
`tauri-app`; `--app` matches the application name, not the window title
`Stauri Web3`).

## Observe / act / verify loop

Every command prints one JSON envelope (`version`, `ok`, `command`,
`data` or `error`) and exits. Refs look like `@<snapshot-id>:eN` and are valid
for the snapshot that produced them; take a fresh snapshot after UI changes.

```bash
agent-desktop list-apps --app tauri-app
agent-desktop snapshot --app tauri-app -i --compact --timeout-ms 10000
agent-desktop find --app tauri-app --role button --name "Mainnet" --first
agent-desktop snapshot --app tauri-app --skeleton -i --compact
agent-desktop click '@s2zkwewuge88n6:e3'
agent-desktop wait --element '@s2zkwewuge88n6:e3' --predicate value --value 7 --timeout 5000
agent-desktop get '@s2zkwewuge88n6:e3' --property value
agent-desktop close-app --app tauri-app
```

A typical Stauri smoke scenario:

1. `snapshot --app tauri-app -i --compact --timeout-ms 10000` — the
   `webarea` and interactive buttons (`Mainnet`, `Testnet`, and the UI
   language's `Create Profile` / `Restore or sync` buttons) are present.
   Ancestors may carry `states: ["hidden"]` while children remain visible;
   inspect the actual role/name entries.
2. Click the `Create Profile` button (localized: `Создать профиль`), then
   `find --app tauri-app --role textfield --first` or locate the password
   field (`input[type=password]`) and confirm it is present.
3. `type` or `set-value` a test password; verify the value with `get`.
4. Confirm the action button is present; if the form needs focus, remember
   `focus-window` requires `--headed` and is not needed for semantic clicks.
5. `close-app --app tauri-app` (add `--force` only if needed) and remove the
   temporary data directory if it was created for the check.

Important rules:

- A successful action reply is `delivery: delivered_unverified`; verify the UI
  with `wait --element ... --predicate ...` or a new snapshot/get. Do not retry
  an action blindly.
- Wait between clicks that are less than ~250 ms apart (GTK treats them as one).
- Prefer semantic ref actions (`click`, `type`, `set-value`, `wait`) over
  coordinates. Popups, menus, dialogs and some GTK4 actions need `--headed`;
  check the error code (`POLICY_DENIED`) and re-run with `--headed` only when
  the user/session allows physical input.
- Wayland has no window control and limited physical input; semantic AT-SPI
  ref actions still work. On X11, `snapshot`, `find`, `click`, `type`,
  `set-value` and `wait` work headless.
- WebKitGTK exposes a real accessibility tree, but its `GetActions` can be slow;
  the tool falls back to `NActions`/`GetName`, so allow a larger
  `--timeout-ms` on a large first snapshot.
- Do not use pixel screenshots as the primary check; agent-desktop reads the
  accessibility tree, not pixels.

## When to run

- After changes to the desktop entry window, login flow, profile creation UI,
  or window/label configuration, when the user environment supports it.
- As an optional check in a release review and before publication when the
  release build is available. Record whether it ran or was skipped (and why) in
  the review record.
- For cross-client acceptance tests with the official Status Desktop or Logos
  Basecamp clients, use the `interop-tests` skill and
  `tests/interop/scenarios/*.md`. Those tests are slow and manual; they do not
  replace `tests/integration/`.
