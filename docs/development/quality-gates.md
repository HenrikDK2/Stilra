# Quality gates

Automated systems that turn recurring review rejects into zero-token compiler and tool errors.

## Rule of Two
1. **1st reject** of a bug class: log in [common rejects](../agents/checklists/rejects.md) or its domain checklist.
2. **2nd reject** of the same class: enforce via Clippy, newtype, `stilra-dev` check, or test macro below, then delete the text rule.

## Live harness gates
- **`bin/pre-review`:** single worker check before `DONE` (`stilra-dev` prepush checks + `bin/slowest` + JSONL telemetry + `DONE` evidence template).
- **`bin/branch`:** structured per-worktree JSON ledger (`target/stilra/branch.json`) and harness telemetry summary (`bin/branch metrics`).
- **`.opencode/compact/`:** cache-quantized observation masking (>10 turns, 5-turn quantum), searchable on-disk session records (`target/agent-records/`), 3x failing-loop guard, and 200k safety compaction.
- **`staging` CI:** full test suites, `smoke-de` journeys, `wm-pixels`, advisories, and fuzzing gate `promote-staging` merges to `main` ([checks](checks.md)).

## Progressive compiler & test guards
Adopt these per crate as safe helpers land:
- **Clippy (`disallowed-methods`):** ban raw `std::fs::{rename,write,File::open}` where storage routes through an `O_NOFOLLOW` + temp-sync + `RENAME_NOREPLACE` helper.
- **Boundary-crate lints:** Wayland, IPC, D-Bus, and file parser crates deny `clippy::arithmetic_side_effects` and `cast_possible_truncation` alongside workspace `unwrap_used` and `let_underscore_must_use`.
- **Newtypes & macros:** `NonZeroU32` dimensions/scales, bounded peer queues, and hostile-parser/allocation test helpers.
