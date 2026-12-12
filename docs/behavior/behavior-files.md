# Files

## Launch and picker
- `Mod+E`, dock or `files [--config FILE] [path]`. Use `org.freedesktop.FileManager1` in Stilra, `org.stilra.Files` standalone. Forward later launches to owner; exit after last window. No D-Bus: independent.
- Native/portal pickers reuse navigation/views/thumbnails. Single/multiple files, folders, filters, save filename. Cancel returns no selection; confirm replace. Caller writes; portal handles access.

## Configuration and custom actions
Reload shared files/theme/font/terminal live. Invalid component settings: warn, keep defaults.

## Files view settings
Files block (defaults first):
- view=list|grid; sort=name|size|modified|type (+ " desc" reverses); folders-first=yes, hidden=no, single-click=no, translucent=no.
- details-widths: Name Size Modified Type, logical px (e.g. 320 72 96 48); omitted auto. sidebar-width=240 (160–480 logical px); double-click: 200–2000 ms, omitted GTK gtk-double-click-time or 500.
- list-size=42 (34/38/42/52); grid-size=192 (96/144/192/224).
- thumbnails=local|all|none; thumbnail-max=64MB (oversize image keeps type glyph; videos exempt); thumbnail-pixels=50MP; thumbnail-cache=256MB (disk LRU).
- terminal=inherit (wm resolution) or argv; editor=auto (text MIME default, installed TextEditor entries) or desktop ID; bookmarks=gtk ($XDG_CONFIG_HOME/gtk-3.0/bookmarks) or own ($XDG_STATE_HOME/wm/files-bookmarks).

## Files archive and device settings
- extract-here=smart|flat; compress-format=zip|tar.gz|tar.xz|tar (persist successful choice). compress-level { zip 0..9, gzip 1..9, xz 0..9 }, Normal per format (unset bsdtar defaults, e.g. 6); Fast=1, Best=9. archiver=bsdtar (command/path; Nix PATH).
- Compress offers `Encrypt` for .zip archives. A matching password of 1–255 UTF-8 bytes protects nonempty file contents with AES-256. Names and metadata remain visible. Folders and empty files may accompany regular files, but links, special files and empty-only selections are rejected. Encrypted jobs use system bsdtar over a private input pipe, bypass custom archiver commands, and never save the password. Open the result with an AES-capable ZIP reader.
- `devices` block: `hide = /boot /efi` (mount points/labels); `show-unmounted = yes` needs UDisks2.

## Files keys and custom menus
```
files {
    keys {
        Ctrl+Alt+T = terminal
        Ctrl+D = none
    }
    action open-code {
        label = Open in Code
        command = code --goto %f
    }
    menu {
        file = open open-with edit open-code cut copy rename trash delete properties compress
        folder = open terminal edit cut copy paste rename trash delete properties compress
        background = new-folder new-file paste terminal bookmark new-window hidden sort
    }
}
```
- Keys override defaults; none removes. Custom argv, no shell; cwd item folder. %f path, %d folder, %n bare name (use -- before it), %% literal. Optional menu lists show only named built-in/custom IDs in order; none hides all. Skip inapplicable, report invalid IDs.

## Views and persistence
- Ctrl+1/2 or header toggles Details/Grid. Configured sort column/direction; back/forward history. Persist view/sort/hidden/zoom. External hidden-file reveal affects one window only.
- Local dates (`Today HH:MM`); align headers/cells, tabular sizes/dates.

## Selection and view geometry
- Shared selection/hover/press, consistent spacing. Grid: two truncated lines; focused name wraps fully at tile width, pill per line, ease/scroll into view. Rename wrapped text in place, no box; Details highlights full row.
- Drag empty space to select intersecting items; Shift adds, Ctrl toggles. Release keeps selection, Escape/focus loss restores. Drag selected items to transfer.
- Compute recursive logical folder sizes async, visible first. Don't follow links/cross filesystems; blank pending/failed. List immediately, order until resort. Reuse sizes, cancel stale work, keep old view until reload ready.

## Creation and resizing
- New folder (Ctrl+Shift+N)/file: inline naming, exclusive create (no overwrite), Escape cancels. Undo new file only while empty.
- Live resize sidebar (160–480 logical px)/Details columns. Keep sort/preferred widths across narrow layouts/restarts. Picker shares controls; device capacity readable.

## Pointer activation and zoom
- Double-click: compositor timestamps, config interval or GTK default (fallback 500 ms). Single-click config, title-area maximize.
- Ctrl+scroll, Ctrl+=/-, Ctrl+0 adjust/reset zoom. Reuse previews while new sizes load; persist zoom per view.

## Navigation and devices
- Breadcrumbs keep current name, collapse middle if needed. Ctrl+L edit, Tab directory completion, Enter open. Expand `~`, `~user`, supported HOME/XDG variables without shell; unknown expressions literal.
- List root/eligible mounted devices, excluding boot/EFI, loops, subtree bind mounts. Respect device visibility.
- Collapse Places/Bookmarks/Devices. Bookmark with Ctrl+D or folder drag to Bookmarks row edge/heading or Devices heading (append). No Bookmark entry in folder context menu.

