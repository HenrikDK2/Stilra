# Architecture

## Layout

`nix/sunity-cursors.nix` packages the upstream cursor theme used by the compositor.

```
packages/<component>/<crate>/
  wm/                compositor, session launcher, portal, wallpaper, calibration and bench tools
    stilra-session   session launcher
    stilra.desktop   Wayland session entry
    stilra-session.target  systemd user target for the graphical session
    wm/              bin `wm`: compositor process (I/O, protocols, wiring)
      src/bin/stilra-session.rs  session launcher and activation environment import
      src/diagnostics.rs and diagnostics/  renderer, output, client, surface and frame diagnostics
      src/backend/kms/pacing.rs  fixed-refresh repaint and standalone vblank scheduling
      src/backend/kms/fake_clock/refresh.rs  headless callback and flip completion clock
      src/profile/memory.rs  compositor owner counters for the profile collector
      src/profile/retention.rs  priority events for the compositor profile ring
      src/xwayland/manager/window_state.rs  X11 window geometry and visibility state exchange
      src/handlers/desktop/panel/launch.rs  panel launch ID correlation with activation and X11 startup IDs
      src/render/gpu/compose.rs  Vulkan scene recording and compose stage timing
      src/render/outline.rs  client corner inference and shared outline geometry
      src/render/gpu/profile_jobs.rs  Vulkan submit identity and joined GPU timing events
      src/render/gpu/profile_probe.rs  Private headless GPU profile perturbations
      src/render/gpu/staging.rs  Idle Vulkan upload staging reclamation
      src/render/gpu/pinned.rs  Texture uploads read large surface pixels in place
      src/render/gpu/dmabuf/color.rs  in-place dma-buf color gain and copier fallback
      protocols/blur.xml  KDE blur protocol from plasma-wayland-protocols (LGPL-2.1-or-later)
      tests/support/  Wayland flow client fixtures, including packed RGBA dma-buf import and feedback
    wm-core/         lib `wm-core`: pure WM model (no I/O, no deps, no unsafe)
      src/focus/minimized.rs  hidden window placement and slot restoration
    wm-bench/        bin `wm-bench`: key and pointer injection, delivery and fake KMS flip latency, resource measurement
      src/xsurface/display.rs  private X11 benchmark display discovery and authentication
      src/desktop_component_frames.py  editor, calibration, power menu and lock workloads
      src/bench_wallpaper_fixture.py  immutable wallpapers for private benchmark sessions
      src/desktop_game.py  fixed-refresh input-to-flip workload
                     `scripts/bench/bench_{churn,energy,energy_idle}.py`: Stage 2 lifecycle, light-load and per-process idle rows
                     `scripts/fixtures/callback_probe.py`: pending frame callback lifetime check
                     `packages/wm/wm-bench/src/surface_probe.rs`: pending frame callback workload
    wm-calibrate/    bin `wm-calibrate`: fullscreen output calibration client
    stilra-profile/  bin `stilra-profile`: desktop capture and offline report command
    wm-portal/       bin `wm-portal`: xdg-desktop-portal backend (Access, ScreenCast, Screenshot, GlobalShortcuts, Settings), grants, PipeWire stream producer, picker
      src/dbus/portal/settings.rs  appearance snapshot for the Settings portal
      src/picker/host_configure.rs  picker surface configure handling
      src/picker/host_cursor.rs  cursor routing for portal picker and consent surfaces
    wm-wallpaper/    bin `wallpaper` (crate `wm-wallpaper`): layer-shell background client, slideshow, transitions
  notifications/
    stilra-notifications-daemon/  bin `stilra-notify`: session notification service, native toasts and isolated mako delivery
  panel/
    panel/           bin `panel`: layer-shell panel
      src/dashboard/resources.rs  on-demand sampling and refresh policy for the full dashboard
      src/dashboard/paint/card/   sound names and levels, credential and reply controls
      src/dashboard/drawer/card/   detail list geometry and scrolling window
      src/session/desktop/launch.rs  launch feedback state, pulse and expiry
      src/rail/{tray,tray_menu}.rs  StatusNotifier placement, activation and application menus
      src/rail/app_menu/submenu.rs  hover-opened tray submenu pages
      src/rail/{tray_pointer,tray_preferences,tray_settings}.rs  Tray drag, config and visibility menu
      src/rail/previews/input.rs  dock preview card, close action and scrollbar input
      examples/panel-fixtures/  private desktop and panel service peers
    panel-media/     lib `panel-media`: notification history client, active-player and artwork policy over `stilra-mpris`, audio via `stilra-pulse`
    panel-system/    lib `panel-system`: service state and controls over `stilra-network`, `stilra-bluetooth` and `stilra-upower`
  launcher/
    stilra-seek/     bin `stilra-seek`: applications, file names and arithmetic in a keyboard-first overlay
  polkit-auth/
    stilra-polkit/   PolicyKit challenge, NetworkManager secret dialog and standalone SSH askpass
      src/network/view.rs        Network credential card rendering
  on-screen-display/
    osd/             bin `osd`: command and device policy for TimedOverlay indicators and an Overlay power menu
  greeter/
    stilra-greeter/  greetd login screen
      src/pointer.rs  sign-in cursor, action routing and tint
  lock-screen/
    lock/            bin `lock`: session lock on stilra-app LockViews and Runtime::run_lock
                     PAM owns unlock authentication and account validation
  screenshot/
    screenshot/      bin `screenshot`: standalone still capture and annotation client
  image-viewer/
    image-viewer/    bin `image-viewer`: standalone still image viewing and Files picker client
  file-manager/
    files/           bin `files`: standalone file manager, native selection windows and activatable FileChooser backend
      src/app/input/details.rs  Details heading clicks, divider grabs and resize damage
      src/app/input/feedback.rs  main surface cursor and enabled action feedback
      src/app/input/item_click.rs  pointer press and animation damage for file items
      src/app/input/marquee.rs  blank-space rectangle selection and cancellation in Details and Grid
      src/app/list/details.rs  Files details column sizing and local date policy
      src/app/navigation/folder_sizes.rs  visible-first folder measurement and listing cancellation policy
      src/app/instance/preferences.rs  process-wide Files preferences and config writeback
      src/app/pathbar/query.rs  path submission, expansion and completion policy
      src/app/properties/  selection dialog pages, inputs and picker policy
      src/app/properties/actions/hit.rs  Properties action targets
      src/app/properties/tabs.rs  visible Properties tabs; Details hides without content
      src/app/menu/{layout,custom,kinds,run,submenu,keys}.rs  configured menu order and visibility, custom argv actions, menu kinds and commands, custom action launch, application and editor submenus, key routing between menu and submenu
      src/app/ops_ui/field.rs  active file operation text field routing
      src/app/ops_ui/dialog/pointer.rs  operation and archive action targets
      src/app/flash/pointer.rs  drive and image-writing action targets
      src/app/ops_ui/clipboard/wayland/text.rs  text selection over the file manager's existing data device
    files-core/      lib `files-core`: compact directory listings, views and selection, navigation history, undo, bookmarks and operation names
    files-ops/       lib `files-ops`: loader and operations lanes
      src/fileops/trash/empty.rs  mounted Trash enumeration, counts and deletion
      src/properties/  live selection metadata, previews and properties tasks
libs/                shared libraries
  platform/
    display/         lib `stilra-display`: EDID, CTA and DisplayID capabilities, luminance overrides and DRM HDR metadata encoding
    disk-image/      lib `stilra-disk-image`: optional xz expansion, cancellable streaming writes and byte-for-byte verification on open descriptors
    sys/             lib `stilra-sys`: syscall wrappers, Linux thread scheduling controls and native pixel kernels
      src/device/monitor.rs  DRM readiness via kobject uevent netlink
      src/inherit/detach.rs  orphan process startup with a pre-exec scope gate
      src/vk/memory.rs  Vulkan allocation tags and device heap budget
      src/vk/host_pixels.rs  Pinned CPU pixel pages imported as transfer-source buffers
      src/vk/profile_fences.rs  Nonblocking sync_file signal timestamps for Vulkan jobs
      src/vk/profile_wait.rs  Timeline semaphore dependency probe for private journeys
      src/vk/pipeline_timing.rs  Scoped Vulkan pipeline timing observer
    os/              lib `stilra-os`: XDG directories and path expansion (`xdg::expand_path`, `xdg::resolve_path`), atomic file write (`AtomicWrite`), random bytes/hex, test time scale (`time::scale`), Linux CPU and RAM samples (`usage`)
      src/{file_usage,permissions}.rs  cancellable size walk and batch filesystem permission edits
    scale/           lib `stilra-scale`: fractional `Scale` (1/120 units), logical <-> physical rounding for clients (`stilra-ui`, `stilra-wlclient`) and output crop edges for wm capture, orthogonal output transforms, integer `Rect` and `Region` operations
    time/            lib `stilra-time`: TZif zones (`TimeZone`), `LocalTime::now()`, calendar `Date` and `MonthSelection`, clock/file-name formats
    input/           lib `stilra-input`: pointing device logic without I/O
    keymap/          lib `stilra-keymap`: compile named layouts via xkbcli, then map evdev keys and modifiers to keysyms and text from XKB v1
  protocol/
    wlserver/        lib `stilra-wlserver`: unit-data global binding, optional client visibility and request dispatch declarations
    x11/             lib `stilra-x11`: nonblocking X11 connection, wire packets, EWMH/ICCCM atoms and metadata
    panel-protocol/  lib `stilra-panel-protocol`: client bindings for wm_panel_v1 and activation launch metadata
    share-protocol/  lib `stilra-share-protocol`: wm_share_v1 bindings and opt-in damage-driven thumbnail client
    dbus/            lib `stilra-dbus`: D-Bus wire client, optional Unix FD passing, object server and RTKit requests
    pipewire/        lib `stilra-pipewire`: PipeWire native protocol codec and client-node state machine
    wlclient/        lib `stilra-wlclient`: app-owned Wayland loops (`Source`, `Deadline`, `ClientWait`)
      src/activation.rs  asynchronous activation tokens for client launchers
  toolkit/
    image/           lib `stilra-image`: image codecs, opaque raster packing, scaling, previews, backdrop blur and slideshows
      examples/wallpaper-kernels.rs  isolated wallpaper decode, placement and first slide timings
    raster/          lib `stilra-raster`: anti-aliased path fill/stroke, rounded rects, shadows, bundled interface icons, premultiplied blits with optional masks
    icons/           lib `stilra-icons`: cached window and freedesktop app icons, AppImage icon worker, PNG/SVG loading, worker-loaded file symbols
      src/pixel_icon.rs  bounded per-size cache for embedded icon pixels
    svg/             lib `stilra-svg`: static SVG renderer for icons (paths, shapes, gradients, transforms, clip paths, simple CSS) over `stilra-raster`
    font/            lib `stilra-font`: TrueType/OpenType parsing, variable weights, glyph cache, line layout
    ui/              lib `stilra-ui`: geometry, damage, theme, painting, input, widgets and text
      src/interact/pointer_feedback.rs  typed pointer hits, press cancellation and tint interpolation
      src/painter/text.rs  painter label fitting and placement
      src/text/fit.rs  cached line limits and ellipsis fitting
      src/text/label.rs  shaped label coverage, ink bounds and buffer-pixel drawing
      src/widgets/breadcrumb/layout.rs  breadcrumb content measurements and middle collapse
      src/widgets/  themed controls, including text fields, tooltips, list choices, drag feedback, file removal menu rows and window previews
      src/widgets/badge.rs  themed status labels, readouts, counts and fallback initials
      src/widgets/readings.rs  compact icon and percentage readouts in a shared badge
      src/widgets/calendar_day.rs  day cell with today, selection and adjacent-month states
      src/widgets/crop_frame.rs  selection outline, resize handles and optional pixel readout
      src/widgets/destination_dialog.rs  compact folder destination dialog and action bounds
      src/widgets/dock_mark.rs  running, minimized and focused dock marks
      src/widgets/menu/popup.rs  shared context menu geometry, keyboard focus and painting
      src/widgets/menu/popup/item.rs  context menu item and icon types
      src/widgets/menu/submenu.rs  submenu hover delay and aim tolerance shared by Files and panel menus
      src/widgets/{checkbox,dialog,dialog_form,picker,choice}.rs  themed checkbox, dialog, aligned form row, picker and tab controls
      src/widgets/pulse_glow.rs  frame-sampled themed icon pulse and fade
      src/widgets/insert_gap.rs  frame-sampled tile offsets and drag ghost bounds
      src/widgets/views/selection.rs  Details row fills, Grid item selection and press animation
      src/widgets/views/columns.rs  Details column fitting, divider drags and sortable headings
      src/widgets/button{.rs,/toolbar.rs}  caption, icon, toolbar, split and palette actions
      src/widgets/{dialog_controls,disclosure,dropdown}.rs  dialog headings and actions, expanders and choice lists
      src/widgets/{settings_group.rs,dropdown/search.rs}  boxed settings rows and searchable grouped choice lists
      src/widgets/settings_popover.rs  compact settings rows with an anchored dropdown, switch and destination
      src/widgets/settings_tile.rs  dashboard settings tiles with expanders or media transport actions
      src/widgets/slider.rs  horizontal level bars, settings slider controls and input geometry
      src/widgets/status_chip.rs  live-status chip with a dot, label and count badge
      src/widgets/workspace_preview.rs  miniature workspace window outlines
      src/widgets/workspace_overview.rs  centered grid and animated preview controls
      src/widgets/preview_tile.rs  selectable thumbnail with aspect-fit image and caption
    color/           lib `stilra-color`: pure color model and transforms (HDR/SDR)
  services/
    desktop/         lib `stilra-desktop`: key-file parser (`ini`), `.desktop` entries (localized Name, NoDisplay, Exec field codes, StartupWMClass), `Applications` (app ID lookup, menu, MIME handlers), `MimeParents` (`subclasses` parent-type walk), `AppGroups` (bookmark and window grouping, detached launches), `wayland_sessions` (installed session entries), `MimeGlobs` (globs2), `file_picker` (native Files requests, selection results and child lifecycle), `Launch` + `Children` (clean-env spawn, optional setsid and activation token, captured app output, reaping)
      src/appimage.rs  type 2 AppImage icon provider over unsquashfs
      src/pin.rs       dropped desktop entry resolution and launcher installation
      src/launch/independent.rs and src/scope.rs  independent desktop app launches and systemd scopes
      src/search.rs and src/search/  cancellable application and incremental file-name search
      src/search/steam.rs  Steam library discovery and bounded library configuration parsing
      src/search/rank.rs  query matching and bounded incremental path ranking
      src/search/usage.rs  private launch and successful Files visit counts
      src/arithmetic.rs  bounded arithmetic evaluation and display formatting
    mpris/           lib `stilra-mpris`: session bus player discovery, borrowed snapshots, on-demand position and transport commands
      examples/mpris-events.rs  private-bus fixture for decoded property event timings
    tray/            lib `stilra-tray`: session-scoped StatusNotifier watcher, host, item snapshots and activation
    notifications/   lib `stilra-notifications`: standard notification protocol, bounded history, hint handling and Panel snapshot client
    dbusmenu/        lib `stilra-dbusmenu`: signal-driven remote menu pages and action delivery
    network/         lib `stilra-network`: NetworkManager mirror, borrowed Wi-Fi, Ethernet and VPN models, asynchronous commands and optional Secret Service-backed secret agent
      src/secret_agent/openvpn.rs  OpenVPN external UI subprocess and key-file replies
      src/secret_agent/profile/fields.rs  Credential fields and secret flags
      src/secret_agent/prompt.rs    Prompt state and credential submission
      src/secret_agent/identity.rs  Profile identity edits over NetworkManager Settings
      src/secret_agent/restart.rs   Activation cancellation and restart with transient credential reuse
    bluetooth/       lib `stilra-bluetooth`: BlueZ mirror, borrowed adapter and device models, and outgoing pairing agent
    upower/          lib `stilra-upower`: aggregate battery snapshot and ownership tracking
    udisks/          lib `stilra-udisks`: filtered UDisks2 drive and filesystem mirror, asynchronous mount and sequential unmount/power-off commands
    login/           lib `stilra-login`: local accounts, session lookup, seat control and device leases, sleep inhibitors and logind action requests
    polkit/          lib `stilra-polkit-agent`: authority messages, session registration, local identity expansion and helper conversation
    greetd/          lib `stilra-greetd`: framed greetd JSON requests and PAM conversation replies
    backlight/       lib `stilra-backlight`: sysfs discovery, cached brightness, level conversion and change FD
    config/          lib `stilra-config`: lexer, UTF-8 and parser diagnostics, value parsers, shared `Theme` tokens and defaults, layout-preserving edits, atomic default file creation and component block insertion
      src/managed.rs   Home Manager defaults and writable setting overlays
    pulse/           lib `stilra-pulse`: Pulse native sinks, sources and playback streams; source_mute confirms default-source toggles after write acknowledgement
  facade/
    app/             lib `stilra-app`: shell views, rounded background effects, shared runtime, service subscriptions, worker delivery and the screenshot editor
      src/image_view.rs  shared standalone and embedded viewer state and decode worker
      src/image_view/motion.rs  `image-viewer` transition setting and reversible slide or fade progress
      src/profiling.rs  component milestones, worker request keys and toolkit owner counters
      src/drag_icon.rs  Wayland drag icon surface and repaint
      src/overlay.rs   Shared layer menu and window dialog presentation
      src/overlay/draw.rs  Buffered overlay painting and frost regions
      src/overlay/place.rs  top-anchored dialog placed a fraction down the measured output
      src/overlay/role.rs  surface role and window dialog description
      src/overlay/activation.rs  fresh activation tokens on menu confirmation
      src/overlay/clipboard.rs  clipboard dispatch for overlays
      src/overlay/menu/input.rs  menu input dispatch and editable fields
      src/overlay/menu/pointer.rs  required overlay hit routing and feedback invalidation
      src/pointer.rs  Wayland cursor mapping and pointer frame pacing
      src/animations.rs  shared animation preference
      src/motion.rs  motion preferences and finite transitions
      src/result_artwork.rs  worker-loaded desktop icons and fitted image thumbnails
      src/named/region.rs  named surface painting over a uniform backdrop
      src/text_field/  Wayland clipboard transfers for toolkit text fields
      src/text_field.rs  Wayland editing input and credential storage
  support/
    log/             lib `stilra-log`: session marker, component diagnostics, app append files, rotation and crash reports
    trace/           lib `stilra-trace`: bench trace, per-thread profiling, Chrome export and profile control
      src/profile/contract.rs  versioned profiler evidence fields
      src/profile/exit.rs  bounded short-lived process exit spool
    test/            lib `stilra-test` (dev only): sandbox, process cleanup, fd waits, capture fixtures, parser robustness
    profile/         Python stdlib profile library: live and sandbox capture, rolling dumps, guided capture, live bisect, procfs and AMD DRM sampling, Perfetto merge, frame miss attribution, GPU/client analysis
      stilra_profile/contract.py  profiler evidence reader and coverage predicate
      stilra_profile/compare.py  paired profile diff and gate
      stilra_profile/evidence.py  capture identity and exit spool ingestion
      stilra_profile/frame_evidence.py  collector registration and coverage for frame attribution
      stilra_profile/memory.py  procfs mapping attribution and retained allocation ranking
      stilra_profile/gpu_jobs.py  Joined queue, pass, dependency and budget records
      stilra_profile/perf.py  opt-in perf subprocesses and build-ID-checked callchain decoding
      stilra_profile/perf_symbols.py  mapped file offsets and split DWARF inline symbol lookup
      stilra_profile/repaint.py  repaint wait coverage, deadline evidence and surface paths
      stilra_profile/stack_windows.py  stack window joins and exclusive CPU attribution
      stilra_profile/stacks.py  stack report and retained heap evidence
      stilra_profile/services.py  observed service stages and process, request and surface joins
scripts/             entry points behind `just` recipes, grouped by purpose
  journey/           private host and guest logins, app interactions and frame assertions
    focus_geometry.py  focus marks and floating outlines in recorded frames
    panel_sections.py  Quick Settings section and full dashboard interactions
    panel_calendar.py  Calendar input, frost and reversible reveal interactions
    panel_resources.py  Quick Settings resource readings and private kernel counters
    vpn_prompt.py    VPN activation cancellation and movable dialog interactions
    sharing_picker.py  ScreenCast picker input and frame checks in the WebRTC journey
    portal_feedback.py  Portal action, disabled state and region cursor and frame assertions
    shot.py, shot_surfaces.py  default-theme capture command and surface states
    screenshot_destination.py  screenshot journey export and Files picker probes
    launch_survival.py  app lifetime across Files and panel exits
    dock_launch.py   dock launch pulse, restart survival, Do Not Disturb restoration and no-window expiry
    dock_drag.py     dock drop negotiation, insertion frames, saved order and launch
    dock_drag_fixture.py  Files drag input and dock app artwork fixtures
    dock_menu_pin.py  running portable and installed app menu pins across panel restarts
    dock_preview_grid.py  live overflow thumbnails, keyboard focus and scrolling
    apps.py          terminal, launcher, browser and application logs
    seek.py          XDG apps, image thumbnails, default handlers, clipboard and focus restoration
    files_launch.py  launch and trace Files, run scripts, AppImages and a real terminal
    files_custom.py  custom menu action and editor launches with hostile paths
    files_menu_restart.py  configured background menu order restored after a Files restart
    files_feedback.py  Files pointer action and cancellation assertions
    files_removable.py  Files sidebar and Flash interactions with a private UDisks peer
    files_scroll.py  retained Files rows after wheel input
    files_submenu.py  Files submenu hover, aim and keyboard assertions
    files_open.py  Files folder opening from the keyboard and sidebar
    files_views.py   Files tile and details frames at fractional scale
    files_marquee.py Files gesture selection frames at fractional scale
    files_grid_caption.py  Files artwork backing and caption clearance at fractional scale
    files_details.py  Files Details text, sort and resize probes
    panel_tray.py    StatusNotifier registration, activation, menu and disappearance
    panel_tray_preferences.py  Tray order, visibility, overflow and managed config restart
    profile_stacks.py  stack capabilities and symbol build identity in the terminal journey
    profile_wrap.py  rolling profile retention and compositor residency with keyboard input
    profile_gpu.py  GPU attribution through profiled terminal repaints
    profile_services.py  component milestones and exit evidence from desktop interactions
    visuals.py       wallpaper, frame predicates and config reload
    config_reload.py  visible managed config reloads and generation changes
    windows.py       window actions and drag frame observations
    window_retile.py  terminal outline checks during layout changes
    window_reservations.py  silent app mapping, numbered tile and X11 activation checks
    x11_activate.py  raw X11 client that maps a window and requests its activation
  fixtures/          headless display and input helpers
    demo-wallpaper.png  default wallpaper for private demos and shots
  bench/             benchmark scenarios, desktop procfs sampling, shell frost, Stage 2 capture and comparisons
    bench_files_ram.py  isolated thumbnail residency, frame pixels and fill time across Files views
    bench_color.py   matched ICC, night-light and uncorrected output workloads
    bench_ram.py     paired private desktop workloads and per-process memory reports
    bench_ram_capture.py  screenshot editor and clipboard memory milestones
    bench_ram_greeter.py  isolated greeter residency and private greetd handoff
    bench_ram_services.py  private service reply milestones for desktop trials
    bench_wallpaper_ram.py  paired slideshow residency and rotation measurements
    bench_components.py  Stage 2 wallpaper kernel rows
    bench_idle.py    private desktop companion setup for settled process counters
    idle-desktop     sustained full-desktop idle CPU, wakeups and PSS per process
    bench_stage2_host.py  host CPU slot and sandbox report publication
    bench_startup.py  private cache and first frame measurements for app launches
    bench_startup_desktop.py  greeter, login, desktop frame and session service measurements
  lib/               shared script helpers
  checks/            lint policies and caches
    check-packages.py  isolated Cargo checks for binary crates and shared libraries, run by `just check`
  hooks/             agent and git hooks
  dev/               development, review, merge and session helpers; `cloud-shell` enters the dev shell where GitHub tarballs are blocked
    agent-cleanup.py  Paseo assignment reclamation after handoff verification, merge and startup
    agent_cleanup_cache.py  disposable tool cache classification for assignment reclamation
    agent_cleanup_fixture.py  private mock workspaces and assertions for cleanup tests
    agent_cleanup_state.py  Git checkout identity and Paseo workspace inventory for reclamation
    agent_lead_message.py  deliver handoff lines to the parent agent through Paseo
    agent_session_review.py  record per-session transcript findings before assignment cleanup
    session-digest.py  compact assignment timelines and indexed evidence lookup
    test-agent-cleanup.py  private daemon integration check for assignment cleanup
    stilra-logs      log reader and support bundler installed by the wm package
```

