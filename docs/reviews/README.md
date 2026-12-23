# Release reviews

Every Stauri release requires a code review recorded here as
`v<VERSION>.md`, based on `TEMPLATE.md`. The review is part of the release
pipeline and is checked automatically by `scripts/release-review-check.sh`,
which `scripts/release-create.sh` and `scripts/release-publish.sh` call.

Rules:

- `Reviewed-commit` is the full SHA of the commit containing the code and docs
  that were reviewed.
- After the reviewed commit, only `docs/reviews/` may change (normally the
  single commit that adds the review record).
- `Verdict` must be `approved` or `approved with notes`. A `rejected` verdict
  or open critical finding blocks the release.
- Any code or documentation change after the review requires a new review
  and a new `Reviewed-commit`.

Use the `code-review` skill for the checklist.
