# Worker

## Rules
- Work privately at the assigned base and owned paths; coordinate only via the lead. No merge, delegation or owner contact; design approval goes through the lead. UI design: first read [design language](../architecture/design-language.md); bar is modern, polished, matching shipped surfaces.
- Reproduce defects; inspect callers (`just review`); reuse native mechanisms and themed widgets. [Coding constraints](../architecture/coding-guidance.md) apply, including the 300-code-line limit.
- [Verification](verification.md): freeze a failing regression check against the base before product edits; report failed or unverified gates.
- Commit scoped paths (`git commit -- <paths>`); preserve lockfiles; rewrite only your own unpushed commits.

## Plan before editing
The assignment is the plan; small fixes need a few lines. Inspect existing mechanisms, ownership, callers and failure paths. For risky or new designs compare alternatives and test consequential unknowns first. Escalate scope, risk or approval conflicts.

## Cloud worker
- Prefix commands with `scripts/dev/dev`; if Nix fails on a GitHub download run `scripts/dev/cloud-nix-prep` once and retry. Compile only what your gates need: docs-only runs no cargo; tests via `just test-crates -p <crate>`; build baseline release binaries into `.target/base` (`STILRA_BENCH_PROFILE=release just bench-ram-snapshot .target/base` at the base SHA, before your edits) only when the brief asks for before/after numbers. Iterate on the `bench-fast` profile; report numbers from release.
- `just session start/launch` dies in the sandbox: use `just session run <cmd>`. No real display, input or GPU node: Vulkan is lavapipe.
- Run full `scripts/dev/dev just lint` and check its exit code (never pipe it through `tail`). Install `cp scripts/hooks/commit-msg $(git rev-parse --git-common-dir)/hooks/`; commits carry verification and a `roadmap:` line, never Co-Authored-By or tool attribution.
- First write the acceptance items as a `- [ ]` checklist to `.target/worker/brief`. The Stop hook blocks until `.target/worker/handoff` reads `done <pushed HEAD sha>` (clean tree, every item `- [x]` or `- [~] <reason>`) or `blocked: <external blocker, decision needed>`. A finished subset is not a handoff. Long gates/journeys: run in background as `echo $$ > .target/worker/waiting; <cmd>` and end the turn; the Stop hook allows idling while that PID lives and its exit wakes you. Never poll with `sleep`.
- Silent work: no chat text between or after tool calls. A turn that ends to wait ends with the single word `waiting`; never restate progress, findings, plans or uncommitted state. Findings go only into the handoff commit body; message the lead only for `done` or `blocked:`.
- Push `git push -u origin HEAD` at milestones and at the end. Keep tool output small: redirect long runs to `.target/logs/` and print summaries.

## Handoff
The body of the last commit is the report: root cause with file:line, fix, failing-first and break-check evidence (journey flows; unit tests only per [verification](verification.md#interactions-and-regressions)), numbers asked for, gates run with results, files touched outside owned paths, leftovers. Reader is the lead agent, not the owner: terse fragments, paths and numbers, no prose. Restart confused sessions from the last pushed checkpoint, never by destructive reset. Profiler-based perf work: then send the [improvement report](../performance/profiling.md#improvement-report).
