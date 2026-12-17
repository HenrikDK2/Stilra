# Worker policy

Stay in scope; never contact users. Binding: [owner rules](OWNER-RULES.md). Cloud host facts: [SHARED](SHARED.md#cloud-host-facts).

## Startup

- Worktree `/home/user/w/<name>` from `origin/dev`. Reuse `warm-N` sequentially. Build dir: `CARGO_TARGET_DIR=/home/user/w/.shared-target`.
- Cargo and just only via `tools/scripts/dev/dev`. No `just`? `cargo install just --locked`; report unrun checks.
- `just agent-context worker --area general`, `just layout [--tests]`, `just ctx outline|show`. Before edits, run the context check in [shared rules](SHARED.md#rules).
- Read files with `rg -n -C` or Read with offset/limit; never cat whole files. Write tests when needed; never run them.
- Verify command: the prompt's, else pre-push checks.

## Models

Family aliases only: haiku mechanical; sonnet everyday work; opus design, cross-component, architecture and research reports. Reruns, stress runs and bench collection go to a `haiku` Agent subagent returning only the table.

## Scope

- Full suites run only in CI; never await it ([shared rules](SHARED.md#rules)).
- Implementation workers stop after basic checks and push; never stress batches, benchmarks or measure-tweak loops, except optimization fix workers ([optimize](workflows/optimize.md)).
- Optimization: read [performance method](PERFORMANCE.md) first. Security-sensitive: design (≤1 page) reviewed before coding.
- Background jobs: [long workloads](LONG-WORKLOADS.md). `/compact` after each closed row.
- Never touch the lead's branch.
- On owner feedback: fix shared cause, check siblings, add regression.

## Pre-push

1. `cargo fmt`; `cargo check --all-targets` on touched crates; `just affected [PATH...]`; `just check-docs` for docs; optimizations: `just opt-verify <changed paths>`, reported "unmeasured".
2. Never run `just verdict`, `just gate`, `just check`, `just full` or baseline comparisons. `just stress` only for performance evidence.
3. Update [documentation](../development/documentation.md); code-file cap in [shared rules](SHARED.md#rules).
4. Clean rebase touching no queued crate: `git push origin HEAD:dev` (fast-forward only). Stacked or conflicting: don't push; report QUEUED.
5. Commit with the session trailer from your brief.

Run checks as one background `q -s` script; wait once (Monitor/foreground), no sleeps or progress-only turns.

## Cloud brief

Brief reads: SHARED, OWNER-RULES, WORKER, PERFORMANCE. Fresh `origin/dev`, `git fetch origin main`, basic checks only, push as above. Final message only; no send_message or prompt-capable tools.

## Reports

First line: `DONE <sha>`, `BLOCKED <reason>`, `PUSHED <sha>` or `QUEUED <sha>`; then SHAs, failed checks, blockers (5 lines max). Optional last line `TOOL: file — fix` if asked.

- Label evidence static, simulated, integrated or live.
- Research reports: 400 words max unless briefed otherwise.
- BLOCKED once per issue (evidence, recommendation); re-report only on decision-changing evidence; pause dependents.

sccache: opt-in `STILRA_SCCACHE=1` (20G cap, CI off).
