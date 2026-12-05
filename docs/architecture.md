# Architecture

`wm`: Wayland compositor on `wayland-*` crates only (`decisions/0001-dependency-policy.md`).

## Layout

```
packages/<component>/<crate>/   folder = cargo crate name; libs/<layer>/<part>/: crate `stilra-<part>`, code several packages use
  wm/                compositor, session launcher, portal, wallpaper, calibration and bench tools
    stilra-session   session launcher
    stilra.desktop   Wayland session entry
    wm/              bin `wm`: compositor process (I/O, protocols, wiring)
      tests/support/  flow clients, with invalid session-lock requests in session_lock_client.rs
      src/state/pixel_storage.rs  page-aligned shared-memory pixel storage
      src/capture/   capture core: sessions (lifecycle), frames (ext and wlr), copy, damage, flush, target, trace; window sources, pointer image, exclusions (exclude, overlay, underlay); ring, sources, pacing (decision 0004)
      protocols/     share launcher XML
    wm-core/         lib `wm-core`: pure WM model (no I/O, no deps, no unsafe)
      src/config/parser/blocks/columns.rs  layout column names and indices
    wm-bench/        bin `wm-bench`: key and pointer injection, latency/resource measurement; bench_drag.py measures held grabs; bench_session.py runs private sessions, bench_proc.py samples their resource windows
    wm-calibrate/    bin `wm-calibrate`: fullscreen output calibration client
      src/step.rs    calibration step order, value ranges and increments
    wm-portal/       bin `wm-portal`: xdg-desktop-portal backend (ScreenCast, Screenshot, GlobalShortcuts), grants, PipeWire stream producer, picker; decision 0004
      src/picker.rs  picker seam (`Picker` trait, test hook); picker/ holds the UI: host*.rs lifecycle (host_bind.rs, bind_ui.rs and bind_ui/, bind_keys.rs, bind.rs: GlobalShortcuts approval and management dialogs and their test script), events, paint, outcome; surface.rs configures one-slot `stilra_app::NamedView` overlays; session.rs and input.rs Wayland state; feed.rs, thumbs.rs wm_share_v1 data and live thumbnails
      src/shortcuts/manage/dialog.rs  per-app shortcut management over org.stilra.PortalShortcuts
      src/picker/ui/ painter context (toolkit painter + text + theme; widgets are thin wrappers over `stilra_ui::widgets`), dialog, region scrim and guides over `stilra_ui::RegionSelection`, input
      data/          portal registration files (`wm.portal`, `wm-portals.conf`, D-Bus service, NixOS snippet)
    wm-wallpaper/    bin `wallpaper` (crate `wm-wallpaper`): layer-shell background client, slideshow, transitions
      src/screen.rs  per-output slideshow; `libs/toolkit/image/src/transition/` draws and tracks damage
  panel/
    panel/           bin `panel`: layer-shell panel
      src/main.rs    stilra-app Runtime wiring for reloads, deadlines, service events and idle icons
      src/input/     rail and dashboard input routing, keyboard focus and replies
      src/content.rs  shared paint data
      src/rail/      workspace pills, app tiles and launches, pinning, menus, tooltips, idle icon loading, rail actions and paint
      src/dashboard/  drawer layout and controls, service details, calendar, capture status and Sharing popover; popup surfaces and dashboard paint
      src/render/    shared painter, blur, scale, text, damage, per-output layout and LayerView buffer submission
      src/session/   Wayland snapshots, desktop actions, wm_panel_v1 events, view and global bindings
      src/status/    clock, service readiness, indicators and status paint; toast.rs presents notifications
      src/config/    panel config and embedded defaults
    panel-media/     lib `panel-media`: notification history and toast expiry, active-player and artwork policy over `stilra-mpris`, audio via `stilra-pulse`
    panel-system/    lib `panel-system`: service state and controls over `stilra-network`, `stilra-bluetooth` and `stilra-upower`; re-exports `stilra-time`
  polkit-auth/
    stilra-polkit/   challenge dispatch, dialog policy and layer UI
  on-screen-display/
    osd/             bin `osd`: command and device policy for TimedOverlay indicators and an Overlay power menu
  greeter/
    stilra-greeter/  greetd login screen
  lock-screen/
    lock/            bin `lock`: session lock on stilra-app LockViews and Runtime::run_lock; app.rs handles editing, auth verdicts and unlock policy, app/seat.rs routes input, background.rs selects wallpaper, auth.rs runs `unix_chkpwd`, fingerprint.rs verifies through fprintd
  file-manager/
    files/           bin `files`: standalone file manager; app modules own window, list, filter, path bar, menus, theme, input and sidebar; grid owns tile painting and viewport thumbnail work; ops_ui owns the operation queue, dialogs and inline names
      src/app/menu/paint.rs  popup menu drawing and archive hint damage
      data/             desktop entry and FileManager1 D-Bus activation service
      src/app/instance/  FileManager1 routing and shared process state for window runtimes
      src/app/sidebar/bookmarks/  bookmark input and GTK file edit transactions on the loader lane
    files-core/      lib `files-core`: compact directory listings, views and selection, navigation history, undo, bookmarks and operation names
    files-ops/       lib `files-ops`: loader and operations lanes; directory enumeration, metadata, Properties, application choices, Places and mounted devices; thumb owns thumbnail eligibility and source reads; fileops owns filesystem jobs, the internal clipboard and undo execution
      src/archiver*.rs, src/extract*.rs, src/compress.rs  external archive listing and progress, extraction guards, archive staging and publication through fileops
libs/                shared libraries
  platform/
    display/         lib `stilra-display`: EDID, CTA and DisplayID capabilities, luminance overrides and DRM HDR metadata encoding
    disk-image/      lib `stilra-disk-image`: optional xz expansion, cancellable streaming writes and byte-for-byte verification on open descriptors
    sys/             lib `stilra-sys`: syscall wrappers; only crate with unsafe
      src/fs.rs             filesystem capacity, regular file opening and directory-relative creation
      src/process_output.rs  cancellable process group and streamed line output
      src/inotify/          directory watch sets, descriptor write notifications and borrowed named events
      shaders/              GPU compositor GLSL, checked-in SPIR-V, Rust shader ABI
      src/memory/fade.rs     scalar and AVX2 wallpaper blend
      src/vk/external.rs     asynchronous dma-buf copy to private host pages; external/ owns import, transfer, and mapping; sampled.rs imports for in-place sampling; planes.rs validates planes, lays out plane-by-plane host copies and binds disjoint planes
      src/pool/              fixed workers for disjoint pixel rows; background.rs one worker for owned jobs, eventfd completion
    os/              lib `stilra-os`: XDG base dirs, atomic file write (`AtomicWrite`), random bytes/hex, test time scale (`time::scale`); std only
      src/file_tree.rs  private staging, chunked cancellable tree copy and removal
      src/archive.rs   archive signatures and compound suffixes
      src/filename.rs  native natural ordering and Unicode filename search
      src/file_uri.rs  local file URI and percent-encoded path bytes
      src/mountinfo.rs  Linux mount table parser
    scale/           lib `stilra-scale`: fractional `Scale` (1/120 units), logical <-> physical rounding for clients (`stilra-ui`, `stilra-wlclient`) and output crop edges for wm capture, orthogonal output transforms, integer `Rect` and `Region` operations
    time/            lib `stilra-time`: TZif zones (`TimeZone`), `LocalTime::now()`, calendar `Date` and `MonthSelection`, clock/file-name formats; std only
    input/           lib `stilra-input`: pointing device logic without I/O; evdev `Raw` records in, `Event`s out (`Touchpad`: taps, clicks, two-finger and edge scroll, pinch, swipe, hold, palm and typing rejection; `Mouse`: motion, wheel, scroll-on-button); `Accel` (flat, adaptive), `Settings`
    keymap/          lib `stilra-keymap`: XKB v1 text keymap -> keysym + char per evdev key and modifier state; repeat flags; bundled US and US/German keymaps
      src/parse/     sections -> definitions; src/compile/ -> flat tables; src/keysyms.txt name/Unicode table
      generate.py    offline: keysym table + fixtures and expected lookups from libxkbcommon
  protocol/
    wlserver/        lib `stilra-wlserver`: unit-data global binding, optional client visibility and request dispatch declarations
    x11/             lib `stilra-x11`: nonblocking X11 connection, wire packets, EWMH/ICCCM atoms and metadata; private Xvfb flows
    panel-protocol/  lib `stilra-panel-protocol`: client bindings for wm_panel_v1; protocols/ holds its XML (compositor builds the server side)
    share-protocol/  lib `stilra-share-protocol`: wm_share_v1 bindings, `client` and `server` features; protocols/ holds its XML (compositor still generates its own server side); picker.rs shares the output catalog and optional thumbnail cache
    dbus/            lib `stilra-dbus`: D-Bus wire client with optional Unix FD passing and object server; `Connection::session_activation` connects to the activating bus; `BusSource` drives a connection on epoll; `Service` declares a model and its events, `ServiceSource` drives a dedicated model on epoll, and `Proxy` builds interface calls and signal subscriptions; `ReplyTracker` matches typed call context on shared connections, and `ReplyBus` owns its connection; owner.rs: `own_name` (claim a name), `NameWatch` (follow NameOwnerChanged for a name or namespace)
      src/object_manager.rs feature `object-manager`: ObjectMirror follows owner generations and applies snapshots and signals
      src/bus_endpoint.rs opens a bus and watches for socket replacement; src/reconnecting_bus.rs registers it on epoll
      src/session_instance.rs  poll-driven name claims, activation, launch forwarding and object dispatch
      src/testing.rs feature `test-support`: TestBus (private dbus-daemon), ScriptedPeer, FixtureObjects
    pipewire/        lib `stilra-pipewire`: PipeWire native protocol codec and client-node state machine; optional `node-link` drives the daemon socket, shared memory and graph eventfds
      src/node/      client-node v6 video-source state machine and driver cycle
    wlclient/        lib `stilra-wlclient`: app-owned Wayland loops (`Source`, `Deadline`, `ClientWait`); scope-owned SHM pools and release-tracked buffer slots; private display socket guard for benchmark clients; seat input (`Seat`, `SeatHandler`, raw keys or keymap via `stilra-keymap`, optional repeat); fractional scale and viewport (`SurfaceScale`, `Scaling`, `ScaleHandler`)
      src/           globals, outputs, layer/xdg/lock roles, `BufferedSurface` frame leases over shm `SlotRing` and `FrameClock`, delegate macros, clipboard.rs (blocking `copy` over ext-data-control), data_transfer.rs (readiness-driven selection descriptors)
  toolkit/
    image/           lib `stilra-image`: in-house PNG/JPEG/PPM/GIF/BMP/ICO/WebP/baseline TIFF decoding, static SVG thumbnails via feature `svg` (-> `stilra-svg`), PNG encoding (`Png::encode`, banded multithreaded deflate), scaling, bounded PNG/JPEG previews, opaque backdrop blur (`BackdropBlur`) and optional slideshow rendering
      src/jpeg/      baseline and progressive decode with reduced DCT previews and worker cap; borrowed EXIF orientation, camera, date and thumbnail
      src/png/       PNG row filtering and sample conversion
      src/thumbnail/ cover tiles and bounded memory LRU; optional `thumbnail-cache` adds a disk LRU
    raster/          lib `stilra-raster`: anti-aliased path fill/stroke, rounded rects, shadows, icon set, premultiplied blits with optional masks
    icons/           lib `stilra-icons`: freedesktop icon themes (index.theme, icon-theme.cache, Inherits chain, stepped file search), PNG/SVG loading, cached canvas paint and queued idle loading
    svg/             lib `stilra-svg`: static SVG renderer for icons (paths, shapes, gradients, transforms, clip paths, simple CSS) over `stilra-raster`
    font/            lib `stilra-font`: TrueType/OpenType parsing, variable weights, glyph cache, line layout
    ui/              lib `stilra-ui`: GUI toolkit: `Rect`, `ViewportGrid`, `Damage` (rect list), `Look` (shared theme and font config), `Painter` + `Shapes` cache, `Widgets` and `Brush` for themed region paint, `BoxShadow`, `interact` (`Interact` hover/press, `Focus`, `State`), `widgets` (controls, menus, modal forms, progress, borrowed list and grid models, breadcrumbs and collapsible sections), `Text` label cache (LRU, ellipsis, wrap), glyphs; feature `timed`: `TimedIndicator` via `stilra-wlclient` deadlines; feature `icons`: theme app icons via `stilra-icons`
      src/retained.rs  widget layout diff, in-place row reuse and exposed repaint clips
      src/text_edit.rs  single-line UTF-8 edits and selection
      src/text_edit/field.rs  focused text field and selection painting
      src/widgets/menu/actions.rs  custom menu row layout, hover and action navigation
    color/           lib `stilra-color`: pure color model and transforms (HDR/SDR); color temperature gains (`temperature.rs`), ICC display profiles (`icc.rs`: matrix and LUT, v2/v4; `icc/pipeline.rs`: SDR and HDR correction grids); `Rgba` straight 8-bit color (hex, premultiply, lerp) shared by raster, svg, config
  services/
    desktop/         lib `stilra-desktop`: key-file parser (`ini`), `.desktop` entries (localized Name, NoDisplay, Exec field codes, StartupWMClass), `Applications` (app ID lookup, menu, MIME handlers), `AppGroups` (bookmark and window grouping, detached launches), `wayland_sessions` (installed session entries), `MimeGlobs` (globs2), `Launch` + `Children` (clean-env spawn, optional setsid and activation token, reaping)
      src/associations.rs  XDG MIME association precedence and atomic user default edits
    mpris/           lib `stilra-mpris`: session bus player discovery, borrowed snapshots, on-demand position and transport commands
    network/         lib `stilra-network`: NetworkManager mirror, borrowed Wi-Fi, Ethernet and VPN models, and asynchronous commands
    bluetooth/       lib `stilra-bluetooth`: BlueZ mirror, borrowed adapter and device models, and outgoing pairing agent
    upower/          lib `stilra-upower`: aggregate battery snapshot and ownership tracking
    udisks/          lib `stilra-udisks`: filtered UDisks2 drive and filesystem mirror, asynchronous mount and sequential unmount/power-off commands; flash sessions guard whole-drive identity and request exclusive descriptors
    login/           lib `stilra-login`: local accounts, session lookup, seat control and device leases, sleep inhibitors and logind action requests
    polkit/          lib `stilra-polkit-agent`: authority messages, session registration, local identity expansion and helper conversation
    greetd/          lib `stilra-greetd`: framed greetd JSON requests and PAM conversation replies
    backlight/       lib `stilra-backlight`: sysfs discovery, cached brightness, level conversion and change FD
    config/          lib `stilra-config`: lexer, UTF-8 and parser diagnostics, value parsers, shared `Theme` tokens and defaults, layout-preserving edits, atomic default file creation and component block insertion; feature `watch`: readiness-driven config reload
    pulse/           lib `stilra-pulse`: Pulse native sinks, sources and playback streams; command.rs encodes controls; link.rs handles inotify reconnect
  facade/
    app/             lib `stilra-app`: shell client facade, named popup and per-output layer views, session-lock views, paced repaint and deadlines, input, ordered single-instance command sockets, file watches, optional settings schemas and minute clocks, timed cards and fullscreen menus, bounded solid backdrops, shared D-Bus and Pulse subscriptions, bounded worker lanes and mailboxes; `DamageSurface` tracks repaint history and `CroppedSurface` pans a retained child buffer; lock_screen provides account and frame rendering, shared clocks and sign-in controls, lock_watch launches the screen and holds the logind delay until its first acknowledged commit
      src/desktop_shell.rs  shared desktop protocols and scaled toplevel and popup creation
      src/scroll_viewport.rs  retained scroll rows and hover on synchronized cropped children
      src/priority_lanes.rs  bounded priority queues with slow-affinity isolation
      src/keymap.rs          normalized shortcut parsing and declarative defaults
  support/
    trace/           lib `stilra-trace`: bounded monotonic event recording with explicit file output
    test/            lib `stilra-test` (dev-dependency only): Sandbox (temp dir + XDG env), KillOnDrop, Watchdog, fd waits, CaptureDump (atomic raw frame fixtures), `robustness` (seeded mutation check for parsers with per-input allocation cap via `AllocationProbe` from sys; `just robustness`)
scripts/             entry points behind `just` recipes, grouped by purpose; run from the repo root
  flows/             interaction flows: session-smoke registers them from topic modules (`*_flow.py`, `*_flows.py`); flow_tools.py maps named flows to build targets; policy_portal_flow.py checks consent when a client or portal disconnects; flow_session.py owns headless sessions (spawn, scratch dirs, private dbus env); private_bus.py owns test D-Bus daemons; session_io.py dumps frames; frame_pixels.py parses/builds PPM frames; greeter_frames.py checks greeter pixels and captures design references; flow_runner.py enforces flow budgets; flow_tools.py maps named flows to the binaries they build; dmabuf-gpu GPU copier flow; gpu_flow.py Vulkan vs software frames; gpu_lost_flow.py simulated device loss
  bench/             bench entry scripts (`bench`, `bench-*`, `share-real`); bench_stage2.py captures repeat baselines, bench_compare.py gates regressions and reports round gains; bench_stats.py reads procfs and summarizes samples; bench_deadline.py bounds scenarios; bench_paths.py puts lib/, flows/ and wm-bench/src on sys.path (import it first in an entry script)
  lib/               helpers shared by flows and bench: bench_slot.py queues pinned CPU slot claims in FIFO order; directory_events.py watches file arrival
  checks/            lint.py runs preflight in one process, lint_cache.py caches content checks, lint_rust.py scopes Rust checks against main; check-*.py holds policy rules
  hooks/             Claude and Codex shell guards and git hooks (commit-msg, strip-attribution)
  dev/               check-gate.py schedules gate stages; check_gate_cache.py records passing suite input hashes on clean main; lead-merge merges and checks batches; mold-linker is on the dev-shell PATH for local Cargo aliases; seed-target.py copies Cargo flow units and Clippy metadata with their build dependencies from a warm primary checkout (`WM_COLD_TARGET=1` bypasses seeding); session (private headless wm), desktop (whole desktop nested in a fresh runtime dir; `just desktop`, flake app `nested`), outline, show, section, tty-check, render-design
```

