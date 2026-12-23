# CLAUDE.md — Stauri

Stauri is a lightweight client for the Status ecosystem: **Tauri 2** (Rust) +
**Svelte 5 / SvelteKit** (static adapter) + Vite + Tailwind v4 + TypeScript.
It runs **status-go as a library inside its own process** (`libstatus.so` /
`libstatus.dll` + `libsds.so` / `libsds.dll`, loaded via `libloading`); there is
no sidecar, no backend port and no WebSocket. Upstream status-go is pinned at
`5b5dca4b3` (see `docs/BUILDING.md`).

## Repository map

- `src-tauri/src/core/` — **safety core** (9 files): keys, credentials, seed,
  pairing, in-process backend, RPC forwarder, error vocabulary, trace log.
  Changes here require extra review (`.github/CODEOWNERS`). `core/surface.rs`
  pins the file set and the 27 core command paths — update it only
  deliberately.
- `src-tauri/src/` — business logic and Tauri commands: wallet, transfer, ens,
  swap, router, providers, dapp, updater, notes, profile, config, commands.
- `src/lib/stores/` — Svelte 5 runes stores (`.svelte.ts`), the only place
  with mutable UI state.
- `src/lib/status/` — the status-go boundary: `http.ts` (Tauri commands,
  JSON-RPC errors, request/reply bodies are never logged), `wallet.ts`,
  `api.ts` (re-export), `messaging.ts`.
- `src/lib/sections/`, `src/lib/locales/` (`en`, `ru`, `es`, `zh`).
- `docs/` — project documentation; `docs/en/` and `docs/ru/` are paired.
- `scripts/` — build, docs sync, and release pipeline scripts.
- `tests/` — `e2e/` (Playwright), `integration/` (real `libstatus.so` via
  `libstatus_node.py`, Waku network), `scenarios/`.

## Commands

Run from the repository root unless noted:

```bash
pnpm install --frozen-lockfile
pnpm check                 # svelte-kit sync + svelte-check
pnpm lint                  # eslint
pnpm test                  # Vitest (frontend unit/component)
pnpm build                 # sync-docs + vite build
pnpm test:rust             # cd src-tauri && cargo test
pnpm tests                 # frontend + rust
pnpm test:e2e              # Playwright (starts `pnpm tauri dev`)
pnpm test:integration      # contact.sh; also :chat, :channel, :wallet, :notes
pnpm test:interop          # manual agent-desktop tests: --check, --list, <scenario>
```

Rust checks (from `src-tauri/`): `cargo fmt --check`,
`cargo clippy --all-targets -- -D warnings`, `cargo test`.
Toolchain is pinned in `rust-toolchain.toml` (Rust 1.96.0, edition 2024);
package manager is pinned as `pnpm@10.34.9` in `package.json`.

Integration tests need real `src-tauri/binaries/libstatus.so` + `libsds.so`
and network access (warm-up 60 s, timeout 120 s). In CI those libraries are
stubbed with `touch` for `cargo test` only. The `status_rpc` command returns a
bare result; `statusFetch` rebuilds `{ result }`.

Android development/build:

```bash
pnpm tauri android init               # once; creates gitignored src-tauri/gen/android
pnpm tauri android dev                # runs scripts/sync-android-native.sh via beforeDevCommand
pnpm tauri android build --apk --target aarch64
```

Android-only sources live in `src-tauri/android/` (not `gen/`, which is
recreated on init) and are copied into `src-tauri/gen/android/` by
`scripts/sync-android-native.sh` on every dev/build. Native libraries for
`arm64-v8a` are taken from `src-tauri/binaries/android/<abi>/` (gitignored) and
copied into `jniLibs`; the script fails if `arm64-v8a/libstatus.so` is missing.
Requirements: JDK 17, Android SDK 35, NDK 27.2.12479018. The debug variant is
`com.magnus.stauri_app.dev` / `Stauri.dev` and installs beside the release.

## Testing rules

Read `docs/en/tests.md` before writing tests. Invariants:

- Unit tests (Rust and frontend) never start status-go; anything needing a real
  backend belongs in E2E, integration, or a manual check.
- Mocks only at boundaries (`api.ts`, `wallet.ts`, `http.ts`, `invoke`), never
  inside a store. `walletStore.test.ts` must mock `$lib/status/wallet`, not
  `$lib/status/api`.
- A test must fail on the broken code; verify before trusting a green test.
  Use comparators for every `.sort()`.
- E2E checks rendering and basic input only; business logic is tested below it.
- **Manual interop group** (`tests/interop/`, see `docs/en/tests.md` §8):
  `agent-desktop` drives the real Tauri window and official Status Desktop /
  Logos Basecamp clients through AT-SPI/Qt accessibility. It is not part of
  CI and does not replace `tests/integration/`: run it before releases and
  after important UI/chat/network changes, with isolated test profiles.
  `pnpm test:interop --check`, `--list`, `stauri-entry`; playbooks in
  `tests/interop/scenarios/*.md`. See `desktop-e2e` and `interop-tests` skills.

