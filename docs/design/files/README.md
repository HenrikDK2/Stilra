# Files: design

Mockup: `mockup.html?state=<s>`. Rendered with headless Chromium at 1920x1080 and real Inter/Noto fonts: `scripts/dev/render-design docs/design/files <state>...` (checks `fc-match Inter`). Renders:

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

Visual tokens, radii, type, focus ring, glass: `../panel/README.md`. Tooltips in the renders explain behavior; they are not part of the UI.

## Goals

- Opens instantly, stays out of the way: one window, one sidebar, one view. No ribbon, no tabs, no side panes, no permanent search box.
- Every action reachable three ways: context menu, keyboard, drag.
- Never blocks: listing, statvfs, thumbnails, copies and extraction run off the UI loop; the window keeps painting at frame rate.
- Never loses data silently: Trash and Undo instead of confirm dialogs; conflicts always ask.

## Features

Required:
- F1 Extract archives (zip, tar, tar.gz, tar.xz, 7z, rar) through the external `bsdtar` (libarchive): Extract here, Extract to folder… (context menu, Enter, Shift+Enter).
- F1b Compress files, folders, multi-selections: Compress… to zip, tar.gz, tar.xz, tar (`bsdtar`).
- F2 Image thumbnails: small in list rows, large in grid tiles. No viewer: Open hands images to the default app.
- F3 Bookmarks: add by drag, context menu or Ctrl+D; reorder by drag or Alt+Up/Down; rename inline (F2); remove.
- F4 Open in terminal: on empty space, folder, bookmark, place, device; Ctrl+Alt+T.
- F5 Places: Home, Desktop, Documents, Downloads, Music, Pictures, Videos, Trash.
- F6 Devices: one row per drive (mounted, or unmounted as reported by UDisks2) with a used/free bar and text.

Extras (each small; none adds chrome to the default view):
- E1 Type-to-filter. Typing in the view turns the path bar into a filter field; Esc restores. Why: fastest way to find a file in a 10k folder without a permanent search box.
- E2 Trash + Undo (Ctrl+Z for trash, copy, move, rename, new folder, extract). Why: removes every "Are you sure?" dialog. Shift+Del (permanent) is the only confirm.
- E3 Background operations in the footer. Copy, move, extract run as one queue shown as a footer pill; the sheet opens only for conflicts or on click. Why: no modal progress windows.
- E4 Mount, unmount, eject via UDisks2. Why: a Devices list that cannot mount or safely remove a USB stick is half a feature.
- E5 `org.freedesktop.FileManager1` + single instance. Browser "Show in folder" starts Files on the session bus or opens a window in the running process. `files <path>` also reuses that process.
- E6 Smart Extract here. Archive with one top folder: extract as is. Several top items: into a new folder named after the archive. Why: never sprays 400 files into Downloads. `extract-here = flat` turns it off.

Out of scope (later, if asked): tabs, split view, tree view, details pane, recursive search, network shares, archive browsing, archive formats beyond `bsdtar`'s, tags.

## Layout and screens

Window: one `xdg_toplevel`, app ID `files`, min 640x420, default 1240x780 (floating) or the tile. wm configures server-side decoration mode and draws no title bar, so the header row is the drag handle (`xdg_toplevel.move` on empty header, double-click toggles maximized).

Background: `popover` token (near opaque, legible over anything). `translucent = yes` uses `glass` plus a blur region (`ext_background_effect_v1`). Corners 14 px, hairline `border`, `highlight`, `shadow` as panel surfaces.