## Packages

For repeated commands, enter `nix develop` once and run `cargo clippy -p <crate>`
and `just flow <name>` in that shell. This reuses the loaded dev environment.
Update the dev shell by re-entering it after a change to the flake inputs.

Flake outputs (`nix build .#<name>`); each builds only its crates with `cargo -p`:

- `lock`: `lock` (lock screen, optional; password auth needs setuid `unix_chkpwd`).
- `greeter`: `stilra-greeter` (greetd login screen, optional).
- `wm`: `wm`, `wm-wallpaper` (bin `wallpaper`), `wm-calibrate`, `wm-portal` and the portal/D-Bus data of `packages/wm/wm-portal/data`; wallpaper and `wm-portal` are optional at runtime.
- `panel`: `panel`, wrapped with the Papirus icon theme on `XDG_DATA_DIRS`.
- `osd`: `osd`; wm key bindings start it, absent binary shows the missing-program notice.
- `files`: `files`, the standalone file manager.
- `compositor`, `wallpaper`, `portal`: separately installable parts of `wm` used by the Nix modules.
- `desktop` (default): `symlinkJoin` of all of them.
- App `nested` (`nix run .#nested`): `scripts/dev/desktop` over `desktop`.

wm runs with any other package or optional program absent: wallpaper, panel and `wm-portal` stay off with one stderr line; missing `files`, terminal, launcher and `spawn` programs show a notice on use (flow `missing-components`).