## Code and comment style

- Code comments are **English**, following `docs/COMMENT_STYLE.md`: Rust `//!`
  module docs / `///` summary + `# Errors` / `# Panics` / `# Safety`; TS/Svelte
  JSDoc with `@param name - description` (no `{type}` except `.js` files);
  shell top block with purpose/usage. Explain non-obvious *why*, not history.
- UI strings live in `src/lib/locales/*.json`; keep all four locales in sync.
- Never log passwords, seeds, signing payloads, RPC request/reply bodies, or
  the RPC proxy secret. Secrets and signing keys stay in Rust / local keyring.
- Security-sensitive areas: dApp sandbox and permissions, EIP-1193 provider,
  SSRF filter in `providers.rs`, URI allow-list in `opener.rs`, HTML rendering
  of untrusted content.

## Documentation rules

- Russian is used only in `docs/ru/*` (and the internal working file
  `docs/current/todo.md`). `docs/en/` holds the English copy of every
  `docs/ru/` document with the **same structure and section order**. Update
  both together, plus any companion cross-references.
- GitHub-facing docs (root `README.md`, `docs/BUILDING.md`,
  `docs/COMMENT_STYLE.md`, `docs/reviews/`) are **English**.
  `README_ru.md` is the Russian README. **`CHANGELOG.md` is always English**
  and is generated by `scripts/release-changelog.sh` from Conventional Commits.
- `docs/es/` and `docs/zh/` currently contain only `about.md`.
- Docs shown inside the app are whitelisted twice: `FILES` in
  `scripts/sync-docs.mjs` and `DOC_WHITELIST` in `src-tauri/src/dapp.rs`.
  Add a document in both places (and to the viewer list if appropriate).
- Other repositories (`stauri-logos-chat`, etc.) use English README/CHANGELOG.
- For all documentation work use the `project-docs` skill
  (`.claude/skills/project-docs/SKILL.md`).

## Git workflow

- Commit directly to `main`; create branches only when the user asks.
- Use Conventional Commits (`feat:`, `fix:`, `docs:`, `refactor:`,
  `perf:`, `test:`, `chore:`, `build:`, `ci:`)—the changelog generator
  groups by these prefixes.
- Do not commit `node_modules`, build outputs, `src-tauri/binaries/*`
  (except `.gitkeep`), signing keys, keystores, `.env`, or release artifacts.

## CI

`.github/workflows/ci.yml` runs two jobs on GitHub Actions (ubuntu-24.04):
`frontend` (check, lint, test, build, AppStream validation) and `rust`
(fmt, clippy `-D warnings`, test with stubbed native libs). Push to `main` and
`refactor/**`, PRs to `main`; concurrency cancels obsolete runs.

## Release and mandatory code review

Release scripts form a staged pipeline (see `docs/en/release.md`):

0. `./scripts/release-changelog.sh VERSION` — generate `CHANGELOG.md`;
   bump version in `package.json`, `src-tauri/tauri.conf.json`,
   `src-tauri/Cargo.toml`, `src-tauri/metainfo/com.magnus.stauri-app.appdata.xml`.
1. **Mandatory code review** — use the `code-review` skill, record the result
   in `docs/reviews/v<VERSION>.md` (template: `docs/reviews/TEMPLATE.md`),
   commit the record. `release-create.sh` and `release-publish.sh` refuse to
   proceed without an approved record whose `Reviewed-commit` is an ancestor
   of `HEAD` and differs from `HEAD` only in `docs/reviews/`.
2. `./scripts/release-create.sh VERSION` — local annotated tag + GitHub draft.
3. `./scripts/release-linux.sh VERSION` — AppImage, `.sha256`, `.sig`,
   `latest.json`; `./scripts/release-android.sh VERSION` — signed APK;
   Windows: build on Windows with `scripts/release-windows.ps1`, then
   `./scripts/release-windows-assets.sh VERSION --installer PATH`.
4. `./scripts/release-publish.sh VERSION` — check only; with `--publish`
   pushes the tag (never forced) and lifts the draft.

Never push a release tag manually. Signing keys/passwords stay local
(environment or `secret-tool`), never in the repo. Before building an AppImage,
confirm the profile password policy in `src/lib/utils/password.ts` still
enforces `PASSWORD_MIN_LENGTH = 8` and there is no default/debug profile
password in the build.

## Skills

- `project-docs` — writing/updating project documentation (language pairs,
  style, whitelists, cross-links).
- `code-review` — pre-release and ad-hoc code review checklist.
- `release` — full release procedure and review gate (user-invoked `/release` only).
- `testing` — choosing the right test level and running checks.
- `desktop-e2e` — real-window desktop checks with `agent-desktop` on Linux.
- `interop-tests` — manual cross-client acceptance tests with official
  Status/Logos clients (before releases and important changes).
