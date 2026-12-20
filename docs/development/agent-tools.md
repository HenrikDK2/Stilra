# Agent tools

Self-review checks workers run before `DONE`. Kit tools live in `tools/devtools/` and run via `bin/kit` under the CPU cap; logs go to `target/kit/`.

## One-command gate: bin/pre-review

`bin/pre-review [--base REF]` runs `stilra-dev` pre-review checks (`bin/run just prepush`) and `bin/slowest --base REF`, appends JSONL telemetry to `target/agent-metrics/pre-review.jsonl`, and prints `git diff --stat` plus the `DONE` evidence template.

## Branch ledger & telemetry: bin/branch

`bin/branch init|contract|round|status|metrics` keeps structured per-worktree state in `target/stilra/branch.json` and summarizes token/cache/review metrics from `target/agent-metrics/`.

Contract updates replace the prior contract and preserve review rounds. Pass signatures and summaries as quoted arguments, including ampersands, braces and line breaks. Test round trips with `python3 bin/tests/branch.py`.

## One file's changes: bin/diff

`bin/diff [BASE] FILE` prints `FILE`'s diff since merge base with `BASE` (default `dev`), capped at 200 lines (`cut:` marks omissions).

## Mutation check: bin/mutate

`bin/mutate FILE:LINE OLD NEW -- TEST_ARGS` syncs the worktree into `target/mutate/tree`, replaces `OLD` (unique on that line), runs `bin/run cargo nextest run TEST_ARGS`, and reverts. Exit: `0` KILLED, `1` SURVIVED, `3` UNDECIDED, `2` bad args. Use `cargo mutants` for a whole crate.

## Contention & slow tests: bin/load, bin/slowest

- `bin/load N -- CMD...` runs `CMD` beside `N` busy loops under the CPU cap and lists the 10 slowest tests.
- `bin/slowest [--base REF] [--min SECS]` runs changed crates' tests twice in parallel and fails if any hits `SECS` (default 0.8).

## Profiling & screenshots

- `bin/profile [--top N] -- CMD...` runs `perf record` (frame pointers) and prints the `N` (default 25) hottest user symbols; see also [profiling](profiling.md) and [measuring](measuring.md).
- Compositor pixel verification: [WM pixels](wm-pixels.md).
