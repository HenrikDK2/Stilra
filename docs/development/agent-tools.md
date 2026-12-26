# Agent tools

Run project review and profiling recipes through Just with [CPU controls](cpu-cap.md). Record the tested commit, commands, results and any unresolved findings in the [review handoff](../agents/roles/reviewer.md).

## Runner checks

`just pre-review [--base REF]` runs `stilra-dev gate`, the tests of `tools/devtools`, `stilra-dev package-source` and `just slowest --base REF`, stopping at a failure. It records worktree-local telemetry in `target/agent-metrics/pre-review.jsonl` and prints a diff summary and evidence template on success. Report actual results for the tested commit.

## Compare revisions

Use `git diff --stat BASE...HEAD` for the scope, `just run git diff BASE...HEAD -- FILE` for one patch and `git grep -n -w NAME HEAD -- "*.rs"` to check callers at the proposed revision.

## Mutation check: just mutate

`just mutate FILE:LINE OLD NEW -- TEST_ARGS` syncs the worktree into `target/mutate/tree`, replaces `OLD` (unique on that line), runs `just run cargo nextest run TEST_ARGS`, and reverts. Exit: `0` KILLED, `1` SURVIVED, `3` UNDECIDED, `2` bad args. Use `cargo mutants` for a whole crate.

## Contention & slow tests: just load, just slowest

- `just load N -- CMD...` runs `CMD` beside `N` busy loops under the CPU cap and lists the 10 slowest tests.
- `just slowest [--base REF] [--min SECS]` runs changed crates' tests twice in parallel and fails if any hits `SECS` (default 0.8). A journey is held to its time in `tools/devtools/kit/journeys.times` instead, corrected by the run's median, and fails when slower in two pairs of runs.
- `just slowest --record missing` adds only unrecorded journeys. Recording takes the median of three complete pairs, using the slower time in each pair. Both `missing` and a name substring adjust for the pace of other journeys. Only `all` replaces the whole baseline. Explain a rise in the commit.

## Profiling and pixels

- `just profile [--top N] -- CMD...` runs `perf record` (frame pointers) and prints the `N` (default 25) hottest user symbols; see also [profiling](profiling.md) and [measuring](measuring.md).
- Compositor pixel verification: [WM pixels](wm-pixels.md).
