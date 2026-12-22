# File operations and selection

[Files](../usage/files.md)

## Existing behavior

Filter menus consume wheel events. Paging preserves selection.

- Ctrl-click toggles selection; Shift extends it. Dragging empty space selects items.
- Dragging moves within a volume and copies across volumes; Ctrl copies, Shift moves.
- Cross-disk moves flush the copy before deleting the source.
- Undo and redo verify moved entries by device, inode and any birth time. Recreating an entry updates later renames. Cross-device moves and Trash replay check both directions. Hard links keep separate histories through parent renames. Undo restores merged directory permissions.
- [Sharing](../usage/samba.md#when-a-shared-folder-goes) ends before its folder goes. Undo never reshares.
- Permanent deletion requires confirmation, defaulting to Cancel. Permission errors may offer administrator authentication.
- Copies, Trash and restore keep folder permissions. Emptying Trash overrides them.
- Previews never execute programs. Type icons cover missing artwork. Visible theme icons have 100 ms before first paint. Automatic ELF searches require visible local files.

Center modals. Drag headings inside the dimmed window. Block other input.

[Journeys](../../packages/stilra-files/main/tests/journeys/journey_grid_names.rs), [tests](../development/testing.md).

## Sidebar

Fold groups independently. Preserve targets and reveal keyboard focus.
Local exports open directly. Saved shares use GVfs. Distinguish duplicate
mounts by host. Deepest mount determines selection and capacity.

## Network browsing

Programmatic changes replace even rejected addresses completely.
Discovered targets normalize escaped IPv6 hosts. Selected-server shares
omitting a port inherit its nondefault port; others keep theirs.

Keep the folder until GVfs supplies a usable share path.
Cancellation or newer requests invalidate listings,
authentication and replies. Report local D-Bus loss only during mounts or sign-in.

Network actions reject drops. Credentials use
protected input and D-Bus messages, never addresses, process arguments or logs.

Discovery and address entry share one dialog. Refresh preserves drafts. Enter activates the focused destination. Local sharing uses an anchored folder popover.

Only advertisement roots refresh automatically, one snapshot at a time for a
bounded window. Updates retain address edits, selected URI, focus and scroll;
changed rows cancel pending presses. Errors notify once per accepted failure and
remain inline. Cancelled or stale work cannot notify.

## Archive availability

Confirm absence before disabling actions or reporting missing tools. Reloads keep results of unchanged programs; changed ones invalidate results and late replies. Extraction rechecks executables. Lookup ignores relative PATH entries.

Owner-approved **Create archive** R3 shows source, size when known and archive icon. **Format** opens upward. Keep errors and collisions inline. Encryption locks ZIP. Preserve grouped masked passwords, submission and cancellation.
