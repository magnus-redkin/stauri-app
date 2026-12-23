# Releasing Stauri

The release is split into scripts that check their own preconditions. Nothing
is pushed to the remote until the last step, and signing keys stay on the
developer's machine.

## 0. Changelog and versions

```bash
./scripts/release-changelog.sh 0.5.9
```

The script groups Conventional Commits since the last `v*` tag into the
English `CHANGELOG.md` sections. Review the diff and commit it together with
the version bump in all four files:

- `package.json`
- `src-tauri/tauri.conf.json`
- `src-tauri/Cargo.toml`
- `src-tauri/metainfo/com.magnus.stauri-app.appdata.xml`

## 1. Mandatory code review

Before a tag is created, the release must be reviewed and the result recorded
in `docs/reviews/v<VERSION>.md` (template: `docs/reviews/TEMPLATE.md`).

The record contains:

- `Version:` — the release version;
- `Reviewed-commit:` — the full SHA of the reviewed commit;
- `Verdict:` — `approved`, `approved with notes`, or `rejected`;
- scope, checks run, safety-core notes, and findings with resolutions.

Only `docs/reviews/` may change between `Reviewed-commit` and `HEAD`; any code
or documentation change after the review requires a new review.

`scripts/release-review-check.sh VERSION` verifies the record. The check is
called by `scripts/release-create.sh` and `scripts/release-publish.sh`, so a
missing or rejected review blocks the release.

## 2. Tag and draft

```bash
./scripts/release-create.sh 0.5.9 --check
./scripts/release-create.sh 0.5.9
```

Checks the clean tree, matching versions, the changelog section, the absence
of the tag and release, GitHub CLI access, and the review record. Creates a
local annotated tag `v<VERSION>` and a GitHub **draft** release; the tag is
not pushed.

## 3. Assets

Linux AppImage:

```bash
./scripts/release-linux.sh 0.5.9 --check
./scripts/release-linux.sh 0.5.9
```

Builds the AppImage, `.sha256`, `.sig` and `latest.json`, and uploads them to
the draft. Requires the Tauri signing key and password (environment or
`secret-tool`) and real `libstatus.so` / `libsds.so` in `src-tauri/binaries/`.

Android APK:

```bash
./scripts/release-android.sh 0.5.9 --check
./scripts/release-android.sh 0.5.9
```

Requires the release keystore and its password from the keyring.

Windows:

```powershell
powershell -File scripts/release-windows.ps1 -Version 0.5.9
```

The installer is built on Windows. Signing and the update manifest are done
on Linux:

```bash
./scripts/release-windows-assets.sh 0.5.9 --installer PATH
```

## 4. Publish

```bash
./scripts/release-publish.sh 0.5.9            # checks only
./scripts/release-publish.sh 0.5.9 --publish  # push tag and lift the draft
```

The check verifies the draft assets (AppImage, `.sha256`, `.sig`,
`latest.json` with `windows-x86_64`, APK, Windows installer and its `.sig`),
the review record, the tag/HEAD alignment and the clean tree. With
`--publish` the tag is pushed without force and the draft becomes visible.
`RELEASE_ALLOW_MISSING_WINDOWS=1` downgrades missing Windows assets to a
warning for an intentional Linux+Android release.

## Secrets

Signing keys, keystores, passwords and `latest.json` are never committed.
Release builds and signing are not performed in CI.