## Trash and drag operations
- Count supported Trash across mounted volumes. Empty/permanent delete: confirm once (Cancel focused), show progress/errors, update count/remove matching records. Broken metadata cannot block payload deletion.
- Trash/delete/empty-trash EACCES/EPERM offers "Delete with administrator rights"; Cancel focused, Retry/Skip remain. Never auto-elevate. Warn permanent delete (root cannot write user's 0700 Trash); second confirm names count, no undo. "Apply to all remaining permission errors" batches later permission errors into one `pkexec rm -rf --one-file-system --` (one password prompt). Wrong Trash owner/mode: explanatory error, no elevation.
- `permissions::remove_elevated` shares change_owner hardening (canonical rm directory, root-owned ancestors, stdin null); re-lstat, refuse /, mounts, changed type/inode. Exit 126 stays in error dialog; 127/other failure reports error, later Cancel logs status=error. Remove user .trashinfo, refresh count, never undo.
- Drag `text/uri-list` with artwork/count/action feedback. Outline accepting targets; hover folder to open, edges to scroll. Default move within volume, copy across volumes or from another client; Ctrl copies, Shift moves, Ctrl+Shift links within Files.

## Properties and permissions
- Alt+Enter: one transient Properties. Rename name/F2, preserve extension selection, Escape cancels. Type/location/preview/timestamps/link target/logical+allocated sizes/cancellable recursive counts. Open containing folder, keep dialog.
- MIME associations set default app. Searchable owner/group, mixed bits, explicit Apply, polkit if needed; recursive edits/errors.
- Regular files: available media metadata, SHA-256/MD5. Storage: filesystem/mount/device/capacity. Hide irrelevant tabs.

## Application launching and menus
- Open with the MIME default, then parent defaults (most specific first), then supported extraction or the image viewer. For common documents and media, try the first available exact association (added before advertised) with one standalone file or URI argument. Otherwise show the chooser. Never infer execution of scripts or programs, or save an inferred choice. Open With: exact MIME first, set default.
- Archive menu: Extract (`extract-here`) keeps the source. Extract and Trash Archive (`extract-trash`) uses the same placement and moves the unchanged source to Trash only after complete extraction without skips, errors or cancellation. Undo restores both in one step. Shift+Enter (`extract-to`) still chooses a folder.
- Launch executable/AppImage in its folder; grant owner execute bit to non-executable AppImages. Activation token if available; survive Files exit; report errors.
- Shared menus: delayed submenu hover, pointer-aim tolerance, keyboard, Escape/Left dismissal. Pointer-opened menus start unselected.

## Program icons
- .exe/.dll: in-process PE icon, never load executable; lowest RT_GROUP_ICON, smallest image ≥ tile else largest, PNG/DIB+AND mask. No thumbnail-max limit; same image-tile scope/cache. Bounds-checked, fixed-depth; caps 256 directory entries, 96 sections, 64 images, 1 MiB/image, 4 MiB read. No panic; failure keeps type icon.
- Type icons: Windows programs try `application-x-ms-dos-executable`, `application-x-msdownload`, `application-x-executable` (`.msi`: `application-x-msi` first) before the category Executable glyph, never a blank document. `.msi` has no embedded program icon and shows the type icon.

## Video thumbnails
- video/* (shared MIME DB): external decoder only. Lookup freedesktop ~/.cache/thumbnails (read-only, matching Thumb::URI/Thumb::MTime) → Stilra cache → installed MIME *.thumbnailer → ffmpegthumbnailer (Nix PATH) → ffmpeg (seek ~10% using ffprobe duration if present).
- No thumbnail-max limit. Skip empty/<2 s old files; decoder timeout 10 s (SIGTERM, SIGKILL after 1 s); PNG ≤32 MiB and thumbnail-pixels. Discard changed file.
- local excludes network/FUSE/removable decoders. Argv-only child, own process group, idle priority, separate one-worker lane (never delay image tiles); kill on folder/view change.
- Paint filmstrip, not cached: shadow-color side bands 17% frame height, evenly spaced rounded holes reveal tile; aspect-fit frame between bands. Holes scale with frame/output. List bands ≥3 physical px, 2–3 holes; plain only if <6 physical px tall. Photos/drag/Properties unchanged.
- No usable decoder: type icon, one warning/cause, no respawn.

## File icons
- Regular-file MIME icon in list/grid/picker/drag/Properties. Infer by name (shared globs2 + known names e.g. LICENSE/README as text), loader worker only, never contents/paint. Directory/link/special icons generic.
- Theme names follow `type-subtype`, the type's `<generic-icon>`, then `<top>-x-generic`; without art, built-in archive, video, audio, image, text or executable glyphs. Load art lazily with bounded cache; repaint tiles on arrival. `stilra_desktop::file_category(name)` gives the category from the name alone.
- Archive names follow extractor suffixes (`.tar.gz`, `.zip`, …, any case); bare suffix `.zip` is not an archive.

## Footer
- Device label right inset 14 px (matches status left), full scaled width unless space runs out. Fixed gauge-label gap; status yields, never negative width. No picker device label.

## AppImage artwork
- Type 2 AppImage artwork without execution: SquashFS (unsquashfs) or DwarFS (uruntime/sharun, dwarfsextract), both Nix PATH. Order .DirIcon (≤8 archive symlink hops, absolute = archive root, no escape) → root .desktop `Icon=` name as PNG/SVG in root, `usr/share/pixmaps` or `usr/share/icons/*/*/apps` → any such image (themed nearest 128 px). Supports non-executable files, gzip/xz/zstd/lz4 SquashFS, padded runtimes; no type 1 ISO 9660. Honor thumbnail limits/cache; generic executable fallback.
- Untrusted archive: child reads open fd, bounded stdout (listing 4 MiB, DwarFS tar 96 MiB, icon thumbnail byte limit; skip oversize unread), 20 s wall kill, no extraction to disk. Log once/file Info category=appimage, path, reason (missing magic, exit/stderr, absent icon, limit, timeout).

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