## Crate graph

`scripts/checks/check-crates.py` (in `just lint`) enforces: a package crate (`packages/<component>/*`) depends only on crates of its own component and `libs/*/*`; `libs/*/*` crates depend only on `libs/*/*` crates. Dev-dependencies, file includes and wayland-scanner XML paths count; test-only exceptions are listed in the script's `TEST_ONLY` with a reason. Packages talk through protocols and D-Bus.

Portal and direct toplevel capture share the off-screen tree, damage intake and staging image in
`capture/window.rs`. Direct delivery lives in `capture/window_direct.rs`; portal slot writes
and completion live in `capture/pace_copy.rs`.

## Docs

- [Structure moves](design/structure-moves.md): component folders, source paths and commit order
- [Codex optimization PR](prompts/codex-perf-pr.md): Codex cloud task prompt: lead plus Sol subagents per area, delivered as one PR
- [Shell client API](design/app-api.md): facade design, package counts and migration slices
- [code-style.md](code-style.md): source readability rules
- [hardware-test.md](hardware-test.md): owner-run KMS acceptance
- [phase1.md](phase1.md): behavior, keybindings, performance rules, trace contract
- [nix.md](nix.md): Home Manager and NixOS configuration
- [performance.md](performance.md): perf design rules; read before hot-path features
- [roadmap.md](roadmap.md): current and missing work, in stage order
- [Desktop API reuse audit](research/2026-12-05-reuse-audit.md): shared API proposals, estimates and slice order
- [Second desktop API reuse audit](research/2026-12-05-reuse-audit-2.md): server handlers, app policies, capture fixtures and benchmark tooling
- decisions: [0001](decisions/0001-dependency-policy.md), [0004](decisions/0004-screen-sharing.md), [0005](decisions/0005-files-worker-lanes.md)
- designs and mockups: [polkit](design/polkit/README.md), [greeter](design/greeter.md), [files](design/files/README.md), [multi-output](design/multi-output.md), [panel](design/panel/README.md), [screenshare](design/screenshare/README.md)
- [Phase 1 flow coverage gaps](research/2026-12-05-flow-coverage-gaps.md): audit and closure status
- [Agent tool use](research/2026-12-05-agent-tool-minimum.md): worker call and wall-time baseline
- research: [stack-evaluation](research/stack-evaluation.md), [code-quality audit](research/2026-12-04-code-quality-audit.md), [bench-overfit audit](research/2026-12-04-bench-overfit-audit.md), [XDP portal contract](research/2026-12-04-xdp-portal-contract.md), [zero-copy GPU plan](research/2026-12-04-zero-copy-gpu-plan.md)
- [benchmarks/README.md](benchmarks/README.md): bench tool, scenarios, method; [usage profile](benchmarks/usage-profile.md), [cost ranking](benchmarks/cost-ranking.md)

