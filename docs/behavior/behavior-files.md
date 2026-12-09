# Files


## Launch and picker
- `Mod+E`, dock or `files [--config FILE] [path]`. Use `org.freedesktop.FileManager1` in Stilra, `org.stilra.Files` standalone. Forward later invocations to the owner; exit after last window. Without D-Bus, run independently.
- Native and portal pickers reuse folder navigation, views and thumbnails. Support single/multiple files, folders, filters and save filename; return no selection on cancel. Confirm replacing existing save targets; caller writes the file. Portal handles document access.

## Configuration and custom actions
Read shared `files`, theme, font and terminal settings; reload without restart. Invalid component settings warn and retain defaults.

```
files {
    view             = list      # list | grid
    sort             = name      # name | size | modified | type; " desc" reverses
    # details-widths = 320 72 96 48 # Name Size Modified Type, logical pixels; omitted uses automatic widths
    # sidebar-width  = 240        # logical pixels, 160 to 480; omitted uses 240
    # double-click   = 500        # milliseconds, 200 to 2000; omitted uses GTK gtk-double-click-time, else 500
    folders-first    = yes
    hidden           = no
    list-size        = 42        # Details zoom: 34 | 38 | 42 | 52
    grid-size        = 192       # Grid zoom: 96 | 144 | 192 | 224
    single-click     = no
    thumbnails       = local     # local | all | none
    thumbnail-max    = 64MB      # larger images keep the type glyph; videos ignore it (see Video thumbnails)
    thumbnail-pixels = 50MP
    thumbnail-cache  = 256MB     # disk cache cap, LRU
    terminal         = inherit   # inherit: wm terminal resolution; or a command line
    editor           = auto      # auto: installed TextEditor entries; or one desktop file ID such as code.desktop
    extract-here     = smart     # smart | flat
    compress-format  = zip       # zip | tar.gz | tar.xz | tar; successful choice written back
    compress-level {             # Normal level in the dialog; unset: bsdtar defaults. Fast=1, Best=9
        zip  = 6                 # 0..9
        gzip = 6                 # 1..9
        xz   = 6                 # 0..9
    }
    archiver         = bsdtar    # libarchive bsdtar: command name or path; the Nix package puts it on PATH
    bookmarks        = gtk       # gtk: $XDG_CONFIG_HOME/gtk-3.0/bookmarks | own: $XDG_STATE_HOME/wm/files-bookmarks
    translucent      = no
    devices {
        hide           = /boot /efi   # mount points or labels
        show-unmounted = yes          # needs UDisks2
    }
    keys {
        Ctrl+Alt+T = terminal
        Ctrl+D     = none             # remove a default binding
    }
    action open-code {             # custom menu action, listed by its ID in `menu`
        label   = Open in Code
        command = code --goto %f     # argv, no shell; %f path, %d folder, %n bare name (use -- before it), %% literal
    }
    menu {                           # optional; a list shows only these actions, in this order
        file       = open open-with edit open-code cut copy rename trash delete properties compress
        folder     = open terminal edit cut copy paste rename trash delete properties compress
        background = new-folder new-file paste terminal bookmark new-window hidden sort   # `none` hides every entry
    }
}
```

- Menus use built-in/custom action IDs; skip inapplicable entries, diagnose invalid IDs. Run custom argv in item folder. `editor = auto` prefers the text MIME default.

## Views and persistence
- Ctrl+1/2 or header toggles Details/Grid. Sort by configured column and direction; support back/forward history. Preserve view, sorting, hidden state and zoom across restarts. External hidden-file reveal stays local to the window.
- Show dates in local time; today uses `Today HH:MM`. Headers and cells share alignment; use tabular sizes and dates.

## Selection and view geometry
- Use shared selection/hover/press feedback and consistent spacing. Grid captions show two truncated lines; the focused item overlays its whole name, wrapped at the tile width, with the selection pill behind every line (eased with the selection transition, scrolled into view), and Rename edits that wrapped text in place with no input box; Details highlights full rows.
- Blank-space drag selects intersected items; Shift adds, Ctrl toggles. Release keeps selection, Escape/focus loss restores it. Drag selected items to transfer them.
- Measure recursive logical folder sizes async, visible first; never follow symlinks or other filesystems. Pending/failed sizes blank. Show listings immediately; preserve order until explicit resort. Reuse valid sizes, cancel stale work, retain old view until reload ready.

## Creation and resizing
- New folder (Ctrl+Shift+N) and New file use inline naming. Create exclusively; never overwrite. Escape cancels. Undo new file only while empty.
- Resize sidebar (160–480 logical px) and Details columns live; preserve sort order and preferred widths across narrow layouts and restarts. Picker shares these controls. Keep device capacity readable.

