# Files

## Launch and picker

- `Mod+E`, dock or `files [--config FILE] [path]`. D-Bus: `org.freedesktop.FileManager1` in Stilra, `org.stilra.Files` standalone. Forward later launches to owner; exit after last window. Without D-Bus, independent instances.
- Native/portal pickers reuse navigation/views/thumbnails; single/multiple files, folders, filters, save filename. Cancel returns no selection; confirm replace. Caller writes; portal handles access. D-Bus activates `files-portal` separately. It keeps the bus connection and starts Files only for active picker requests.

## Configuration and custom actions

Reload shared files/theme/font/terminal live; warn and keep defaults for invalid component settings.

## Files view settings

Files block (defaults first):
- view=list|grid; sort=name|size|modified|type (+ " desc" reverses); folders-first=yes, hidden=no, single-click=no, translucent=no.
- details-widths: Name Size Modified Type, logical px (e.g. 320 72 96 48; omitted auto); sidebar-width=240 (160–480 logical px); double-click: 200–2000 ms (omitted GTK gtk-double-click-time or 500).
- list-size=42 (34/38/42/52); grid-size=192 (96/144/192/224).
- thumbnails=local|all|none; thumbnail-max=64MB (oversize image keeps type glyph; videos exempt); thumbnail-pixels=50MP; thumbnail-cache=256MB (disk LRU).
- terminal=inherit (wm resolution) or argv; editor=auto (text MIME default, installed TextEditor entries) or desktop ID; bookmarks=gtk ($XDG_CONFIG_HOME/gtk-3.0/bookmarks) or own ($XDG_STATE_HOME/wm/files-bookmarks).

## Files archive and device settings

- extract-here=smart|flat; compress-format=zip|tar.gz|tar.xz|tar (persist successful choice). compress-level { zip 0..9, gzip 1..9, xz 0..9 }: Normal per format (unset bsdtar defaults, e.g. 6); Fast=1, Best=9. archiver=bsdtar (command/path; Nix PATH).
- A RAR fallback that cannot report sizes asks for confirmation before extracting, including after a failed extraction. Discard partial files before asking.
- Before extraction, stop the listing helper at more than 100,000 archive members or 16 MiB of member names in total.
- Verify the selected archive’s identity before each extraction attempt. Listing and extraction helpers read the same open file through `/proc/self/fd/`. A replacement at the original name stays in place.
- Compress → .zip → Encrypt: matching password of 1–255 UTF-8 bytes protects nonempty file contents with AES-256; names/metadata remain visible. Folders/empty files may accompany regular files; reject links, special files, empty-only selections. Use a private input pipe and never save passwords. Pin bsdtar at build time in Nix. Else verify bsdtar in `/usr/bin`, `/usr/local/bin` or `/run/current-system/sw/bin`. Missing or untrusted helpers stop encryption. PATH and configured archivers apply only to unencrypted jobs. Requires AES-capable ZIP reader.
- `devices` block: `hide = /boot /efi` (mount points/labels); `show-unmounted = yes` needs UDisks2.

## Files keys and custom menus

Enter opens the selection; Alt+Up goes to the parent; Ctrl+L edits the path; Ctrl+H toggles hidden files; Ctrl+1 / Ctrl+2 selects Details / Grid.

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
- Keys override defaults; none removes. Custom argv, no shell; cwd item folder. %f path, %d folder, %n bare name (use -- before it), %% literal. Optional menu lists show only named built-in/custom IDs in order; none hides all. Skip inapplicable IDs, report invalid ones.

## Views and persistence

- Ctrl+1/2 or header toggles Details/Grid. Configured sort column/direction; back/forward history. Persist view/sort/hidden/zoom per view. External hidden-file reveal affects one window only.
- Local dates (`Today HH:MM`); align headers/cells, tabular sizes/dates.

## Selection and view geometry