`just lint` checks links and doc reachability from here and `AGENTS.md`.

`just lint` formats changed Rust files and runs Clippy for changed crates and their reverse dependencies. Cargo or toolchain configuration changes use the whole workspace. The merge gate always formats and lints the whole workspace.

## Dependencies

- `wm` -> `wm-core`, `stilra-config`, `stilra-sys`, `stilra-color`, `stilra-dbus`, `stilra-display`, `stilra-x11`, `stilra-wlserver`, `stilra-trace`; `wm-bench` -> `stilra-sys`, `stilra-x11`.
- Portal wire codec: `stilra-pipewire` depends on nothing and forbids unsafe. Direct dependencies are in crate manifests.
- `stilra-svg` -> `stilra-raster`; `stilra-desktop` -> `stilra-os`, `stilra-sys`; `stilra-icons` -> `stilra-image`, `stilra-svg`, `stilra-raster`, `stilra-os`, `stilra-desktop`; `panel` -> `stilra-os` (tooltip time scale), `stilra-icons` (themes are installed at runtime, never vendored), `stilra-ui` (feature `icons`); `stilra-ui` -> `stilra-raster`, `stilra-font`, `stilra-config`, `stilra-color`, optional `stilra-icons`.
- `lock` -> `stilra-wlclient`, `stilra-ui`, `stilra-image`, `stilra-time`, `stilra-os`, `stilra-config`, `stilra-dbus`. Package `lock` (flake output, in `desktop`); wm runs without it.
- `stilra-greeter` -> `stilra-app`, `stilra-config`, `stilra-desktop`, `stilra-greetd`, `stilra-login`, `stilra-os`, `stilra-time`, `stilra-ui`, `stilra-wlclient`. Package `greeter` (flake output, in `desktop`); wm connects it through `session/greeter.rs` only in greeter mode. The greeter and lock share credential painting and layout in `stilra-app::lock_screen::sign_in`, which also provides the account row and picker and caches per-output blurred wallpaper. The greeter owns account selection in `accounts.rs`, transition timing in `motion.rs` and per-service session preferences in `remember.rs`.
- `stilra-os`, `stilra-time` depend on nothing. `stilra-os` users: `stilra-config`, `wm-wallpaper`, `panel-media`, `stilra-font`, `stilra-x11` (dev). `stilra-time` users: `panel-system`, `wm-portal`.
- `stilra-test` -> `stilra-sys`; dev-dependency of tests, plus optional dependency of `stilra-dbus` behind `test-support`.
- `stilra-wlclient` -> `stilra-sys` (unsafe stays there), `stilra-keymap`, `stilra-scale`; `stilra-ui` -> also `stilra-scale`; `wm-wallpaper`, `wm-calibrate`, `panel`, `wm-portal` -> `stilra-wlclient`.
- `stilra-input` depends on nothing; users: `wm-core` (config types), `wm`.
- `stilra-keymap` depends on nothing; tests compare against libxkbcommon output checked in as fixtures.
- Tools and components talk to `wm` over protocols, never by linking it.

