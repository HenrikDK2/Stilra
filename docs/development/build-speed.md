# Build speed ledger

Incremental `cargo flow-test -p CRATE --no-run` after appending a comment to the crate's
`lib.rs`; median of 5 after a warm-up; 4 cores, stable 1.100.1, mold 2.30 baseline. Evidence: integrated.

| Option | Before | After | Verdict |
| --- | --- | --- | --- |
| `wild` 0.11 instead of mold (stilra-sys / stilra-ui / stilra-wm) | 0.50 s / 1.00 s / 7.06 s | 0.48 s / 0.83 s / 5.84 s | Adopted for debug-profile links (-4% / -17% / -17%); mold stays for release, vmtest and as fallback. Rebuild after a commit is 0.11 s with either (no relink) |
| `codegen-units` 16 / 64 / 256 on `flow` (wm) | 32: 6.69 s | 5.83 / 6.47 / 6.79 s | Rejected: within noise or slower |
| `incremental = false` on `flow` (ui / wm) | 1.07 s / 6.69 s | 5.61 s / 56.3 s | Rejected |
| `flow` dependencies `opt-level` 0 vs 1 (stilra-files) | 1: deps build 40 s, tests 0.38-0.45 s | 0: 56 s, 0.40-0.97 s | Rejected; 1 stays |
| Debug info `debug=0` deps, line tables, `split-debuginfo=unpacked` | already in `dev` | n/a | Present |
| Cranelift, workspace crates only | sys / ui / wm 0.54 / 0.90 / 6.51 s; cold workspace crates 91.5 s | 0.47 / 0.94 / 7.0 s; cold 103 s | Rejected: cold 13% slower |
| `stilra-wm` `opt-level = 0` | wm 6.51 s | 7.10 s | Rejected: slower |
| `lto = "off"` + wm `opt-level = 0` | wm 6.51 s | 6.63 s | Rejected: noise |
| `-Zthreads=8` + `-Zshare-generics=y` | cold 137 s; sys / ui / wm 0.54 / 0.90 / 6.51 s | cold 129 s; 0.52 / 1.01 / 6.48 s | Rejected: noise |

Comment-only edits skip most codegen: times bound link and front-end cost.

Linking: `tools/scripts/dev/mold-linker` uses wild for outputs under `target/debug` when `wild` is on PATH (nix dev shell; cloud-setup installs it from crates.io), else mold, else `cc`. Run `just speed` after changing it.

The `stilra-session` launcher (`wm-session`) and the journey client example (`wm-flow-client`) are their own crates, so a `stilra-wm` body edit rebuilds only `stilra-wm` and `stilra-journey`.

Per-unit timings: the CI `dev-build` job uploads `timings-dev-build` (`cargo test --no-run --timings` HTML, 7 days).
