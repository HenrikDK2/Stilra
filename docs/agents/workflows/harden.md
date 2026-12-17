# Harden

[security](../SECURITY.md); [worker policy](../WORKER.md); [owner rules](../OWNER-RULES.md).

## Start

0. [Audit phase](audit.md) first: opus research per area; findings become ledger rows before any fix worker. Auditors end with one line per finding, `id | sec/bug | critical/high/medium/low | file:line | cause | cloud/owner`, for `just harden-ledger`.
1. Owner picks TARGET `audit` | `reports` | `all`, ROUNDS and REPORTS `new` | `reuse`. Unstated: `all`, 1 round, `reuse`.
2. `new`: owner supplies fresh reports each round; the lead waits silently. `reuse`: existing reports in {REPORT_DIR}.
3. Owner bug reports and crash dumps are private, stored locally in {REPORT_DIR}; never commit or upload them. Cloud briefs carry only row id, file, class and cause.
4. Lead fills the [goal template](#goal-template).

## Rounds

- One round covers every row the target yields; the last ends the goal.
- Each round runs fresh fuzz, sanitizer and stress runs on dev; never reuse earlier output.

## Ledger

`just harden-ledger OUT.md [INPUT...]` merges fuzz crash dirs, sanitizer logs, `just advisories --json` output, nextest JUnit, CI logs and audit lines into one row per finding:

`id | class sec/bug | severity | source | file | evidence cloud/owner | status`

Re-runs keep hand-set statuses. Weights: [SECURITY.md](../SECURITY.md#weights).

Sources:

- (a) Audit lines.
- (b) Owner reports: every crash, journal error, repro.
- (c) Fresh stress, fuzz and sanitizer runs: every panic, crash, leak, UB or timeout, deduplicated by stack.
- (d) CI: failing, flaky, skipped or ignored tests, and warnings, on dev and staging.

Dedupe by file and cause against all rows; a match adds evidence, not a row.

Status: open, in progress; final: `fixed` (commit + test), `rejected` (evidence), `not reproducible` (after 2 repro attempts, with evidence), `owner-only` (hardware, real login or seat, owner repro).

## Tooling wave

Sonnet, beside the audit; fixes only broken or missing tools:

- `just fuzz` lists targets; `just fuzz TARGET|all --time SECONDS`; crashes land in `.target/harden/fuzz/TARGET/crashes`.
- `just sanitize CRATE`: ASan, else Miri on `unsafe` modules; exit 3 (neither) is a tooling row, never a pass.
- `just advisories [--json OUT]`: cargo-deny.
- ci.yml has `fuzz` and `advisories` jobs; add a sanitizer job.

## Fix waves

- Keep 4 workers on the top-weighted rows; owner requests run beside, uncounted.
- Rows on one file or `unsafe` module go to one worker, in sequence.
- Sonnet takes each row; opus once sonnet fails it, and every security-sensitive row after an opus design review ([review gate](../SECURITY.md#review-gate)).
- Per row:
  1. Re-check file:line on fresh dev; re-locate or close stale rows with evidence.
  2. Reproduce with a failing test or fuzz case; synthetic, never owner data.
  3. Minimal root-cause fix. No opt switches.
  4. Run only that repro: fails on origin/dev, passes with the fix; report both. It stays as the regression test.
  5. Hot paths: `just bench CRATE --base origin/dev` before/after; a regression is a bug, not a trade.
  6. Basic checks only; staging CI runs the suites.
- Fixes land on dev by fast-forward; staging advances by fast-forward to dev, never cherry-pick.
- After each fix, a haiku variant hunt greps for the same pattern and files deduplicated rows.
- Never weaken, delete or skip tests or checks. Never remove a feature unless the owner names it.
- Restart a worker idle over 15 minutes; the new brief carries its final message.

## Owner checkpoint

- Owner-only rows go to the final report with the exact action.
- Each merged security fix lists its repro test, fail-before/pass-after evidence and commit.
- Owner-only items and running jobs count as satisfied.

## Goal template

Fill {TARGET}, {ROUNDS}, {REPORTS}, {REPORT_DIR} (private, never committed), {LEDGER}, {DATE}; reply with fenced `/goal`. New reports: fresh /goal.

```
/goal Harden Stilra: {TARGET} of {DATE}, {ROUNDS} round(s), reports {REPORTS} from {REPORT_DIR}. Follow docs/agents/. Ledger: {LEDGER}. Never ask the owner for input.
Each pass:
1. Read ledger; integrate finished work; act on BLOCKED.
2. Read the latest staging CI; fix the slowest job and broken tools first.
3. Re-rank rows by weights; tag cloud or owner.
4. Fix waves on top rows; tooling wave and variant hunt beside them.
5. Re-audit when ledger runs low or after major change; fresh fuzz, sanitize and advisories runs; new rows feed the waves.
6. Per green batch, fast-forward staging to dev unless a staging run is in progress; fix its CI on dev; promote-staging merges green staging.
Round end: next round; fresh reruns; `new` waits for reports.
Run until: every row final or owner-only; two audit/re-mine passes add no sec row of medium or higher; each fuzz target runs 30 CPU-minutes with no new crash; three staging CI runs in a row green; staging merged to main.
Owner-only items, running jobs count satisfied; resume on notification. Final report: fixed rows (repro → test), rejected rows with reasons, owner actions, residual risks, next checklist.
```
