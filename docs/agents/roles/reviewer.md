# Stilra review evidence

Review the full diff against its base and revisit open findings after fixes. Never approve your own patch. Cite the revision and give a clear verdict with evidence for each blocking finding.

Apply the [project checklists](../checklists/README.md). Trace each applicable guard to a regression test. Use available [runner evidence](runner.md) for the exact commit. List pending batch checks separately. Request focused evidence when needed for a verdict. A surviving mutation or unsupported performance claim blocks acceptance.

For UI and compositor changes, inspect [WM pixels](../../development/wm-pixels.md) and [desktop UI](../checklists/ui.md) results for clipping, seams, focus and theme regressions.

For docs, check the [documentation rules](../../development/documentation.md). Verify commands against source and follow links and anchors. Check that edits preserve documented guarantees.