- Header, 52 px: Back, Forward, Up (32 px buttons, 9 px radius) · path bar (breadcrumb, last segment 650 weight; click a segment to go there; click empty path bar or Ctrl+L: editable text path with completion) · Filter (search icon button; the path bar becomes the filter field, see `filter.png`) · List/Grid segmented toggle · ⋯ menu (New window, Show hidden files, Keyboard shortcuts; grid view adds Sort by ▸ since it has no column headers; see `menu-more.png`).
- Sidebar, 240 px, resizable 180–360 by dragging its edge. Section labels 10.5 px caps `text-3`; rows 32 px, 18 px icon `text-2`, 13 px label. Current location: `accent-soft` fill, icon `accent-text`. Sections collapse on label click; collapsed state persists.
  - Places: XDG user dirs that exist. Trash shows item count, hidden at 0.
  - Bookmarks: user folders; `+` on the label adds the current folder. Missing target: row in `text-3` with a strike-through icon; click offers Remove.
  - Devices: rows 50 px: icon (drive, USB), name, eject button (removable only), 4 px bar (`slider-track`, fill `accent`; ≥ 90 % used: `danger`), "412 GB free of 1 TB" (free value in mono). Values sum all mounted filesystems of the drive; the tooltip and Properties list each partition. Unmounted drive: outlined empty bar, "Not mounted · 4 TB"; click mounts. Until the first statvfs reply: bar and text in `text-3` placeholder.
- Content:
  - List (default): columns Name, Size, Modified, Type; header 32 px, click to sort, drag edges to resize, right-click header to hide columns. Rows 34 px, 22 px type glyph or 22 px image thumbnail. Folder size column shows item count.
  - Grid: tile per size step 96 / 144 / 192 (Ctrl+plus/minus or Ctrl+wheel); at 144: tile 160x174, thumbnail 144x108 cover-cropped, rounded 8 px; name 2 lines, middle-ellipsis. Selected: `accent-soft` tile + 2 px `accent` thumbnail ring + check badge.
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

## Config (`## Config` grammar)

Block, keys and defaults: `phase1.md` `## Files`.

- Same file, path rules and syntax as the wm config (`## Config`: quoting, comments, nested blocks), read through `stilra-config`. `archiver` is quoted like `start`; `unrar` (fallback for RAR, see Archive extraction) is looked up on `PATH`, no setting. The app reads `files`, `theme`, panel font settings and the top-level `terminal`. Unknown keys or bad values: warning on stderr, default kept (as `panel`). Config change: re-read and redraw, no restart.
- Colors: shared theme tokens only, see Colors below. No `files`-only color keys.
- wm accepts the `files` block and skips its body, nested blocks included (no diagnostics); it does not start the app. Dock: `panel { dock = foot firefox files }`.
- State (not config): `$XDG_STATE_HOME/wm/files` holds window size, sidebar width, collapsed sections, per-folder view/sort overrides (512 folders, LRU). Bookmarks live in the GTK file (default) or `$XDG_STATE_HOME/wm/files-bookmarks`.

## Colors

Every color is a token of the shared `theme { }` block (see Panel in `docs/phase1.md`). The mockup defines its colors in `:root` with the same token names.

| Element | Token |
| --- | --- |
| Window background | `popover` (`glass` + blur when `translucent = yes`) |
| Window edge | `border` hairline, `highlight` inner top line, `shadow` drop shadow |
| Text: names, secondary (size, date, type), hints/placeholder | `text-1`, `text-2`, `text-3` |
| Icons, type glyphs | `text-2`; folder glyph and sidebar current icon `accent-text`; glyph tile `card` |
| Sidebar current location | `accent-soft` fill |
| List rows: hover | `hover` |
| List rows: selected | `accent-soft`; keyboard focus ring `focus` |
| Column header text, sort arrow | `text-3`, `text-2` |
| Separators (header, sidebar edge, menu rules) | `separator` |
| Segmented view toggle, filter field, rename field | `toggle-off` track; active segment `accent-soft` + `accent-text`; rename ring `focus` |
| Grid tile selected | `accent-soft` tile, `accent` thumbnail ring, check badge `accent` + `accent-ink` |
| Thumbnail border; placeholder while decoding | `border`; `card` |
| Usage bar track / fill / nearly full (≥ 90 %) | `slider-track` / `accent` / `danger`; free value in the warning state `danger` |
| Footer progress pill | pill `accent-soft` + `accent-text`; track `slider-track`, fill `accent`; paused (conflict) hatch `accent` / `accent-soft` |
| Context menu | `popover`, `border`, `highlight`, `shadow`; item text `text-1`, disabled `text-3`; hover/keyboard item `accent` + `accent-ink` |
| Tooltips, hints | `popover`, `border`; text `text-2`, emphasis `text-1`; toasts: success `success`, error `danger` |
| Dialogs, sheets | `popover`; scrim `shadow`; cards `card` + `border`; checkbox `accent` + `accent-ink`; default button `accent` + `accent-ink`; other buttons `card` + `border`; NEWER tag `accent-soft` + `accent-text` |
| Drag insertion line, drop target | `accent` |

