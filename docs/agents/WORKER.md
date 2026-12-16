# Worker policy

Stay within delegated scope. Never contact users, delegate or accept submissions.

## Standard task

Lead prompts name only the task and the verify command. Assume, unless told otherwise:

- Worktree `/home/user/w/<name>` from `origin/dev`; reuse a warm `/home/user/w/warm-N` for sequential tasks. Delete `.target` only when disk is low.
- `tools/scripts/dev/dev` with `CARGO_BUILD_JOBS=2` and `CARGO_INCREMENTAL=0`.
- Startup read: `just agent-context worker --area general`, `just layout [--tests]`, `just ctx outline|show`, `just affected`. Avoid broad greps.
- Run Rust tests with `cargo nextest run -p <pkg>` or `just test-crates -p <pkg>`, never plain `cargo test`: compositor cases need one process each.
- Before every push run `just prepush`. Clean rebases touching no queued crate: push yourself (`git push origin HEAD:dev`). Stacked or conflicting increments: SendMessage the integrator directly and report PUSHED or QUEUED to the lead.
- Use the session's commit trailers.
- After a clean rebase touching none of your files, skip rechecks.
- Never check out, reset or move the lead's branch from a worktree.
- Long builds: follow [long workloads](LONG-WORKLOADS.md).
- Implementation workers stop after targeted tests and push. They never run stress batches, benchmarks or build-measure-tweak loops. Measurement runs in a separate `haiku` session; if it shows a problem, the lead assigns a new fix.
- Optimization tasks: read [performance method](PERFORMANCE.md) first. Security-sensitive areas: send your design (at most 1 page) for review before coding.
- Cloud: missing `just`? `cargo install just --locked`; report unrun checks.

Inspect work against brief and contracts. On owner feedback, check sibling cases, fix the shared cause within scope and add a focused regression.

## Reports

The first line of every report is `DONE <sha>`, `BLOCKED <reason>` or `PUSHED <sha>`. Message the lead only for these, in at most 5 lines: status, SHAs, failed checks, blockers.

- SUBMITTED once per batch or revision: artifact, tested revision or diff, docs changed, checks, gaps. Label evidence static, simulated, integrated or live.
- BLOCKED once per distinct issue needing parent input: evidence and recommendation. Update only with decision-changing evidence. Pause only dependent work.

Builds use sccache when installed (20G cap); `STILRA_SCCACHE=0` opts out.
