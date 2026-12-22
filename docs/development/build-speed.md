# Build speed ledger

Build options already measured; check here before trying one again. Method: incremental `cargo flow-test -p CRATE --no-run` after appending a comment to the crate's
`lib.rs`; median of 5 after a warm-up; 4 cores, stable 1.100.1, mold 2.30 baseline. Evidence: integrated.

| Option | Before | After | Verdict |
| --- | --- | --- | --- |
| `wild` 0.11 instead of mold (sys / ui / wm) | 0.50 / 1.00 / 7.06 s | 0.48 / 0.83 / 5.84 s | Adopted for debug links; mold for release, vmtest, fallback |
| `codegen-units` 16 / 64 / 256 on `flow` (wm) | 32: 6.69 s | 5.83 / 6.47 / 6.79 s | Rejected |
| `incremental = false` on `flow` (ui / wm) | 1.07 s / 6.69 s | 5.61 s / 56.3 s | Rejected |
| `flow` dependencies `opt-level` 0 vs 1 (stilra-files) | 1: deps 40 s, tests 0.38-0.45 s | 0: 56 s, 0.40-0.97 s | Rejected |
| Cranelift, workspace crates only | wm 6.51 s; cold 91.5 s | 7.0 s; cold 103 s | Rejected: cold 13% slower |
| wm `opt-level = 0` / plus `lto = "off"` | wm 6.51 s | 7.10 / 6.63 s | Rejected |
| wm unit tests in the lib (`unit-tests`), run by `--test unit` | body edit, median of 3: 35.0 s | 23.9 s | Adopted: one wm compile |
| `-Zthreads=8` + `-Zshare-generics=y` | cold 137 s; wm 6.51 s | 129 s; 6.48 s | Rejected: noise |
| `dev` `lto = "off"`: wm body edit (same line / shifted lines), cold CI test build | 11.1 / 18.2 s; 183 s | 3.7 / 11.5 s; 157 s | Adopted: ThinLTO redid most wm objects |
| Macro crates (`syn`, `quote`, `serde_derive`, ...) `opt-level` 0, not 1 | cold check 75.7 s; journey+wm build 101.3 s | 68.0 s; 94.5 s | Adopted |
| `hint-mostly-unused` on `wayland-protocols*` | check 75.7 s; build 101.3 s | 75.6 s; 99.1 s | Rejected: noise |

Linking: `tools/scripts/dev/mold-linker` uses wild for `target/debug` outputs when on PATH, else mold, else `cc`. Run `just speed` after changing it.

`wm-session` and `wm-flow-client` are separate crates, so a `stilra-wm` body edit rebuilds only `stilra-wm`, `wm-journey` and wm's tests, never app journeys.

Per-unit timings: CI `dev-build` uploads `timings-dev-build` (`--timings` HTML, 7 days).
