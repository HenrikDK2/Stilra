# Agent tools

Review, test and profiling helpers in `bin/`. [Initialize the harness](agent-harness.md) before using its shims. Stilra's separate kit tools live in `tools/devtools/` and run via `bin/kit` with [CPU controls](cpu-cap.md). Logs go to `target/kit/`.

## Branch ledger and telemetry

Use `bin/branch init "claim" "verify command"` once per branch. Pass signatures, three failure modes and affected siblings to `bin/branch contract`. Quote literal arguments. Updating the contract preserves review rounds.

`bin/branch round --sha SHA AGENT VERDICT "summary"` records a checkpoint or review. Clearing a rejection on acceptance needs `--clears` with the original open rejection SHA. Check `bin/branch status`, `bin/branch --branch NAME status` or `bin/branch list` before continuing.

The main worktree holds one ledger per branch under `target/agent/branches/`. `bin/branch metrics` summarizes shared harness telemetry in `target/agent-metrics/`. Run `python3 bin/tests/branch.py` for isolated worktree and quoting tests.

## Runner checks

`bin/pre-review [--base REF]` runs `stilra-dev gate` via `bin/run`, then `bin/slowest --base REF` on success. It records worktree-local telemetry in `target/agent-metrics/pre-review.jsonl` and prints a diff summary and evidence template on success. Report actual results for the tested commit.

## One file's changes: bin/diff

`bin/diff [BASE] FILE` prints `FILE`'s diff since merge base with `BASE` (default `origin/dev`), capped at 200 lines (`cut:` marks omissions).

## Mutation check: bin/mutate

`bin/mutate FILE:LINE OLD NEW -- TEST_ARGS` syncs the worktree into `target/mutate/tree`, replaces `OLD` (unique on that line), runs `bin/run cargo nextest run TEST_ARGS`, and reverts. Exit: `0` KILLED, `1` SURVIVED, `3` UNDECIDED, `2` bad args. Use `cargo mutants` for a whole crate.

## Contention & slow tests: bin/load, bin/slowest

- `bin/load N -- CMD...` runs `CMD` beside `N` busy loops under the CPU cap and lists the 10 slowest tests.
- `bin/slowest [--base REF] [--min SECS]` runs changed crates' tests twice in parallel and fails if any hits `SECS` (default 0.8). A journey is held to its time in `tools/devtools/kit/journeys.times` instead, corrected by the run's median, and fails when slower in two pairs of runs; `--record NAME|all` writes it. Explain a rise in the commit.

## Profiling & screenshots

- `bin/profile [--top N] -- CMD...` runs `perf record` (frame pointers) and prints the `N` (default 25) hottest user symbols; see also [profiling](profiling.md) and [measuring](measuring.md).
- Compositor pixel verification: [WM pixels](wm-pixels.md).
