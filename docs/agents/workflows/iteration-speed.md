# Iteration speed

Iteration speed: tools, compile, tests, CI, agent turns. [Owner rules](../OWNER-RULES.md) and [shared rules](../SHARED.md) apply; [audit](audit.md) method; [build ledger](../../development/build-speed.md); [CI costs](../../development/ci-performance.md).

## Start

0. [Audit phase](audit.md) first: one `opus` cloud session per area, research only, same accuracy and report rules (file:line evidence, public sources, measured vs estimated, confidence, already-done list). Areas:
   - tools and hooks (including agent turn cost: hook latency, tool round trips, worker brief size);
   - compile config and crate graph;
   - tests;
   - CI.
1. Findings become ledger rows before any fix worker.
2. Unstated: one round.

## Measure

1. `just speed --tests --ci --session --out .target/speed/round-N.tsv`: every item, one file per round.
2. CI: per-job wall and job-minutes come from `--ci` (GitHub jobs API, last green staging run). Critical path is the longest `needs` chain; fix it first.
3. Re-measure at each round end; compare against the previous round file.

## Ledger

Local and private, one row per slowdown or idea, every metric, no top-N cutoff:

`id | area | metric | current | idea | expected gain | status | evidence | owner worker`

Status: open, landed, rejected.

Sources:
- `cargo --timings`, `-Zself-profile`, nextest durations;
- hook traces, CI step durations, strace or perf of tools;
- outside research: compiler flags, linkers, caches, CI techniques. Queries name only public projects and versions ([owner rules](../OWNER-RULES.md)).

## Tool cost model

Session cost = cold compile × P(built in a session) + calls per session × call latency. Any language; pick what measures cheapest (`--session` prints it per tool).

- Prebuilt in the cloud setup snapshot and in CI.
- Never wait on a compile when an older build exists; rebuild in the background.
- Hot tools (hooks, `ctx`, `q`) are standalone fast executables, run directly.
- Warm and cold tools build separately on first use.

## Fix waves

- Keep at least 4 cloud workers on open rows, highest expected gain first.
- Models per [owner rules](../OWNER-RULES.md): haiku measurement and mechanical rows, sonnet fixes, opus design and risky or cross-crate rows.
- Brief: goal; evidence with file:line; exact items; proof required; push rules ([worker policy](../WORKER.md)).
- Rows touching the same files run in sequence.
- Crate-graph changes are design-first: opus design, then sonnet increments.
- Every landed row carries before/after numbers. No gain: revert, mark rejected with the numbers.
- App runtime behavior and features never change.

## Integrate

1. Workers fast-forward push to `dev`.
2. Staging advances by fast-forward once per green batch, never during a run, and only to a dev sha whose fast tier (`fast` job of fast.yml, [checks](../../development/checks.md)) is green.
3. Promotion fast-forwards `main` to the green staging sha.
4. `dev` is never behind `main`.

## Guard

- Speed regressions are bugs; fix them first.
- Fix red gates before promotion.
- A check may move CI tier only if it still runs before `main`.

## Round end

1. Write a short round summary in the ledger: deltas, landed, rejected.
2. Promote, then start the next round immediately.
3. Re-audit when the ledger runs low.
4. Contact the owner only for paid infrastructure, feature removal, weakening a check, or environment changes (cloud setup-script prebuild, a binary cache such as Cachix).
