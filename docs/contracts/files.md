# File operations and selection

[Files and pickers](../usage/files.md)

## Existing behavior

- Ctrl-click toggles selection; Shift extends it. Dragging empty space selects items.
- Dragging within a volume moves; across volumes it copies. Ctrl forces copying; Shift forces moving.
- Permanent deletion requires confirmation. Permission errors may offer administrator authentication.
- AppImage and Windows artwork previews must not execute programs. Unsupported previews retain type icons.

Check implementation and tests before changing modifier precedence, cancellation, recovery or selection persistence.

## Sidebar

Fold groups independently. Preserve full targets and reveal keyboard focus.
Below Browse Network, distinguish duplicate shares by host. The deepest mount
determines selection and available footer readings.

## Network browsing

Programmatic address changes replace all text, including rejected addresses.
Discovered targets normalize escaped IPv6 hosts. Shares inherit nondefault ports
only from the same selected server when their target omits a port; explicit ports
and other servers retain their destinations.

Browsing preserves the filesystem folder until a share has a usable GVfs path.
Work cannot block input. Cancellation or newer requests invalidate older listings,
authentication and replies; stale completions cannot navigate.

Browse Network rejects drops. Its modal captures input before
background operations and picker confirmation. Credentials use
protected input and D-Bus messages, never addresses, process arguments or logs.

Browsing uses named breadcrumbs. Address entry replaces results. Back restores selection.
Enter uses the visible destination. Distinguish browsing, connecting, sign-in and retry.

Only advertisement roots refresh automatically, with one request at a time for a
bounded window. Updates retain address edits, selected URI, focus and scroll;
changed rows cancel pending presses. Errors notify once per accepted failure and
remain inline. Cancelled or stale work cannot notify.

## Archive availability

Pending archiver discovery must not disable archive actions or report a missing
tool. Settings reloads preserve the known result for an unchanged program;
selecting another program discards it and ignores replies for the previous one.
An unchecked helper remains usable even if its discovery request cannot be queued.
Only confirmed absence disables the actions. The extraction worker checks the
actual executable when the request runs.

See [Files journey examples](../../packages/file-manager/files/tests/journey_grid_names.rs) and [testing guidance](../development/testing.md).