## `packages/wm/wm/src`

One concern per file, named after what it handles. `handlers/surface/tearing_control.rs` owns surface hint state, `render/direct.rs` selects flip policy, and `backend/kms/draw.rs` handles driver fallback.

```
args.rs        option parsing
main.rs        startup and event dispatch; session/socket.rs binds the listening socket
config.rs      config reload; config/source.rs resolves, installs and validates the startup file; config/startup.rs loads and applies initial settings
state.rs       shared state; state/ owns lifecycle, arrangement, the pre-draw pass (pass.rs), window placement and surface commits; state/surface.rs the Surface struct; state/geometry.rs window geometry, content and buffer rectangles; state/layers.rs positions layer surfaces and reserves usable space; state/size_sync.rs tracks a size the client still owes; state/scaled.rs imports buffers whose placement needs resampling; state/scaled/gpu.rs defers eligible SHM resampling to Vulkan and supplies physical pixels to CPU readers; state/surface_scale.rs gives each surface the scale of the output it overlaps most; state/surface_outputs.rs tracks the dominant output and sends wl_surface.enter/leave per overlap
output/        output list, configured scales and positions, runtime canvas resize, hotplug and output globals
output/scale.rs       output scale: the only logical <-> physical conversion; output/scale/surface.rs buffer scale, transform and viewport placement; output/scale/border.rs border width (2 logical px) at a scale; output/scale/resample.rs bilinear resampling
backend/       backend entry points; nested/ shares client shm with the host, host.rs selects the single or multi-window session, multi.rs manages one host window per output, multi/events.rs handles output pacing and resize, multi/slots.rs copies clipped damage into host shm, scanout.rs presents exported Vulkan buffers on host release, color.rs tags XR30 buffers as BT.2020/PQ, probe.rs reads host globals and output size before config, capture.rs holds VirtualBox-style input capture, scale.rs negotiates host scale and window geometry with stilra-wlclient, resize.rs rebuilds host buffers when physical size changes, overlay.rs the software cursor while captured (sprite helpers shared with kms in backend/sprite.rs); kms/ owns buffers, pitch-aware PQ scanout targets, dispatch, drawing, device-free output planning (plan/layout.rs assigns CRTCs and packs connector snapshots, plan/hdr.rs plans HDR) and direct plane scanout (kms/scanout/: device caps to plane model, framebuffer imports, request building, TEST_ONLY blacklist, fake device; composed.rs the composed primary: GPU target or dumb buffer); kms/gpu_target.rs GPU scanout targets (format negotiation, image rotation, buffer-age damage)
backend/kms/   plan/vrr.rs plans variable refresh per connector, hotplug.rs tracks evdev nodes, timing.rs predicts repaint deadlines and delivers DRM presentation events, fake_clock.rs drives private timing and input fixtures
backend/headless/events.rs  schedules callbacks and handles fake device events and frame dumps; rotated.rs writes native rows from the upright canvas
handlers/shell/decoration.rs, handlers/surface/single_pixel_buffer.rs, handlers/surface/alpha_modifier.rs, handlers/surface/content_type.rs, handlers/shell/xdg_dialog.rs, handlers/session/system_bell.rs, handlers/shell/toplevel_tag.rs, handlers/shell/xdg_foreign.rs, handlers/session/security_context.rs  small protocols ([phase1](phase1.md#small-protocols)); staged.rs is the shared double-buffered surface value; `restricted!` (mod.rs) marks globals hidden from sandboxed clients, whose listeners `handlers/session/security_context.rs` accepts on poll tokens from `BASE`
handlers/mod.rs  protocol registration and dispatch macros; staged.rs and protocol_trace.rs are shared
handlers/{seat,selection,shell,output,session,capture,desktop}/  protocol families
handlers/surface/  surface protocols; color_management/ owns parametric descriptions and surface color state; handlers/surface/color_representation.rs owns surface buffer metadata; handlers/surface/presentation.rs owns commit feedback; linux_dmabuf* owns feedback, params, deferred commits, acquire fences, Vulkan copies, plane-lease imports (lease), software imports and the CPU Y'CbCr decode (yuv: plane scratch, mapped or copier host copy, `libs/toolkit/color` `YuvDecoder`; yuv_conversion: representation to conversion key for decoder and Vulkan sampler, reconversion without attach); linux_drm_syncobj* owns explicit sync (surface points, acquire wait kinds, release points)
handlers/desktop/panel.rs, handlers/desktop/workspace.rs  workspace previews, controls and notifications; handlers/desktop/panel/color.rs sends brightness and night light state; handlers/desktop/panel/capture.rs sends capture sessions, viewers and grants to the panel and runs its Stop, Stop viewer and Revoke requests
handlers/output/drm_lease.rs  fake KMS lease global, connector availability and lease lifetime
handlers/surface/commit_timing.rs, handlers/surface/subsurface_commit.rs  FIFO barriers, timestamp gates and synchronized commit groups; linux_dmabuf_fence/ready.rs applies ready groups and individual deferred commits
handlers/selection/dnd.rs, handlers/selection/dnd_grab.rs, handlers/selection/dnd_offer.rs, handlers/selection/toplevel_drag.rs  input drag grabs, drag icon, target offers and xdg attachment
state/frame_callbacks.rs  software frame callback and presentation completion
handlers/output/globals.rs, handlers/surface/viewporter.rs, handlers/shell/positioner.rs  wl_output and xdg-output; wp_viewporter and wp_fractional_scale_v1 surface state; xdg_positioner placement
handlers/surface/background_effect.rs  ext_background_effect_v1 blur regions (protocol from `wayland-protocols` staging; no vendored XML)
render/animation.rs   window animations (open, close, retile, workspace slide, outline fade) on the frame clock; render/animation/ owns paths, per-frame advance, start hooks, workspace swipe previews and close snapshots
drag.rs        floating transitions and interactive move/resize; floating tiles hug the committed buffer (`Surface::tile`, state/window.rs); drag/tile.rs owns the preview toggle and drop; render/animation/preview.rs animates the highlight; render/tile_preview.rs supplies rounded spans to both renderers
handlers/session/session_lock.rs  ext-session-lock-v1: lock state, lock surfaces; arrange (state/arrange.rs) hides everything else, `shortcuts_inhibited` and `execute` gate input while locked
handlers/seat/input_lock.rs  keyboard shortcut inhibit, pointer constraints and relative pointer (input_lock/)
handlers/seat/input_method.rs  text-input v3 and input-method v2 relay: focus enter/leave, activation, serials; input_method/ owns text_input.rs (fields, commit), method.rs (seat input method, preedit/commit relay), popup.rs (candidate surface by the cursor rectangle), grab.rs (keyboard grab)
handlers/session/idle_notify.rs, handlers/session/idle_inhibit.rs, handlers/output/output_power.rs  idle protocols; session/idle/ owns policy, veil and per-output power state, ScreenSaver cookies, logind suspend requests
handlers/seat/cursor_shape.rs, handlers/shell/activation.rs, handlers/shell/toplevel_icon.rs  wp_cursor_shape_v1 (cursor image state), xdg_activation_v1 (tokens, urgency), xdg_toplevel_icon_v1; protocol_trace.rs their trace records
handlers/seat/cursor_surface.rs  `wl_pointer.set_cursor` surfaces: pixels of role-less shm or linear dma-buf surfaces, shown through the shared cursor image
input/cursor_theme.rs  Xcursor theme lookup and image loading (no wm state); kms/plan/gamma.rs plans the SDR GAMMA_LUT for the dry run, kms/cursor.rs cursor plane buffers (device cap size, software fallback for larger images) and software blend, nested/cursor.rs forwards the shape to the host
input.rs       keyboard routing (input/pass.rs: `global-keys`/`exclusive-keys`); input/layouts.rs validates configured XKB maps and tracks the selected group; input/commands.rs applies wm-core actions
input/input_devices.rs  device registry (`Devices`: decoders, per-device `Settings` from `input` blocks, live reload, key repeat); input/input_devices/apply.rs delivers events to clients, source.rs feeds fake devices from evdev FIFOs, kms/routed.rs feeds KMS pointing and touch devices
input/input_devices/touch.rs  wl_touch contact routing and focus, with device coordinates normalized by libs/platform/input/src/touchscreen.rs
handlers/seat/tablet.rs  tablet seat, tool and pad resources; libs/platform/input/src/tablet.rs decodes tool and pad reports
handlers/seat/pointer_gestures.rs  zwp_pointer_gestures_v1 (swipe, pinch, hold to the client under the pointer) and the workspace swipe
input/pointer.rs     pointer focus and button delivery; input/pointer/follow.rs focus follows mouse and output; input/pointer/space.rs logical pointer space across outputs
config/overlay.rs     config error panel and embedded config/overlay/font.rs glyphs
render/gpu/           Vulkan selection, KMS and nested frame submission, texture damage, scene batches and sync_file completion; render/gpu/effects.rs records blur/frost backdrops before the paint pass and propagates damage through blur halos; dmabuf.rs imports client GPU dma-bufs per wl_buffer and binds them instead of uploads; lost.rs owns the device-lost fallback to software, the retry timer and the `WM_TEST_DEVICE_LOST` test hook; hdr.rs uploads native HDR surface images and records the HDR output stage
render.rs      composition, damage (latency-critical)
render/        night light schedule, fade and temperature (night_light.rs), ICC file loading with fast-path check (output_icc.rs), SDR output stage for brightness, night light and ICC on 8-bit outputs (sdr_output.rs), panel brightness and night light overrides (color_control.rs), output tuning rebuild (output_color.rs), animated window drawing, scaled and faded, plus GPU placement (animated.rs), region-limited blur painting (limited.rs), surface painting, edge padding while a resize is owed (pad.rs), staged shm imports, direct presentation and client buffer lifetime (direct_source.rs reads leased shm and dma-buf pixels), pure plane planner with headless fake caps (planes/), plane leases and what composition skips under KMS planes (plane_lease.rs), frame-backed surface images, damage storage and visible background damage projection, HDR output conversion, surface path selection and pixel transforms
render/effects/       surface effects, stack sampling, shared backdrop tiles, opaque image sampling and Gaussian filtering; area.rs holds blur regions
render/effects/cache/ tile building and cold wallpaper tile batches; prewarm.rs builds large software wallpaper batches on a worker and publishes matching generations
session/autostart.rs   schedule configured starts at readiness and reload
session/spawn.rs       launch and reap children, session environment; session/spawn/companion.rs supervises wallpaper and panel; session/spawn/portal.rs runs wm-portal on a private connection with respawn backoff
config/notice.rs      shortcut launches and the program-not-found banner
xwayland.rs    X display reservation and server lifetime
xwayland/      window-manager connection, surface arrangement, frame extents, XSETTINGS, key routing and text selection
handlers/shell/xwayland_shell.rs  privileged Xwayland surface role
handlers/selection/data_device.rs, handlers/selection/primary_selection.rs, handlers/selection/data_control.rs, handlers/selection/ext_data_control.rs, handlers/selection/wlr_data_control.rs  clipboard and primary selection state; shared data-control logic (traits, owner, macro) and the two protocol files
handlers/shell/foreign_toplevel*.rs  window lists, handle requests, batched updates and X11 titles
handlers/capture/image_capture_source.rs, handlers/capture/image_copy_capture.rs  ext-image-copy-capture over capture/; handlers/shell/foreign_toplevel_list.rs toplevel capture sources
backend/kms/devices.rs  logind seat leases, pause and resume dispatch (libs/services/login/src/seat.rs)
backend/kms/startup.rs  first-presentation deadline for packages/wm/stilra-session
backend/kms/plan/matrix.rs  dry-run CRTC CTM and degamma/gamma payloads
backend/kms/plan/rotation.rs  dry-run primary-plane rotation and composition fallback
render/hdr_icc.rs  ICC correction wiring for composed HDR damage
capture/hdr_stream.rs  packed PQ delivery to portal MemFd rings
capture/indicator.rs  live capture rings, edge damage and display-only paint
handlers/capture/share.rs  wm_share_v1 (portal connection); share/ owns sources, sessions and pools, picker feed (picker/output.rs tracks output changes), share actions, portal shortcut table (shortcuts.rs), direct-capture consent; handlers/capture/share_launcher.rs wm_share_launcher_v1
capture/       HDR XRGB2101010 offer and PQ copy (hdr.rs), main-thread copy (main_copy.rs); capture sessions (lifecycle.rs start/stop, constraints), copy, damage, flush, trace; jobs.rs capture worker (copies, slot ring allocation, releases), handoff.rs output and window copies on it, slot_write.rs stream slot pixels; cursor.rs pointer image placement, blend over the copy, cursor sessions; exclude.rs, overlay.rs, underlay.rs exclusions; policy.rs direct-client rules, identity, saved answers; target.rs abstracts software copy and Vulkan blit; source.rs, stream.rs, ring.rs, pace.rs portal streams (sizes, states, slot ring, delivery), scale.rs box-filter downscale; window*.rs toplevel sources (tree, off-screen composite, commit damage, hidden frame pacing)
trace.rs       preallocated event recording
```

