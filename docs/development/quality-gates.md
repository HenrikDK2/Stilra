# Quality gates

Turn a review reject that keeps coming back into a compiler or tool error, so nobody has to remember it.

## Rule of Two
1. **1st reject** of a bug class: log in [common rejects](../agents/checklists/rejects.md) or its domain checklist.
2. **2nd reject** of the same class: enforce via Clippy, newtype, `stilra-dev` check, or test macro below, then delete the text rule.

## Live harness gates

- `check-harness` verifies the [pinned submodule](agent-harness.md) and provider configuration against upstream roles and Stilra overlays.
- Workers run cheap checks. Independent reviewers inspect the proposed commits. The runner verifies the integrated candidate using [Stilra checks](checks.md), including `just pre-review` when assigned.
- The [shared branch ledger](branch-ledger.md) records contracts, review decisions and unresolved rejections. `bin/agent branch metrics` summarizes usage.
- OpenCode's `.opencode/compact/` plugin routes sessions, masks older observations and stores searchable output under `target/agent-records/`.
- [Staging CI](checks.md) gates promotion to main with full suites, `smoke-de` journeys, `wm-pixels`, advisories and fuzzing.

## Progressive compiler & test guards
Adopt these per crate as safe helpers land:
- **Clippy (`disallowed-methods`):** ban raw `std::fs::{rename,write,File::open}` where storage routes through an `O_NOFOLLOW` + temp-sync + `RENAME_NOREPLACE` helper.
- **Boundary-crate lints:** Wayland, IPC, D-Bus, and file parser crates deny `clippy::arithmetic_side_effects` and `cast_possible_truncation` alongside workspace `unwrap_used` and `let_underscore_must_use`.
- **Newtypes & macros:** `NonZeroU32` dimensions/scales, bounded peer queues, and hostile-parser/allocation test helpers.
