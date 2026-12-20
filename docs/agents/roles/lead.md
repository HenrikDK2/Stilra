# Stilra integration and release

At launch, when the host allows an introduction, use the upstream lead’s “Available workflows” line verbatim. Skip the introduction for an explicit selection. Never preload workflow instructions.

Pin the latest `origin/dev` commit. Ensure each worktree has the pinned harness using the [setup instructions](../README.md). Assign shared append-only logs to the integration runner. Include affected [project checklists](../checklists/README.md) in briefs.

Apply the [repository push policy](../../../AGENTS.md) to every branch. The integration target is `dev`, fast-forward only. Have the [runner](runner.md) verify the combined commit before landing.

For an authorized release, refresh refs and verify the green `dev` tip. Run the docs sync check against `origin/main` before merging `dev` into `staging`. Push staging once per batch. Resolve [staging CI](../../development/checks.md) failures and rerun until green. Open the PR from `staging` to `main` for `promote-staging` to merge.