## Architecture

New component group `packages/apps/files/` (own process, talks to wm only over Wayland):

| Crate | Kind | Holds |
| --- | --- | --- |
| `files/files` | bin `files` | Wayland client, event loop, views, menus, dialogs, input, config reload, FileManager1 server |
| `files/files-core` | lib `files-core` | pure model, no I/O: entry table, natural sort, filter, selection, history, undo log, bookmarks file format, user-dirs parse, mountinfo parse, trashinfo format, conflict naming |
| `files/files-ops` | lib `files-ops` | workers and jobs: listing, stat batches, statvfs, MIME/apps load, thumbnails, copy/move/trash/delete, extract, busy-process scan; job queues + completion eventfd |
| `libs/platform/keymap` | lib `stilra-keymap` | XKB v1 text keymap parser for clients: keycode → keysym → UTF-8, modifier levels, repeat |
| `libs/services/config` | lib `stilra-config` | reader for the documented `## Config` syntax (quoting, comments, nested blocks, diagnostics) and `theme` tokens; replaces the ad-hoc reader in `panel` |

Reuses: `stilra-raster` (shapes, icons), `stilra-font` (text), `stilra-image` (PNG/JPEG/PPM decode, scaling, EXIF orientation), `stilra-dbus` (UDisks2 on the system bus, FileManager1 on the session bus), `stilra-sys` (epoll, eventfd, timers, inotify, signals; new statvfs and `renameat2(RENAME_NOREPLACE)`). Deps stay workspace + `wayland-*`; archives go through the external `bsdtar` program (runtime tool, not a crate). wm-core keeps its own parser (libraries depend on nothing); `stilra-config` is flow-tested against the same config fixtures.

Threads:
- Main thread: one epoll loop (Wayland fd, inotify fd, mountinfo fd, D-Bus fds, completion eventfd, signalfd, timerfd). File I/O only for config (start and change), fonts at start and procfs reads (mountinfo, which never block); everything else, including the archiver lookup, runs on a lane.
- Loader lane: listing, stat batches, statvfs, thumbnails, MIME/apps, properties sums. Priority: visible listing > visible thumbnails > metadata/statvfs > prefetch.
- Operations lane: copy, move, trash, delete, fsync, and the archiver child (extract, compress: spawned, `-v` output read from a pipe, waited on by this lane). Kept separate so a slow USB write never delays a listing.
- A loader job blocked > 300 ms on one filesystem (sleeping disk, NFS) moves that filesystem's pending jobs to a lane of its own (max 2 extra, exit when drained); the folder shows "Waiting for disk…".
- `stilra-image` spawns its own scoped threads per call today (scale: up to 8 when output ≥ 1 MPx; JPEG packing: up to 4 at ≥ 4 MPx). S6 adds a worker-count parameter; thumbnails pass 1. Lanes: `decisions/0005-files-worker-lanes.md` (ADR 0002 covers compositor pixel threads only).

## Data sources (in-house only)

