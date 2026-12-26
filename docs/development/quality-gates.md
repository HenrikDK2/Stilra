# Quality gates

Turn a review reject that keeps coming back into a compiler or tool error, so nobody has to remember it.

## Rule of Two
1. **1st reject** of a bug class: log in [common rejects](../agents/checklists/rejects.md) or its domain checklist.
2. **2nd reject** of the same class: enforce via Clippy, newtype, `stilra-dev` check, or test macro below, then delete the text rule.

## Review and integration

- Workers run affected checks and record the commit, commands and results.
- Independent reviewers inspect the diff, test evidence and unresolved findings. Return fixes for review and verify the final revision.
- The runner verifies the integrated candidate with [Stilra checks](checks.md), including `just pre-review`. Record failures and environment limits explicitly.
- [Staging CI](checks.md) gates promotion to main with full suites, `smoke-de` journeys, `wm-pixels`, advisories and fuzzing.

## Progressive compiler & test guards
Adopt these per crate as safe helpers land:
- **Clippy (`disallowed-methods`):** ban raw `std::fs::{rename,write,File::open}` where storage routes through an `O_NOFOLLOW` + temp-sync + `RENAME_NOREPLACE` helper.
- **Boundary-crate lints:** Wayland, IPC, D-Bus, and file parser crates deny `clippy::arithmetic_side_effects` and `cast_possible_truncation` alongside workspace `unwrap_used` and `let_underscore_must_use`.
- **Newtypes & macros:** `NonZeroU32` dimensions/scales, bounded peer queues, and hostile-parser/allocation test helpers.
