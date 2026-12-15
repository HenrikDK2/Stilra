# File operations and selection

[Files and pickers](../usage/files.md)

## Existing behavior

- Ctrl-click toggles selection; Shift extends it. Dragging empty space selects items.
- Dragging within a volume moves; across volumes it copies. Ctrl forces copying; Shift forces moving.
- Permanent deletion requires confirmation, defaulting to Cancel. Permission errors may offer administrator authentication.
- Previews never execute programs. Type icons cover missing artwork. The first frame waits up to 100 ms for the icon theme's folder, sidebar and first-listing file-type artwork, so built-in glyphs never flash before the theme; later artwork loads lazily. Automatic ELF searches require visible local files.

Open modals centered. Drag headings within the dimmed window. Block background input, including scrolling and secondary clicks.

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

Network actions reject drops. Credentials use
protected input and D-Bus messages, never addresses, process arguments or logs.

Discovery and address entry share one dialog. Refresh preserves drafts. Enter activates the focused destination. Local sharing uses an anchored folder popover.

Only advertisement roots refresh automatically, one snapshot at a time for a
bounded window. Updates retain address edits, selected URI, focus and scroll;
changed rows cancel pending presses. Errors notify once per accepted failure and
remain inline. Cancelled or stale work cannot notify.

## Archive availability

Confirm absence before disabling archive actions or reporting missing tools. Reloads preserve unchanged programs’ probe results. Program changes invalidate results and late replies. Extraction rechecks executables at runtime.

Owner-approved **Create archive** R3 shows source, size when known and archive icon. **Format** opens upward. Keep errors and collisions inline. Encryption locks ZIP. Preserve grouped masked passwords, submission and cancellation.

See [Files journey examples](../../packages/file-manager/files/tests/journey_grid_names.rs) and [testing guidance](../development/testing.md).