## Ownership

- Packages contain component policy. Build shared code in `libs/<layer>/<part>/`. Package crates use their own component and shared libraries. Components communicate through protocols and D-Bus. See [crate checks](../scripts/checks/check-crates.py).
- Core layout, focus, config and action definitions live in `wm-core`. Dispatch lives in `wm`.
- `wm-core/src/focus/tiling.rs` selects workspace layouts and updates tile geometry. The compositor supplies the output's logical size separately from its usable canvas area.
- The workspace model caches full-layout column rectangles for drag hit testing and preview paint.
- `wm-core/src/focus/reservations.rs` fits vacant and occupied app tile slots using the same column geometry.
- `wm/src/render/overview/` shares real workspace scene placement, desktop frost and card state between software and Vulkan composition.
- Compositor I/O lives under `packages/wm/wm/src`. Backends own display and device integration, `handlers/` owns protocol requests, `state/` owns surfaces and scene state, and `capture/` owns capture pixels and pacing. Interactive resize skips relayout while the requested client size changes but the committed scene stays fixed.
- `input/key_delivery.rs` delivers focused key events and tracks held presses.
- `screenshot` uses the shared `stilra-app` capture editor, `stilra-wlclient` still capture and data control, and `stilra-image` PNG encoding. It reuses screenshot pixels and weighs PNG effort against publication latency and bytes. The capture editor keeps tool availability and capture options in `toolbar/controls.rs`. Its `destination.rs` opens the optional Files picker through `stilra-desktop` and keeps the capture while browsing. wm supplies the visible window and output targets through the optional launch path.
- The editor's `raster` module positions and shades captured frames. The capture controller owns the target and delay. The toolbar places shared controls and anchors the annotation settings.
- The portal owns D-Bus, grants, picker, and PipeWire delivery. The panel owns rail, dashboard and service policy. Files owns view, navigation and worker policy.
- Kernel calls belong behind safe wrappers in `libs/platform/sys`. Shared GUI code belongs in `libs/toolkit` or the shell facade. End-to-end tests belong in `scripts/journey/` with package fixtures.
- Screenshot journey annotation interactions live in `scripts/journey/screenshot_annotations.py`.
- Seek's folder search journey and native captures live in `scripts/journey/seek_folders.py` and `scripts/journey/seek_shot.py`.
- External launcher placement journeys live in `scripts/journey/look_placement.py`.
- Native host journey output variants live in `scripts/journey/output_variants.py`. `host.py` drives one worker; `suite.py` runs workers in parallel. Design captures and failure crops live in `captures.py`, the Files capture tour in `files_capture_tour.py`, `just frame` in `frame_tool.py` and `just break-check` in `break_check.py`.
- Files sidebar input lives in `sidebar/input.rs`. The Files journey checks disclosure and destination feedback in `scripts/journey/files_sidebar.py` and zoom continuity in `scripts/journey/files_zoom.py`.

