# Architecture

`wm`: Wayland compositor on `wayland-*` crates only (`decisions/0001-dependency-policy.md`).

## Map

```
packages/<package>/<part>/   cargo package `<package>-<part>`; shared/<part>/: code several packages use
  wm/                the window manager package: compositor and the programs it ships
    compositor/      bin `wm`: compositor process (I/O, protocols, wiring)
      src/state/pixel_storage.rs  page-aligned shared-memory pixel storage
      src/capture/   capture core: sessions (lifecycle), frames (ext and wlr), copy, damage, flush, target, trace; window sources, cursor, exclusions (exclude, overlay, underlay); ring, sources, pacing (decision 0004)
      protocols/     private protocol XML: share (portal), share launcher
    core/            lib `wm-core`: pure WM model (no I/O, no deps, no unsafe)
      src/config/parser/blocks/columns.rs  layout column names and indices
    display/         lib `wm-display`: pure EDID/DisplayID parsing, output capabilities
    x11/             lib `wm-x11`: in-house X11 wire client for the XWayland WM role
      src/events/     X11 wire packet decoding
      src/wm/         atoms, EWMH messages, decoded window metadata
      tests/flows/    private X11 flows; tests/support/ runs isolated Xvfb servers
    bench/           bin `wm-bench`: key and pointer injection, latency/resource measurement; bench_drag.py measures held grabs
    calibrate/       bin `wm-calibrate`: fullscreen output calibration client
      src/step.rs    calibration step order, value ranges and increments
    portal/          bin `wm-portal`: xdg-desktop-portal backend (ScreenCast, Screenshot), grants, PipeWire stream producer, picker; decision 0004
      src/picker.rs  picker seam (`Picker` trait, test hook); picker/ holds the UI: host*.rs lifecycle, events, paint, outcome; session.rs and input.rs Wayland state; feed.rs, thumbs.rs wm_share_v1 data and live thumbnails
      src/picker/ui/ generic GUI parts without portal state, for extraction into a shared UI crate: theme, text, brush, painter, widgets, dialog, grid, region tool, input
      data/          portal registration files (`wm.portal`, `wm-portals.conf`, D-Bus service, NixOS snippet)
    wallpaper/       bin `wallpaper`: layer-shell background client, slideshow, transitions
      src/damage.rs  changed pixel bounds for slide transitions
      src/paint.rs   transition progress and frame drawing
  panel/             the panel package
    app/             bin `panel`: layer-shell panel; desktop.rs tracks Wayland snapshots, services.rs dispatches service fds; blur.rs sets the glass blur region
                      popup.rs owns layer-parented detail surfaces; popup/events.rs dispatches their protocol
                      popup/control.rs maps service controls to icons and descriptions; paint/cards.rs draws notification cards
                      details.rs selects service actions; input/keyboard.rs handles focus and replies
                      screen/paint.rs submits damaged buffers; drawer.rs lays out controls; paint/drawer.rs paints them
    media/           lib `panel-media`: notification history, MPRIS players, Pulse native audio controls with inotify reconnect
    system/          lib `panel-system`: local clock, service state and controls
  files/             the file manager package (planned, design/files/README.md)
    app/             bin `files`: Wayland client, event loop, views, menus, dialogs, FileManager1 server
    core/            lib `files-core`: pure model, no I/O (entries, sort, filter, selection, undo, bookmarks/trash/user-dirs/mountinfo formats)
    ops/             lib `files-ops`: loader and operations lanes (decision 0005), file operations, thumbnails, archiver child
  shared/            code used by several packages
    sys/             lib `wm-sys`: syscall wrappers; only crate with unsafe
      shaders/              GPU compositor GLSL, checked-in SPIR-V, Rust shader ABI
      src/memory/fade.rs     scalar and AVX2 wallpaper blend
      src/vk/external.rs     asynchronous dma-buf copy to private host pages; external/ owns import, transfer, and mapping
      src/pool/              fixed workers for disjoint pixel rows
    panel-protocol/  client bindings for wm_panel_v1; protocols/ holds its XML (compositor builds the server side)
    share-protocol/  wm_share_v1 bindings, `client` and `server` features; protocols/ holds its XML (compositor still generates its own server side)
    image/           lib `shared-image`: in-house PNG/JPEG/PPM decoding, PNG encoding (`Png::encode`, banded multithreaded deflate) and scaling
      src/jpeg/exif.rs  JPEG orientation metadata
      src/png/       PNG row filtering and sample conversion
    raster/          lib `shared-raster`: anti-aliased path fill/stroke, rounded rects, shadows, icon set, premultiplied blits
    icons/           lib `shared-icons`: freedesktop icon themes (index.theme, icon-theme.cache, Inherits chain, stepped file search), PNG/SVG loading, bounded raster cache, queued idle loading
    desktop/         lib `shared-desktop`: key-file parser (`ini`), `.desktop` entries (localized Name, NoDisplay, Exec field codes, StartupWMClass), `Applications` (app ID lookup, menu, MIME handlers), `MimeGlobs` (globs2)
    svg/             lib `shared-svg`: static SVG renderer for icons (paths, shapes, gradients, transforms, clip paths, simple CSS) over `shared-raster`
    os/              lib `shared-os`: XDG base dirs, atomic file write (`AtomicWrite`), random bytes/hex; std only
    font/            lib `shared-font`: TrueType/OpenType parsing, variable weights, glyph cache, line layout
    dbus/            lib `shared-dbus`: in-house D-Bus wire client and object server
      src/testing.rs feature `test-support`: TestBus (private dbus-daemon), ScriptedPeer
    test/            lib `shared-test` (dev-dependency only): Sandbox (temp dir + XDG env), KillOnDrop, Watchdog, fd waits
    config/          lib `shared-config`: config lexer (`Line`, `Word`, `uncomment`, `block_header`), `Diagnostic`, value parsers (`Color`, `DurationRule`, `Word::flag/choice/int`), layout-preserving edits (`set_block_settings`, `edit_file`)
    pipewire/        lib `shared-pipewire`: pure PipeWire native protocol codec and client-node state machine; no fds, no syscalls
      src/node/      client-node v6 video-source state machine and driver cycle
    wlclient/        lib `shared-wlclient`: Wayland client parts; app owns the loop (Source fd + prepare/dispatch, Deadline timerfd)
      src/           globals (version caps), output tracker, shm SlotRing, layer and xdg window/popup surfaces, frame clock, delegate macros
    color/           lib `shared-color`: pure color model and transforms (HDR/SDR)
    keymap/          lib `shared-keymap`: XKB v1 text keymap (wl_keyboard.keymap; `US_XKB` is the keymap wm sends) -> keysym + char per evdev key and modifier state; repeat flags
      src/parse/     sections -> definitions; src/compile/ -> flat tables; src/keysyms.txt name/Unicode table
      generate.py    offline: keysym table + fixtures and expected lookups from libxkbcommon
scripts/             entry points behind `just` recipes; flow_session.py owns headless sessions (spawn, scratch dirs, private dbus env); frame_pixels.py parses/builds PPM frames; bench_stats.py reads procfs and summarizes samples; flow_runner.py enforces flow budgets
  session-smoke      registers interaction flows from topic modules
```

