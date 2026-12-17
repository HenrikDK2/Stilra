# Worker policy

Stay in scope; never contact users.

## Standard task

Prompts name task and verify command; else assume:

- Worktree `/home/user/w/<name>` from `origin/dev`. Reuse `warm-N` sequentially. Delete `.target` only when disk is low.
- Cargo and just: `tools/scripts/dev/dev`.
- Startup: `just agent-context worker --area general`, `just layout [--tests]`, `just ctx outline|show`, `just affected`. Code: Grep, Read, Glob; q for pipelines. Rust tests: `cargo nextest run -p <pkg>` or `just test-crates -p <pkg>`, never `cargo test`.
- Pre-push: SHARED rule. Clean rebase touching no queued crate: push `HEAD:dev` yourself. Stacked or conflicting: don't push; report QUEUED.
- Session commit trailers. Clean rebases touching none of your files: skip rechecks.
- Never check out, reset or move the lead's branch.
- Long builds: [long workloads](LONG-WORKLOADS.md). Background jobs: `q -s CMD` per SHARED; start all independent ones (baseline, bench-stress, stress --switch) together, end the turn once, wait for all. Never end a turn just to say one runs. After closing a row, `/compact` before the next.
- Implementation workers stop after targeted tests and push; never stress batches, benchmarks or measure-tweak loops, except optimization fix workers ([optimize](workflows/optimize.md)).
- Opus workers do design, hypotheses, code; reruns, stress runs and bench collection go to a haiku subagent (Agent tool, `model: haiku`) returning only the table.
- Optimization: read [performance method](PERFORMANCE.md) first. Security-sensitive: design (≤1 page) reviewed before coding.
- No `just`? `cargo install just --locked`; report unrun checks.

On owner feedback: fix shared cause, check siblings, add regression.

## Cloud brief

Read SHARED (incl. Cloud host facts), OWNER-RULES, WORKER, PERFORMANCE; dev wrapper; fresh `origin/dev` plus `git fetch origin main`; targeted checks, then pre-push; `git push origin HEAD:dev` (fast-forward only); brief's commit trailer. Report only in FINAL MESSAGE; never send_message or prompt-capable tools.

## Reports

First line: `DONE <sha>`, `BLOCKED <reason>`, `PUSHED <sha>` or `QUEUED <sha>`; then SHAs, failed checks, blockers (5 lines max). Optional last line `TOOL: file — fix` if the brief asks.

- Label evidence static, simulated, integrated or live.
- BLOCKED once per issue: evidence, recommendation. Update only on decision-changing evidence; pause dependents.

sccache: opt-in `STILRA_SCCACHE=1` (20G cap, CI off).
