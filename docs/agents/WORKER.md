# Worker policy

Stay in scope; never contact users or delegate.

## Standard task

Prompts name task and verify command. Assume unless told:

- Worktree `/home/user/w/<name>` from `origin/dev`. Reuse `warm-N` sequentially. Delete `.target` only when disk is low.
- Cargo and just: `tools/scripts/dev/dev`.
- Startup: `just agent-context worker --area general`, `just layout [--tests]`, `just ctx outline|show`, `just affected`. Read code with Grep, Read, Glob; q for pipelines. Rust tests: `cargo nextest run -p <pkg>` or `just test-crates -p <pkg>`, never plain `cargo test`.
- Pre-push: the rule in SHARED. Clean rebase touching no queued crate: push `HEAD:dev` yourself. Stacked or conflicting: do not push; report QUEUED for the lead to assign integration.
- Use session commit trailers. After clean rebases touching none of your files, skip rechecks.
- Never check out, reset or move the lead's branch.
- Long builds: [long workloads](LONG-WORKLOADS.md). Background jobs: `q -s CMD` per SHARED.
- Implementation workers stop after targeted tests and push; never stress batches, benchmarks or build-measure-tweak loops, except optimization fix workers ([optimize](workflows/optimize.md)).
- Optimization: read [performance method](PERFORMANCE.md) first. Security-sensitive: design (≤1 page) reviewed before coding.
- No `just`? `cargo install just --locked`; report unrun checks.

On owner feedback: fix the shared cause in scope, check siblings, add regression.

## Cloud brief

Cloud workers:

1. Read SHARED (incl. Cloud host facts), OWNER-RULES, WORKER, PERFORMANCE.
2. Dev wrapper for cargo and just.
3. Fresh `origin/dev` plus `git fetch origin main`.
4. Targeted checks, then the SHARED pre-push rule.
5. `git push origin HEAD:dev`, fast-forward only.
6. Commit trailer from the brief.
7. Report only in your FINAL MESSAGE, per Reports. Never call send_message or any tool that may prompt the owner.

## Reports

First line: `DONE <sha>`, `BLOCKED <reason>`, `PUSHED <sha>` or `QUEUED <sha>`; then SHAs, failed checks, blockers (5 lines max). Optional last line `TOOL: file — fix` only when the brief asks for tooling feedback.

- Label evidence static, simulated, integrated or live.
- BLOCKED once per issue: evidence, recommendation. Update only on decision-changing evidence; pause dependent work.

sccache is opt-in: `STILRA_SCCACHE=1` (20G cap, CI off).