## Pointer activation and zoom
- Double-click uses compositor timestamps, configured interval or GTK default (500 ms fallback). Support single-click configuration and title-area maximize.
- Ctrl+scroll, Ctrl+=/-, Ctrl+0 adjust/reset view-specific zoom. Reuse previews while new sizes load; persist zoom independently for each view.

## Navigation and devices
- Breadcrumbs retain current name and collapse middle segments as needed. Ctrl+L edits path; Tab completes directories; Enter opens. Expand `~`, `~user` and supported HOME/XDG variables without shell execution; unknown expressions stay literal.
- List root and eligible mounted devices, excluding boot/EFI, loops and subtree bind mounts. Respect device visibility settings.
- Places, Bookmarks and Devices are collapsible. Ctrl+D and dragging a folder into Bookmarks (onto a row edge, the heading or the Devices heading to append) create bookmarks; the folder context menu has no Bookmark entry.

## Trash and drag operations
- Count supported Trash directories across mounted volumes. Empty and permanent deletion require one confirmation (Cancel focused first); show progress and errors, refresh count, remove matching trash records. Broken metadata must not prevent payload deletion.
- Trash, delete and empty-trash errors with EACCES/EPERM add "Delete with administrator rights" (Cancel focused first; Retry/Skip stay). Never automatic. Trash jobs say it deletes permanently, since root cannot write into the user's 0700 Trash. A second confirmation names the item count and says it cannot be undone. "Apply to all remaining permission errors" batches later EACCES/EPERM items into one `pkexec rm -rf --one-file-system --` call (one password prompt). A Trash folder with the wrong owner or mode shows an explanatory error and no elevation.
- `permissions::remove_elevated` reuses `change_owner` hardening (canonical `rm` directory, root-owned ancestors, stdin null), re-`lstat`s each path and refuses `/`, mount points and entries whose type or inode changed since the error. Exit 126 keeps the job in its error dialog; 127 or other failure reports an error and a later Cancel logs `status=error`. Elevated deletes also remove the user-owned `.trashinfo`, refresh the Trash count and never enter the undo stack.
- Transfer `text/uri-list` with drag artwork, count and action feedback. Outline accepting targets, hover folders to open and edges to scroll. Default move within volume, copy across volumes or from another client; Ctrl copies, Shift moves, Ctrl+Shift links within Files.

## Properties and permissions
- Alt+Enter opens one transient Properties dialog. Rename via name/F2; preserve extension selection, cancel with Escape. Show type, location, preview, timestamps, link target, logical/allocated sizes and cancellable recursive counts. Open containing folder without closing Properties.
- Change default app through MIME associations. Show searchable owner/group choices, mixed permission bits and explicit Apply; use polkit if needed. Support recursive edits and report errors.
- Show available media metadata and SHA-256/MD5 for regular files. Storage shows filesystem, mount, device and capacity. Hide irrelevant tabs.

## Application launching and menus
- Open MIME default, then parent MIME defaults (most specific first); otherwise chooser or supported archive extraction. Open With lists exact-type associations first and supports setting default.
- Launch executable/AppImage from its folder, granting owner execute permission to non-executable AppImages. Pass activation token when available; apps survive Files exit. Report launch errors.
- Shared menus support delayed submenu hover, pointer-aim tolerance, keyboard navigation and Escape/Left dismissal. Pointer-opened menus start without selected row.

## Program icons
- `.exe`/`.dll` show the icon embedded in the PE resources (lowest RT_GROUP_ICON; smallest image ≥ the tile, else the largest; PNG or DIB with AND mask), read in-process from the file without loading it, so `thumbnail-max` does not apply. Parsing is bounds-checked, fixed-depth (no recursion), capped (256 directory entries, 96 sections, 64 images, 1 MiB per image, 4 MiB read in total) and never panics; any failure keeps the type icon. Same scope rules and cache as image tiles.
- Type icons: Windows programs try `application-x-ms-dos-executable`, `application-x-msdownload`, `application-x-executable` (`.msi`: `application-x-msi` first) before the category Executable glyph, never a blank document. `.msi` has no embedded program icon and shows the type icon.

