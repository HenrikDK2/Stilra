# Files: design

Mockup: `mockup.html?state=<s>`. Render at 1920×1080 with `scripts/dev/render-design docs/design/files <state>...`. Renders:

| State | File | Shows |
| --- | --- | --- |
| `main` | `main.png` | list view of Downloads; sidebar Places, Bookmarks, Devices; selected row with keyboard focus, hovered row; free space in footer |
| `grid` | `grid.png` | grid view of a bookmarked photo folder: thumbnails, 2 selected, 1 hovered, last row still decoding (placeholders), background copy in footer |
| `menu-archive` | `menu-archive.png` | right-click on a zip: Extract here (default), Extract to folder…, explainer tooltip |
| `menu-empty` | `menu-empty.png` | right-click on empty space: Open in terminal highlighted |
| `menu-more` | `menu-more.png` | ⋯ menu open: New window, Show hidden files, Keyboard shortcuts |
| `extract` | `extract.png` | extract sheet: progress paused on a name conflict, side-by-side compare, apply-to-all |
| `compress` | `compress.png` | Compress dialog over the list: name field, zip / tar.gz / tar.xz / tar picker, Create |
| `bookmark` | `bookmark.png` | dragging a folder into Bookmarks: insertion line, drop hint |
| `menu-device` | `menu-device.png` | right-click on a USB drive: Unmount, Eject (popup flipped up) |
| `filter` | `filter.png` | typing filters the folder: path bar becomes the filter field, matches marked |

