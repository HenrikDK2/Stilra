# Tool index

Pick a tool for a task. Run commands from the repository root. If one reports a missing tool or variable, prefix it with `tools/scripts/dev/dev` to enter the full development shell. Complete lists: `just --list`, `just tool` and `tools/scripts/dev/stilra-bench`.

## Read and navigate

- Search, outline or read a range: [`bin/agent find`, `outline`, `read`](context.md)
- Rust definitions and uses: [`bin/agent symbol`, `around`](devtools.md)
- Query a CSV, JSONL or SQLite file: [`bin/agent data`](devtools.md)
- Compare commits: [`bin/agent analyze diff`](agent-tools.md)
- Find tests for a layout word: `just tool layout-tests WORD`
- List shared UI components: `just ui-catalog`

## Check and test

- Run anything with short output: [`just run CMD`](devtools.md)
- Keep a check's result as proof: [`bin/agent run`](branch-ledger.md#receipts)
- Test one crate: `just test-crates -p CRATE`
- Test what changed: `just affected`, `just verdict`
- Full gate before review: [`just pre-review`](agent-tools.md)
- Prove a test catches a bug: [`just mutate`](agent-tools.md)
- Find slow or load-sensitive tests: [`just slowest`, `just load`](agent-tools.md)
- Check docs: `just check-docs`, `just doc-budget`

## Drive the desktop

- Private headless session: [`just session`](testing.md#harness)
- End-to-end journeys: `just journey`, `just smoke-de`
- Compare pixels: [`just tool wm-pixels`](wm-pixels.md)
- Greeter and PAM in a VM: `just vm-test` (needs KVM)

## Measure performance

- Whole desktop under load: [`just stress REF`](profiling.md#stress-a-branch)
- Save and compare a baseline: `just stress-baseline origin/dev`, then `just stress HEAD --against-baseline`
- Screen switches: [`just stress-batch`](stress-loop.md)
- Compare one crate: [`just bench CRATE --counters`](measuring.md)
- Time without interference: [`just measure CMD`](measuring.md)
- Profile a command: [`just profile`](agent-tools.md)
- Rank costs in captures: `just ledger CAPTURE... OUT.md`
- Time builds and the dev loop: [`just compile-bench`](measuring.md), `just speed`

## Harden

Use `just fuzz`, `just sanitize CRATE`, `just robustness` and `just advisories` ([guide](hardening.md)).

## Coordinate

Track work with [`bin/agent branch`](branch-ledger.md). Free disk with [`just prune`](devtools.md).