## Video thumbnails
- Files whose MIME type (shared MIME database) is `video/*` get a frame thumbnail from an external decoder; the Nix package puts `ffmpegthumbnailer` on the Files PATH and no in-process decoder exists. Lookup order: valid freedesktop shared cache entry (`~/.cache/thumbnails`, read-only; `Thumb::URI` and `Thumb::MTime` must match; never written) → Stilra cache → installed `*.thumbnailer` for the MIME type → `ffmpegthumbnailer` → `ffmpeg` (seek ~10%, via `ffprobe` duration when present).
- Size rule: `thumbnail-max` does not apply. Zero-length files and files modified in the last 2 s are skipped, each decoder gets 10 s (SIGTERM, then SIGKILL after 1 s), and its PNG is read only up to 32 MiB and `thumbnail-pixels`. A file that changes while decoding is discarded.
- `thumbnails` scope rules are unchanged: with `local`, network, FUSE and removable folders never spawn a decoder. Decoders run argv-only in their own process group at idle priority on a separate one-worker lane, so image tiles are never delayed; folder or view changes kill the running decoder.
- A video frame is drawn between film-strip bands at paint time, never baked into a cache: dark bands (the theme's `shadow` colour) down both sides, evenly spaced rounded sprocket holes that show the tile, the frame between them keeping its aspect ratio. Band width is 17% of the frame height and holes scale with it and the output scale. Small frames (list rows) keep the same bands scaled down: at least 3 physical px wide with 2-3 holes each; only a frame too short for one hole (under 6 physical px) is drawn plain. Photos, the drag icon and Properties header are unchanged.
- With no usable decoder the type icon stays; one warning is logged per cause and nothing is re-spawned.

## File icons
- Regular files show icon-theme art for their MIME type in the list, grid, picker, drag icon and Properties header. Type by file name only (shared `globs2`, plus a small known-name list such as `LICENSE`/`README` as text), resolved on a loader worker, never while painting and never from file contents. Directories, links and special files stay generic.
- Theme names follow `type-subtype`, the type's `<generic-icon>`, then `<top>-x-generic`; without art, built-in archive, video, audio, image, text or executable glyphs. Art arrives lazily (bounded cache), and tiles repaint when it does. `stilra_desktop::file_category(name)` gives the category from the name alone.
- Archive names (`.tar.gz`, `.zip`, …, any case) follow the extractor's suffix list; a bare suffix like `.zip` is not an archive.

## Footer
- The device label is right-aligned 14 px from the right edge (mirroring the status text's left inset), capped at 216 px with an ellipsis; the usage gauge sits a fixed gap before it and the status text yields, never negative width. Pickers draw their own footer without the device label.

## AppImage artwork
- Read embedded type 2 artwork without executing the app, from SquashFS (`unsquashfs`) or DwarFS (uruntime/sharun, `dwarfsextract`) payloads; both tools are on the Nix package PATH. Icon order: `.DirIcon` (archive symlinks followed up to 8 hops, absolute targets mean the archive root, never outside it), then the root `.desktop` `Icon=` name as a root, `usr/share/pixmaps` or `usr/share/icons/*/*/apps` PNG/SVG, then any such image (themed art nearest 128 px). Works for non-executable files, gzip/xz/zstd/lz4 SquashFS and runtimes with padding. Type 1 (ISO 9660) is unsupported. Respect thumbnail limits/cache; use the theme's generic executable icon when unavailable.
- Untrusted input: the archive is read through the open descriptor by a child with stdout bounded by the byte limit (listing 4 MiB, DwarFS tar stream 96 MiB, icon at most the thumbnail byte limit; oversize candidates are skipped unread) and a 20 s wall-clock kill; nothing from the archive is written to disk. A failure logs once per file at Info (`category=appimage`, path, reason: missing image magic, tool exit status and stderr line, no icon entry, over size limit, timeout).

## Trace events
`WM_FILES_TRACE=1` emits one event per stderr line.

| Line | When |
| --- | --- |
| `files-ready` | first frame presented |
| `files-trash label=Trash (<count>)` | sidebar places updated |
| `files-listed n=<entries>` | listing of the shown folder complete |
| `files-update n=<changes>` | coalesced inotify changes applied (at most one per frame) |
| `files-op-done kind=<copy\|move\|link\|trash\|empty-trash\|delete\|rename\|new-folder\|new-file\|undo\|redo\|extract\|compress> status=<ok\|error\|cancel>` | operation job finished |
| `files-archiver <ok\|missing>` | archiver looked up (loader lane) at start and on config change |
| `files-compress-dialog` | compress dialog (name, format, level, destination) opened |
| `files-menu-ready width=<w> height=<h> child=<bool> open=<label>` | context popup configured; `open` is the default-application row label, empty when none |
| `files-free mount=<path> free=<bytes>` | statvfs result applied |
| `files-thumbnail hit=<0\|1> ns=<duration>` | tile result applied, with elapsed loader time |
| `files-thumbnails-filled ns=<duration>` | visible thumbnail work complete and last damaged frame presented |
| `files-thumbnails-flushed` | loader finished the cache flush |
| `files-idle timers=<armed>` | main loop blocks |
