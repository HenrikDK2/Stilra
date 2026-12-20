# Stilra review evidence

Apply the [project checklists](../checklists/README.md). Match each applicable guard to its regression test and the [runner’s evidence](runner.md). A surviving mutation or unsupported performance claim blocks acceptance.

For UI and compositor changes, inspect [WM pixels](../../development/wm-pixels.md) and [desktop UI](../checklists/ui.md) results for clipping, seams, focus and theme regressions.

For docs, check the [documentation rules](../../development/documentation.md). Compare role and provider mappings against the pinned harness. Verify the local configuration loads the matching overlays after the base files.
