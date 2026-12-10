# Layout — part 2

```
      src/properties/  live selection metadata, previews & properties tasks
libs/                shared libraries
  platform/
    display/         lib `stilra-display`: EDID, CTA & DisplayID capabilities, luminance overrides & DRM HDR metadata encoding
    disk-image/      lib `stilra-disk-image`: optional xz expansion, cancellable streaming writes & byte-for-byte verification on open descriptors
    sys/             lib `stilra-sys`: syscall wrappers, event loop, clocks, memory & shared mappings, dmabuf/udmabuf, Linux thread scheduling controls
      src/inherit/detach.rs  orphan process startup with a pre-exec scope gate
    sys-display/     lib `stilra-sys-display`: DRM/KMS, device discovery & VT, evdev
      src/device/monitor.rs  DRM readiness via kobject uevent netlink
    sys-pixels/      lib `stilra-sys-pixels`: SIMD colour row kernels (SDR, HDR/PQ, 3D LUT), bilinear resampling & capture ARGB blend
    sys-profiling/   lib `stilra-sys-profiling`: perf CPU sampler, sampling heap allocator, allocation probe
    sys-vulkan/      lib `stilra-sys-vulkan`: Vulkan device, allocator, textures, imports, pipelines & embedded SPIR-V shaders
      src/vk/memory.rs  Vulkan allocation tags & device heap budget
      src/vk/host_pixels.rs  Pinned CPU pixel pages imported as transfer-source buffers
      src/vk/commit_copy.rs  Commit-time staging copies and texture readback
      src/vk/profile_fences.rs  Nonblocking sync_file signal timestamps for Vulkan jobs
      src/vk/profile_wait.rs  Timeline semaphore dependency probe for private journeys
      src/vk/pipeline_timing.rs  Scoped Vulkan pipeline timing observer
    os/              lib `stilra-os`: XDG directories & path expansion (`xdg::expand_path`, `xdg::resolve_path`), atomic file write (`AtomicWrite`), random bytes/hex, test time scale (`time::scale`), Linux CPU & RAM samples (`usage`)
      src/{file_usage,permissions}.rs  cancellable size walk & batch filesystem permission edits
    scale/           lib `stilra-scale`: fractional `Scale` (1/120 units), logical <-> physical rounding for clients (`stilra-ui`, `stilra-wlclient`) & output crop edges for wm capture, orthogonal output transforms, integer `Rect` & `Region` operations
    time/            lib `stilra-time`: TZif zones (`TimeZone`), `LocalTime::now()`, calendar `Date` & `MonthSelection`, clock/file-name formats
    input/           lib `stilra-input`: pointing device logic without I/O
    keymap/          lib `stilra-keymap`: compile named layouts via xkbcli, then map evdev keys & modifiers to keysyms & text from XKB v1
  protocol/
    x11/             lib `stilra-x11`: nonblocking X11 connection, wire packets, EWMH/ICCCM atoms & metadata
    panel-protocol/  lib `stilra-panel-protocol`: client bindings for wm_panel_v1 & activation launch metadata
    share-protocol/  lib `stilra-share-protocol`: wm_share_v1 bindings & opt-in damage-driven thumbnail client
    dbus/            lib `stilra-dbus`: D-Bus wire client, optional Unix FD passing, object server & RTKit requests
    pipewire/        lib `stilra-pipewire`: PipeWire native protocol codec & client-node state machine
    wlclient/        lib `stilra-wlclient`: app-owned Wayland loops (`Source`, `Deadline`, `ClientWait`)
      src/activation.rs  asynchronous activation tokens for client launchers
  toolkit/
    image/           lib `stilra-image`: image codecs, opaque raster packing, scaling, previews, backdrop blur & slideshows
      examples/wallpaper-kernels.rs  isolated wallpaper decode, placement & first slide timings
    raster/          lib `stilra-raster`: anti-aliased path fill/stroke, rounded rects, shadows, bundled interface icons, premultiplied blits with optional masks
    icons/           lib `stilra-icons`: cached window & freedesktop app icons, AppImage icon worker, PNG/SVG loading, worker-loaded file symbols
      src/pixel_icon.rs  bounded per-size cache for embedded icon pixels
    svg/             lib `stilra-svg`: static SVG renderer for icons (paths, shapes, gradients, transforms, clip paths, simple CSS) over `stilra-raster`
    font/            lib `stilra-font`: TrueType/OpenType parsing, variable weights, glyph cache, line layout
    ui/              lib `stilra-ui`: geometry, damage, theme, painting, input, widgets & text
      src/interact/pointer_feedback.rs  typed pointer hits, press cancellation & tint interpolation
      src/painter/text.rs  painter label fitting & placement
      src/text/fit.rs  cached line limits & ellipsis fitting
      src/text/label.rs  shaped label coverage, ink bounds & buffer-pixel drawing
      src/widgets/breadcrumb/layout.rs  breadcrumb content metrics & middle collapse
      src/widgets/  themed controls, incl. text fields, tooltips, list choices, drag feedback, file removal menu rows & window previews
      src/widgets/badge.rs  themed status labels, readouts, counts & fallback initials
      src/widgets/readings.rs  compact icon & percentage readouts in a shared badge
      src/widgets/calendar_day.rs  day cell with today, selection & adjacent-month states
      src/widgets/crop_frame.rs  selection outline, resize handles & optional pixel readout
      src/widgets/destination_dialog.rs  compact folder destination dialog & action bounds
      src/widgets/dock_mark.rs  running, minimized & focused dock marks
      src/widgets/menu/popup.rs  shared context menu geometry, keyboard focus & painting
      src/widgets/menu/popup/item.rs  context menu item & icon types
      src/widgets/menu/submenu.rs  submenu hover delay & aim tolerance shared by Files & panel menus
      src/widgets/{checkbox,dialog,dialog_form,picker,choice}.rs  themed checkbox, dialog, aligned form row, picker & tab controls
      src/widgets/pulse_glow.rs  frame-sampled themed icon pulse & fade
      src/widgets/insert_gap.rs  frame-sampled tile offsets & drag ghost bounds
      src/widgets/views/selection.rs  Details row fills, Grid item selection & press animation
      src/widgets/views/columns.rs  Details column fitting, divider drags & sortable headings
      src/widgets/button{.rs,/toolbar.rs}  caption, icon, toolbar, split & palette actions
      src/widgets/{dialog_controls,disclosure,dropdown}.rs  dialog headings & actions, expanders & choice lists
      src/widgets/{settings_group.rs,dropdown/search.rs}  boxed settings rows & searchable grouped choice lists
      src/widgets/settings_popover.rs  compact settings rows with an anchored dropdown, switch & destination
      src/widgets/settings_tile.rs  dashboard settings tiles with expanders or media transport actions
      src/widgets/slider.rs  horizontal level bars, settings slider controls & input geometry
      src/widgets/status_chip.rs  live-status chip with a dot, label & count badge
      src/widgets/workspace_preview.rs  miniature workspace window outlines
      src/widgets/workspace_overview.rs  centered grid & animated preview controls
      src/widgets/preview_tile.rs  selectable thumbnail with aspect-fit image & caption
    color/           lib `stilra-color`: pure color model & transforms (HDR/SDR)
  services/
    desktop/         lib `stilra-desktop`: key-file parser (`ini`), `.desktop` entries (localized Name, NoDisplay, Exec field codes, StartupWMClass), `Applications` (app ID lookup, menu, MIME handlers), `MimeParents` (`subclasses` parent-type walk), `AppGroups` (bookmark & window grouping, detached launches), `wayland_sessions` (installed session entries), `MimeGlobs` (globs2), `file_picker` (native Files requests, selection results & child lifecycle), `Launch` + `Children` (clean-env spawn, optional setsid & activation token, captured app output, reaping)
      src/appimage.rs  type 2 AppImage icon provider over unsquashfs
      src/pin.rs       dropped desktop entry resolution & launcher installation
      src/launch/independent.rs and src/scope.rs  independent desktop app launches & systemd scopes
```
