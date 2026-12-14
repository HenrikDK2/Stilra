# Layout — part 2

These libraries use crate names `stilra-<directory>`. [Services continue in part 3](architecture-layout-3.md).

```text
libs/
  platform/
    display/         EDID/CTA/DisplayID, luminance overrides, DRM HDR metadata
    disk-image/      optional xz expansion, cancellable streaming writes, byte-for-byte FD checks
    sys/             syscalls, event loop/clocks, memory/shared mappings, dmabuf/udmabuf, thread scheduling
    sys-display/     DRM/KMS, device discovery/VT, evdev
    sys-pixels/      SIMD color rows (SDR/HDR/PQ/3D LUT), bilinear resampling, capture ARGB blend
    sys-profiling/   perf CPU sampler, heap sampler/allocation probe
    sys-vulkan/      Vulkan device/allocator/textures/imports/pipelines, embedded SPIR-V
    os/              xdg::{expand_path, resolve_path}, AtomicWrite, random bytes/hex, time::scale, Linux CPU/RAM samples
    scale/           Scale (1/120), logical/physical rounding, orthogonal transforms, Rect/Region; UI/Wayland/capture edges
    time/            TZif TimeZone, LocalTime::now, Date/MonthSelection, clock/filename formats
    input/           pointing-device logic; no I/O
    keymap/          xkbcli layout compilation; XKB v1 evdev/modifiers to keysym/text
  protocol/
    x11/             nonblocking connection/packets, EWMH/ICCCM metadata
    panel-protocol/  wm_panel_v1, activation/launch metadata
    share-protocol/  wm_share_v1, opt-in damage-driven thumbnails
    dbus/            wire client/object server, optional Unix FDs, RTKit
    pipewire/        native codec/client-node state machine
    wlclient/        app-owned Wayland loops: Source, Deadline, ClientWait
  toolkit/
    image/           codecs, opaque raster packing, scaling/previews, backdrop blur/slideshows
    raster/          antialiased fill/stroke, rounded rectangles/shadows/icons, premultiplied blits/masks
    icons/           cached window/freedesktop icons; worker AppImage/PNG/SVG/file symbols
    svg/             static paths/shapes/gradients/transforms/clips/simple CSS over stilra-raster
    font/            TrueType/OpenType, variable weights, glyph cache/line layout; HarfRust shaping
    ui/              geometry, damage, theme, paint, input, widgets/text
    color/           pure HDR/SDR models/transforms
  services/
    desktop/         .desktop localization/NoDisplay/Exec/StartupWMClass; ini facade over stilra-keyfile
                     Applications (IDs/menus/MIME); MimeParents (subclasses); MimeGlobs (globs2)
                     AppGroups (bookmarks/windows/detached launches); installed wayland_sessions
                     file_picker (Files requests/results/child lifecycle); Launch/Children (clean env, setsid/activation, capture/reap)
```
