# File operations and selection

[Files and pickers](../usage/files.md)

## Existing behavior

- Ctrl-click toggles selection; Shift extends it. Dragging empty space selects items.
- Dragging within a volume moves; across volumes it copies. Ctrl forces copying; Shift forces moving.
- Permanent deletion requires confirmation. Permission errors may offer administrator authentication.
- Previews never execute programs. Type icons cover missing artwork. Automatic ELF searches require visible local files.

Check tests before changing modifier precedence, cancellation, recovery or selection persistence.

## Sidebar

Fold groups independently. Preserve targets and reveal keyboard focus.
Local exports open directly. Saved shares use GVfs. Distinguish duplicate
mounts by host. Deepest mount determines selection and capacity.

## Network browsing

Programmatic changes replace even rejected addresses completely.
Discovered targets normalize escaped IPv6 hosts. Shares inherit nondefault ports
only from the same selected server when their target omits a port; explicit ports
and other servers retain their destinations.

Keep the current folder until GVfs supplies a usable share path.
Keep input responsive. Cancellation or newer requests invalidate listings,
authentication and replies. Report local D-Bus loss only during mounts or sign-in.

Network actions reject drops. Modals capture input before background operations and picker confirmation. Credentials use
protected input and D-Bus messages, never addresses, process arguments or logs.

Browse uses breadcrumbs. Back restores selection after address entry. Direct SMB entry skips discovery and Back. Enter activates the visible destination.

Only advertisement roots refresh automatically, one snapshot at a time for a
bounded window. Updates retain address edits, selected URI, focus and scroll;
changed rows cancel pending presses. Errors notify once per accepted failure and
remain inline. Cancelled or stale work cannot notify.

## Archive availability

Disable archive actions and report missing tools only after confirming absence. Pending or unqueued probes leave actions available. Reloads preserve results for unchanged programs. Program changes invalidate results and late replies. Extraction checks the executable at runtime.

Owner-approved **Create archive** R3 shows source, size when known and archive icon. **Format** opens upward. Keep errors and collisions inline. Encryption locks ZIP. Preserve grouped masked passwords, submission and cancellation.

See [Files journey examples](../../packages/file-manager/files/tests/journey_grid_names.rs) and [testing guidance](../development/testing.md).
