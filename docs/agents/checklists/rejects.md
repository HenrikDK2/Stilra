# Common rejects

Cross-cutting rejects; check every item before `DONE`. Keep <=15 items:
- Domain rejects belong in [Wayland & WM](wayland-wm.md), [hostile-input](hostile-input.md), [performance](performance.md), or [UI](ui.md).
- **Rule of Two:** on the 2nd reject of the same class, enforce it via Clippy, newtype, or test macro ([quality gates](../../development/quality-gates.md)) and delete the text bullet.

## Correctness & state
- Errors hidden behind defaults or `unwrap_or`.
- One-way-only checks.
- State popped, evicted, or overwritten before a fallible step succeeds.
- Integer halving/scaling turning non-zero size into `0`; test smallest sizes and fractional scales.
- One bad client/surface failing the whole frame or silently skipped; isolate and handle it cleanly.
- Fix misses cached copies: grep every store (damage, layout, theme, config), not just setters.
- Fixing only the named example, not its siblings.

## Tests & hygiene
- Skipped, ignored, or loosened tests.
- Test still passes with check removed (reused buffer resets need a failed/blocked call before a good one).
- Untested failure path: prove partial-change rollback by injecting the failure.
- Claims without measured numbers (or Lavapipe numbers presented as hardware absolutes).
- Separate check and commit commands: join with `&&` so failures never commit.
- Unapproved edits to protected files, or stale mentions left in the repo.
