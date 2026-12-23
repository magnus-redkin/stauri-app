# Release review v<VERSION>

- Version: <VERSION>
- Reviewed-commit: <full 40-character git SHA>
- Date: YYYY-MM-DD
- Reviewer: <name / tool>
- Verdict: approved

Verdict values: `approved`, `approved with notes`, `rejected`.

## Scope

Briefly list what was reviewed: range (last tag..commit), main changes,
affected areas.

## Checks

- [ ] `pnpm check`
- [ ] `pnpm lint`
- [ ] `pnpm test`
- [ ] `cd src-tauri && cargo fmt --check`
- [ ] `cd src-tauri && cargo clippy --all-targets -- -D warnings`
- [ ] `cd src-tauri && cargo test`
- [ ] `pnpm build`
- [ ] E2E / integration (or state why skipped)
- [ ] Versions match in `package.json`, `tauri.conf.json`, `Cargo.toml`, `appdata.xml`
- [ ] `CHANGELOG.md` reviewed
- [ ] Docs updated in `docs/en` + `docs/ru` (and whitelists if app-visible)

## Safety core

Note any changes under `src-tauri/src/core/` (including `surface.rs`), or
write `No changes in the safety core.`

## Findings

List findings with `file:line`, severity, and resolution. Write `None.` if
none were found.
