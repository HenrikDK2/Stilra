# File operations and selection

[Files](../usage/files.md)

## Existing behavior

Filter menus consume wheel events. Paging and caret moves preserve selection. Typing focuses results. Pickers check destinations asynchronously.

- Ctrl-click toggles, Shift extends. Drag empty space to select.
- Drag moves within volumes, copies across volumes. Ctrl copies, Shift moves. Reordering retargets drops. Removal cancels renaming.
- Cross-disk moves flush before source removal.
- Undo/redo verify device, inode and birth time; recreation updates renames; cross-device moves and Trash check both ways; parent renames keep hard-link histories; undo restores merged permissions.
- [Sharing](../usage/samba.md#when-a-shared-folder-goes) ends before removal. Undo never reshares. [Notices](../usage/samba.md#devices-and-bans).
- Permanent deletion requires confirmation, default Cancel. Permission failures authenticate via `org.stilra.files.remove` (`stilra-files-remove`), unlinking verified `O_NOFOLLOW` dirfd targets without crossing mounts.
- Copies, Trash and restore preserve folder permissions. Emptying Trash overrides them.
- Previews never execute programs. Type icons replace missing artwork. Wait 100 ms for visible theme icons. Auto-search ELF icons only for visible local files.

Center modals, confine heading drags and block other input.

[Journeys](../../packages/stilra-files/main/tests/journeys/journey_grid_names.rs), [tests](../development/testing.md).

Search keeps native paths/duplicates, lists symlinks without descending, skips unreadable dirs and `/proc`/`/sys`/`/dev`, reads bounded `.desktop` metadata (`O_NOFOLLOW`, never executes). Hidden rules cover ancestors; matching folds accents. Session caches invalidate on refresh, hidden, root or navigation changes. Escape restores selection/scroll; transitions clear double-clicks; newer queries drop stale replies. Gestures share test time.

## Sidebar

Fold groups independently, preserve targets and reveal focus.
Local exports open directly. Saved shares use GVfs. Hostnames distinguish mounts. Deepest mount determines selection/capacity.

## Network browsing

Replace rejected addresses completely. Normalize escaped IPv6 hosts. Only selected-server shares inherit omitted nondefault ports.

Keep folders until GVfs supplies usable paths. Cancellation and newer requests invalidate listings, auth and replies. Report local D-Bus loss only during mounts/sign-in.

Reject network-action drops. Credentials use protected input and D-Bus, never addresses, arguments or logs.

Combine discovery and address entry. Refresh preserves drafts. Enter activates focus. Anchor sharing to folders. Show reachable shares with their configured names.

Auto-refresh only advertisement roots serially and briefly. Preserve edits, URI, focus, scroll. Changed rows cancel presses. Accepted errors notify once inline. Ignore stale replies.

## Archive availability

Confirm missing tools before disabling actions. Invalidate results/replies for changed programs. Reloads keep results of unchanged programs. Recheck before extraction. Ignore relative PATH entries.

**Create archive** shows source, size when known and icon. **Format** opens upward. Keep errors/collisions inline. Encryption locks ZIP. Preserve grouped masked passwords, submission and cancellation.
