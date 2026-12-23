#!/usr/bin/env bash
# release-review-check.sh — verifies the mandatory pre-release code review record.
#
# Usage (from stauri-app/):
#   ./scripts/release-review-check.sh <version>
#
# Checks docs/reviews/v<VERSION>.md:
#   - the file exists and is tracked by git;
#   - Version: matches VERSION;
#   - Verdict: approved (or approved with notes);
#   - Reviewed-commit: a full 40-character SHA of a valid ancestor of HEAD;
#   - everything changed between Reviewed-commit and HEAD is under docs/reviews/.
#
# Exits non-zero on the first failed check group. Called by release-create.sh
# and release-publish.sh; a rejected or missing record blocks the release.

set -euo pipefail

VERSION="${1:-}"
if [[ -z "$VERSION" ]]; then
  echo "Usage: $0 <version>" >&2
  exit 1
fi
if ! [[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]]; then
  echo "ERROR: версия должна быть semver, например 0.4.0-beta" >&2
  exit 1
fi

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

FILE="docs/reviews/v$VERSION.md"
FAIL=0
fail() { echo "  ✗ $1" >&2; FAIL=1; }
ok()   { echo "  ✓ $1"; }

echo "Ревизия кода: $FILE"

# 1. Record exists and is committed.
if [[ ! -f "$FILE" ]]; then
  fail "нет записи о ревизии $FILE (см. docs/reviews/TEMPLATE.md)"
  exit 1
fi
if git ls-files --error-unmatch "$FILE" >/dev/null 2>&1; then
  ok "запись отслеживается git"
else
  fail "запись $FILE не закоммичена"
fi

# 2. Version line.
VERSION_VAL="$(grep -m1 -iE '^[-*]?[[:space:]]*Version:' "$FILE" 2>/dev/null \
  | sed -E 's/^[-*]?[[:space:]]*Version:[[:space:]]*//I; s/`//g; s/[[:space:]]+$//' || true)"
if [[ "$VERSION_VAL" == "$VERSION" ]]; then
  ok "Version: $VERSION"
else
  fail "Version: '$VERSION_VAL', ожидалось $VERSION"
fi

# 3. Verdict.
VERDICT_VAL="$(grep -m1 -iE '^[-*]?[[:space:]]*Verdict:' "$FILE" 2>/dev/null \
  | sed -E 's/^[-*]?[[:space:]]*Verdict:[[:space:]]*//I; s/`//g; s/[[:space:]]+$//' \
  | tr '[:upper:]' '[:lower:]' || true)"
case "$VERDICT_VAL" in
  "approved"|"approved with notes")
    ok "Verdict: $VERDICT_VAL"
    ;;
  *)
    fail "Verdict: '$VERDICT_VAL', нужно 'approved' или 'approved with notes'"
    ;;
esac

# 4. Reviewed commit and the diff since it.
REVIEWED="$(grep -m1 -iE '^[-*]?[[:space:]]*Reviewed-commit:' "$FILE" 2>/dev/null \
  | grep -oE '[0-9a-fA-F]{40}' | head -1 || true)"
if [[ -z "$REVIEWED" ]]; then
  fail "нет Reviewed-commit (нужен полный 40-символьный SHA)"
elif ! git cat-file -e "${REVIEWED}^{commit}" 2>/dev/null; then
  fail "Reviewed-commit $REVIEWED не найден в репозитории"
elif ! git merge-base --is-ancestor "$REVIEWED" HEAD; then
  fail "Reviewed-commit $REVIEWED не является предком HEAD"
else
  ok "Reviewed-commit: $REVIEWED"
  CHANGED="$(git diff --name-only "$REVIEWED" HEAD || true)"
  BAD="$(printf '%s\n' "$CHANGED" | grep -v '^docs/reviews/' | grep -v '^$' || true)"
  if [[ -n "$BAD" ]]; then
    fail "после ревизии изменены файлы вне docs/reviews/:"
    printf '%s\n' "$BAD" | sed 's/^/      /' >&2
  else
    ok "после ревизии изменены только docs/reviews/"
  fi
fi

if [[ "$FAIL" -ne 0 ]]; then
  echo "  Ревизия не подтверждена — релиз заблокирован." >&2
  exit 1
fi
echo "  Ревизия подтверждена."
