# Layout — part 2

```
libs/                shared libraries
  platform/
    display/         lib `stilra-display`: EDID/CTA/DisplayID capabilities, luminance overrides, DRM HDR metadata encoding
    disk-image/      lib `stilra-disk-image`: optional xz expansion, cancellable stream writes, byte-for-byte checks on open descriptors
    sys/             lib `stilra-sys`: syscall wrappers, event loop, clocks, memory/shared mappings, dmabuf/udmabuf, Linux thread scheduling
    sys-display/     lib `stilra-sys-display`: DRM/KMS, device discovery/VT, evdev
    sys-pixels/      lib `stilra-sys-pixels`: SIMD colour rows (SDR, HDR/PQ, 3D LUT), bilinear resampling, capture ARGB blend
    sys-profiling/   lib `stilra-sys-profiling`: perf CPU sampler, heap sampling allocator, allocation probe
    sys-vulkan/      lib `stilra-sys-vulkan`: Vulkan device, allocator, textures, imports, pipelines, embedded SPIR-V shaders
    os/              lib `stilra-os`: XDG dirs/path expansion (`xdg::expand_path`, `xdg::resolve_path`), atomic writes (`AtomicWrite`), random bytes/hex, test time scale (`time::scale`), Linux CPU/RAM samples (`usage`)
    scale/           lib `stilra-scale`: fractional `Scale` (1/120), logical <-> physical rounding (clients `stilra-ui`/`stilra-wlclient`, wm capture crop edges), orthogonal output transforms, integer `Rect`/`Region` operations
    time/            lib `stilra-time`: TZif (`TimeZone`), `LocalTime::now()`, calendar `Date`/`MonthSelection`, clock/file-name formats
    input/           lib `stilra-input`: pointing device logic without I/O
    keymap/          lib `stilra-keymap`: xkbcli compiles named layouts; XKB v1 maps evdev keys/modifiers to keysyms/text
  protocol/
    x11/             lib `stilra-x11`: nonblocking X11 connection, packets, EWMH/ICCCM atoms/metadata
    panel-protocol/  lib `stilra-panel-protocol`: wm_panel_v1 bindings, activation launch metadata
    share-protocol/  lib `stilra-share-protocol`: wm_share_v1 bindings & opt-in damage-driven thumbnail client
    dbus/            lib `stilra-dbus`: D-Bus wire client, optional Unix FD passing, object server, RTKit
    pipewire/        lib `stilra-pipewire`: native PipeWire protocol codec, client-node state machine
    wlclient/        lib `stilra-wlclient`: app-owned Wayland loops (`Source`, `Deadline`, `ClientWait`)
  toolkit/
    image/           lib `stilra-image`: image codecs, opaque raster packing, scaling, previews, backdrop blur, slideshows
    raster/          lib `stilra-raster`: antialiased path fill/stroke, rounded rects, shadows, bundled UI icons, premultiplied blits/optional masks
    icons/           lib `stilra-icons`: cached window/freedesktop app icons, AppImage icon worker, PNG/SVG loads, worker file symbols
    svg/             lib `stilra-svg`: static SVG renderer for icons (paths, shapes, gradients, transforms, clip paths, simple CSS) over `stilra-raster`
    font/            lib `stilra-font`: TrueType/OpenType parser, variable weights, glyph cache, line layout
    ui/              lib `stilra-ui`: geometry, damage, theme, painting, input, widgets & text
    color/           lib `stilra-color`: pure color model & transforms (HDR/SDR)
  services/
    desktop/         lib `stilra-desktop`: key-file parser (`ini`), `.desktop` entries (localized Name, NoDisplay, Exec field codes, StartupWMClass), `Applications` (app ID lookup/menu/MIME handlers), `MimeParents` (`subclasses` parent walk), `AppGroups` (bookmark/window groups, detached launches), `wayland_sessions` (installed sessions), `MimeGlobs` (globs2), `file_picker` (native Files requests/selection results/child lifecycle), `Launch` + `Children` (clean-env spawn, optional setsid/activation token, capture output, reap)
```
