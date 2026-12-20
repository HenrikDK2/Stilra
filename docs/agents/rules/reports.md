# External reports and research

Use this workflow when a brief calls for a shared audit or research report.

## Set the scope

The lead supplies a report path readable by all participants outside the checkout, the baseline commit, scope, evidence required and stop condition. Confirm access from each worktree. Report inaccessible files or a mismatched baseline before relying on them. Keep private paths and raw transcripts out of tracked docs.

The lead decides status and assigns one authorized writer per report. Use a runner when the lead cannot edit. Assign each finding or proposal a stable ID. Merge duplicates by reference and preserve IDs across revisions. Cite baseline paths and lines separately from later fixes. Each branch keeps its own contract, rounds and next steps in [the branch ledger](../../development/agent-tools.md).

## Return evidence

Include assigned IDs in briefs and handoffs. Follow the role's output format.

- For findings, give the trigger, observed effect and reproduction or source trace. Mark unresolved assumptions.
- For research, link primary sources and distinguish cited results from inference. Separate experiments from confirmed defects. Record the comparison, workload, environment, samples, correctness checks and uncertainty. Explain rejected trials and retained behavior.
- For changes, map IDs to commits and checks. Name failed or skipped checks and remaining work.
- Reviewers verify the exact commits independently and return verdicts by ID. Leave the report and submitted branch untouched.

The lead reconciles handoffs against the diff and report before updating status. Distinguish review, integration and publication. When discovery stops, finish only authorized work and flag gaps without expanding scope.
