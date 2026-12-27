# Edit to answer

`just iteration` measures edits in a locked scratch checkout. It includes uncommitted source, uses a private Cargo target, and leaves original files alone. Each step warms up on clean source, then measures three edits. The report in `target/iteration/latest.tsv` records the revision, dirty state, machine, compiler, warm-up, raw wall seconds, median and range.

```sh
just iteration
just iteration --crates stilra-scale,stilra-ui --runs 5
just iteration --body packages/stilra-wm/main/src/lib.rs:default_config --lint
```

The default inserts changing black-box calls into `Scale::factor`, shifting later lines. Pick a unique single-line function signature with `--body FILE:FUNCTION`. For a link-visible static at the crate root, use `--crates`. Both measure package checks and own-test builds. Options add:

- `--lint` for package Clippy
- `--all-tests` for whole-workspace test compilation after each edit
- `--tests` for sandboxed execution of tests of the selected crates and reverse dependents after warming the binaries
- `--cold` for a single workspace test build in an empty target with Cargo timings in `target/iteration/cold.html`. This still uses the host dependency and compiler caches.

## A local sample

On four EPYC 9V74 threads with nightly-2026-12-04 the default three edits took 0.194 s for checks and 0.540 s for own-test builds (medians). The untimed preparation and first builds differ. Warm-ups were 0.331 s and 3.138 s.

See [thin crates](thin-crates.md) for a measured dependency cut. For daily editing, use [quick tests](quick-tests.md) and [quality checks](clarity.md). Stilra already used incremental compilation, debug linking through wild where available and a single WM unit-test program. Disabling incremental compilation took WM edits from 6.69 s to 56.3 s in earlier trials. Keep the existing paired slow-test measurement. One gate run cannot reproduce its concurrent load.

## Comparing changes

These measurements adapt the isolated probes and shifted-body workloads from Anima revision `84b7ba0`. Use the same toolchain, idle machine, source revision and flags. Compare the same type of edit. Warm changes and an empty target answer different questions.

Use [compile-bench](measuring.md) for alternating base and head measurements, [speed](stress-loop.md#iteration-speed) for tool session costs and [the ledger](build-speed.md) for prior profile and linker experiments. A timing run never replaces the gate.