## Packages

Flake outputs (`nix build .#<name>`); each builds only its crates with `cargo -p`:

- `wm`: `wm`, `wallpaper`, `wm-calibrate`, `wm-portal` and the portal/D-Bus data of `packages/wm/portal/data`; wallpaper and `wm-portal` are optional at runtime.
- `panel`: `panel`, wrapped with the Papirus icon theme on `XDG_DATA_DIRS`.
- `files`: planned, commented stub in `flake.nix` until `packages/files/*` exists.
- `desktop` (default): `symlinkJoin` of all of them.

wm runs with any other package or optional program absent: wallpaper, panel and `wm-portal` stay off with one stderr line; missing `files`, terminal, launcher and `spawn` programs show a notice on use (flow `missing-components`).

## Crate graph

`scripts/check-crates.py` (in `just lint`) enforces: a package crate (`packages/<package>/*`) depends only on crates of its own package and `shared/*` (incl. `wm-sys`); shared crates depend only on shared crates. Dev-dependencies, file includes and wayland-scanner XML paths count; test-only exceptions are listed in the script's `TEST_ONLY` with a reason. Packages talk through protocols and D-Bus.

## Docs

- [code-style.md](code-style.md): source readability rules
- [hardware-test.md](hardware-test.md): owner-run KMS acceptance
- [phase1.md](phase1.md): behavior, keybindings, performance rules, trace contract
- [performance.md](performance.md): perf design rules; read before hot-path features
- [roadmap.md](roadmap.md): current and missing work, in stage order
- decisions: [0001](decisions/0001-dependency-policy.md), [0002](decisions/0002-pixel-worker-threads.md), [0003](decisions/0003-zero-copy-and-gpu-renderer.md), [0004](decisions/0004-screen-sharing.md), [0005](decisions/0005-files-worker-lanes.md)
- designs and mockups: [files](design/files/README.md), [panel](design/panel/README.md), [screenshare](design/screenshare/README.md), [shared code extraction](design/reuse/README.md)
- research: [stack-evaluation](research/stack-evaluation.md), [code-quality audit](research/2026-12-04-code-quality-audit.md), [bench-overfit audit](research/2026-12-04-bench-overfit-audit.md), [XDP portal contract](research/2026-12-04-xdp-portal-contract.md), [zero-copy GPU plan](research/2026-12-04-zero-copy-gpu-plan.md)
- [benchmarks/README.md](benchmarks/README.md): bench tool, scenarios, method; [usage profile](benchmarks/usage-profile.md), [cost ranking](benchmarks/cost-ranking.md)