- Listing: `std::fs::read_dir` (getdents64), `DirEntry::file_type` from `d_type` (no stat). `symlink_metadata` (statx) per entry in batches on the loader. Hidden = leading dot.
- Changes: `inotify` on the shown folder (`IN_CREATE|IN_DELETE|IN_MOVED_FROM|IN_MOVED_TO|IN_CLOSE_WRITE|IN_ATTRIB|IN_DELETE_SELF|IN_MOVE_SELF`), events coalesced to one model update per frame. `IN_Q_OVERFLOW` → re-list. One watch per window; Trash `files/` watched for its count.
- User dirs: `$XDG_CONFIG_HOME/user-dirs.dirs` (`XDG_*_DIR="$HOME/…"`), defaults when absent.
- Mounts: `/proc/self/mountinfo` parsed at start (main thread, procfs never blocks); re-read on `EPOLLPRI` from the open fd (kernel signals mount table changes; no polling). Kept: sources under `/dev/` (not `loop` unless under `/run/media`), plus mounts under `/run/media/$USER`, `/media`, `/mnt`. Filesystems collapse by `major:minor` (btrfs subvolumes `/`, `/home`, `/nix` → one); hidden: `devices.hide`, pseudo filesystems, `/boot`, `/efi`.
- Drives: each filesystem's block device maps to its disk via `/sys/class/block/<part>/..` (partition → parent; device-mapper/LUKS via `/sys/class/block/dm-N/slaves/`), or UDisks2 `Block.Drive`. One row per disk; mount point for Open = largest mounted filesystem. Name: label of that filesystem from `/dev/disk/by-label/*` (`read_link`), else UDisks2 `Drive.Model`, else "System" when it holds `/`. Removable: `/sys/class/block/<disk>/removable` or UDisks2 `Drive.Removable`; model from `/sys/class/block/<disk>/device/model`.
- Free space: `statvfs(mount point)` via new `stilra-sys::fs::statvfs` (safe wrapper): free `f_bavail * f_frsize`, total `f_blocks * f_frsize`, summed per drive. Runs as a loader job (never on the main loop; a hung network mount blocks only its lane). Triggered on: first frame done, mountinfo change, navigation into the filesystem, completion of an operation touching it, coalesced inotify writes in the shown folder (at most once per second, deadline armed only while events arrive), keyboard focus gain. No periodic timer.
- Unmounted drives, mount/unmount/eject: UDisks2 over `stilra-dbus` (system bus, async on epoll) after the first frame: `ObjectManager.GetManagedObjects` once; then `AddMatch` rules with `sender=org.freedesktop.UDisks2,path_namespace=/org/freedesktop/UDisks2` for `InterfacesAdded`/`InterfacesRemoved` and for `PropertiesChanged` with `arg0` = `org.freedesktop.UDisks2.Filesystem`, `.Block`, `.Drive` only (not `Drive.Ata`, `Drive.Nvme`, `Job`, which refresh on timers). Calls: `Filesystem.Mount/Unmount`, `Drive.PowerOff`; polkit prompts come from the user's agent. UDisks2 absent: Devices shows mounted drives only; Unmount/Eject hidden.
- Trash (freedesktop Trash spec): home filesystem → `$XDG_DATA_HOME/Trash`. Other filesystem → `$topdir/.Trash/$uid` if `$topdir/.Trash` exists, has the sticky bit and is not a symlink; else `$topdir/.Trash-$uid` (mode 0700). Steps: create `info/<name>.trashinfo` with `create_new` (suffix on exists), then `rename(2)` into `files/<name>`; on rename failure unlink the info file. `Path=` relative to `$topdir` for topdir trashes, absolute for home. Never copies across filesystems into home Trash. uid from the `Uid:` line of `/proc/self/status`.
- Copy: `std::io::copy` on `File::take(chunk)` per chunk (kernel `copy_file_range`, reflink on btrfs/xfs): 8 MiB chunks, 1 MiB on removable targets; progress per chunk; `fsync` at the end on removable targets; mode and mtime preserved (`File::set_times`).
- MIME and apps: extension globs from `$XDG_DATA_DIRS/mime/globs2` plus magic for PNG/JPEG/ZIP/PDF/ELF; apps from `$XDG_DATA_DIRS/applications/*.desktop` and `mimeapps.list`. Loader job prefetched once idle after the first frame; refreshed when those directories' mtimes change (stat checked on the loader at menu open).
- Terminal: command from `files.terminal`, else wm's resolution order (`WM_TERMINAL`, config `terminal`, `foot`). Spawned with `std::process::Command::current_dir(path)`, `PWD` set to the path, stdin/stdout null, `process_group(0)`; reaped via `SIGCHLD` signalfd. No per-terminal flags: common terminals start in the inherited cwd.
- Clipboard and drag to other apps: `wl_data_device` with `text/uri-list` and `x-special/gnome-copied-files` (cut vs copy). Needs wm to forward those MIME types (today text only) and to support drag-and-drop: wm-side slice (S15).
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
- Formats: PNG, JPEG, PPM at S9. S17 adds, in-house, one decoder per format: WebP (lossy, lossless, alpha), GIF (first frame with transparency), BMP (1/4/8/16/24/32 bits, RLE4/8, bitfields), ICO (largest supported entry with bit depth as tie-breaker, DIB or PNG), TIFF (baseline), SVG (static; basic shapes, paths, gradients), AVIF (later slice, larger decoder). HEIC not supported: the HEVC decoder is too large for in-house. Unsupported or undecodable files keep the type glyph. Decode runs on the loader lane, never the UI loop; results cached on disk (see below). All decoders live in `libs/toolkit/image` and share its scaling, EXIF and premultiply code.