`libs/platform/sys/src/vk/` owns graphics pipelines, exportable attachments, persistent upload staging and command submission; layers.rs pools effect images, blur.rs records backdrop layers, blur passes and frost reconstruction; dmabuf_texture.rs wraps imported client dma-bufs, ycbcr.rs caches Y'CbCr sampler conversions with their immutable-sampler pipelines, pipeline_build.rs creates quad pipelines, dmabuf_frame.rs waits on their write fences, acquires/releases them and publishes the frame as read fence.; output_stage.rs (pipelines in hdr_pipelines.rs) converts the frame to output light and PQ codes.

`libs/platform/sys/src/vk/sdr.rs` applies output tuning and per-channel response curves. `libs/toolkit/color/src/icc_output.rs` prepares shared SDR and PQ ICC corrections. The compositor's `render/gpu/color.rs` caches the shared grids as textures, which `libs/platform/sys/shaders/icc.frag` samples in the SDR and PQ output passes. `libs/platform/sys/src/color_lut.rs` applies the prepared tables to software rows with SIMD. `readback.rs` records scene and PQ transfers. The compositor's `render/gpu/capture.rs` publishes completed pixels to capture readers.

`libs/platform/sys/src/vk/scanout.rs`: scanout swapchain on the canvas (exported images, modifier and plane layout for ADDFB2, foreign queue release per frame). `canvas/resize.rs` rebuilds the off-screen attachment when the output size changes.