Every file under `docs/` must stay linked from here or `AGENTS.md`; `just lint` enforces.

## Dependencies

- `wm` -> `wm-core`, `wm-sys`, `shared-color`, `wm-display`, `wm-x11`; `wm-bench` -> `wm-sys`, `wm-x11`. Libraries depend on nothing.
- `wm-portal` -> `wm-sys`, `shared-dbus`, `shared-image`, `shared-os`, `shared-raster`, `shared-font`, `shared-keymap`, `shared-pipewire`. `shared-pipewire` depends on nothing and forbids unsafe.
- `shared-svg` -> `shared-raster`; `shared-desktop` -> `shared-os`; `shared-icons` -> `shared-image`, `shared-svg`, `shared-raster`, `shared-os`, `shared-desktop`; `panel` -> `shared-icons` (themes are installed at runtime, never vendored).
- `files` -> `files-core`, `files-ops`, `shared-config`, `shared-keymap`, `shared-raster`, `shared-font`, `shared-image`, `shared-dbus`, `wm-sys`; `files-ops` -> `files-core`, `shared-image`, `wm-sys`; `files-core` depends on nothing. Archives through the external `bsdtar` program. `panel`, `wallpaper`, `wm-calibrate`, `wm-core` -> `shared-config`; `shared-config` -> `shared-os`.
- `shared-os` depends on nothing. Users: `shared-config`, `wallpaper`, `panel-media`, `shared-font`, `wm-x11` (dev).
- `shared-test` -> `wm-sys`; dev-dependency of tests, plus optional dependency of `shared-dbus` behind `test-support`.
- `shared-wlclient` -> `wm-sys` (unsafe stays there); `wallpaper`, `wm-calibrate` -> `shared-wlclient`.
- `shared-keymap` depends on nothing; tests compare against libxkbcommon output checked in as fixtures.
- Tools and components talk to `wm` over protocols, never by linking it.

## `wm/compositor/src`

One concern per file, named after what it handles. `handlers/tearing_control.rs` owns surface hint state, `render/direct.rs` selects flip policy, and `backend/kms/draw.rs` handles driver fallback.

