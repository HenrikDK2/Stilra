# Stilra review evidence

Apply the [project checklists](../checklists/README.md). Trace each applicable guard to a regression test. Use available [runner evidence](runner.md) for the exact commit. List pending batch checks separately. Request focused evidence when needed for a verdict. A surviving mutation or unsupported performance claim blocks acceptance.

For UI and compositor changes, inspect [WM pixels](../../development/wm-pixels.md) and [desktop UI](../checklists/ui.md) results for clipping, seams, focus and theme regressions.

For docs, check the [documentation rules](../../development/documentation.md). Compare role and provider mappings against the pinned harness. Verify the local configuration loads the matching overlays after the base files.
