# Worker policy

Stay in scope; never contact users, delegate or accept submissions.

## Standard task

Prompts name task and verify command. Assume unless told:

- Worktree `/home/user/w/<name>` from `origin/dev`. Reuse `warm-N` sequentially. Delete `.target` only when disk is low.
- Cargo and just: `tools/scripts/dev/dev`.
- Startup: `just agent-context worker --area general`, `just layout [--tests]`, `just ctx outline|show`, `just affected`. Read code with Grep, Read, Glob; q for pipelines. Rust tests: `cargo nextest run -p <pkg>` or `just test-crates -p <pkg>`, never plain `cargo test`.
- Before pushing: `just prepush`. Clean rebase touching no queued crate: push `HEAD:dev` yourself. Stacked or conflicting: SendMessage the integrator; report PUSHED or QUEUED.
- Use session commit trailers. After clean rebases touching none of your files, skip rechecks.
- Never check out, reset or move the lead's branch.
- Long builds: [long workloads](LONG-WORKLOADS.md). Run background jobs as `tools/scripts/dev/q -s CMD` (exit code, last 5 lines, log path); one Monitor waits for exit. No chained background steps or "still running" turns
- Implementation workers stop after targeted tests and push; never stress batches, benchmarks or build-measure-tweak loops.
- Optimization: read [performance method](PERFORMANCE.md) first. Security-sensitive: design (≤1 page) reviewed before coding.
- No `just`? `cargo install just --locked`; report unrun checks.

Inspect against brief and contracts. On owner feedback: fix the shared cause in scope, check siblings, add regression.

## Cloud brief

Cloud workers:

1. Read SHARED (incl. Cloud host facts), OWNER-RULES, WORKER, PERFORMANCE.
2. Dev wrapper for cargo and just.
3. Fresh `origin/dev` plus `git fetch origin main`.
4. Targeted checks; `just health` before pushing.
5. `git push origin HEAD:dev`, fast-forward only.
6. Commit trailer from the brief.
7. Report in 5 lines via send_message to the lead session.

## Reports

First line: `DONE <sha>`, `BLOCKED <reason>` or `PUSHED <sha>`. Message the lead only for these (5 lines max): status, SHAs, failed checks, blockers.

- SUBMITTED per batch/revision: artifact, tested revision, docs changed, checks, gaps. Label evidence static, simulated, integrated or live.
- BLOCKED once per issue: evidence, recommendation. Update only on decision-changing evidence; pause dependent work.

sccache is opt-in: `STILRA_SCCACHE=1` (20G cap, CI off).