See [shared styling](../panel/README.md) and [Files configuration](../../behavior.md#files).

## Layout

Window: one `xdg_toplevel`, app ID `files`, min 640x420, default 1240x780 (floating) or the tile. wm configures server-side decoration mode and draws no title bar, so the header row is the drag handle (`xdg_toplevel.move` on empty header, double-click toggles maximized).

Background: `popover` token (near opaque, legible over anything). `translucent = yes` uses `glass` plus a blur region (`ext_background_effect_v1`). Corners 14 px, hairline `border`, `highlight`, `shadow` as panel surfaces.

Controls use bundled raster symbols. Places and file previews use theme artwork from the XDG and NixOS profile icon directories when available, with bundled symbols as the fallback. The loader checks Papirus, Adwaita, Breeze and hicolor after the first frame.

- Header, 52 px: Back, Forward, Up (32 px buttons, 9 px radius) · path bar (drive icon at root, evenly spaced chevrons, last segment 650 weight; click a segment to go there; click empty path bar or Ctrl+L: editable text path with completion) · Filter (search icon button; the path bar becomes the filter field, see `filter.png`) · List/Grid segmented toggle · ⋯ menu (New window, Show hidden files, Keyboard shortcuts; grid view adds Sort by ▸ since it has no column headers; see `menu-more.png`).
- Sidebar, 240 px, resizable 180–360 by dragging its edge. Section labels 10.5 px caps `text-3`; rows 32 px, 18 px icon `text-2`, 13 px label. Current location: `accent-soft` fill, icon `accent-text`. Sections collapse on label click; collapsed state persists.
  - Places: XDG user dirs that exist. Trash shows item count, hidden at 0.
  - Bookmarks: user folders; `+` on the label adds the current folder. Missing target: row in `text-3` with a strike-through icon; click offers Remove.
  - Devices: rows 50 px: icon (drive, USB), name, eject button (removable only), 4 px bar (`slider-track`, fill `accent`; ≥ 90 % used: `danger`), "412 GB free of 1 TB" in the UI font. Values sum all mounted filesystems of the drive; the tooltip and Properties list each partition. Unmounted drive: outlined empty bar, "Not mounted · 4 TB"; click mounts. Until the first statvfs reply: bar and text in `text-3` placeholder.
- Content:
  - List (default): columns Name, Size, Modified, Type; header 32 px, click to sort, drag edges to resize, right-click header to hide columns. Rows 34 px, 22 px type glyph or 22 px image thumbnail. A separator divides rows, and hover and selection fill the full row. Folder size column shows item count.
  - Grid: tile per size step 96 / 144 / 192 (Ctrl+plus/minus or Ctrl+wheel); at 144: tile 160 × 132 with an 8 px gap, 64 px icons, and a two-line filename with end ellipsis. Hover and selection cover the icon and name together. Single selection shows the name in the footer.
  - Empty folder: centered "Folder is empty" in `text-3`; empty filter: "No match for “x”".
- Footer, 30 px: item count, selection count and size, image dimensions for a single image · operation pills · free space of the current filesystem (mini bar + value).
- Extract sheet: 600 px card over a scrim (`shadow` token) on the content area. Title, destination (mono), 6 px progress bar, counts, then the conflict block when needed. The sheet hides itself (pill stays) when the window loses focus.

States follow the panel: hover 8–9 % overlay; keyboard focus 2 px `focus` outline (inset on rows); owner of an open popup: `accent-soft` + 1.5 px inset `accent-text` ring (right-clicked row, device).

## Interactions

- Click selects, double-click or Enter opens (`single-click = yes` opens on click). Ctrl+click toggles, Shift+click ranges, rubber-band drag from empty space selects.
- Open: folder navigates; archive → Extract here (E6); other (images included) → default app (mimeapps.list), else Open with.
- Drag files: onto a folder or bookmark moves (same filesystem) or copies (other filesystem); Ctrl forces copy, Shift forces move. Onto the Bookmarks section between rows adds a bookmark at the insertion line (folders only). Onto a device row copies to its main filesystem root. Hovering a folder for 700 ms during a drag opens it. Esc cancels.
- Filter: with no filter active, a printable key starts it. While active, every printable key including Space goes into the query and Backspace deletes the last character; Backspace on an empty query closes the filter like Esc (never navigates). Matches are case- and accent-insensitive substrings, marked in `accent-soft`. Up/Down move within matches, Enter opens, Esc clears and restores the selection. Navigation clears the filter.
- Rename (F2): inline field; stem selected, extension not. Enter commits, Esc cancels, Tab renames the next item.
- Path bar: Ctrl+L or click empty area; Tab completes; Enter goes; `~` expands; unknown path shakes and stays.
- Bookmarks: drag a bookmark to reorder; F2 renames the label. An empty label restores the folder name. Del or menu removes; Undo in the sidebar restores the last removed bookmark. Local edits preserve GTK entries for remote folders.
- Devices: click opens the drive's main filesystem (largest mounted; mounts the largest filesystem first if needed). Unmount detaches all filesystems of the drive. Eject detaches them and powers off a removable drive that supports it. Busy: inline error under the row names a blocking process when visible (`/proc/*/fd`, `cwd` scan on the loader) and offers Open in terminal.

### Keyboard

| Keys | Action name (`keys { }`) | Action |
| --- | --- | --- |
| Enter / Shift+Enter | `open` / `extract-to` | open / Extract to folder… on an archive |
| Backspace (no filter), Alt+Left / Alt+Right | `back` / `forward` | history |
| Alt+Up | `parent` | parent folder |
| Alt+Home | `home` | Home |
| Ctrl+L | `edit-path` | edit path |
| Ctrl+F or typing | `filter` | filter |
| Ctrl+1 / Ctrl+2 | `view-list` / `view-grid` | view |
| Ctrl+plus / Ctrl+minus | `zoom-in` / `zoom-out` | grid size |
| Ctrl+H | `hidden` | show hidden |
| Ctrl+A, Ctrl+I | `select-all`, `invert` | selection |
| Ctrl+C / Ctrl+X / Ctrl+V | `copy` / `cut` / `paste` | clipboard |
| Ctrl+Shift+C | `copy-path` | copy path as text |
| F2 | `rename` | rename |
| Ctrl+Shift+N | `new-folder` | new folder |
| Ctrl+Alt+N | `new-file` | new empty file, inline rename like new folder |
| Del / Shift+Del | `trash` / `delete` | trash / delete permanently (confirm) |
| Ctrl+Z / Ctrl+Shift+Z | `undo` / `redo` | undo / redo |
| Ctrl+D | `bookmark` | bookmark selected folder, else current |
| Alt+Up/Down in sidebar | `bookmark-up` / `bookmark-down` | move bookmark |
| Ctrl+Alt+T | `terminal` | terminal at selected folder, else current |
| Alt+Enter | `properties` | properties popover |
| F5 | `reload` | re-list |
| F6 / Tab | `focus-next` | sidebar ↔ view ↔ path bar |
| Ctrl+N / Ctrl+W | `new-window` / `close-window` | windows |
| Esc | (fixed) | close innermost: menu, filter, rename, selection |

Menus show the active binding.

## Context menus

`xdg_popup` with `popover` glass, 14 px radius, 272 px wide, 30 px items (16 px icon, 13 px label, mono shortcut right). No header and no item or drive names in entries: the selected, hovered or right-clicked row already shows the target. Nothing a visible control or column header already does (view toggle, Sort by, Show hidden files) and no rarely used extras (Copy path, Select all: keyboard only). Default item in 650 weight. Hover/keyboard item: solid `accent` with `accent-ink`. Disabled: `text-3`. Positioner flips when constrained (device menu flips up). Multi-selection menus show only actions valid for all.

| Target | Items |
| --- | --- |
| File, image | **Open** (default app), Open with ▸ · Cut, Copy, Compress…, Rename · Move to Trash · Properties |
| Folder | **Open**, Open in terminal, Bookmark · Cut, Copy, Paste into, Compress…, Rename · Move to Trash · Properties |
| Empty space | New folder, New file, Paste · **Open in terminal**, Bookmark this folder |
| Archive (zip, tar, tar.gz, tar.xz, 7z, rar) | **Extract here**, Extract to folder… · Open with ▸ · Cut, Copy, Compress…, Rename · Move to Trash |
| Bookmark | **Open**, Open in terminal · Rename, Remove from bookmarks |
| Place | **Open**, Open in terminal · (Trash: Empty Trash, confirm) |
| Device | **Open** (or **Mount**), Open in terminal · Unmount, Eject (removable) · Properties (lists mount paths) |

Archiver missing (`archiver` not found on `PATH`; looked up on the loader lane at start and on config change): Extract here, Extract to folder… and Compress… stay in the menu, disabled, tooltip "Install libarchive (bsdtar)".

Dropped (keyboard, drag or other control covers them): Open in new window (Ctrl+N, middle-click), Copy path (Ctrl+Shift+C), Move up/down (drag, Alt+Up/Down), Select all (Ctrl+A), view toggle and Sort by (header controls), Show hidden files (⋯ menu, Ctrl+H).

Open with ▸: apps registered for the MIME type, default first, then "Other application…" (filterable list of all `.desktop` apps; choice can be made default). Until the app list has loaded (loader job), the submenu shows one disabled "Loading…" row.

## Dialogs

- Conflict (copy, move, extract share one): names the file, compares existing vs incoming (thumbnail for images, size, dimensions, date, NEWER tag), checkbox "Use this answer for the other N conflicts", buttons Skip (S), Keep both (K, `name (2).ext`), Replace (R). Default (focus): Replace when the incoming file is newer, else Skip. Folder vs folder: Merge / Skip / Keep both. Progress pauses while asking (hatched bar).
- Errors: inline in the sheet or footer pill, with Retry / Skip / Cancel; never a stack of dialogs. Permission denied on a folder: content shows the message and "Open in terminal".
- Extract to folder…: compact popover: name field prefilled with the archive stem, destination defaults to the archive's folder, "Browse" switches the window into a folder-pick mode (sidebar + folders only, Choose/Cancel in the header).
- Compress…: in the menu of a file, folder or multi-selection (not empty space). Dialog (440 px card over the scrim): archive name field prefilled with the item name, or the parent folder name for several items (extension shown after the field, follows the format), format picker zip / tar.gz / tar.xz / tar (default `compress-format`, remembers the last successful choice), Create (Enter) and Cancel (Esc). Name taken: ` (2)` suffix. The operations lane runs `bsdtar -a -c -v -f <temp>` into a private staging directory beside the items. The temporary file keeps the format suffix for `-a`. On success an exclusive rename publishes it. Cancel sends SIGTERM, then removes the staging directory after exit. Errors also remove the staging directory. Levels from `compress-level`, passed as `--options`; no level control in the dialog. Same footer progress pill as extract (sum of completed input file sizes from the `a <path>` lines). Symlinks stored as links.
- Delete permanently: one confirm, Delete is not default.
- Properties: popover with path, size (folders summed on the loader, live), item counts, modified, permissions (read-only rwx), filesystem, mount, drive model; images add dimensions and EXIF date/camera.

## Data sources

- Listing: `std::fs::read_dir` (getdents64), `DirEntry::file_type` from `d_type` (no stat). `symlink_metadata` (statx) per entry in batches on the loader. Hidden = leading dot.
- Changes: `inotify` on the shown folder (`IN_CREATE|IN_DELETE|IN_MOVED_FROM|IN_MOVED_TO|IN_CLOSE_WRITE|IN_ATTRIB|IN_DELETE_SELF|IN_MOVE_SELF`), events coalesced to one model update per frame. `IN_Q_OVERFLOW` → re-list. One watch per window; Trash `files/` watched for its count.
- User dirs: `$XDG_CONFIG_HOME/user-dirs.dirs` (`XDG_*_DIR="$HOME/…"`), defaults when absent.
- Mounts: `/proc/self/mountinfo` parsed at start (main thread, procfs never blocks); re-read on `EPOLLPRI` from the open fd (kernel signals mount table changes; no polling). Kept: sources under `/dev/` (not `loop` unless under `/run/media`), plus mounts under `/run/media/$USER`, `/media`, `/mnt`. Filesystems collapse by `major:minor` (btrfs subvolumes `/`, `/home`, `/nix` → one); hidden: `devices.hide`, pseudo filesystems, `/boot`, `/efi`.
- Drives: each filesystem's block device maps to its disk via `/sys/class/block/<part>/..` (partition → parent; device-mapper/LUKS via `/sys/class/block/dm-N/slaves/`), or UDisks2 `Block.Drive`. One row per disk; mount point for Open = largest mounted filesystem. Name: label of that filesystem from `/dev/disk/by-label/*` (`read_link`), else UDisks2 `Drive.Model`, else "System" when it holds `/`. Removable: `/sys/class/block/<disk>/removable` or UDisks2 `Drive.Removable`; model from `/sys/class/block/<disk>/device/model`.
- Free space: `statvfs(mount point)` via new `stilra-sys::fs::statvfs` (safe wrapper): free `f_bavail * f_frsize`, total `f_blocks * f_frsize`, summed per drive. Runs as a loader job (never on the main loop; a hung network mount blocks only its lane). Triggered on: first frame done, mountinfo change, navigation into the filesystem, completion of an operation touching it, coalesced inotify writes in the shown folder (at most once per second, deadline armed only while events arrive), keyboard focus gain. No periodic timer.
- Unmounted drives, mount/unmount/eject: UDisks2 over `stilra-dbus` (system bus, async on epoll) after the first frame: `ObjectManager.GetManagedObjects` once; then `AddMatch` rules with `sender=org.freedesktop.UDisks2,path_namespace=/org/freedesktop/UDisks2` for `InterfacesAdded`/`InterfacesRemoved` and for `PropertiesChanged` with `arg0` = `org.freedesktop.UDisks2.Filesystem`, `.Block`, `.Drive` only (not `Drive.Ata`, `Drive.Nvme`, `Job`, which refresh on timers). Calls: `Filesystem.Mount/Unmount`, `Drive.PowerOff`; polkit prompts come from the user's agent. UDisks2 absent: Devices shows mounted drives only; Unmount/Eject hidden.
- Trash (freedesktop Trash spec): home filesystem → `$XDG_DATA_HOME/Trash`. New directories use mode 0700. Existing home Trash directories must belong to the user and deny group and other write access. Other filesystem → `$topdir/.Trash/$uid` if `$topdir/.Trash` exists, has the sticky bit and is not a symlink; else `$topdir/.Trash-$uid` (mode 0700). Steps: create `info/<name>.trashinfo` with `create_new` (suffix on exists), then `rename(2)` into `files/<name>`; on rename failure unlink the info file. `Path=` relative to `$topdir` for topdir trashes, absolute for home. Never copies across filesystems into home Trash. uid from the `Uid:` line of `/proc/self/status`. Failed operations show an error in the window and write to the component log.
- Copy: `std::io::copy` on `File::take(chunk)` per chunk (kernel `copy_file_range`, reflink on btrfs/xfs): 8 MiB chunks, 1 MiB on removable targets; progress per chunk; `fsync` at the end on removable targets; mode and mtime preserved (`File::set_times`).
- MIME and apps: extension globs from `$XDG_DATA_DIRS/mime/globs2` plus magic for PNG/JPEG/ZIP/PDF/ELF; apps from `$XDG_DATA_DIRS/applications/*.desktop` and `mimeapps.list`. Loader job prefetched once idle after the first frame; refreshed when those directories' mtimes change (stat checked on the loader at menu open).
- Terminal: command from `files.terminal`, else wm's resolution order (`WM_TERMINAL`, config `terminal`, `foot`). Spawned with `std::process::Command::current_dir(path)`, `PWD` set to the path, stdin/stdout null, `process_group(0)`; reaped via `SIGCHLD` signalfd. No per-terminal flags: common terminals start in the inherited cwd.
- Clipboard and drag to other apps: `wl_data_device` with `text/uri-list` and `x-special/gnome-copied-files` (cut vs copy). Clipboard and drop transfers use readiness-driven I/O.
- Archives: external `bsdtar` (`archiver`), `unrar` fallback for RAR; see Archive extraction. Spawned with `std::process::Command`, stdin null, `process_group(0)`, own pid waited on by the operations lane (the main loop's SIGCHLD handler reaps only terminal pids it spawned).
- FileManager1: session bus `org.freedesktop.FileManager1` at `/org/freedesktop/FileManager1`. A second `files` invocation sends `ShowFolders` and exits. `ShowItems` and `ShowItemProperties` group local file URIs by parent folder, reveal the items and, for properties, show a summary from listing metadata.

## Archive formats

- External tool, no in-house codecs: `bsdtar` from libarchive (BSD license), path from `archiver`. Extract: zip, tar, tar.gz, tar.xz, tar.bz2, tar.zst, 7z, rar (RAR4, RAR5). Compress: zip, tar.gz, tar.xz, tar, chosen by suffix with `-a`.
- Archive detection by magic in the first 512 bytes (zip `PK\3\4`, 7z, `Rar!`, gzip, xz, bzip2, zstd, ustar at 257), read by the archive probe on the loader; extension only as fallback for empty reads.
- RAR is extract-only: the RAR encoder is proprietary and its license forbids writing RAR archives. A RAR that `bsdtar` fails on is retried with `unrar` when it is on `PATH`.
- Missing `bsdtar`: archive items disabled with tooltip "Install libarchive (bsdtar)" (see Context menus); nothing else changes.

## Archive extraction

- Archiver children run with `LC_ALL=C` (stable listing dates and messages), stdin null, `-v` lines read from stderr.
- Listing: `bsdtar -tvf <archive>` on the operations lane when Extract is chosen (never on selection). Per line: mode, links, owner, group, size, date, name (symlinks: mode `l…`, name split at the last ` -> `). Gives the top-level entries for smart Extract here, the total size and per-entry sizes. Listing failure on a `Rar!` file with `unrar` on `PATH`: the job switches to the RAR fallback. Other listing failures: the error line from bsdtar in the sheet; nothing written.
- Guards before writing: total size above free space of the destination (statvfs) refuses with a message; total / archive size > 1000:1 and total > 1 GiB asks first. Encrypted archives ("passphrase" in bsdtar's error): message "Encrypted archives are not supported"; no passphrase prompt.
- Extract: `mkdirat` a fresh hidden temp folder `.<stem>.extract-<n>` (mode 0700) inside the destination, then `bsdtar -x -v -f <archive> -C <temp> --no-same-owner`. Never `-P`, so bsdtar's default security stays on: absolute paths and `..` components are refused and nothing is written through a symlink (secure-symlinks default).
- Verify: walk the temp folder without following links (`symlink_metadata`). Remove links that can escape their published subtree, including after a merge, and links with parent components after a named component. Devices, FIFOs and sockets are removed and listed as skipped. Mode bits keep bsdtar's umask handling.
- Move into place with `renameat2(RENAME_NOREPLACE)` (new `stilra-sys` wrapper): one top folder → that folder moves into the destination; several top items → the temp folder gets mode 0777 masked by the umask (`Umask:` in `/proc/self/status`), then itself becomes `<stem>` (` (2)` when taken); `extract-here = flat` or Extract to folder… into an existing folder → each top item moves. A taken name opens the conflict dialog (Merge walks the folder and moves per file; Skip; Keep both). Merge never follows a destination symlink: a link is a file conflict. Temp folder removed at the end.
- RAR fallback: bsdtar exit status ≠ 0 (listing or extract) on a `Rar!` file and `unrar` on `PATH`: temp folder emptied, top-level entries from `unrar lb <archive>`, then `unrar x -o- -y <archive> <temp>/` (unrar refuses `..` and absolute paths by default); same verify and move. Progress counts files only (no sizes).
- Progress: each `x <name>` line on bsdtar's stderr marks the previous entry complete; completed bytes = sum of their listed sizes / listed total; file count; ETA from a 2 s moving window. Footer pill and sheet read the same job state.
- Cancel: SIGTERM to the child's process group, wait on the lane, remove the temp folder; items already moved are removed by Undo only. Errors: bsdtar's last stderr line in the sheet with Retry / Cancel; temp folder removed.
- Undo: one step per job, removes the moved top items (only those this job created).

## Thumbnails

- Scope (`thumbnails`): `local` = filesystems that are neither removable (`/sys/class/block/<disk>/removable`) nor network (nfs, cifs, smb3, sshfs, `fuse.*`); `all` adds those; `none` disables. Never inside `$XDG_CACHE_HOME` or Trash.
- Requested only for rows/tiles in view plus one screen ahead in scroll direction; cancelled when scrolled out (job generation counter).
- Target sizes (cover-cropped): list 22x22 → 24x24 tile; grid 96 → 96x72, 144 → 144x108, 192 → 192x144. Cache dimensions follow physical output scale. Grid 192 at scale 2 uses 384x288 = 432 KiB.
- Per image: cache hit → one vectored read of the header and raw premultiplied tile (61 KiB at 144/scale 1) → blit. Miss: JPEG EXIF thumbnail when it is at least the target after orientation (160x120 typical: list and grid 96/144 at scale 1), else decode, EXIF orientation, box-filter scale, premultiply, write cache. Images over `thumbnail-pixels` or `thumbnail-max` keep the type glyph.
- `stilra-image` additions (S6, required by S9): JPEG DCT-domain downscale (1/2, 1/4, 1/8), EXIF thumbnail, `Model` and `DateTimeOriginal`, worker-count parameter.
- Disk cache: `$XDG_CACHE_HOME/wm/files/thumbs/<aa>/<hash>` (dir 0700), hash = 64-bit FNV-1a of format version and (st_dev, st_ino, mtime_ns, size, tile size). Header: magic, width, height, source pixel count. One writer owns the index lock; concurrent clients can read tiles. The loader loads the index (key, bytes, last-use tick) lazily, updates ticks in memory on hits, removes it before changing the tile set, and publishes it when idle or at exit. A missing or corrupt index triggers one directory scan. When the running total passes `thumbnail-cache`, evict LRU in a batch down to 90 %; no scan per write.
- Memory cache: LRU of decoded tiles sized from the working set: 2 × (visible + prefetch tiles) × tile bytes for the current grid step and scale, recomputed on resize, grid-size or scale change, capped at 64 MiB.
- Formats: PNG, JPEG, PPM, WebP (lossy, lossless, alpha), GIF (first frame), BMP (1/4/8/16/24/32 bits, RLE4/8, bitfields), ICO (largest supported entry), baseline TIFF and static SVG. Unsupported or undecodable files keep the type glyph. Decoding uses `libs/toolkit/image` on the loader lane.


## Files behavior

- State, not config: `$XDG_STATE_HOME/wm/files` (window size, sidebar width, collapsed sections, per-folder view/sort for 512 folders, LRU).
- View: use the header switch or Ctrl+1/2 for list/grid. Grid uses two-line filenames and arrow-key movement by tile. Ctrl++/− or Ctrl+wheel changes the grid size. The grid background menu offers sorting.
- Source changes invalidate cached thumbnails. Visible rows take priority over prefetch. See [Thumbnails](#thumbnails).
- Devices groups filesystems by drive and opens the largest mounted filesystem, or mounts the largest filesystem on an unmounted drive. Unmount detaches the drive's filesystems. Eject detaches them and powers off a removable drive when supported. An inline busy error shows a blocking process when visible in procfs and offers a terminal at the affected mount point.
- Archives: external `bsdtar` (`archiver`); RAR retried with `unrar` from `PATH` when bsdtar fails. Extract lists first (`bsdtar -tvf`), extracts into a fresh temp folder inside the destination (`-x -v -C`, never `-P`), removes escaping symlinks, then renames into place without replacing. Compress creates zip, tar.gz, tar.xz or tar with `bsdtar -a -c` and renames into place without replacing. Undo removes the created archive. Both jobs report progress in the footer and clean staging after SIGTERM cancellation. Archiver missing: archive menu items disabled, tooltip "Install libarchive (bsdtar)". See [archive extraction](#archive-extraction).
- Flash to drive: right-click a regular `.iso` or `.img` file, or `.img.xz` when `xz` is on PATH. Compressed images expand to an unnamed temporary file before target selection. The dialog shows image name and expanded size, tracks eligible removable drives as they connect, excludes system and protected mounts, and disables targets smaller than the image. Confirm the named drive before UDisks2 unmounts it and opens it exclusively. Writing and byte-for-byte read-back report progress, speed and time remaining. Cancel stops further work at a chunk boundary, leaving any bytes already written. A disconnected target fails the job. The result offers safe eject when supported.
- Idle: zero wakeups. Wake sources: Wayland fd, inotify, mountinfo, D-Bus, completion eventfd, signalfd. Timers armed only while needed (key repeat, drag hover-open, tooltip, free-space coalescing, slow-disk notice, second-buffer release). No polling. Main loop file I/O: config, fonts at start, procfs mountinfo only; the rest runs on worker lanes.
- Copy and cut publish local file URIs as `text/uri-list` and `x-special/gnome-copied-files`. Paste and Paste into queue a copy or move based on the clipboard data. Cut rows dim until paste, Escape or selection replacement. Dragging files between Wayland windows offers local URIs. Files accepts drops in the list and on sidebar folder or device targets. Ctrl requests copy and Shift requests move. Device targets copy.
- Open extracts archives and uses the configured MIME handler for other files, or shows Open with when no handler is configured. Open with lists registered handlers with the default first. Other application filters the installed applications by name and can save the selection in the user's `mimeapps.list`. The loader resolves handlers and the operations lane saves defaults and launches applications.
- Properties shows the path, size, item counts, modification time, read-only permissions, filesystem, mount and available drive model. PNG and JPEG show header dimensions and JPEG adds available EXIF date and camera. The loader sums directories without following symlinks. Change notifications refresh the popover for the first 1024 directories watched during each scan.
- Copy, move, rename, new folder, trash, confirmed permanent delete, extraction and compression run on the operations lane. The footer opens the queue sheet. Name conflicts pause the queue for Skip, Keep both, Replace, or Merge for two folders. Extraction offers Skip, Keep both and Merge. Undo and redo cover copy, move, rename, new folder, trash, extraction and compression. Copy, extraction and compression stage their output before publication. Undo sends each created item to Trash so redo can restore it.
- Keyboard (see [key actions](#keyboard)): Enter open, Shift+Enter extract to folder, Backspace/Alt+Left back, Alt+Up parent, Ctrl+L path, typing filters, Ctrl+1/2 list/grid, Ctrl+H hidden, F2 rename, Del trash, Shift+Del delete (confirm), Ctrl+Z undo, Ctrl+D bookmark, Ctrl+Alt+T terminal here, Alt+Enter properties, Esc closes the innermost.