`libs/platform/sys/src/syscall.rs` (private): shared libc declarations, ioctl encoders, fcntl/seal/mman constants.

`libs/platform/sys/src/drm/syncobj.rs`: timeline syncobjs on a render node (import, point state and sync_file export, eventfd, CPU or fence signal).

`libs/platform/sys/src/memory/scatter.rs` imports shm rows into visible and clipped spans. `memory/blend.rs` blends ARGB rows. `memory/pixels.rs` owns anonymous compositor pixel storage.

`libs/platform/sys/src/color_hdr/table.rs`: binned HDR table lookup and PQ encode.

`libs/platform/sys/src/opacity.rs` blends premultiplied surfaces with sampled backdrop rows (AVX2 and scalar).

`libs/platform/sys/src/inherit.rs` passes descriptors across exec and configures nonblocking transfers. `event/interest.rs` changes epoll subscriptions. `event/watchdog.rs` guards dispatch stalls. `event/signal.rs` routes signals and shutdown. `event/timer.rs` wraps timerfd and registers timer readiness with the event loop.

`libs/platform/sys/src/ancillary.rs` sends and receives descriptors with `SCM_RIGHTS` (stack control buffer, CLOEXEC, truncation flags). `eventfd.rs` nonblocking counter or semaphore. `peercred.rs` reads `SO_PEERCRED`. `shared_mapping.rs` maps memfd/shm `MAP_SHARED` with copy-only bounds-checked access; `fault_guard.rs` lets writes survive a peer truncating the file (SIGBUS swaps in private pages). `memory/pixels.rs` lends pixel ranges to other threads (`PixelLease`).

