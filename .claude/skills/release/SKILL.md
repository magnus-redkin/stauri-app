---
name: release
description: Prepare, build, and publish a Stauri release. Use for version bumps, changelog generation, the mandatory pre-release review gate, AppImage/APK/Windows assets, and publishing the GitHub release.
disable-model-invocation: true
---

# Stauri release procedure

The release pipeline is staged; each script checks its own preconditions and
does not push anything until publication.

## 0. Prepare

1. Make sure `main` is clean and all intended changes are committed.
2. Generate the English changelog (Conventional Commits):
   ```bash
   ./scripts/release-changelog.sh VERSION
   ```
   Review the generated `CHANGELOG.md`, then bump the version in all four
   places:
   - `package.json`
   - `src-tauri/tauri.conf.json`
   - `src-tauri/Cargo.toml`
   - `src-tauri/metainfo/com.magnus.stauri-app.appdata.xml`
3. Commit the version bump and changelog. Confirm the tree is clean.
4. Before any AppImage build, confirm the profile password policy is still
   enforced and no default/debug profile password exists in the build:
   ```bash
   grep -n "PASSWORD_MIN_LENGTH\|isPasswordValid" src/lib/utils/password.ts
   grep -rn "PASSWORD=" src src-tauri scripts || true
   ```
   `PASSWORD_MIN_LENGTH` must be 8 (or stricter) and `isPasswordValid` must be
   used on profile creation and login.

## 1. Mandatory code review

- Run the `code-review` skill over the release diff (last tag..HEAD).
- Ensure checks pass: `pnpm check`, `pnpm lint`, `pnpm test`,
  `cargo fmt --manifest-path src-tauri/Cargo.toml --check`,
  `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`,
  `pnpm test:rust`, `pnpm build` as relevant; run E2E/integration where the
  environment allows. When UI behavior changed and `agent-desktop` is
  available, run the real-window smoke check from the `desktop-e2e` skill, and
  for releases run the official-client interop playbooks from the
  `interop-tests` skill when the graphical environment and clients are
  available; record skipped checks and why.
- Write `docs/reviews/v<VERSION>.md` from `docs/reviews/TEMPLATE.md` with the
  full `Reviewed-commit` SHA, checks, findings and verdict.
- Commit only the review record.
- Verify the gate:
  ```bash
  ./scripts/release-review-check.sh VERSION
  ```
- A `rejected` verdict or open critical finding stops the release. Any change
  after review requires re-review and a new `Reviewed-commit`.

## 2. Create local tag and draft release

```bash
./scripts/release-create.sh VERSION --check
./scripts/release-create.sh VERSION
```

Creates local annotated tag `v<VERSION>` and a GitHub draft release; the tag
is not pushed.

## 3. Build and upload assets

Linux AppImage (also creates `.sha256`, `.sig`, `latest.json`):
```bash
./scripts/release-linux.sh VERSION --check
./scripts/release-linux.sh VERSION
```
Requires the Tauri signing key/password (env or `secret-tool`), and real
`libstatus.so`/`libsds.so` in `src-tauri/binaries/`.

Android APK:
```bash
./scripts/release-android.sh VERSION --check
./scripts/release-android.sh VERSION
```
Requires the keystore and its password via `secret-tool`.

Windows (built on Windows, signed on Linux):
```powershell
powershell -File scripts/release-windows.ps1 -Version VERSION
```
then on Linux:
```bash
./scripts/release-windows-assets.sh VERSION --installer PATH
```
This signs the installer, merges `windows-x86_64` into `latest.json`, and
uploads the assets to the draft.

## 4. Publish

```bash
./scripts/release-publish.sh VERSION            # checks only
./scripts/release-publish.sh VERSION --publish  # push tag + lift draft
```

Checks that the draft has AppImage, `.sha256`, `.sig`, `latest.json` (with
`windows-x86_64`), APK, and Windows installer + `.sig`; re-checks the review
gate, tag/HEAD alignment and clean tree. `RELEASE_ALLOW_MISSING_WINDOWS=1`
turns missing Windows assets into a warning only for an intentional
Linux+Android release. Never push the tag manually or force-push it.

## Secrets and safety

- Never commit signing keys, keystores, passwords, `latest.json` or builds.
- Keep signing operations local; CI does not sign or publish releases.
- Do not remove or weaken the review gate in the release scripts.