## Performance design

Checklist (`docs/performance.md`):
- Data flow: directory: getdents → entry table (name arena + 40-byte records) → visible rows drawn into the shm buffer. JPEG thumbnail: file bytes → DCT-scaled decode → box scale → premultiplied tile → blit (file buffer + 2 pixel buffers, all ≤ 1/16 of full size at 1/8 DCT). PNG: file bytes → full decode → scaled tile (3 buffers, one full size). Cached tile: 1 read + blit. Archives: bsdtar reads and writes the files itself; the app reads only its listing and `-v` lines through one reused 64 KiB pipe buffer, zero copies of archive data.
- Ownership: lanes own file I/O and job state; main owns the model; results cross once via a bounded channel + eventfd. Drive free-space values live in the device table only; footer reads them.
- Change rate: per frame only hover/selection/scroll rows change; per event one entry insert/remove/update (binary search in the sorted index). Theme, fonts, icons rasterized once per scale.
- Skipping: draw only rows in the viewport; hidden windows (no frame callback) draw nothing; out-of-view thumbnails cancelled; inotify updates coalesced per frame.
- Scroll: copying the list region between alternating buffers dominates at 5120x1440 (≈ 4880x1320x4 = 25.8 MB, ≈ 1.5 ms per 4d0bdd4 aligned copy, destination aligned like the source). S7 measures copy vs exposed-band-only redraw into a reused buffer vs `wp_viewport` over a taller list buffer, keeps the fastest and records it in `docs/performance.md`. Compositor upload of damaged rows is wm's cost, measured in the same bench.
- Memory: entry 40 B + name bytes (10k ≈ 0.4 MB + names). Name arena compacted (rebuilt from live entries) when dead bytes exceed live bytes or 1 MiB; a re-list resets it. Two window buffers (1240x780: 7.7 MB; 5120x1440 maximized: 59 MB), second buffer dropped after 1 s idle once released. Tile LRU ≤ 64 MiB (working-set sized). Archive job in the app: 64 KiB pipe buffer + listing (16 B per entry + name bytes), freed when the job ends; bsdtar's peak RSS reported separately. Loader transients (freed after each job): JPEG with DCT ≤ file + 2 × full/64 pixels; PNG ≤ file + full ARGB (50 MP cap → ≤ 200 MB, reported separately).
- Wakeups: idle 0. Wake sources: Wayland fd, inotify (shown folder, Trash, config), mountinfo `EPOLLPRI`, D-Bus system (filtered UDisks2 signals only) and session (FileManager1 calls), completion eventfd, signalfd (SIGCHLD, SIGTERM). Archiver output wakes the operations lane, not the main loop; progress reaches the main loop at most once per frame. Timers armed only while needed: key repeat (key held), drag hover-open (700 ms), tooltip (600 ms), free-space coalescing, slow-disk notice (300 ms), second-buffer release.
- Startup order: first frame waits only for config, keymap, fonts, user-dirs, mountinfo parse and the start folder listing; statvfs, UDisks2, MIME/apps and thumbnails follow.
- Future paths: views draw into a `&mut [u32]` target; the Wayland buffer kind (shm now, dmabuf later) stays in the buffer module.

