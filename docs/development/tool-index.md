# Tool index

Pick a tool for a task. Run commands from the repository root. If one reports a missing tool or variable, prefix it with `tools/scripts/dev/dev` to enter the full development shell. Run `just --list` for everyday commands, `just commands` for the full catalog and `just --usage NAME` for a recipe’s arguments. For lower-level commands, run `just tool` or `tools/scripts/dev/stilra-bench`.

## Read and navigate

- Search by name and read a range with [Git and sed](context.md)
- Compare revisions with [Git diff](agent-tools.md#compare-revisions)
- Find tests for a layout word: `just tool layout-tests WORD`
- List shared UI components: `just ui-catalog`

## Check and test

- Run anything with short output: [`just run CMD`](devtools.md)
- Locate command logs in the [developer tools guide](devtools.md#project-commands)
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

Track branches with [Git](context.md#branch-state-and-records). Free disk with [`just prune`](devtools.md).
