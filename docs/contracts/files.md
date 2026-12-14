# File operations and selection

Applies to Files and its shared browsing interface in pickers; [user controls](../usage/files.md) remain in the usage guide.

## Existing behavior

- Ctrl-click toggles selection; Shift extends it. Dragging empty space selects items.
- Dragging within a volume moves; across volumes it copies. Ctrl forces copying; Shift forces moving.
- Permanent deletion requires confirmation. Permission errors may offer administrator authentication.
- AppImage and Windows artwork previews must not execute programs. Unsupported previews retain type icons.

Preserve these observable behaviors across view changes and refactors. For changes to modifier precedence, cancellation, failure recovery or selection persistence, inspect existing implementation and tests before refining explicit acceptance criteria; this contract does not invent those details.

## Network browsing

Programmatic address changes replace the full text, including when clearing a
rejected address; they never insert into the previous address at its cursor.
Discovered targets normalize escaped IPv6 hosts. A share inherits its selected
server's nondefault port only when the target names the same host and omits a
port; explicit ports and other servers retain their own destinations.

Network browsing preserves the current filesystem folder until a share has a
usable GVfs mount path. Discovery and connection work must not block input.
Cancellation or a newer request invalidates earlier listings, authentication
prompts and connection replies. A stale completion cannot navigate the window.

The Network row is an action, not a filesystem or drop destination. Its modal
captures input before background file operations or picker confirmation.
Credentials use protected input and D-Bus messages; they never enter addresses,
process arguments or logs.

## Archive availability

Pending archiver discovery must not disable archive actions or report a missing
tool. Settings reloads preserve the known result for an unchanged program;
selecting another program discards it and ignores replies for the previous one.
An unchecked helper remains usable even if its discovery request cannot be queued.
Only confirmed absence disables the actions. The extraction worker checks the
actual executable when the request runs.

See [Files journey examples](../../packages/file-manager/files/tests/journey_grid_names.rs) and [testing guidance](../development/testing.md).
