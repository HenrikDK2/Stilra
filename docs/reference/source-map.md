# Source map

Use `git grep -n -w NAME -- PATH` for definitions and callers, or `stilra-dev layout-tests WORD` for a crate's test files, journeys and owning doc. Preserve the indentation of the first fenced block. Packages own behavior; shared libraries provide mechanisms.

```text
packages/<component>/<crate>/
  stilra-wm/         tiers, lowest first: wm-testkit, wm-core-api, wm-settings, wm-desktop-model, wm-core, wm-portal-picker-ui, wm-portal-picker, wm-portal-core, wm-portal-capture, wm-portal-shortcuts, wm-output, wm-effects, wm-buffer, wm-gpu, wm-kms-api, wm-kms-timing, wm-kms-heads, wm-kms-scanout, wm-kms-plan, wm-kms, wm-ctl, wm-capture, wm-session-api, wm-spawn, wm-session, wm-profile-probe, wm-profile-report-api, wm-profile-memory, wm-input, wm-xwayland, wm-trace-model, wm-view-model, wm-surface-model, wm-capture-model, wm-commit-model, wm-seat-model, wm-surface-proto, wm-boot, wm-selection, wm-scanout-model, wm-diagnostics-model, wm-shell-model, wm-state, wm-ops-base, wm-capture-window, wm-anim, wm-commit-dmabuf, wm-commit, wm-commit-shm, wm-focus, wm-scene, wm-window, wm-testbed, wm-links, wm-idle, wm-render, wm-gpu-paint, wm-commit-intake, wm-compose, wm-commit-pixels, wm-hdr, wm-color-ops, wm-capture-ops, wm-dispatch-base, wm-capture-proto, wm-input-base, wm-proto-base, wm-dnd, wm-gpu-scene, wm-gpu-frame, wm-backend-kms, wm-backend-display, wm-backend-loop, wm-commit-apply, wm-window-ops, wm-shell-proto, wm-input-ops, wm-xwayland-ops, wm-lifecycle, wm-profile-glue, wm-profile-report, profile-base, profile-symbols, profile-proc, profile-memory, profile-frames, profile-gpu, profile-stacks, profile-trace, profile-report-cli; then wm
    main/            bins: stilra-wm (I/O/protocols/devices/surfaces/State; src/commit applies client commits, src/window_management arranges and layers windows, src/handlers sweeps dead objects, src/scanout builds direct-scanout plane requests), stilra (report/shortcuts)
    journey/         wm-journey: bin journey-wm (private compositor for app journeys), `testing` the compositor in one test process
    flow-client/     wm-flow-client: example flow-client (journey Wayland client)
    core/            config, layout, actions, re-exports focus from desktop-model, trace Event/sink, Damage/output pixels, pointer image/blending; no unsafe
    output/          outputs, scale/apply, surface placement/resampling
    effects/         blur grids/regions, paint order, backdrop damage history
    buffer/          client shm/dma-buf/solid buffers: budgets, row hashes and diffs, copy worker, dma-buf validation, CPU copies, Y'CbCr decode, staged values
    gpu/             Vulkan canvas, upload damage, capture readback, staging, SHM import, device-loss recovery, GPU profiling, dumb-buffer mirror, --renderer
    kms/             KMS plans/options, planes, scanout requests/retry/caps, flip timing, color persistence, display keeper process; heads: CRTC/plane routes, fallback modes, monitor identity and hotplug settling for several monitors
    ctl/             stilra-ctl socket, hdr line protocol and switching over a Target; compositor side: main src/ctl/live.rs
    capture/         client-buffer views, damage/copies/downscale, exclusion overlays, pointer, share rings/slot writes/frames/trace, copy worker, direct-capture policy and client identity
    session/         wm-session: bin stilra-session (launcher); bin glue over wm-spawn; greeter process, realtime scheduling, idle battery/ScreenSaver, stage and veil values in api/; report writes session logs/facts/config as DEFLATE ZIP
    input/           seat, key routing/delivery, modifiers/layouts, touch, pointer space, pointer cursor and themes
    profile-probe/   motion/surface/app-id profiler instants; no State
    spawn/           wm-spawn: resolve/spawn/respawn/reap commands, companions, polkit agent, portal, screenshot tool; no State
    trace-model/     wm-trace-model: compositor trace payload types and their text/profiler rendering; no State
    desktop-model/   wm-desktop-model: window model (desktops, workspaces, monitors, tiling, focus); wm-core re-exports it
    view-model/      wm-view-model: window style, message banner, night light schedule, HDR output settings, HDR policy and replayed SDR pieces, color control overrides, SDR white ease, SDR and HDR output stages, login log lines, frame clock, overlays, notice, bell flash, slow-frame counts, outputs with their monitor settings, color-management and DRM-lease objects; no State
    surface-model/   wm-surface-model: toplevel icons, xdg-foreign registry and configured-size, map-log and frame-callback state, shell roles, surface regions and look (decoration, material, corner radii), configure and window-geometry records; no State
    capture-model/   wm-capture-model: capture sessions, streams, delivery, exclusions, consent and portal share state; no State
    capture-window/  wm-capture-window: capture source geometry, surface-tree walk and window compositing
    commit-model/    wm-commit-model: release queues, fences, timing, direct leases, explicit-sync and placement values, content hints, cursor pixels, the shm recovery source, the committed and HDR images and per-surface frame state, surface scale and downscale pacing, the dma-buf commit queue and subsurface trees; no State
    gpu-model/       wm-gpu-model: shm holds and udmabuf imports, panel scratch, simulated-work counters, banner, LUT and pointer-sprite texture records; no State
    seat-model/      wm-seat-model: window drag, resize axis, idle values, MIME bounds, Xwayland client data, disconnect count, cleanup gate, session state, session lock and its surface role, pointer motion coalescing, hit cache, hover-focus state, the input lock, pointer state, gesture, input-source, virtual-input, shortcut-recorder, tablet and drag-grab records and the seat's handler parts (`SeatHandlers`); no State
    scanout-model/   wm-scanout-model: direct-scanout record, plane request, framebuffer imports, primary-plane damage clips, composed targets, dumb buffers, cursor plane, retired framebuffers and the per-monitor views; no State
    shell-model/     wm-shell-model: input-method, selection, popup and shell state the handlers drive; no State
    state/           wm-state: `State`, `Surface`, the renderer and animation records, id index and parents; above the model crates
    ops-base/        wm-ops-base: the lowest behaviour over `State` (storage tracing, idle blanking, notice banner, socket, dump protection)
    anim/            wm-anim: animation behaviour over `State` (dock peek, tiling drop zone, workspace swipe, focus indicator)
    commit-dmabuf/   wm-commit-dmabuf: dma-buf commit behaviour over `State` (held buffers, release, scanout feedback, sampling mode, renderer damage)
    commit-shm/      wm-commit-shm: SHM commit behaviour (warm-page release, commit digests, settled frames, renderer holds)
    scene/           wm-scene: effect geometry, capture exclusions and underlay, desktop fill, HDR SDR shadows
    window/          wm-window: `State` construction, outputs, explicit sync and fences, overview scene, companions, portal client
    testbed/         wm-testbed: bare-`State` fixture for unit tests above `wm-window`; dev-dependency only
    links/           wm-links: traits of `State` the crates above call, seat, popup and foreign-link upkeep, portal shortcuts, X11 key routing, panel capture and notification holds
    idle/            wm-idle: idle stage and notification deadlines, stage actions, power supply events
    render/          wm-render: frame entry and presentation, views and visibility, frame callbacks, window animations, overview, GPU capture readback, HDR capture streams
    commit-pixels/   wm-commit-pixels: dma-buf import and lease, shm copies, lazy content, resampling, corner detection and the HDR import of a new buffer
    commit/          wm-commit: surface commit behaviour (color, representation, viewport damage, content hints, resize padding)
    focus/           wm-focus: subsurface, popup and drag-icon placement, pointer hit test, modal blocking
    gpu-paint/       wm-gpu-paint: renderer leaves over `State` (banner, colour tables, pinned uploads, primitives, HDR foregrounds, small scanout helpers), veil display, SDR hardware switch, renderer callback retirement
    commit-intake/   wm-commit-intake: cursor surfaces, sampled dma-bufs, lazy uploads, downscale snapshots, share indicator colours, arrange configures and surface target scale
    compose/         wm-compose: plane scene, mirror painting, effect propagation, GPU targets and audit, ghosts, pointer-follow focus
    color-ops/       wm-color-ops: output colour orchestration on State: brightness, night light, colour control, white easing, per-output HDR switches
    capture-ops/     wm-capture-ops: capture sessions, pacing, consent, share state and dialogs, plus autostart, close pictures and surface scale
    dispatch-base/   wm-dispatch-base: pending-state marking, dispatch macros, sandbox listeners, output globals, the output cycle (plugging, placing, scaling)
    capture-proto/   wm-capture-proto: capture protocol dispatch on State (ext image capture, wlr screencopy, portal share)
    surface-proto/   wm-surface-proto: surface protocols (viewport, colour, dma-buf, sync, presentation) and deferred dma-buf commits
    input-base/      wm-input-base: pointer delivery and grabs, layer placement, X button forwarding, tile drop preview
    proto-base/      wm-proto-base: small protocol globals (cursor shape, tablet, gestures, input lock, idle, bell, drm lease, output power, toplevel icon, panel helpers)
    selection/       wm-selection: clipboard and primary selection, data control, data sources and offers
    boot/            wm-boot: command-line options, the render device capability and the startup wait for a display
    gpu-scene/       wm-gpu-scene: what a frame draws (scene, effects, HDR scene, occlusion, overview) and what the renderer keeps
    gpu-frame/       wm-gpu-frame: composing a frame, dma-buf imports, direct scanout and recovery after a lost device
    commit-apply/    wm-commit-apply: running one commit and first-buffer window placement
    window-ops/      wm-window-ops: arranging, overview controls, role reset and unmap, window dragging
    dnd/             wm-dnd: drag and drop, data devices and toplevel drag
    shell-proto/     wm-shell-proto: toplevel, dialog, export, popup placement and toplevel-list protocols
    lifecycle/       wm-lifecycle: cleanup, roles, per-pass work, session lock, shell roles, virtual input, workspace and panel requests, surface and subsurface requests
    input-ops/       wm-input-ops: input devices, keymaps, layouts, key and pointer delivery, focus, gestures and key bindings
    xwayland-ops/    wm-xwayland-ops: the window-manager host, client reconciliation and X11 requests on compositor windows
    backend-kms/     wm-backend-kms: the KMS layer below the display session
    backend-display/ wm-backend-display: monitors, DRM events, startup planes, HDR switch and handoff
    backend-loop/    wm-backend-loop: KMS session, seat input, pause, resume, hotplug, headless and fake clock
    hdr/             wm-hdr: HDR shadow planning and paths, GPU shadows
    profile-glue/    wm-profile-glue: control socket, memory gauge walk, session and client metadata, issue-report facts
    diagnostics-model/ wm-diagnostics-model: map deadline timer, profile capture requests and the issue-report worker; no State
    profile-report/  profile bundle writers: frames.jsonl timeline, off-loop writer, trim; `compositor/` writes dumps and checkpoints from State
      memory/        wm-profile-memory: smaps, allocator and surface-peak memory snapshot writers; no State
    xwayland/        Xwayland process, X11 WM, clipboard; compositor boundary: src/host.rs::XwmHost
    bench/           bin: stress clients: key/pointer injection, surfaces, portal casts
    profile/         bin stilra-profile: CLI, live capture, rolling dumps, workload, sandbox, evaluation tests
    profile-base/    profiler events, evidence rows, capture files, host and progress helpers
    profile-symbols/ perf runs and symbol resolution, tool diagnostics
    profile-proc/    /proc, DRM and resource sampling, GPU state, metadata, capture session
    profile-memory/  memory snapshots, mapping summaries and diagnostics
    profile-frames/  frame analysis, episodes, profiler rules and the span source map
    profile-gpu/     GPU clients and jobs, flows, attribution, repaint and surface reports
    profile-stacks/  stack windows, idle motion/dispatch/budget, work accounting
    profile-trace/   trace loading and merge, gauges, services, session segments and zips
    profile-report-cli/ offline report build and scores
    portal/          bin stilra-portal: xdg-desktop-portal backend (Access, ScreenCast, Screenshot, Settings, Inhibit); grants
    portal-core/     private wm connection, capture messages, bus reply steps, state-file format
    portal-capture/  PipeWire stream producer
    portal-shortcuts/ GlobalShortcuts: binding, management, remembered triggers
    portal-picker/   overlay host, consent/access/color/region dialogs, SlotPixels; re-exported by wm-portal
      ui/            picker model, layout, input, painting, shortcut dialog, source grants, trigger parsing/title globs
  stilra-wallpaper/
    main/            bin stilra-wallpaper: layer-shell background, slideshow/transitions
  stilra-notifications/
    main/            bin stilra-notify: session notifications/native toasts
  stilra-panel/
    main/            bin stilra-panel: layer-shell panel
    media/           notification history, player/artwork via stilra-mpris, audio via stilra-pulse
    system/          controls/state via stilra-network, stilra-bluetooth, stilra-upower
  stilra-launcher/
    main/            bin stilra-seek: keyboard overlay for apps, filenames, arithmetic
  stilra-polkit/
    main/            PolicyKit challenges, NetworkManager secrets, SSH askpass
  stilra-osd/
    main/            bin stilra-osd: command/device policy, TimedOverlay indicators, Overlay power menu
  stilra-greeter/
    main/            greetd login screen
  stilra-lock/
    main/            bin stilra-lock: LockViews/Runtime::run_lock; PAM validates unlock/auth/account
  stilra-screenshot/
    main/            bin stilra-screenshot: still capture/annotation
    annotations/     screenshot-annotations: marks, effects, history, selection, raster/damage
    toolbar/         screenshot-toolbar: toolbar layout, hit-testing, controls, style popover
    editor/          stilra-screenshot-editor: Wayland capture/paint/input/export through stilra-app
  stilra-image-viewer/
    main/            bin stilra-image-viewer: still viewer/Files picker; decode/input here, view/layout/paint in stilra-ui
  stilra-task-manager/
    core/            crate task-core: process identity, actions, typed errors, formatting
    metrics/         crate task-metrics: procfs/sysfs/GPU/identity sampling
    views/           crate task-views: App state, layout, table/tree, performance series, popups, input
    paint/           crate task-paint: cards, table, performance plots, overlays
    main/            crate/bin stilra-task-manager & stilra-priority: runtime/process control
  stilra-files/
    main/            bins stilra-files (manager/native selection), stilra-files-portal (activatable FileChooser), stilra-files-remove (polkit helper)
    core/            compact listings, views/selection, history/undo/bookmarks, operation names
    ops/             loader/operation lanes
    samba-admin/     polkit helper: Samba shares, share-only people, devices, bans, trusted networks
                     api/ for shared types, client/ for requests and state views
    share-guard/     root service: firewall sets, Samba connection check, owner Allow/Block notices
libs/
  platform/
    file-uri/        local filesystem URI encoding/decoding for non-UTF-8 paths; shared by os and the repository tools
    display/         EDID/CTA/DisplayID, luminance overrides, DRM HDR metadata
    disk-image/      optional xz expansion, cancellable streaming writes, byte-for-byte FD checks
    sys/             syscalls, event loop/clocks (a batched wait can deliver a timer that was re-armed since: read it with `Timer::expired`), memory/shared mappings, thread scheduling
                     runtime/ owns clocks, polling and limits, mapping/ owns mappings and signal handling
    sys-display/     DRM/KMS, device discovery/VT, evdev
    sys-dmabuf/      udmabuf, shm pool, shm-dmabuf import and route (wm, gpu, capture, colors, icons)
    sys-net/         netlink, dial, socket helpers, xattr, zstd
    sys-pixels/      SIMD color rows (SDR/HDR/PQ/3D LUT), bilinear resampling, capture ARGB blend
    sys-proc/        child-process output capture, named anonymous maps, map cleaning
    sys-profiling/   perf CPU sampler, heap sampler/allocation probe (largest allocation, live peak)
    sys-vulkan-ffi/  raw Vulkan layouts, loader, instance, result codes
    sys-vulkan-device/ device selection, queue, formats, timestamps, allocation ledger
    sys-vulkan-import/ dma-buf copies and sampled imports with implicit fences, test buffer producer
    sys-vulkan-memory/ staging buffers and their reuse, device images, textures, copy regions
    sys-vulkan-pipelines/ pipelines and their cache, command submission, simulation counters
    sys-vulkan-resources/ descriptor images, render targets and dma-buf textures
    sys-vulkan-frame/   canvas state, command slot, uploads, screens and profiling
    sys-vulkan-commit/  client commits, shared-memory sources and texture readback
    sys-vulkan-effects/ layers, blur, downscale and HDR quads
    sys-vulkan-hdr/     HDR scene, capture, display encoding and mirror
    sys-vulkan-canvas/  public Canvas, Uploads and Paint types over the crates above
    sys-vulkan/      facade re-exporting sys-vulkan-canvas as `vk`; SPIR-V shaders
                     api/ defines shared graphics types and device contracts
    os/api/          xdg paths, AtomicWrite, private sockets, program names, random values, base64, sha256 and time::scale
    os/              reexports os-api plus filesystem trees, URI, archive, random hex, Linux CPU/RAM samples
                     files/ owns file trees, archive handling, mount info, permissions and filename folding
    scale/           Scale (1/120), logical/physical rounding, orthogonal transforms, Rect/Region; UI/Wayland/capture edges
    time/            TZif TimeZone, LocalTime::now, Date/MonthSelection, clock/filename formats
    input/           pointing-device logic; no I/O
    keymap/          xkbcli layout compilation; XKB v1 evdev/modifiers to keysym/text
    microbench/      std-only harness of crate benches/ targets (`just bench`): calibration, samples, pair/switch arms, counters, CPU pinning, JSON lines
  protocol/
    x11/             nonblocking connection/packets, EWMH/ICCCM metadata
    protocols/       generated server/client bindings of the five Wayland XMLs (share, panel, share-launcher, blur, test-control), scanned once
    share-protocol/  wm_share_v1, opt-in damage-driven thumbnails
    dbus/            wire client/object server, optional Unix FDs, RTKit; decode memory budget, undecodable messages dropped, replies accepted only from the called peer
                     wire/ owns typed messages and encoding
    pipewire/        native codec/client-node state machine
                     codec/ owns protocol, clocks and shared I/O buffers
    wlclient/        app-owned Wayland loops: Source, Deadline, ClientWait
                     transport/ owns low-level client communication
  toolkit/
    image/           codecs, opaque raster packing, scaling/previews, backdrop blur/slideshows
                     api/, decode/, encode/, render/, thumbnail/, wallpaper/ separate pixel data from operations
    raster/          antialiased fill/stroke, rounded rectangles/shadows/icons, premultiplied blits/masks
    icons/api/       desktop keyfile scanner
    icons/           cached window/freedesktop icons; reexports keyfile; worker AppImage/PNG/SVG/file symbols; raster sources capped at 16 Mpx by header; themed rasters shared across apps in a private per-user disk cache (disk). Misses expire after 30 s and searches periodically reopen GTK indexes. Each resolver retains up to 32 recent writes (2 MiB), batches publication and drains the UI queue on its last request
                     pixels/ owns raster data, themes/ owns lookups and caching
    svg/             static paths/shapes/gradients/transforms/clips/simple CSS over stilra-raster
    font/            TrueType/OpenType, variable weights, glyph cache/line layout; HarfRust shaping
    ui/              widget library over stilra-ui-core (re-exported); breadcrumbs share measured keyboard and pointer targets after truncation
                     controls/, dialogs/, lists/ and previews/ group related widgets
    ui-core/         geometry, damage, theme, paint, text, input, scroll, text edit, Brush/Banner/workspace grid; all stilra-wm links (no widgets)
                     paint/ owns painting and text
    color/           pure HDR/SDR models/transforms
  services/
    desktop/api/     ini sections and Locale matching over icons/api keyfile
    desktop/         .desktop localization/NoDisplay/Exec/StartupWMClass; reexports desktop-api parsing; data/stilra.desktop stock session entry, data/stilra-session.target systemd graphical user target
                     entries/, launch/, picker/ and search/ own application data and operations
                     Applications (IDs/menus/MIME); MimeParents (subclasses); MimeGlobs (globs2)
                     AppGroups (bookmarks/windows/detached launches); installed wayland_sessions
                     file_picker (Files requests/results/child lifecycle); Launch/Children (clean env, setsid/activation, capture/reap)
    mpris/           session-bus players, borrowed snapshots, on-demand position/transport
    tray/            StatusNotifier watcher/host, item snapshots/actions, per-sender item cap
    notifications/   protocol/bounded history/hints, panel snapshots; file paths (`image-path`, absolute icon, `sound-file`) only from unconfined same-user senders, else `image-data`
    dbusmenu/        remote menu pages/actions/signals
    network/         NetworkManager mirror, borrowed Wi-Fi/Ethernet/VPN, async commands, active-network identity (profile + SSID or gateway MAC) with change flag, optional Secret Service agent
                     api/ owns identity and events, client/ owns NetworkManager communication
    announce/        name a device announces (Bonjour/NetBIOS/LLMNR), asked of the device only, with a timeout; safe-name cleaning and the shared filter for untrusted names (`reorders`)
    bluetooth/       BlueZ mirror, borrowed adapters/devices, outgoing pairing agent
    upower/          battery aggregation/snapshot ownership
    udisks/          filtered UDisks2 mirror, async mount, sequential unmount/lock/power-off
    login/           accounts/session lookup, seat/device leases, sleep inhibitors/logind
    polkit/          authority/session registration, identity expansion, helper dialogue
    greetd/          framed greetd JSON requests/PAM replies
    backlight/       sysfs discovery/cache/scaling/change FD
    config/          lexer/diagnostics/value parsers; Look colors/fonts over stilra-color Theme; layout-preserving edits, atomic defaults/component blocks
    pulse/           sinks/sources/playback; one percent conversion (`Endpoint::percent`, `volume_raw`); source_mute changes on write acknowledgment
  facade/
    lock-screen/     lock/greeter wallpaper, identity/paint/sign-in through stilra-app
    app/             views/frost, runtime/services, worker delivery
                     runtime/, surfaces/ and artwork/ own event delivery, views and assets
  support/
    log/             session markers, diagnostics/app logs, rotation/crash reports
    trace/           journey/bench trace, thread profiling, Chrome export/profile control
                     resources/ owns resource sampling
    test/            test-only sandbox/process cleanup, FD waits, capture fixtures/parser robustness
    unit/            test-only libtest-style harness for unit tests compiled into a lib (stilra-wm `--test unit`)
    unit-macros/     `#[stilra_unit::test]`: registers a unit test before main
    json/            ordered JSON, Python-compatible profiler output; strict parse (last duplicate key wins, depth 128, 64-byte numbers, no lone surrogates)
    fakes/           test-only lib/bin: D-Bus peers (NM/UDisks/polkit/keyring/Pulse/greetd/file chooser), X11 clients
    journey/         test-only tier-1 Rust journeys; private compositor/virtual clock
    journey-boot/    test-only lib; bin journey-boot: real-session greeter/lock/terminal/notifications/profiler/Firefox/dmabuf, gate/ram
    wm-control/      test-only control of a running compositor, shared by wm's fixture and the journey harness
    fixtures/        stilra-fixtures: replayable synthetic stress inputs for benches
    score/           performance score areas, weights and gauge keys (profile report, stress-batch)
