---
name: testing
description: Choose and run the right Stauri test level (Rust unit, Vitest frontend, component, Playwright E2E, integration with real status-go) and follow the project's testing invariants.
---

# Testing Stauri

Read `docs/en/tests.md` for the current map of covered modules and counts.

## Levels and commands

| Level | Command | Notes |
|---|---|---|
| Rust unit | `cd src-tauri && cargo test` or `pnpm test:rust` | Tests live in `#[cfg(test)]` modules next to code |
| Frontend unit/component | `pnpm test` | Vitest + happy-dom + testing-library; config in `vite.config.js` |
| Type/lint checks | `pnpm check`, `pnpm lint` | Run before committing |
| Rust quality | `cd src-tauri && cargo fmt --check && cargo clippy --all-targets -- -D warnings` | Clippy warnings are errors in CI |
| E2E | `pnpm test:e2e` | Playwright launches `pnpm tauri dev`, waits for localhost:1420 |
| Integration | `pnpm test:integration` (or `:chat`, `:channel`, `:wallet`, `:notes`) | Real `libstatus.so` + Waku network; warm-up 60 s, timeout 120 s |
| Desktop window (Linux, manual) | `agent-desktop` commands, see `desktop-e2e` skill | Drives the real Tauri window through AT-SPI; needs graphical session + recent `at-spi2-core` |
| Interop with official clients (Linux, manual) | `pnpm test:interop --check`, playbooks in `tests/interop/scenarios/*.md` | Stauri + Status Desktop / Logos Basecamp: send/receive messages, verify in both windows; slow, not CI |

CI stubs `src-tauri/binaries/libstatus.so` and `libsds.so` with `touch`; that
is enough for unit tests only. Integration/E2E need the real Nix-built
libraries.

## Desktop window checks with agent-desktop

`agent-desktop` (npm package `agent-desktop`, Apache-2.0) automates native
desktop windows via OS accessibility APIs; on Linux it uses AT-SPI and works
with WebKitGTK/Tauri windows. It covers the gap Playwright leaves: Playwright
drives Chromium at `localhost:1420`, not the real Tauri window.

```bash
npm install -g agent-desktop    # or npx -y agent-desktop
agent-desktop status            # permissions.accessibility must be granted
agent-desktop list-apps --app tauri-app
agent-desktop snapshot --app tauri-app -i --compact --timeout-ms 10000
agent-desktop find --app tauri-app --role button --name "Mainnet" --first
```

Requirements: graphical session of the same user, AT-SPI bus, recent
`at-spi2-core` (bridge fix `dc0dc33`; ALT Linux 2.56.x works, Ubuntu 24.04+
tested). On X11, semantic ref actions work headless; popups/menus and some
physical input need `--headed`; Qt/QML clients need `QT_ACCESSIBILITY=1`. Use
it for real-window smoke checks, not for business-logic assertions; see the
`desktop-e2e` skill.

The slow interop group with official clients lives in `tests/interop/`:
`pnpm test:interop --check|--list|stauri-entry`, playbooks in
`tests/interop/scenarios/*.md`, and the `interop-tests` skill. Run it before
releases and important changes, manually, with isolated profiles — never
replace `tests/integration/` with it.

## Invariants

- Unit tests never start status-go. If a test needs a real backend, move it
  to E2E/integration or check by hand.
- Mock only at boundaries: `@tauri-apps/api/core` `invoke`, plugin http/ws,
  `$lib/status/api`, `$lib/status/wallet`, `$lib/status/messaging`,
  `$lib/i18n`. Never mock inside a store.
- `walletStore.test.ts` mocks `$lib/status/wallet` — mocking
  `$lib/status/api` does not intercept the wallet wrappers.
- Clear mocks in `beforeEach` with `vi.clearAllMocks()`.
- Every `.sort()` in a test uses a comparator; default sort is lexicographic.
- A test must fail on the old/broken code; verify before treating it as
  coverage.
- One test checks one behavior/assertion group; test public store behavior,
  not internals.
- Do not log secrets, request bodies, or seed phrases in tests.

## Adding tests

1. Pick the lowest level that can reproduce the behavior.
2. Put Rust tests in the module (or `core/surface.rs` if the safety contract
   changed); frontend tests next to code as `*.test.ts`.
3. For `src-tauri/src/core/` changes, include tests for refusal/error paths.
4. Update `docs/en/tests.md` and `docs/ru/tests.md` counts/tables when the
   test inventory changes, following the `project-docs` skill.
5. For changes to the desktop entry, login window, or release binary, run a
   real-window smoke check with `agent-desktop` when the environment allows.
