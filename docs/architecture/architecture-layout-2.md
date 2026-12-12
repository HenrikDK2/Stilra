# Layout — part 2

```
libs/                shared libraries
  platform/
    display/         lib `stilra-display`: EDID, CTA & DisplayID capabilities, luminance overrides & DRM HDR metadata encoding
    disk-image/      lib `stilra-disk-image`: optional xz expansion, cancellable streaming writes & byte-for-byte verification on open descriptors
    sys/             lib `stilra-sys`: syscall wrappers, event loop, clocks, memory & shared mappings, dmabuf/udmabuf, Linux thread scheduling controls
    sys-display/     lib `stilra-sys-display`: DRM/KMS, device discovery & VT, evdev
    sys-pixels/      lib `stilra-sys-pixels`: SIMD colour row kernels (SDR, HDR/PQ, 3D LUT), bilinear resampling & capture ARGB blend
    sys-profiling/   lib `stilra-sys-profiling`: perf CPU sampler, sampling heap allocator, allocation probe
    sys-vulkan/      lib `stilra-sys-vulkan`: Vulkan device, allocator, textures, imports, pipelines & embedded SPIR-V shaders
    os/              lib `stilra-os`: XDG directories & path expansion (`xdg::expand_path`, `xdg::resolve_path`), atomic file write (`AtomicWrite`), random bytes/hex, test time scale (`time::scale`), Linux CPU & RAM samples (`usage`)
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
  toolkit/
    image/           lib `stilra-image`: image codecs, opaque raster packing, scaling, previews, backdrop blur & slideshows
    raster/          lib `stilra-raster`: anti-aliased path fill/stroke, rounded rects, shadows, bundled interface icons, premultiplied blits with optional masks
    icons/           lib `stilra-icons`: cached window & freedesktop app icons, AppImage icon worker, PNG/SVG loading, worker-loaded file symbols
    svg/             lib `stilra-svg`: static SVG renderer for icons (paths, shapes, gradients, transforms, clip paths, simple CSS) over `stilra-raster`
    font/            lib `stilra-font`: TrueType/OpenType parsing, variable weights, glyph cache, line layout
    ui/              lib `stilra-ui`: geometry, damage, theme, painting, input, widgets & text
    color/           lib `stilra-color`: pure color model & transforms (HDR/SDR)
  services/
    desktop/         lib `stilra-desktop`: key-file parser (`ini`), `.desktop` entries (localized Name, NoDisplay, Exec field codes, StartupWMClass), `Applications` (app ID lookup, menu, MIME handlers), `MimeParents` (`subclasses` parent-type walk), `AppGroups` (bookmark & window grouping, detached launches), `wayland_sessions` (installed session entries), `MimeGlobs` (globs2), `file_picker` (native Files requests, selection results & child lifecycle), `Launch` + `Children` (clean-env spawn, optional setsid & activation token, captured app output, reaping)
```
