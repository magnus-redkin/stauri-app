# Interop tests with agent-desktop

This folder is a separate, slow, **manually run** test group. It drives real
desktop windows through [agent-desktop](https://agent-browser.dev/desktop)
(npm package `agent-desktop`) and is not part of CI.

It complements, and does not replace:

- `tests/integration/` — protocol/RPC checks against the real `libstatus.so`
  through `libstatus_node.py` (no GUI, much faster and more deterministic);
- `tests/e2e/` — Playwright against Chromium at `localhost:1420`;
- `tests/scenarios/` — manual log-based cross-client scenarios for Stauri
  Desktop / Android / Status Desktop.

## What is checked

1. **Local desktop smoke** (`stauri-entry.sh`): the real Tauri window is
   present, its accessibility tree exposes `webarea` and entry controls.
   Verified on ALT Linux X11 with `agent-desktop` 1.4.1 and the debug
   `tauri-app` binary.
2. **Official-client interop playbooks** (`scenarios/*.md`): launch Stauri
   and an official Status Desktop or Logos Basecamp client, exchange a
   contact request and messages in both directions, and verify each message in
   both windows with agent-desktop. These are agent/manual playbooks because
   the official clients' UI and versions change and their selectors must be
   inspected in the running window.
3. **Automated Status Desktop 1:1 interop**
   (`scenarios/status-desktop-1to1.sh`): attaches to a running Status Desktop
   started with `-d=<profile>` or launches it from the AppImage directory,
   creates a fresh isolated Stauri profile, sends a contact request through
   the Status profile link, accepts it in Status Desktop, and exchanges a 1:1
   message in each direction. Stauri → Status Desktop is verified in the
   Status Desktop accessibility tree; Status Desktop → Stauri is verified by
   OCR of the Stauri window screenshot, because the WebKitGTK tree exposes
   buttons and inputs but not message text.

## When to run

- Before every release and after important changes to login/profile,
  chats/channels, contacts, network switching, or the Logos adapter.
- On demand; not on every commit. Launching two clients and waiting for Waku
  delivery is slow and depends on the graphical session.

## Requirements

- Graphical session of the same user (X11 or Wayland), AT-SPI bus, recent
  `at-spi2-core` (bridge fix `dc0dc33`; ALT Linux 2.56.x works, Ubuntu 24.04+
  is the documented target).
- `agent-desktop` (`npm install -g agent-desktop` is preferred; the runner and
  scenarios use the global binary when it is in `PATH` and fall back to
  `npx -y agent-desktop` otherwise).
- `python3` for parsing the JSON envelopes.
- `tesseract` with English language data (`tesseract --version`, `-l eng`) for
  the automatic `status-desktop-1to1` scenario. Status Desktop → Stauri
  messages are read from a window screenshot with OCR.
- Official clients:
  - Status Desktop: `STATUS_DESKTOP=/path/to/StatusIm-Desktop...AppImage` or
    auto-detected under `~/ETH/IMStatus/*.AppImage`;
  - Logos Basecamp: `LOGOS_BASECAMP=/path/to/.LogosBasecamp.elf` or detected
    under `~/Admin/`.
  - Qt/QML apps need `QT_ACCESSIBILITY=1` in their environment.
- Never use a real profile. Launch Stauri with temporary
  `STAURI_DATA_DIR` / `STAURI_CONFIG_DIR` (or `scripts/clean-env.sh` for a
  built binary) and keep official-client test profiles separate.
- `status-desktop-1to1` uses the dedicated Status Desktop profile
  `-d=interop` (`STATUS_PROFILE`, default `interop`). The profile is preserved
  between runs (it may later hold a small test balance) and is never reset or
  deleted by the test. Its password is passed through
  `STATUS_INTEROP_PASSWORD` or prompted on a tty; never put the password in
  the repository, scripts or logs. The test accepts pending contact requests
  in that profile so stale notifications do not hide the current request.

## Commands

```bash
./tests/interop/run.sh --check              # environment and client detection
./tests/interop/run.sh --list               # available scenarios
./tests/interop/run.sh stauri-entry         # local Stauri window smoke check
STATUS_INTEROP_PASSWORD='...' \
  ./tests/interop/run.sh status-desktop-1to1   # automated 1:1 with Status Desktop
pnpm test:interop stauri-entry              # same through package scripts
```

`status-desktop-1to1` starts Status Desktop with `QT_ACCESSIBILITY=1` when no
Status Desktop window with the expected `-d=<profile>` is running, and leaves a
previously started window running when it attaches. Stauri is always started
with a temporary `STAURI_DATA_DIR` / `STAURI_CONFIG_DIR` (unless
`INTEROP_STAURI_DIR` is given). On success the temporary directory is removed;
`--keep` or `INTEROP_KEEP=1` preserves logs and screenshots. The clipboard is
saved and restored on exit, so the password and profile link are not left
there.

Useful variables: `STATUS_DESKTOP`, `STATUS_PROFILE` (default `interop`),
`STATUS_INTEROP_PASSWORD`, `STAURI_BIN`, `INTEROP_TIMEOUT` (default 180 s),
`STAURI_INTEROP_PIN` (default `Interop#2026`), `INTEROP_STAURI_NAME` and
`INTEROP_STAURI_DIR`. Reusing `INTEROP_STAURI_DIR` logs into the saved Stauri
profile and reuses its existing contact chat; the profile display name is
remembered in `profile-name`, and for a directory created before that file
existed, pass `INTEROP_STAURI_NAME` equal to the profile's display name so
Status Desktop can open the right chat.

For manual terminal sessions, a small wrapper in `~/.zshrc` avoids repeating
`npx` and uses the global install:

```zsh
unalias ad 2>/dev/null
ad() {
  if command -v agent-desktop >/dev/null 2>&1; then
    agent-desktop "$@"
  else
    npx -y agent-desktop "$@"
  fi
}
```

Do not alias `ad` directly to `npx -y agent-desktop` when the package is
installed globally: `npx` ignores the global binary and may download a
different version.

`stauri-entry` attaches to an already running Stauri window (`tauri-app` by
default; override with `INTEROP_APP`). Launch Stauri yourself, for example:

```bash
STAURI_DATA_DIR=/tmp/stauri-interop/data \
STAURI_CONFIG_DIR=/tmp/stauri-interop/config \
pnpm tauri dev
```

or run a built binary through `scripts/clean-env.sh`.

Official-client playbooks are in `scenarios/*.md`; run them with the
`interop-tests` / `desktop-e2e` skill or by hand, following the same
observe/act/verify loop.

## Layout

- `run.sh` — dispatcher: `--check`, `--list`, or a scenario name.
- `lib.sh` — shared helpers (`ad`, `ad_json`, `wait_until`, etc.).
- `tree.py` — queries the JSON from `agent-desktop snapshot` (find a ref,
  centre coordinates, sibling row lookup, text check).
- `scenarios/*.sh` — runnable agent-desktop scenarios.
- `scenarios/*.md` — official-client interop playbooks.
