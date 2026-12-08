# Layout — part 1

`nix/sunity-cursors.nix` packages the upstream cursor theme used by the compositor.

```
packages/<component>/<crate>/
  wm/                compositor, session launcher, portal, wallpaper, calibration & bench tools
    stilra-session   session launcher
    stilra.desktop   Wayl& session entry
    stilra-session.target  systemd user target for the graphical session
    wm/              bin `wm`: compositor process (I/O, protocols, wiring)
      src/bin/stilra-session.rs  session launcher & activation environment import
      src/diagnostics.rs and diagnostics/  renderer, output, client, surface & frame diagnostics
      src/backend/kms/pacing.rs  fixed-refresh repaint & standalone vblank scheduling
      src/backend/kms/fake_clock/refresh.rs  headless callback & flip completion clock
      src/profile/memory.rs  compositor owner counters for the profile collector
      src/profile/retention.rs  priority events for wm profile ring
      src/xwayland/manager/window_state.rs  X11 window geometry & visibility state exchange
      src/handlers/desktop/panel/launch.rs  panel launch ID correlation with activation & X11 startup IDs
      src/render/gpu/compose.rs  Vulkan scene recording & compose stage timing
      src/render/outline.rs  client corner inference & shared outline geometry
      src/render/gpu/profile_jobs.rs  Vulkan submit identity & joined GPU timing events
      src/render/gpu/profile_probe.rs  Private headless GPU profile perturbations
      src/render/gpu/staging.rs  Idle Vulkan upload staging reclamation
      src/render/gpu/pinned.rs  Texture uploads read large surface pixels in place
      src/render/gpu/lazy.rs  Renderer side of commit-time staging copies
      src/state/lazy.rs  Textured surfaces without CPU pixels; readback on demand
      src/render/gpu/dmabuf/color.rs  in-place dma-buf color gain & copier fallback
      protocols/blur.xml  KDE blur protocol from plasma-wayland-protocols (LGPL-2.1-or-later)
      tests/support/  Wayl& flow client fixtures, incl. packed RGBA dma-buf import & feedback
    wm-core/         lib `wm-core`: pure WM model (no I/O, no deps, no unsafe)
      src/focus/minimized.rs  hidden window placement & slot restoration
    wm-bench/        bin `wm-bench`: key & pointer injection, delivery & fake KMS flip latency, resource metrics
      src/xsurface/display.rs  private X11 benchmark display discovery & auth
      src/desktop_component_frames.py  editor, calibration, power menu & lock workloads
      src/bench_wallpaper_fixture.py  immutable wallpapers for private benchmark sessions
      src/desktop_game.py  fixed-refresh input-to-flip workload
                     `scripts/bench/bench_{churn,energy,energy_idle}.py`: Stage 2 lifecycle, light-load and per-process idle rows
                     `scripts/fixtures/callback_probe.py`: pending frame callback lifetime check
                     `packages/wm/wm-bench/src/surface_probe.rs`: pending frame callback workload
    wm-calibrate/    bin `wm-calibrate`: fullscreen output calibration client
    stilra-profile/  bin `stilra-profile`: desktop capture & offline report command
    wm-portal/       bin `wm-portal`: xdg-desktop-portal backend (Access, ScreenCast, Screenshot, GlobalShortcuts, Settings), grants, PipeWire stream producer, picker
      src/dbus/portal/settings.rs  appearance snapshot for the Settings portal
      src/picker/host_configure.rs  picker surface configure handling
      src/picker/host_cursor.rs  cursor routing for portal picker & consent surfaces
    wm-wallpaper/    bin `wallpaper` (crate `wm-wallpaper`): layer-shell background client, slideshow, transitions
  notifications/
    stilra-notifications-daemon/  bin `stilra-notify`: session notification service, native toasts & isolated mako delivery
  panel/
    panel/           bin `panel`: layer-shell panel
      src/dashboard/resources.rs  on-dem& sampling & refresh policy for the full dashboard
      src/dashboard/paint/card/   sound names & levels, credential & reply controls
      src/dashboard/drawer/card/   detail list geometry & scrolling window
      src/session/desktop/launch.rs  launch feedback state, pulse & expiry
      src/rail/{tray,tray_menu}.rs  StatusNotifier placement, activation & app menus
      src/rail/app_menu/submenu.rs  hover-opened tray submenu pages
      src/rail/{tray_pointer,tray_preferences,tray_settings}.rs  Tray drag, config & visibility menu
      src/rail/previews/input.rs  dock preview card, close action & scrollbar input
      examples/panel-fixtures/  desktop & panel service peers
    panel-media/     lib `panel-media`: notification history client, active-player & artwork policy over `stilra-mpris`, audio via `stilra-pulse`
    panel-system/    lib `panel-system`: service state & controls over `stilra-network`, `stilra-bluetooth` & `stilra-upower`
  launcher/
    stilra-seek/     bin `stilra-seek`: apps, file names & arithmetic in a keyboard-first overlay
  polkit-auth/
    stilra-polkit/   PolicyKit challenge, NetworkManager secret dialog & standalone SSH askpass
      src/network/view.rs        Network credential card rendering
  on-screen-display/
    osd/             bin `osd`: comm& & device policy for TimedOverlay indicators & an Overlay power menu
  greeter/
    stilra-greeter/  greetd login screen
      src/pointer.rs  sign-in cursor, action routing & tint
  lock-screen/
    lock/            bin `lock`: session lock on stilra-app LockViews & Runtime::run_lock
                     PAM owns unlock authentication and account validation
  screenshot/
    screenshot/      bin `screenshot`: standalone still capture & annotation client
  image-viewer/
    image-viewer/    bin `image-viewer`: standalone still image viewing & Files picker client
  file-manager/
    files/           bin `files`: standalone file manager, native selection windows & activatable FileChooser backend
      src/app/input/details.rs  Details heading clicks, divider grabs & resize damage
      src/app/input/feedback.rs  main surface cursor & enabled action feedback
      src/app/input/item_click.rs  pointer press & animation damage for file items
      src/app/input/marquee.rs  blank-space rectangle selection & cancellation in Details & Grid
      src/app/list/details.rs  Files details column sizing & local date policy
      src/app/navigation/folder_sizes.rs  visible-first folder metrics & listing cancellation policy
      src/app/instance/preferences.rs  process-wide Files preferences & config writeback
      src/app/pathbar/query.rs  path submission, expansion & completion policy
      src/app/properties/  selection dialog pages, inputs & picker policy
      src/app/properties/actions/hit.rs  Properties action targets
      src/app/properties/tabs.rs  visible Properties tabs; Details hides without content
      src/app/menu/{layout,custom,kinds,run,submenu,keys}.rs  configured menu order & visibility, custom argv actions, menu kinds & commands, custom action launch, app & editor submenus, key routing between menu & submenu
      src/app/ops_ui/field.rs  active file operation text field routing
      src/app/ops_ui/dialog/pointer.rs  operation & archive action targets
      src/app/flash/pointer.rs  drive & image-writing action targets
      src/app/ops_ui/clipboard/wayland/text.rs  text selection over the file manager's existing data device
    files-core/      lib `files-core`: compact directory listings, views & selection, navigation history, undo, bookmarks & operation names
    files-ops/       lib `files-ops`: loader & operations lanes
      src/fileops/trash/empty.rs  mounted Trash enumeration, counts & deletion
      src/properties/  live selection metadata, previews & properties tasks
libs/                shared libraries
  platform/
    display/         lib `stilra-display`: EDID, CTA & DisplayID capabilities, luminance overrides & DRM HDR metadata encoding
    disk-image/      lib `stilra-disk-image`: optional xz expansion, cancellable streaming writes & byte-for-byte verification on open descriptors
    sys/             lib `stilra-sys`: syscall wrappers, Linux thread scheduling controls & native pixel kernels
      src/device/monitor.rs  DRM readiness via kobject uevent netlink
      src/inherit/detach.rs  orphan process startup with a pre-exec scope gate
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
    wlserver/        lib `stilra-wlserver`: unit-data global binding, optional client visibility & request dispatch declarations
    x11/             lib `stilra-x11`: nonblocking X11 connection, wire packets, EWMH/ICCCM atoms & metadata
    panel-protocol/  lib `stilra-panel-protocol`: client bindings for wm_panel_v1 & activation launch metadata
    share-protocol/  lib `stilra-share-protocol`: wm_share_v1 bindings & opt-in damage-driven thumbnail client
    dbus/            lib `stilra-dbus`: D-Bus wire client, optional Unix FD passing, object server & RTKit requests
    pipewire/        lib `stilra-pipewire`: PipeWire native protocol codec & client-node state machine
    wlclient/        lib `stilra-wlclient`: app-owned Wayl& loops (`Source`, `Deadline`, `ClientWait`)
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
```
