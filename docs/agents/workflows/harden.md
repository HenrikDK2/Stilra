# Harden

[security](../SECURITY.md); [worker policy](../WORKER.md); [owner rules](../OWNER-RULES.md).

## Start

0. [Audit phase](audit.md) first: opus research per area; findings become ledger rows before any fix worker.
1. Owner picks TARGET `audit` | `reports` | `all` (default `all`), ROUNDS (default 1) and REPORTS `new` | `reuse`. Unstated: `all`, 1 round, `reuse`.
2. `new`: owner supplies fresh reports each round; the lead waits for them silently. `reuse`: existing reports in {REPORT_DIR}.
3. Owner bug reports and crash dumps are private and stored locally in {REPORT_DIR}, like captures. Never commit or upload them. Cloud briefs carry only row id, file, class and cause.
4. Lead fills the [goal template](#goal-template).

## Rounds

- One round covers every row the target yields. The last round ends the goal.
- Each round runs fresh fuzz, sanitizer and stress runs on dev; never reuse earlier output.
- Later rounds start from the re-ranked ledger.

## Ledger

`just harden-ledger OUT.md` writes one row per finding:

`id | class sec/bug | severity | source | file | evidence cloud/owner | status`

Severity is the weight in [SECURITY.md](../SECURITY.md#weights).

Sources:

- (a) [Audit phase](audit.md) reports: one opus session per area.
- (b) Owner reports: every crash, journal error or repro becomes a row.
- (c) Fresh stress, fuzz and sanitizer runs each round: every panic, crash, leak, UB or timeout, deduplicated by stack.
- (d) CI: failing, flaky, skipped or ignored tests, and warnings, on dev and staging.

Status: open, in progress; final: `fixed` (commit + test), `rejected` (evidence), `not reproducible` (after 2 repro attempts, with evidence), `owner-only` (hardware, real login or seat, owner repro).

## Tooling wave

First, sonnet, running beside the audit:

- `just fuzz TARGET --time SECONDS`: cargo-fuzz; crashes go to `.target/harden/fuzz/TARGET/crashes`.
- `just sanitize CRATE`: ASan/UBSan, else Miri on `unsafe` modules.
- `just advisories`: cargo-deny advisories and licenses.
- A staging CI job running the three.
- Crashes and sanitizer hits become rows automatically.

## Fix waves

- Keep 4 workers on the top-weighted rows at all times. Owner requests run beside them and never count against the 4.
- Sonnet takes each row. Opus takes a row once sonnet fails it, and every security-sensitive row after an opus design review (see [review gate](../SECURITY.md#review-gate)).
- Per row:
  1. Reproduce first with a failing test or fuzz case.
  2. Fix the root cause, not the symptom.
  3. Make the minimal fix. No opt switches.
  4. The repro becomes a regression test.
  5. Basic checks only; staging CI runs the tests.
- Fixes land on dev. Staging takes them by cherry-pick.
- After each fix, a haiku variant hunt greps for the same pattern elsewhere and files new rows.
- Never weaken, delete or skip tests or checks. Never remove a feature unless the owner names it.
- The lead restarts any worker idle over 15 minutes.

## Owner checkpoint

- Owner-only rows go to the final report with the exact action needed.
- Each merged security fix lists its repro test and commit in the report.
- Owner-only items and running jobs count as satisfied for the goal.

## Goal template

Fill {TARGET}, {ROUNDS}, {REPORTS}, {REPORT_DIR} (private, never committed), {LEDGER}, {DATE}; reply with fenced `/goal`. New reports: fresh /goal.

```
/goal Harden Stilra: {TARGET} of {DATE}, {ROUNDS} round(s), reports {REPORTS} from {REPORT_DIR}. Follow docs/agents/. Ledger: {LEDGER}. Never ask the owner for input.
Each pass:
1. Read ledger; integrate finished work; act on BLOCKED.
2. Read the latest staging CI; fix the slowest job and broken tools first.
3. Re-rank rows by weights; tag cloud or owner.
4. Fix waves on top rows; tooling wave and variant hunt beside them.
5. Re-audit when ledger runs low or after major change ([audit](audit.md)); fresh fuzz, sanitize and advisories runs; new rows feed the waves.
6. Dev and health passes: advance staging, fix its CI on dev; promote-staging merges green staging.
Round end: next round if any; fuzz and stress reruns fresh; `new` waits for reports.
Run until: every row final or owner-only; two audit/re-mine passes add no sec row of medium or higher; each fuzz target runs 30 CPU-minutes with no new crash; three staging CI runs in a row green; staging merged to main.
Owner-only items and running jobs count as satisfied; resume on notification. Final report: fixed rows (repro → test), rejected rows with reasons, owner actions, residual risks, next checklist.
```
