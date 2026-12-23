---
name: code-review
description: Review Stauri changes before a release or on request. Use to inspect a diff for correctness, safety-core rules, tests, documentation sync, and release hygiene, and to produce the mandatory pre-release review record.
allowed-tools:
  - Read
  - Grep
  - Glob
  - Bash(git diff *)
  - Bash(git status)
  - Bash(git log *)
  - Bash(git show *)
  - Bash(git rev-parse *)
  - Bash(git merge-base *)
  - Bash(git ls-files *)
  - Bash(pnpm check)
  - Bash(pnpm lint)
  - Bash(pnpm test)
  - Bash(pnpm test:*)
  - Bash(pnpm build)
  - Bash(cargo fmt *)
  - Bash(cargo clippy *)
---

# Stauri code review

Perform a real review of the changes, not a summary of the diff. For a release
the review is **mandatory**: no tag or draft may be created without an
approved record in `docs/reviews/v<VERSION>.md`.

## Scope

- Default: diff from the last release tag to `HEAD`
  (`git diff <last-tag>..HEAD`), or the range the user names.
- List changed files first and read the relevant surrounding code, not only
  the diff hunks.
- For a release review, record the exact commit being reviewed
  (`git rev-parse HEAD`).

## What to check

1. **Correctness and regressions** — edge cases, error paths, async/race
   issues, state resets, network switching, backwards compatibility of data
   directories and stored profiles.
2. **Safety core (`src-tauri/src/core/`)** — every change gets line-by-line
   scrutiny. Confirm:
   - secrets (password, PIN, seed, signing bytes, RPC proxy secret) never reach
     the webview, logs, traces, or error messages;
   - `credentials.rs` / `seed.rs` / `pairing.rs` / `lanpair.rs` keep key
     material in Rust;
   - changes to `core/surface.rs` are intentional and reflect a deliberate
     contract change (file set and 27 core command paths);
   - any change in `core/` is noted explicitly in the review record.
3. **Frontend boundary** — `statusFetch` still rebuilds `{ result }` and does
   not log request/reply bodies; stores do not bypass `status/*` wrappers;
   locale keys exist in all four `src/lib/locales/*.json` files.
4. **Security surface** — dApp permissions/sandbox, EIP-1193 provider,
   SSRF filter in `providers.rs`, `opener.rs` scheme/host allow-list, embedded
   HTML rendering, CSP.
5. **Tests** — run and check:
   ```bash
   pnpm check && pnpm lint && pnpm test
   cargo fmt --manifest-path src-tauri/Cargo.toml --check
   cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
   pnpm test:rust
   ```
   New behavior needs a test that fails without the change. Mocks only at
   boundaries; `walletStore.test.ts` mocks `$lib/status/wallet`; comparators
   for every `.sort()`. Run `pnpm build` when frontend build/CSP/docs changed.
   E2E/integration need the real `libstatus.so` and network — note if skipped.
6. **Documentation** — `docs/en/` and `docs/ru/` updated in pairs; app-visible
   docs present in both `scripts/sync-docs.mjs` and
   `src-tauri/src/dapp.rs`; `CHANGELOG.md` is English and, **during a release
   review**, covers user-visible changes. During an ad-hoc review, a missing
   `CHANGELOG.md` entry is not a finding: the file is generated only at release
   time by `scripts/release-changelog.sh`. Comments follow
   `docs/COMMENT_STYLE.md`.
7. **Release hygiene** — versions match in `package.json`,
   `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`,
   `src-tauri/metainfo/com.magnus.stauri-app.appdata.xml`; no secrets, keys,
   keystores, `src-tauri/binaries/*` (except `.gitkeep`), or release artifacts
   are staged; tree is clean after review record commit.
8. **Operational risks** — build scripts, release pipeline, migration notes,
   and anything that affects existing profiles or updates. When UI behavior
   changed and a graphical Linux session with `agent-desktop` is available,
   smoke-check the real Tauri window using the `desktop-e2e` skill; before a
   release, run the `interop-tests` playbooks with official Status/Logos
   clients where the environment allows, and record skipped checks.

## Output

- Report findings ranked by severity with `file:line` references and a
  concrete failure scenario. Do not invent issues; say explicitly if none were
  found.
- Fix findings if the task includes fixing; re-run affected checks.
- For a release, write `docs/reviews/v<VERSION>.md` from
  `docs/reviews/TEMPLATE.md`:
  - `Version:` equals the release version;
  - `Reviewed-commit:` is the full 40-character SHA of the reviewed commit;
  - `Verdict:` is `approved`, `approved with notes`, or `rejected`;
  - include scope, commands run and their results, safety-core notes, and
    findings with resolution.
- Commit the record separately (only `docs/reviews/` should change after the
  reviewed commit). Any code/doc change after review requires a new review
  and a new `Reviewed-commit`.

The gate `scripts/release-review-check.sh VERSION` verifies the record; it is
called by `release-create.sh` and `release-publish.sh`.
