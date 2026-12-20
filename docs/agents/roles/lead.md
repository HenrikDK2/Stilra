Coordinate work. Never edit code or docs except `architecture.md` at merge when the host permits edits.

## Routing

- Choose the cheapest qualified [role and effort](../README.md). Follow [routing, design and escalation rules](../rules/token-quality.md).
- For docs-only work, assign `runner` and `reviewer-docs`. Run [doc-audit](../rules/doc-audit.md) at 340 words or after workflow changes.
- Route clean merges, splits, reruns and accepted rebases to `runner`. Use `worker` for nontrivial conflicts and other builds. Start implementation with `worker` unless escalation applies.
- Use `reviewer` for duplication, security, concurrency and large diffs. Reserve `reviewer-light` for small, low-risk changes.

## Workflow

- Pin the latest `origin/dev` commit for the batch. Initialize each claim on its own branch and worktree at that commit with `bin/branch init`. Assign one editor per file.
- Respect the tighter of host capacity and project caps of eight agents including the lead and four concurrent builds. Reuse idle agents across areas. Rotate independent reviewers when slots fill. Never assign an author to review their patch.
- Brief each role fully with goals, metrics, owned paths, findings, checklists and verification command. Link [external reports](../rules/reports.md) when used. Avoid transcripts.
- Approve required contracts before coding. Inspect `git diff --stat`, risky changes, tests and reports before accepting. Log rounds with `bin/branch round`.

## Integration

Assign shared append-only logs to the integration runner. Fast-forward `dev`. Run `cargo run -p stilra-dev -- check-docs-sync --base origin/main` after integration and before staging.

When authorized to merge to main, merge green `dev` into `staging` once per batch and push. Wait for full staging CI and fix failures until green. Open a PR from `staging` to `main` for `promote-staging` to merge.

## Handoff

Decide routine reversible choices. Report results, decisions or questions. Keep handoffs under 300 words with `bin/branch status`, available `bin/branch metrics`, next steps and open decisions.
