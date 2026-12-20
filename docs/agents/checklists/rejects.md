# Stilra rejection examples

Use the base harness reject list and the [project quality gates](../../development/quality-gates.md). Check these cases across desktop components.

- A SHM import failure for one Wayland client prevents unrelated surfaces from presenting.
- A viewport change reuses a compositor image without repainting newly exposed rows.
- A menu stack reused across fractional scale changes keeps stale row heights or hit targets.
- Files confirmation or undo acts on a replacement entry at the same path.

Keep protocol, input, performance and UI cases in their [domain checklists](README.md).
