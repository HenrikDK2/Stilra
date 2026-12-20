# Stilra rejection examples

Use the base harness reject list and the [project quality gates](../../development/quality-gates.md). Check these cases across desktop components.

- A failed Wayland client or surface corrupts the rest of a frame or disappears without an error.
- A layout, damage, theme or configuration change updates the setter but leaves stale cached copies.
- Fractional scaling or halving collapses the smallest visible size to zero.
- A buffer reuse test skips the failed or blocked operation before the successful retry.

Keep protocol, input, performance and UI cases in their [domain checklists](README.md).
