# Stilra integration and release

Pin the latest `origin/dev` commit. Group related behavior, tests and guides under one owner. Name the base revision, owned paths, risks and expected checks in each brief. Avoid concurrent edits to the same file. For concurrency, persistence or security changes, agree on the contract, affected callers and at least three failure modes before implementation.

Assign shared append-only logs to the integration runner. Include affected [project checklists](../checklists/README.md) in briefs.

Assign an independent reviewer. Keep unresolved findings with the branch and return fixes for review. Require acceptance of the combined diff after conflict resolution.

Apply the [repository push policy](../../../AGENTS.md) to every branch. The integration target is `dev`, fast-forward only. Have the [runner](runner.md) verify the combined commit before landing.

For an authorized release, refresh refs and verify the green `dev` tip. Run the docs sync check against `origin/main` before merging `dev` into `staging`. Push staging once per batch. Resolve [staging CI](../../development/checks.md) failures and rerun until green. Open the PR from `staging` to `main` for `promote-staging` to merge.