- Shared selection/hover/press, consistent spacing. Grid: two truncated lines; focused name wraps fully at tile width, pill per line, ease/scroll into view. Rename wrapped text in place, no box; Details highlights full row.
- Drag empty space to select intersecting items; Shift adds, Ctrl toggles. Release keeps selection, Escape/focus loss restores. Drag selection to transfer.
- Compute recursive logical folder sizes async, visible first. Don't follow links/cross filesystems; blank pending/failed. List immediately, keep order until resort. Reuse sizes, cancel stale work, keep old view until reload ready.

## Creation and resizing

- New folder (Ctrl+Shift+N)/file: inline naming, exclusive create (no overwrite), Escape cancels. Undo new file only while empty.
- Live resize sidebar ([width limits](#files-view-settings))/Details columns. Keep sort/preferred widths across narrow layouts/restarts. Picker shares controls; device capacity readable.

## Pointer activation and zoom

- Double-click uses compositor timestamps and [configured interval](#files-view-settings). Single-click config; title-area maximize.
- Ctrl+scroll, Ctrl+=/-, Ctrl+0 adjust/reset zoom. Reuse previews while new sizes load.

## Navigation and devices

- Breadcrumbs keep current name, collapse middle as needed. Ctrl+L edit, Tab directory completion, Enter open. Expand `~`, `~user`, supported HOME/XDG variables without shell; unknown expressions literal.
- List root/eligible mounted devices, excluding boot/EFI, loops, subtree bind mounts. Respect device visibility.
- Collapse Places/Bookmarks/Devices. Bookmark with Ctrl+D or folder drag to Bookmarks row edge/heading or Devices heading (append). No Bookmark entry in folder context menu.

## Trash and drag operations

- Count supported Trash across mounted volumes. Empty/permanent delete: confirm once (Cancel focused), show progress/errors, update count/remove matching records. Broken metadata cannot block payload deletion.
- Trash/delete/empty-trash EACCES/EPERM offers "Delete with administrator rights"; Cancel focused, Retry/Skip remain. Never auto-elevate. Warn permanent delete (root cannot write user's 0700 Trash); second confirm names count, no undo. "Apply to all remaining permission errors" batches later permission errors into one `pkexec rm -rf --one-file-system --` (one password prompt). Wrong Trash owner/mode: explanatory error, no elevation.
- `permissions::remove_elevated` shares change_owner hardening (canonical rm directory, root-owned ancestors, stdin null); re-lstat, refuse /, mounts, changed type/inode. Exit 126 stays in error dialog; 127/other failure reports error, later Cancel logs status=error. Remove user .trashinfo, refresh count, never undo.
- Drag `text/uri-list` with artwork/count/action feedback. Outline accepting targets; hover folder to open, edges to scroll. Default move within volume, copy across volumes or from another client; Ctrl copies, Shift moves, Ctrl+Shift links within Files.

## Properties and permissions

- Alt+Enter: one transient Properties. Rename name/F2, preserve extension selection, Escape cancels. Type/location/preview/timestamps/link target/logical+allocated sizes/cancellable recursive counts. Open containing folder without closing dialog.
- MIME associations set default app. Searchable owner/group, mixed bits, explicit Apply, polkit if needed; recursive edits/errors.
- Regular files: available media metadata, SHA-256/MD5. Storage: filesystem/mount/device/capacity. Hide irrelevant tabs.

## Application launching and menus

- Open with MIME default → parent defaults (most specific first) → supported extraction or image viewer. Common documents/media: try first available exact association (added before advertised) with one standalone file/URI argument. Otherwise chooser. Never infer execution of scripts/programs or save inferred choice. Open With: exact MIME first, set default.
- Archive menu: Extract (`extract-here`) retains source. Extract and Trash Archive (`extract-trash`): same placement, Trash unchanged source only after complete extraction without skips/errors/cancellation. Undo restores both in one step. Shift+Enter (`extract-to`) chooses folder.
- Double-click or press Enter on a .desktop application to launch its Exec with no documents. Honor TryExec, Terminal and absolute Path. Launch installed entries in XDG applications directories and executable copies directly. Ask before running other copies. Hidden, invalid and unavailable entries follow the document path.
- Launch executable/AppImage in its folder; grant owner execute bit to non-executable AppImages. Activation token if available; survive Files exit; report errors.
- Shared menus: delayed submenu hover, pointer-aim tolerance, keyboard, Escape/Left dismissal. Pointer-opened menus start unselected.

## Program icons

- .exe/.dll: in-process PE icon, never load executable; lowest RT_GROUP_ICON, smallest image ≥ tile else largest, PNG/DIB+AND mask. No thumbnail-max limit; same image-tile scope/cache. Bounds-checked, fixed-depth; caps 256 directory entries, 96 sections, 64 images, 1 MiB/image, 4 MiB read. No panic; failure keeps type icon.
- Type icons: Windows programs try `application-x-ms-dos-executable`, `application-x-msdownload`, `application-x-executable` (`.msi`: `application-x-msi` first) before the category Executable glyph, never a blank document. `.msi` has no embedded program icon and shows the type icon.

## Video thumbnails

- video/* (shared MIME DB): external decoder only. Lookup freedesktop ~/.cache/thumbnails (read-only, matching Thumb::URI/Thumb::MTime) → Stilra cache → installed MIME *.thumbnailer → ffmpegthumbnailer (Nix PATH) → ffmpeg (seek ~10% using ffprobe duration if present).
- No thumbnail-max limit. Skip empty/<2 s old files; decoder timeout 10 s (SIGTERM, SIGKILL after 1 s); PNG ≤32 MiB and thumbnail-pixels. Pass the checked source to both probe and decoder through `/proc/self/fd/`. Discard results if the file or path identity changes.
- local excludes network/FUSE/removable decoders. Argv-only child, own process group, idle priority, separate one-worker lane (never delay image tiles); kill on folder/view change.
- Paint filmstrip, not cached: shadow-color side bands 17% frame height, evenly spaced rounded holes reveal tile; aspect-fit frame between bands. Holes scale with frame/output. List bands ≥3 physical px, 2–3 holes; plain only if <6 physical px tall. Photos/drag/Properties unchanged.
- No usable decoder: type icon, one warning/cause, no respawn.

## File icons

- .desktop applications use their own Icon name from the session theme (Papirus by default), falling back to the desktop ID then the file type. Installed entries may also specify absolute icon paths. Listing previews follow thumbnail scope and stay in memory. Previewing never runs the application.
- Regular-file MIME icon in list/grid/picker/drag/Properties. Infer by name (shared globs2 + known names, e.g. LICENSE/README as text), loader worker only, never contents/paint. Directory/link/special icons generic.
- Theme names: `type-subtype` → type's `<generic-icon>` → `<top>-x-generic` → fallback built-in archive/video/audio/image/text/executable glyphs. Lazy art loading, bounded cache, repaint tiles on arrival. `stilra_desktop::file_category(name)` returns category from name alone.
- Archive names follow extractor suffixes (`.tar.gz`, `.zip`, …, any case); bare suffix `.zip` is not an archive.

## Footer

- Device label right inset 14 px (matches status left), full scaled width unless space runs out. Fixed gauge-label gap; status yields, never negative width. No picker device label.

## AppImage artwork

- Type 2 AppImage artwork without execution: SquashFS (unsquashfs) or DwarFS (uruntime/sharun, dwarfsextract), both Nix PATH. Order .DirIcon (≤8 archive symlink hops, absolute = archive root, no escape) → root .desktop `Icon=` name as PNG/SVG in root, `usr/share/pixmaps` or `usr/share/icons/*/*/apps` → any such image (themed nearest 128 px). Supports non-executable files, gzip/xz/zstd/lz4 SquashFS, padded runtimes; no type 1 ISO 9660. Honor thumbnail limits/cache; generic executable fallback.
- Untrusted archive: child reads open fd; bounded stdout (listing 4 MiB, DwarFS tar 96 MiB, icon thumbnail byte limit; skip oversize unread), 20 s wall kill, no disk extraction. Log once/file Info category=appimage, path, reason (missing magic, exit/stderr, absent icon, limit, timeout).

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