```
args.rs        option parsing
main.rs        startup and event dispatch
config.rs      startup validation and applying saved configuration
state.rs       shared state; state/ owns lifecycle, arrangement, the pre-draw pass (pass.rs), window placement and surface commits; state/layers.rs positions layer surfaces and reserves usable space
backend/       backend entry points; nested/ shares client shm with the host; kms/ owns buffers, pitch-aware PQ scanout targets, dispatch, drawing and output planning (including device-free HDR snapshots)
handlers/      protocol entry points; color_management/ owns parametric descriptions and surface color state; color_representation.rs owns surface buffer metadata; presentation.rs owns commit feedback; linux_dmabuf* owns feedback, params, acquire fences, Vulkan copies and software imports
handlers/panel.rs, handlers/workspace.rs  workspace previews, controls and notifications
handlers/background_effect.rs  ext_background_effect_v1 blur regions (protocol from `wayland-protocols` staging; no vendored XML)
drag.rs        floating transitions and interactive move/resize
input.rs       keyboard routing; commands.rs applies wm-core actions
pointer.rs     pointer focus and button delivery
overlay.rs     config error panel and embedded overlay/font.rs glyphs
gpu/           headless Vulkan selection, texture damage, scene batches and sync_file completion
render.rs      composition, damage (latency-critical)
render/        region-limited blur painting (limited.rs), surface painting, staged shm imports, direct presentation and client buffer lifetime, frame-backed surface images, damage storage and visible background damage projection, HDR output conversion, surface path selection and pixel transforms
effects/       surface effects, stack sampling, shared backdrop tiles, opaque image sampling and Gaussian filtering; area.rs holds blur regions
effects/cache/ tile building and cold wallpaper tile batches
autostart.rs   schedule configured starts at readiness and reload
spawn.rs       launch and reap children, session environment; spawn/companion.rs supervises wallpaper and panel; spawn/portal.rs runs wm-portal on a private connection with respawn backoff
notice.rs      shortcut launches and the program-not-found banner
xwayland.rs    X display reservation and server lifetime
xwayland/      window-manager connection, surface arrangement, key routing and text selection
handlers/xwayland_shell.rs  privileged Xwayland surface role
handlers/foreign_toplevel*.rs  window lists, handle requests, batched updates and X11 titles
handlers/image_capture_source.rs, image_copy_capture.rs  ext-image-copy-capture over capture/; foreign_toplevel_list.rs toplevel capture sources
handlers/share.rs  wm_share_v1 (portal connection); share/ owns sources, sessions and pools, picker feed, share actions, direct-capture consent; share_launcher.rs wm_share_launcher_v1
capture/       capture sessions (lifecycle.rs start/stop, constraints), copy, damage, flush, trace; cursor.rs sprite and cursor sessions; exclude.rs, overlay.rs, underlay.rs exclusions; policy.rs direct-client rules, identity, saved answers; target.rs abstracts software copy and Vulkan blit; source.rs, stream.rs, ring.rs, pace.rs portal streams (sizes, states, slot ring, delivery), scale.rs box-filter downscale; window*.rs toplevel sources (tree, off-screen composite, commit damage, hidden frame pacing)
trace.rs       preallocated event recording
```

`wm/sys/src/vk/` owns graphics pipelines, exportable attachments, persistent upload staging and command submission.

`wm/sys/src/syscall.rs` (private): shared libc declarations, ioctl encoders, fcntl/seal/mman constants.

`wm/sys/src/memory/scatter.rs` imports shm rows into visible and clipped spans. `memory/blend.rs` blends ARGB rows. `memory/pixels.rs` owns anonymous compositor pixel storage.

`wm/sys/src/color_hdr/table.rs`: binned HDR table lookup and PQ encode.

`wm/sys/src/opacity.rs` blends premultiplied surfaces with sampled backdrop rows (AVX2 and scalar).

`wm/sys/src/inherit.rs` passes descriptors across exec and configures nonblocking transfers. `event/interest.rs` changes epoll subscriptions. `event/watchdog.rs` guards dispatch stalls. `event/signal.rs` routes signals and shutdown. `event/timer.rs` wraps timerfd.