tools/
  dev/               bin stilra-dev; depends on stilra-tool-common, stilra-file-uri and regex-lite
    src/checks/      check-* / lint / documentation links
    src/ops/         gate/verdict/test-crates/review
    src/tables/      `tables` command: checked-in keysym and filename-fold generators (just tables)
    tests/           tooling/launcher tests
  devtools/          standalone Cargo workspace (Rust symbol lookup, run, kit)
  common/            stilra-tool-common: cargo/git/JSON/TOML/regex-lite/process helpers; launcher/ includes its inflate.rs and sha256.rs
  launch/            bin stilra-launch: private sessions/sandboxes, target seeding
  launcher/          std-only validator that builds or runs the cached host tools
  vmtest/            bin stilra-vmtest: NixOS VM test helpers
  perf/              techniques.toml, the technique register
  zerotier-import/   bin stilra-zerotier-import: offline ZeroTier member directory importer (std only, NixOS unit)
  bench/             bin stilra-bench: stress, crate benches; no stilra-dev dependency on it
tools/scripts/             thin wrappers; logic in stilra-dev/stilra-bench
  dev/               dev shell, private session/sandbox, cloud-setup, tty-check (wrapper of `stilra-dev tty-check`)
  checks/            lint baselines/allowlists/caps, dependency register, shader pin; checks implemented in tools/dev
nix/                 packages, NixOS/Home Manager modules, VM test: nix/tests/session.nix
  sunity-cursors.nix  compositor cursor theme
  rust-toolchain.toml  pinned nightly for development builds, checks and tests
  rust-toolchain-release.toml  pinned stable for nix packages, release and VM tests
docs/                usage guides, contributor guides and exact reference data
  usage/             installation, CLI, configuration and desktop behavior
  development/       build, checks, design, maintenance and scoped agent policies
  reference/         source map, trace format and profiler rules
```

## Buffer path

The compositor uses [lazy uploads](../../packages/stilra-wm/commit-pixels/src/lazy.rs), [GPU-held SHM buffers](../../packages/stilra-wm/gpu-frame/src/shm_holds.rs) where supported, and CPU readback for consumers that need pixels. [Commit handling](../../packages/stilra-wm/commit-pixels/src/fast.rs) and [renderer setup](../usage/display.md#renderer-selection-and-recovery) define the current paths.
