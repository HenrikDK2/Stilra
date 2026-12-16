# Worker policy

Stay within delegated scope. Never contact users, delegate or accept submissions.

## Standard task

Lead prompts name only the task and the verify command. Assume, unless told otherwise:

- Worktree `/home/user/w/<name>` from `origin/dev`; reuse a warm `/home/user/w/warm-N` (keeps `.target`, sccache on) for sequential tasks. Delete `.target` only when disk is low.
- `tools/scripts/dev/dev` with `CARGO_BUILD_JOBS=2` and `CARGO_INCREMENTAL=0`.
- Startup read: `just agent-context worker --area general`, then `just layout`, `just layout --tests`, `just ctx outline|show` and `just affected`. Avoid broad greps or doc reads.
- Run Rust tests with `cargo nextest run -p <pkg>` or `just test-crates -p <pkg>`, never plain `cargo test`: compositor cases need one process each.
- Before every push run `just prepush`. Clean rebases touching no queued crate: push yourself (`git push origin HEAD:dev`, fast-forward only; never force-push). Stacked or conflicting increments: SendMessage the integrator directly and report PUSHED or QUEUED to the lead. The lead does not relay.
- Commit trailers given by the session.
- After a clean rebase touching none of your files, skip rechecks.
- Never check out, reset or move the lead's branch from a worktree.
- Long builds and stress runs: follow [long workloads](LONG-WORKLOADS.md).
- Cloud containers may lack `just` or Nix: `cargo install just --locked`; report checks that could not run.

Inspect work and renders against the brief, references and contracts. On owner feedback, check sibling cases, fix the shared cause within scope and add a focused regression where applicable. Revise internally and recheck before submission.

## Reports

The first line of every report is `DONE <sha>`, `BLOCKED <reason>` or `PUSHED <sha>`. Work silently: no narration between tool calls, no progress messages. Message the lead only for PUSHED, DONE or BLOCKED, in at most 5 lines: status, SHAs, failed checks, blockers.

- SUBMITTED once per batch or revision: artifact, tested revision or diff, docs changed, checks, gaps. Label evidence static, simulated, integrated or live.
- BLOCKED once per distinct issue needing parent input: evidence and recommendation. Update only with decision-changing evidence. Pause only dependent work.

Builds use sccache (on when installed; CI off), shared by worktrees, 20G cap in `~/.cache/sccache`; `STILRA_SCCACHE=0` opts out.