Targets (share = % of an 8.33 ms frame for per-frame ops):

| Op | 1920x1080 (window 1240x780) | 5120x1440 (maximized) | Share 1080p / 5120 |
| --- | --- | --- | --- |
| Cold start (exec → first frame, Home ≤ 200 entries, warm page cache) | ≤ 25 ms | ≤ 35 ms | – |
| Second window via FileManager1 | ≤ 8 ms | ≤ 12 ms | – |
| Navigate 10k entries: first frame with names | ≤ 12 ms | ≤ 14 ms | – |
| Same while a 1 GB copy or extract runs | ≤ 12 ms | ≤ 14 ms | – |
| 10k entries: all sizes/dates filled (warm) | ≤ 40 ms | ≤ 40 ms | – |
| Key/hover/selection → frame (damage only) | ≤ 0.3 ms CPU | ≤ 0.6 ms CPU | 4 % / 7 % |
| Scroll one notch in 10k list | ≤ 0.8 ms CPU | ≤ 2 ms CPU | 10 % / 24 % |
| Filter keystroke over 10k names | ≤ 1.5 ms | ≤ 1.5 ms | 18 % |
| Thumbnail, cache hit (read + blit) | ≤ 0.15 ms | ≤ 0.3 ms (2x tile) | – |
| Thumbnail miss, 24 MP JPEG, scale 1 (EXIF / DCT 1/8 / PNG-like full) | 2 / 25 / 110 ms on the loader, 0 on the UI loop | – | – |
| Thumbnail miss, 24 MP JPEG, scale 2 (DCT 1/4 / full) | – | 35 / 110 ms on the loader | – |
| Idle wakeups | 0/s | 0/s | – |
| PSS idle, Home, list, incl. buffers | ≤ 14 MB | ≤ 66 MB (≤ 7 MB excl. buffers) | – |
| PSS 10k folder, grid 192, scrolled, excl. loader transients | ≤ 40 MB | ≤ 130 MB (64 MiB tile cap) | – |
| Archiver spawn → first progress line | ≤ 5 ms | same | – |
| Extract / compress: app CPU while bsdtar runs; app memory | ≤ 2 % of bsdtar's CPU; ≤ 128 KiB + listing | same | – |
| Extract / compress throughput | bsdtar's (report MB/s per format, child peak RSS) | same | – |
| Binary size, stripped | ≤ panel binary | same | – |

Miss timings assume `stilra-image` with 1 worker; re-measure in S9.

## Safety and privacy

- No network. Thumbnail scope: see Thumbnails. Cache holds only downscaled pixels, user-only permissions.
- Extraction writes only beneath the destination (see Archive extraction). Copy/move of a folder into itself is refused.
- Permanent delete only by Shift+Del with confirm, or Empty Trash with confirm.

## Spec changes (contract slice)

- `phase1.md`: new `## Files` (process, config block, data sources, idle rule, keyboard summary, trace lines); `## Config` top level lists `files { }` (wm accepts and skips it).
- `architecture.md`: map entries for `files/*`, `libs/platform/keymap`, `libs/services/config` (planned).
- wm: `spawn <command>` keybind action; default `Mod+E = spawn files`.
- `decisions/0005-files-worker-lanes.md`: lanes in the files process.
- `roadmap.md`: Files under features.

## Test strategy