`wm/sys/src/ancillary.rs` sends and receives descriptors with `SCM_RIGHTS` (stack control buffer, CLOEXEC, truncation flags). `eventfd.rs` nonblocking counter or semaphore. `peercred.rs` reads `SO_PEERCRED`. `shared_mapping.rs` maps memfd/shm `MAP_SHARED` with copy-only bounds-checked access.

## `wm/core/src`

```
config.rs      binding overrides, spawn command table and pass rules
config/        window, output, app, panel, theme and wallpaper settings, skipped files block, shortcut key codes, command quoting, block parser (lexer, diagnostics and value parsers from `shared-config`) and printable defaults
action.rs      everything a binding can trigger
keymap.rs      default bindings: (modifiers, key) -> action
layout.rs      layout definitions and window tiles; layout/rect.rs owns Rect geometry
focus.rs       per-workspace focus, slots, stack and fullscreen; focus/navigation.rs handles directional actions; focus/stack.rs the floating stack; focus/area.rs owns the usable area
floating.rs    preferred geometry, size constraints and drag anchors
```

## `portal/app/src`

```
main.rs        `wm-portal [--ensure]`
portal.rs      epoll loop, bus name, caller routing; portal/events.rs handles wm requests and seam completions
bus.rs         session bus connection with reply bookkeeping
frontend.rs    caller check: unique owner of org.freedesktop.portal.Desktop
screencast.rs  impl ScreenCast v6 with Request and Session objects; screencast/ holds session state and Start completion
screenshot.rs  impl Screenshot v3, Print: picker pick -> wm still -> PNG on worker thread -> `<pictures>/Screenshots` (screenshot/: job, request, stage, save, saver); slot.rs memfd slot pixel reads
grants.rs      grant ids and restore_data; grants/ owns the grants file and source/option syntax
revoke.rs      PermissionStore cleanup after Revoke or Forget
environment.rs session environment push and frontend restart
scope.rs       app scope unit names and StartTransientUnit
wm.rs          wm_share_v1 control: ready, scopes, grant mirror, revoke, config; wm/capture.rs applies capture requests (sources, sessions, pools), wm/topology.rs short-lived picker feed
capture.rs     messages between the stream producer and wm (WmRequest, CaptureEvent)
stream/        stream producer: selection -> wm session -> client node (session.rs, resolve.rs), wm session events (wm_events.rs), negotiation against the wm pool (negotiate.rs), node events (graph.rs), metas and capture pacing (frames.rs, slots.rs, damage.rs), graph cycles: publication, buffer returns, retries, keepalive (cycles.rs)
pipewire/      PipeWire socket I/O for one client node: framing, fd passing, mapped blocks over SharedMapping atomics, eventfds, metas
ensure.rs      `--ensure` activation helper over wm_share_launcher_v1
picker.rs      seam to the picker UI; streams.rs seam to the stream producer (and the flow fake)
protocol.rs    client bindings for the share protocols
```

## Where a feature goes

| Feature | Location |
| --- | --- |
| Shortcut or command | variant in `wm/core` `action.rs`, entry in `keymap.rs`, match arm in `wm/compositor` `input.rs` |
| Config setting | extend `config/parser.rs` (new value kind: `shared-config`); X11 class and Wayland app ID use `PassRule::matches` |
| Layout or focus behavior | module in `wm/core` |
| Protocol | one file in `wm/compositor/src/handlers/` |
| Backend (e.g. DRM/KMS) | one file in `wm/compositor/src/backend/` |
| Desktop program (panel, launcher, daemon) | new package `packages/<name>/`, own process |
| Syscall or kernel interface | safe wrapper in `wm/sys` |
| Code shared across components | `shared/<part>/` |
| GUI widget, popup, menu, dialog | `shared/<part>/`; apps only compose |
| Test | interaction flow against headless `wm` |
| Measurement | `wm/bench`, via `just bench`; `wm-bench xwayland` for mixed-client latency, map time and event CPU |
| Architectural change | record in `docs/decisions/`, with measurements |

No empty placeholder directories.
