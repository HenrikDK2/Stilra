# Files


## Launch and picker
- `Mod+E`, dock or `files [--config FILE] [path]`. Use `org.freedesktop.FileManager1` in Stilra, `org.stilra.Files` standalone. Forward later invocations to the owner; exit after last window. Without D-Bus, run independently.
- Native and portal pickers reuse folder navigation, views and thumbnails. Support single/multiple files, folders, filters and save filename; return no selection on cancel. Confirm replacing existing save targets; caller writes the file. Portal handles document access.

## Configuration and custom actions
Read shared files, theme, font and terminal settings; reload live. Invalid component settings warn and retain defaults.

## Files view settings
In the files block (defaults first):
- view=list|grid; sort=name|size|modified|type (+ " desc" reverses); folders-first=yes, hidden=no, single-click=no, translucent=no.
- details-widths: Name Size Modified Type, logical px (e.g. 320 72 96 48); omitted auto. sidebar-width=240 (160–480 logical px); double-click: 200–2000 ms, omitted GTK gtk-double-click-time or 500.
- list-size=42 (34/38/42/52); grid-size=192 (96/144/192/224).
- thumbnails=local|all|none; thumbnail-max=64MB (oversize image keeps type glyph; videos exempt); thumbnail-pixels=50MP; thumbnail-cache=256MB (disk LRU).
- terminal=inherit (wm resolution) or argv; editor=auto (text MIME default, installed TextEditor entries) or desktop ID; bookmarks=gtk ($XDG_CONFIG_HOME/gtk-3.0/bookmarks) or own ($XDG_STATE_HOME/wm/files-bookmarks).

## Files archive and device settings
- extract-here=smart|flat; compress-format=zip|tar.gz|tar.xz|tar (persist successful choice). compress-level { zip 0..9, gzip 1..9, xz 0..9 }, Normal per format (unset bsdtar defaults, e.g. 6); Fast=1, Best=9. archiver=bsdtar (command/path; Nix PATH).
- devices { hide = /boot /efi; show-unmounted = yes }: hide by mount point/label; unmounted needs UDisks2. Use native one-setting-per-line grammar.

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
- Keys override defaults; none removes. Custom command is argv (no shell), cwd item folder: %f path, %d folder, %n bare name (use -- before it), %% literal. Optional menu lists show only named built-in/custom IDs in order; none hides all. Skip inapplicable entries, diagnose invalid IDs.

## Views and persistence
- Ctrl+1/2 or header toggles Details/Grid. Sort by configured column and direction; support back/forward history. Preserve view, sorting, hidden state and zoom across restarts. External hidden-file reveal stays local to the window.
- Show dates in local time; today uses `Today HH:MM`. Headers and cells share alignment; use tabular sizes and dates.

## Selection and view geometry
- Shared selection/hover/press feedback, consistent spacing. Grid: two truncated caption lines; focused item overlays full wrapped name at tile width with selection pill behind each line, eased/scrolled into view. Rename edits wrapped text in place, no box; Details highlights full rows.
- Blank-space drag selects intersected items; Shift adds, Ctrl toggles. Release keeps selection, Escape/focus loss restores it. Drag selected items to transfer them.
- Recursive logical folder sizes async, visible first; never follow links or cross filesystems. Pending/failed blank. List immediately, keep order until resort; reuse sizes, cancel stale work, retain old view until reload ready.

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
- Trash/delete/empty-trash EACCES/EPERM offers "Delete with administrator rights"; Cancel focused, Retry/Skip remain. Never automatic. Trash warns permanent deletion (root cannot write user's 0700 Trash); second confirmation names count, no undo. "Apply to all remaining permission errors" batches later permission errors into one `pkexec rm -rf --one-file-system --` (one password prompt). Wrong Trash owner/mode: explanatory error, no elevation.
- `permissions::remove_elevated` shares change_owner hardening (canonical rm directory, root-owned ancestors, stdin null); re-lstat, refuse /, mounts, changed type/inode. Exit 126 stays in error dialog; 127/other failure reports error, later Cancel logs status=error. Remove user .trashinfo, refresh count, never undo.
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
- .exe/.dll: in-process PE icon, never load executable; lowest RT_GROUP_ICON, smallest image ≥ tile else largest, PNG/DIB+AND mask. No thumbnail-max limit; same image-tile scope/cache. Bounds-checked, fixed-depth; caps 256 directory entries, 96 sections, 64 images, 1 MiB/image, 4 MiB read. No panic; failure keeps type icon.
- Type icons: Windows programs try `application-x-ms-dos-executable`, `application-x-msdownload`, `application-x-executable` (`.msi`: `application-x-msi` first) before the category Executable glyph, never a blank document. `.msi` has no embedded program icon and shows the type icon.

## Video thumbnails
- video/* (shared MIME DB): external decoder only. Lookup freedesktop ~/.cache/thumbnails (read-only, matching Thumb::URI/Thumb::MTime) → Stilra cache → installed MIME *.thumbnailer → ffmpegthumbnailer (Nix PATH) → ffmpeg (seek ~10% using ffprobe duration if present).
- No thumbnail-max limit. Skip empty/<2 s old files; decoder timeout 10 s (SIGTERM, SIGKILL after 1 s); PNG ≤32 MiB and thumbnail-pixels. Discard changed file.
- local excludes network/FUSE/removable decoders. Argv-only child, own process group, idle priority, separate one-worker lane (never delay image tiles); kill on folder/view change.
- Paint filmstrip, not cached: shadow-color side bands 17% frame height, evenly spaced rounded holes reveal tile; aspect-fit frame between bands. Holes scale with frame/output. List bands ≥3 physical px, 2–3 holes; plain only if <6 physical px tall. Photos/drag/Properties unchanged.
- With no usable decoder the type icon stays; one warning is logged per cause and nothing is re-spawned.

## File icons
- Regular-file MIME icon in list/grid/picker/drag/Properties. Infer by name (shared globs2 + known names e.g. LICENSE/README as text), loader worker only, never contents/paint. Directory/link/special icons generic.
- Theme names follow `type-subtype`, the type's `<generic-icon>`, then `<top>-x-generic`; without art, built-in archive, video, audio, image, text or executable glyphs. Art arrives lazily (bounded cache), and tiles repaint when it does. `stilra_desktop::file_category(name)` gives the category from the name alone.
- Archive names (`.tar.gz`, `.zip`, …, any case) follow the extractor's suffix list; a bare suffix like `.zip` is not an archive.

## Footer
- The device label is right-aligned 14 px from the right edge (mirroring the status text's left inset), capped at 216 px with an ellipsis; the usage gauge sits a fixed gap before it and the status text yields, never negative width. Pickers draw their own footer without the device label.

## AppImage artwork
- Type 2 AppImage artwork without execution: SquashFS (unsquashfs) or DwarFS (uruntime/sharun, dwarfsextract), both Nix PATH. Order .DirIcon (≤8 archive symlink hops, absolute = archive root, no escape) → root .desktop Icon= name in root/usr/share/pixmaps/usr/share/icons/*/*/apps PNG/SVG → any such image (themed nearest 128 px). Supports non-executable files, gzip/xz/zstd/lz4 SquashFS, padded runtimes; no type 1 ISO 9660. Honor thumbnail limits/cache; generic executable fallback.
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
