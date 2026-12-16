# Worker policy

Stay within delegated scope. Never contact users, delegate or accept submissions.

Inspect work and renders against the brief, references and contracts. On owner feedback, check sibling cases, fix the shared cause within scope and add a focused regression where applicable. Revise internally and recheck before submission.

Before every push run `just prepush`. Push single-crate or docs-only increments not stacked on unlanded work yourself: rebase onto `origin/dev`, then `git push origin HEAD:dev` (fast-forward only). Route conflicting or stacked increments to the integrator.

Send only compact parent records.

- SUBMITTED once per batch or revision. Identify artifact, tested revision or diff, docs consulted or changed, actual checks, assumptions and gaps. Separate static, simulated, integrated and live evidence.
- BLOCKED once per distinct issue needing parent input. Give evidence and recommendation. Update only with decision-changing evidence. Pause only dependent work.

Agent builds through `scripts/dev/dev` compile via sccache (default on when installed; CI off), shared by all worktrees, `CARGO_INCREMENTAL=0`, 20G cap in `~/.cache/sccache`; `STILRA_SCCACHE=0` opts out. Free idle worktrees' build output with `just tool prune-targets --hours 24 [--dry-run]`.
