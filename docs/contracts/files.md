# File operations and selection

[Files and pickers](../usage/files.md)

## Existing behavior

- Ctrl-click toggles selection; Shift extends it. Dragging empty space selects items.
- Dragging within a volume moves; across volumes it copies. Ctrl forces copying; Shift forces moving.
- Permanent deletion requires confirmation. Permission errors may offer administrator authentication.
- AppImage and Windows artwork previews must not execute programs. Unsupported previews retain type icons.

Check implementation and tests before changing modifier precedence, cancellation, recovery or selection persistence.

## Sidebar

Fold groups independently. Preserve targets and reveal keyboard focus.
Local exports open directly. Saved shares use GVfs. Distinguish duplicate
mounts by host. Deepest mount determines selection and capacity.

## Network browsing

Programmatic address changes replace all text, including rejected addresses.
Discovered targets normalize escaped IPv6 hosts. Shares inherit nondefault ports
only from the same selected server when their target omits a port; explicit ports
and other servers retain their destinations.

Keep the current folder until GVfs supplies a usable share path.
Keep input responsive. Cancellation or newer requests invalidate listings,
authentication and replies. Report local D-Bus loss only during mounts or sign-in.

Browse Network rejects drops. Its modal captures input before
background operations and picker confirmation. Credentials use
protected input and D-Bus messages, never addresses, process arguments or logs.

Browsing uses named breadcrumbs. Address entry replaces results. Back restores selection.
Enter uses the visible destination. Distinguish browsing, connecting, sign-in and retry.

Only advertisement roots refresh automatically, one snapshot at a time for a
bounded window. Updates retain address edits, selected URI, focus and scroll;
changed rows cancel pending presses. Errors notify once per accepted failure and
remain inline. Cancelled or stale work cannot notify.

## Archive availability

Disable archive actions and report missing tools only after confirming absence. Pending or unqueued probes leave actions available. Reloads preserve results for unchanged programs. Program changes invalidate results and late replies. Extraction checks the executable at runtime.

Owner-approved **Create archive** v2 opens **Format** upward, including in narrow windows. Show errors and collisions inline. ZIP encryption locks format and groups masked password fields. Preserve submission and cancellation.

See [Files journey examples](../../packages/file-manager/files/tests/journey_grid_names.rs) and [testing guidance](../development/testing.md).
