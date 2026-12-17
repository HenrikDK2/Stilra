# Build speed ledger

Incremental `cargo flow-test -p CRATE --no-run` after appending a comment to the crate's
`lib.rs`; median of 5 after a warm-up; 4 cores, mold, stable 1.100.1. Evidence: integrated.

| Option | Before | After | Verdict |
| --- | --- | --- | --- |
| `wild` 0.11 instead of mold (stilra-ui / stilra-wm) | 1.07 s / 6.69 s | 0.81 s / 5.41 s | Wins 19-24%; not adopted: needs `wild` in `flake.nix`, cloud packages and CI |
| `codegen-units` 16 / 64 / 256 on `flow` (wm) | 32: 6.69 s | 5.83 / 6.47 / 6.79 s | Rejected: within noise or slower |
| `incremental = false` on `flow` (ui / wm) | 1.07 s / 6.69 s | 5.61 s / 56.3 s | Rejected |
| `flow` dependencies `opt-level` 0 vs 1 (stilra-files) | 1: deps build 40 s, tests 0.38-0.45 s | 0: 56 s, 0.40-0.97 s | Rejected; 1 stays |
| Debug info `debug=0` deps, line tables, `split-debuginfo=unpacked` | already in `dev` | n/a | Present |
| `-Zshare-generics=y` | n/a | n/a | Not run: nightly not on dev |

Comment-only edits skip most codegen, so these times bound the link and front-end cost.