## Docs

- [Whole desktop reuse audit](research/2026-12-07-whole-de-reuse-audit.md)
- [Pointer feedback coverage](research/2026-12-07-pointer-feedback.md)
- [Desktop security review](research/2026-12-07-desktop-security.md)
- [Advanced optimisation research](research/2026-12-08-advanced-optimisation.md): RAM, GPU and CPU techniques ranked per owner
- [Performance audit 2026-12-08](research/2026-12-08-performance-audit.md): cut-short sweep, ranked candidates and worker briefs
- [Performance audit](performance-audit.md): audit agent ranks offenders and writes baseline and worker briefs before each optimisation round

- [Desktop journey coverage](journey.md)
- [Widget inventory](research/widget-inventory.md)
- [Shell client API](app-api.md): client facade
- [Coding guidance](coding-guidance.md): code style, preferences, agent tooling, hot-path design and performance measurement
- [hardware-test.md](hardware-test.md): owner-run KMS acceptance
- [behavior.md](behavior.md): behavior and configuration
- [Trace contract](trace.md): event names, payloads and timing
- [Desktop profiling](profiling.md): capture and report guide
- [Profiler gap audit](research/2026-12-07-profiler-gap-audit.md). Frame export lives in `packages/wm/wm/src/profile/frames/`, with presentation decoding in `timeline/presentation.rs` and terminal journey assertions in `scripts/journey/profile_frames.py`.
- [nix.md](nix.md): Home Manager and NixOS configuration
- [roadmap.md](roadmap.md): current and missing work
- decisions: [0001](decisions/0001-dependency-policy.md), [0004](decisions/0004-screen-sharing.md), [0005](decisions/0005-files-worker-lanes.md)
- [benchmarks/README.md](benchmarks/README.md): bench tool, scenarios, method; [usage profile](benchmarks/usage-profile.md), [cost ranking](benchmarks/cost-ranking.md)
