# File operations and selection

Applies to Files and its shared browsing interface in pickers; [user controls](../usage/files.md) remain in the usage guide.

## Existing behavior

- Ctrl-click toggles selection; Shift extends it. Dragging empty space selects items.
- Dragging within a volume moves; across volumes it copies. Ctrl forces copying; Shift forces moving.
- Permanent deletion requires confirmation. Permission errors may offer administrator authentication.
- AppImage and Windows artwork previews must not execute programs. Unsupported previews retain type icons.

Preserve these observable behaviors across view changes and refactors. For changes to modifier precedence, cancellation, failure recovery or selection persistence, inspect existing implementation and tests before refining explicit acceptance criteria; this contract does not invent those details.

## Archive availability

Pending archiver discovery must not disable archive actions or report a missing
tool. Settings reloads preserve the known result for an unchanged program;
selecting another program discards it and ignores replies for the previous one.
An unchecked helper remains usable even if its discovery request cannot be queued.
Only confirmed absence disables the actions. The extraction worker checks the
actual executable when the request runs.

See [Files journey examples](../../packages/file-manager/files/tests/journey_grid_names.rs) and [testing guidance](../development/testing.md).