## `packages/wm/wm-core/src`

```
config.rs      binding overrides, spawn command table and pass rules
config/        output color tuning and night light schedule (color.rs, color/night.rs, parser/night.rs), window, output, app, panel, theme and wallpaper settings, skipped files block, shortcut key codes, command quoting, block parser (lexer, diagnostics and value parsers from `stilra-config`) and printable defaults
action.rs      everything a binding can trigger
keymap.rs      default bindings: (modifiers, key) -> action
layout.rs      layout definitions and window tiles; re-exports shared Rect geometry
focus.rs       per-workspace focus, slots, stack and fullscreen; focus/navigation.rs handles directional actions; focus/stack.rs the floating stack; focus/tile_drop.rs previews and applies manual tile insertions; focus/area.rs owns usable areas; focus/monitors.rs one monitor per output (shown workspace, crossing, add/remove)
floating.rs    preferred geometry, size constraints and drag anchors
```

## `packages/wm/wm-portal/src`

```
main.rs        `wm-portal [--ensure]`
lib.rs         portal library entry and public module paths
dbus/portal.rs  epoll loop, bus name, caller routing; dbus/portal/events.rs handles wm requests and seam completions
dbus/bus.rs    portal reply context for stilra-dbus `ReplyBus`
dbus/frontend.rs  caller check: unique owner of org.freedesktop.portal.Desktop (via stilra-dbus `NameWatch`)
screencast.rs  impl ScreenCast v6 with Request and Session objects; screencast/ holds session state and Start completion
screenshot.rs  impl Screenshot v3, Print: picker pick -> wm still -> PNG on worker thread -> `<pictures>/Screenshots` (screenshot/: job, request, stage, save, saver)
shortcuts.rs   impl GlobalShortcuts v1: sessions, Activated signals (shortcuts/: request.rs call parsing; bind.rs tentative bind, approval dialog seam and answer; manage.rs `org.stilra.PortalShortcuts` Revoke/SetTrigger + ShortcutsChanged; trigger parsing; remembered triggers file)
picker.rs      seam to the picker UI; picker/preselect.rs resolves the last source against the current catalog
permissions/  grant ids, restore_data, grants file and source syntax; PermissionStore cleanup after Revoke or Forget
session/      environment push and frontend restart, app scopes, systemd calls, `--ensure` activation helper
compositor/   share protocol bindings and wm_share_v1 control: ready, scopes, grants, config, shortcuts, capture requests and picker topology feed
capture/messages.rs  messages between the stream producer and wm (WmRequest, CaptureEvent)
capture/streams.rs   seam to the stream producer and flow fake
capture/slot.rs      memfd slot pixel reads
capture/stream/      stream producer: selection, wm session, buffer negotiation, node events, damage, pacing and cursor metadata
config/              embedded screenshare defaults
```

## Where a feature goes

| Feature | Location |
| --- | --- |
| Shortcut or command | variant in `wm-core` `action.rs`, entry in `keymap.rs`, match arm in `wm` `input.rs` |
| Config setting | extend `config/parser.rs` (new value kind: `stilra-config`); X11 class and Wayland app ID use `PassRule::matches` |
| Layout or focus behavior | module in `wm-core` |
| Protocol | one file in `packages/wm/wm/src/handlers/<family>/` |
| Backend (e.g. DRM/KMS) | one file in `packages/wm/wm/src/backend/` |
| Desktop program (panel, launcher, daemon) | new package `packages/<component>/<crate>/`, own process |
| Syscall or kernel interface | safe wrapper in `libs/platform/sys` |
| Code shared across components | `libs/<layer>/<part>/` |
| GUI widget, popup, menu, dialog | `libs/<layer>/<part>/`; apps only compose |
| Test | interaction flow against headless `wm` |
| Idle stage or protocol | `wm` `session/idle/` and `handlers/session/`; settings in `wm-core` `config/idle.rs` |
| Measurement | `wm-bench`, via `just bench`; `scripts/bench/bench_suite.py` selects Stage 2 workloads and areas, `bench_area_apps.py` adapts standalone swipe and app workloads, and `bench_resources.py` samples compositor counters; `wm-bench xwayland` for mixed-client latency, map time and event CPU; `scripts/bench/bench-zero-copy` for udmabuf and GPU clients (`WM_BENCH_BUFFER=udmabuf|gpu|yuv`), output-write and fullscreen game rows per renderer; `scripts/bench/bench-layer-callback` for first buffered layer commit through callback |
| Scrim measurement | `scripts/bench/bench-underlay BASE TRIAL` compares OSD opens, commits below an open scrim and bounded dialog redraws against tiled and fullscreen clients |
| Swipe preview measurement | `scripts/bench/bench_swipe.py` drives the fake touchpad with a committing `wm-bench` client |
| Architectural change | record in `docs/decisions/`, with measurements |

No empty placeholder directories.