Flows only: headless wm, `files` as client, private `$HOME` and `$XDG_*` per test. `WM_FILES_TRACE=1` makes the app print trace lines on stderr (pattern of the panel's `WM_PANEL_MEASURE`), including `files-idle timers=0` each time the loop blocks with no timer armed.
- `files_start_home`: first frame dump shows sidebar + list; `files-ready`.
- `files_list_10k`: flow creates 10k files, navigates, waits for `files-listed n=10000`, frame dump of the first rows; creates/deletes one file, asserts one update.
- `files-list-during-copy`: holds a copy at the source open with a file lease, navigates, and asserts `files-listed` arrives before `files-op-done`. The benchmark measures the same navigation during a 1 GiB transfer.
- `files-cut-paste`, `files-copy-paste`, `files-paste-across-windows`, `files-paste-replace-undo`: internal clipboard, cut cancellation, Keep both, Replace, and copy and move undo/redo.
- `files-edit-trash-delete`: inline names, Trash records and undo; permanent delete confirmation defaults to Cancel.
- `files_bookmark_drag`: drags a folder to the sidebar, asserts the GTK bookmarks file; rename and reorder by keyboard.
- Archive fixtures are small and generated inside each private flow. bsdtar comes from the devshell (`libarchive`); flows that need it print `skip: bsdtar not on PATH (devshell package libarchive)` and pass when it is absent.
- `files-extract-conflict`: merge a top folder, keep both colliding files, skip an escaping symlink and undo the published file. `files-extract-guard` refuses a traversal path at listing.
- `files-extract-cancel`: a fixture archiver pauses after writing a partial entry. Navigate to another folder, cancel from the sheet and check child reaping and staging cleanup.
- `files-rar-fallback`: `archiver` exits 1 and a fixture `unrar` on `PATH` validates the fallback flags and publishes its output.
- `files-compress`: Compress… to each format and list the result with `bsdtar -tf`. Checks symlinks, name conflicts, saved format and undo. `files-compress-cancel` holds the child at a pipe and checks that cancellation reaps it and removes the temporary archive.
- `just bench-files-compress`: one 64 MiB input per format on a private headless session. Reports input MB/s, app CPU milliseconds and archiver peak RSS.
- `files-archiver-missing`: `archiver = /nonexistent`; archive menu items disabled with install guidance.
- Extraction smoke benchmark: `python3 scripts/bench/bench-files-extract .target/flow` after building the Files flows. One 64 MiB job per generated format, with navigation, app CPU/PSS and extractor peak RSS. The RAR fallback flow uses a stub.
- `files_terminal_here`: `terminal` set to a tiny test client that reports its cwd; asserts the path.
- `files-instance`: private FileManager1 bus, forwarded CLI, URI validation, item reveal, properties and opening another window after close.
- `files-activation`: private bus starts Files from the service entry, opens only the requested folder and exits on window close.
- `files_devices`: root filesystem row present, free text matches `statvfs`; UDisks2 behavior against an in-test D-Bus stub of `org.freedesktop.UDisks2`, which also emits a `Drive.Ata` `PropertiesChanged` that must not wake the app (no trace line).

## Implementation slices

Contract first; each slice own worktree and branch. Done (merged): S0. S7 creates the module split so later slices own disjoint paths: `app/{window,list,filter,pathbar,menu,input,theme}`, `app/sidebar/{places,bookmarks,devices}`, `app/{ops_ui,grid,open_with,properties,instance,clipboard}`, `ops/{lanes,listing,statvfs,fileops,thumb,extract,devices,apps}`. Shared files take one-line hooks only. Each slice that touches a latency/resource path adds its bench rows (`packages/tools/wm/wm-bench/`, `scripts/`).

| Slice | Paths | Depends on |
| --- | --- | --- |
| S0 contract: phase1 `## Files`, config grammar, architecture entries; wm-core accepts `files { }` and skips its body including nested blocks, flow proves no banner | `docs/`, `packages/compositor/wm/wm-core/src/config/parser*` | none |
| S1 `stilra-config` (documented syntax, nested blocks, diagnostics, theme tokens), panel switched over, no behavior change. Done (merged): shared syntax, diagnostics, config watch, panel migration and reusable theme reader in `stilra-ui::Look`. | `libs/services/config/`, `packages/shell/panel/panel/src/config/` | S0 |
| S2 `stilra-keymap`: XKB v1 text keymap → keysyms, UTF-8, levels, repeat. Done (merged): full slice. | `libs/platform/keymap/` | none |
| S3 `stilra-sys`: `statvfs`; inotify with names and multiple watches; `EPOLLPRI` interest; `renameat2(RENAME_NOREPLACE)` + `mkdirat`. Done (merged): priority interest, exclusive rename, multi-directory change flag. Added: named events, dynamic watch control, `statvfs` and `mkdirat`. | `libs/platform/sys/` | none |
| S5 `files-core` model. Added: listing and selection, sorting and filtering, history, undo, bookmarks and operation naming. | `packages/apps/files/files-core/`, `libs/platform/os/` | S0 |
| S6 `stilra-image`: JPEG DCT downscale, EXIF thumbnail + Model + DateTimeOriginal, worker-count parameter. Done (merged): JPEG decode and EXIF orientation. Added: reduced IDCT, borrowed EXIF metadata and thumbnail, and capped JPEG and render workers. | `libs/toolkit/image/` | none |
| S7 app skeleton: window, header, list, navigation, keyboard, filter, path bar, theme + live reload, loader + operations lanes, inotify, sidebar Places + Bookmarks (read-only) + Devices (mounted, statvfs via loader), Open in terminal, menu framework, module split; bench: start, navigate 10k, scroll, filter typing, idle, PSS. Added: standalone `files`, private headless flows and `just bench-files`. | `packages/apps/files/files/`, `packages/apps/files/files-ops/{lanes,listing,statvfs}`, bench | S1, S2, S3, S5 |
| S8 file operations: copy, move, trash, delete, rename, new folder, conflict dialog, footer queue, undo; bench: navigate during copy | `app/ops_ui*`, `ops/fileops*`, bench | S7 |
| S9 grid view, thumbnail pipeline (lanes, disk index, LRU, cancel) for PNG + JPEG; bench: thumbnail fill cold/warm | `app/grid*`, `ops/thumb*`, bench | S7, S6 |
| S17 thumbnail decoders, one slice per format, each decodes into `stilra-image`'s pixel buffer and plugs into `ops/thumb*`: WebP (lossy + lossless + alpha), GIF (first frame), BMP + ICO, TIFF (baseline), SVG (static: basic shapes, paths, gradients), AVIF (last, larger decoder) | `libs/toolkit/image/` (one module per format) | S6, S9 |
| S10 extract via `bsdtar` subprocess (Archive extraction): magic sniff, listing, guards, temp folder + verify + move, unrar fallback, smart Extract here for all formats, Extract to folder… popover, progress sheet, cancel, conflicts via S8, archiver-missing state; bench: MB/s per format, app CPU and memory, child peak RSS, navigate during extract | `ops/extract*`, `ops/archiver*`, `app/ops_ui/extract*`, fixtures, bench | S3, S8 |
| S11 bookmarks editing: drag add, reorder, rename, remove, GTK file sync | `app/sidebar/bookmarks*` | S7 |
| S12 devices: drive grouping, UDisks2 unmounted rows, mount/unmount/eject, busy-process message | `app/sidebar/devices*`, `ops/devices*` | S7 |
| S13 Open with (MIME globs, .desktop, mimeapps) and Properties popover | `app/{open_with,properties}*`, `ops/apps*` | S7 |
| S14 FileManager1 + single instance, multiple windows | `app/instance*` | S7 |
| S15 clipboard and drag to other apps (`text/uri-list`); wm MIME forwarding + drag-and-drop | `app/clipboard*`; wm `handlers/selection/data_device.rs` (wm owner) | S8 |
| S16 panel dock default gains `files` | `packages/shell/panel/` config default | S7 |
| S22 compress via `bsdtar -a -c` subprocess: Compress… menu item, name + format dialog, temp name + rename, cancel, footer pill, `compress-format` and `compress-level` config, undo (removes the created archive); bench: MB/s per format, app CPU, child peak RSS | `app/ops_ui/compress*`, `ops/compress*`, bench | S8, S10 (`ops/archiver*`) |

Order: S0, S2, S3 → S1, S5, S6 → S7 → S8, S9, S11, S12, S13, S14, S16 (parallel, disjoint paths) → S10, S15 → S22, S17 → optimization agent. First usable: S7 (browse, terminal). Owner's list complete: S9 + S10 + S11 + S12 + S22.

## Open points

None.
