# File operations and selection

[Files and pickers](../usage/files.md)

## Existing behavior

An open file-type menu takes wheel input before the folder view. Paging leaves the active filter unchanged until selection.

- Ctrl-click toggles selection; Shift extends it. Dragging empty space selects items.
- Dragging within a volume moves; across volumes it copies. Ctrl forces copying; Shift forces moving.
- Undo and redo verify moved files and folders by device, inode and available birth time. Recreating a file or folder updates later renames. Cross-device moves and Trash replay check both directions. Separate hard links keep independent histories through parent renames. Undo restores merged source directory permissions.
- Permanent deletion requires confirmation, defaulting to Cancel. Permission errors may offer administrator authentication.
- Previews never execute programs. Type icons cover missing artwork. The first frame waits up to 100 ms for visible theme icons; others load lazily. Automatic ELF searches require visible local files.

Open modals centered. Drag headings within the dimmed window. Block background input.

Check [Files journey examples](../../packages/stilra-files/main/tests/journeys/journey_grid_names.rs) and [tests](../development/testing.md) before changing modifier precedence, cancellation, recovery or selection persistence.

## Sidebar

Fold groups independently. Preserve targets and reveal keyboard focus.
Local exports open directly. Saved shares use GVfs. Distinguish duplicate
mounts by host. Deepest mount determines selection and capacity.

## Network browsing

Programmatic changes replace even rejected addresses completely.
Discovered targets normalize escaped IPv6 hosts. Selected-server shares
omitting a port inherit its nondefault port; others keep theirs.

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

Confirm absence before disabling archive actions or reporting missing tools. Reloads preserve unchanged programs’ probe results. Program changes invalidate results and late replies. Extraction rechecks executables at runtime. Lookup ignores relative PATH entries.

Owner-approved **Create archive** R3 shows source, size when known and archive icon. **Format** opens upward. Keep errors and collisions inline. Encryption locks ZIP. Preserve grouped masked passwords, submission and cancellation.
