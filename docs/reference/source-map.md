# Source map

Use `just layout WORD` for a filtered view, or `just layout --tests WORD` for a crate's test files, journeys and owning doc. The command reads the first fenced block; preserve its indentation. Packages own behavior; shared libraries provide mechanisms.

```text
packages/<component>/<crate>/
  stilra-wm/         tiers, lowest first: wm-core, wm-portal-picker, wm-output, wm-effects, wm-gpu, wm-kms, wm-ctl, wm-capture, wm-session, wm-profile-probe, wm-profile-report, wm-input, wm-xwayland; then wm
    stilra-session.target  systemd graphical user target
    wm/              bins: stilra-wm (I/O/protocols/devices/surfaces/State), stilra (report/shortcuts), stilra-session (launcher)
    wm-core/         config, layout, focus, actions, trace Event/sink, Damage/output pixels; no unsafe
    wm-output/       outputs, scale/apply, surface placement/resampling
    wm-effects/      blur grids/regions, paint order, backdrop damage history
    wm-gpu/          Vulkan canvas, upload damage, capture readback, staging, SHM import, device-loss recovery, GPU profiling, dumb-buffer mirror, --renderer
    wm-kms/          KMS plans/options, planes, scanout requests/retry/caps, flip timing, color persistence
    wm-ctl/          stilra-ctl socket, hdr line protocol and switching over a Target; compositor side: wm src/ctl/live.rs
    wm-capture/      client-buffer views/function-pointer FD resolver, damage/copies/downscale, exclusion overlays, share rings/frames/trace
    wm-session/      resolve/spawn/respawn/reap commands/companions; report writes session logs/facts/config as DEFLATE ZIP
    wm-input/        seat, key routing/delivery, modifiers/layouts, touch, pointer space, cursor themes
    wm-profile-probe/  motion/surface/app-id profiler instants; no State
    wm-profile-report/ profile bundle writers: frames.jsonl timeline, memory snapshot, off-loop writer, trim; no State
    wm-xwayland/     Xwayland process, X11 WM, clipboard; compositor boundary: src/host.rs::XwmHost
    wm-bench/        bin: stress clients: key/pointer injection, surfaces, portal casts
    stilra-profile/  bin: desktop capture/analysis/offline reports; sandbox, rolling dumps, token names
    wm-portal/       bin stilra-portal: xdg-desktop-portal backend (Access, ScreenCast, Screenshot, GlobalShortcuts, Settings); grants/PipeWire producer/picker
    wm-portal-picker/  consent/shortcut overlays; source grants, SlotPixels, trigger parsing/title globs; re-exported by wm-portal
    wm-wallpaper/    bin stilra-wallpaper: layer-shell background, slideshow/transitions
  stilra-notifications/
    stilra-notifications-daemon/  bin stilra-notify: session notifications/native toasts
  stilra-panel/
    panel/           bin stilra-panel: layer-shell panel
    panel-media/     notification history, player/artwork via stilra-mpris, audio via stilra-pulse
    panel-system/    controls/state via stilra-network, stilra-bluetooth, stilra-upower
  stilra-launcher/
    stilra-seek/     bin: keyboard overlay for apps, filenames, arithmetic
  stilra-polkit/
    stilra-polkit/   PolicyKit challenges, NetworkManager secrets, SSH askpass
  stilra-osd/
    osd/             bin stilra-osd: command/device policy, TimedOverlay indicators, Overlay power menu
  stilra-greeter/
    stilra-greeter/  greetd login screen
  stilra-lock/
    lock/            bin stilra-lock: LockViews/Runtime::run_lock; PAM validates unlock/auth/account
  stilra-screenshot/
    screenshot/      bin stilra-screenshot: still capture/annotation
    editor/          stilra-screenshot-editor: annotations/toolbar/export through stilra-app
  stilra-image-viewer/
    image-viewer/    bin stilra-image-viewer: still viewer/Files picker; decode/input here, view/layout/paint in stilra-ui
  stilra-task-manager/
    task-manager/    crate/bin stilra-task-manager: resources/process control
  stilra-files/
    files/           bins stilra-files (manager/native selection), stilra-files-portal (activatable FileChooser)
    files-core/      compact listings, views/selection, history/undo/bookmarks, operation names
    files-ops/       loader/operation lanes
    stilra-samba-admin/  polkit helper: Samba shares, share-only people, devices, bans, trusted networks
    stilra-share-guard/  root service: firewall sets, Samba connection check, owner Allow/Block notices
libs/
  platform/
    display/         EDID/CTA/DisplayID, luminance overrides, DRM HDR metadata
    disk-image/      optional xz expansion, cancellable streaming writes, byte-for-byte FD checks
    sys/             syscalls, event loop/clocks, memory/shared mappings, dmabuf/udmabuf, thread scheduling
    sys-display/     DRM/KMS, device discovery/VT, evdev
    sys-pixels/      SIMD color rows (SDR/HDR/PQ/3D LUT), bilinear resampling, capture ARGB blend
    sys-profiling/   perf CPU sampler, heap sampler/allocation probe (largest allocation, live peak)
    sys-vulkan/      Vulkan device/allocator/textures/imports/pipelines, embedded SPIR-V
    os/              xdg::{expand_path, resolve_path}, AtomicWrite, random bytes/hex, time::scale, Linux CPU/RAM samples
    scale/           Scale (1/120), logical/physical rounding, orthogonal transforms, Rect/Region; UI/Wayland/capture edges
    time/            TZif TimeZone, LocalTime::now, Date/MonthSelection, clock/filename formats
    input/           pointing-device logic; no I/O
    keymap/          xkbcli layout compilation; XKB v1 evdev/modifiers to keysym/text
    microbench/      std-only harness of crate benches/ targets (`just bench`): calibration, samples, JSON lines
  protocol/
    x11/             nonblocking connection/packets, EWMH/ICCCM metadata
    panel-protocol/  wm_panel_v1, activation/launch metadata
    share-protocol/  wm_share_v1, opt-in damage-driven thumbnails
    dbus/            wire client/object server, optional Unix FDs, RTKit; decode memory budget, undecodable messages dropped, replies accepted only from the called peer
    pipewire/        native codec/client-node state machine
    wlclient/        app-owned Wayland loops: Source, Deadline, ClientWait
  toolkit/
    image/           codecs, opaque raster packing, scaling/previews, backdrop blur/slideshows
    raster/          antialiased fill/stroke, rounded rectangles/shadows/icons, premultiplied blits/masks
    icons/           cached window/freedesktop icons; worker AppImage/PNG/SVG/file symbols; raster sources capped at 16 Mpx by header
    svg/             static paths/shapes/gradients/transforms/clips/simple CSS over stilra-raster
    font/            TrueType/OpenType, variable weights, glyph cache/line layout; HarfRust shaping
    ui/              geometry, damage, theme, paint, input, widgets/text
    color/           pure HDR/SDR models/transforms
  services/
    desktop/         .desktop localization/NoDisplay/Exec/StartupWMClass; ini facade over stilra-keyfile; data/stilra.desktop stock session entry
                     Applications (IDs/menus/MIME); MimeParents (subclasses); MimeGlobs (globs2)
                     AppGroups (bookmarks/windows/detached launches); installed wayland_sessions
                     file_picker (Files requests/results/child lifecycle); Launch/Children (clean env, setsid/activation, capture/reap)
    mpris/           session-bus players, borrowed snapshots, on-demand position/transport
    tray/            StatusNotifier watcher/host, item snapshots/actions, per-sender item cap
    notifications/   protocol/bounded history/hints, panel snapshots; file paths (`image-path`, absolute icon, `sound-file`) only from unconfined same-user senders, else `image-data`
    dbusmenu/        remote menu pages/actions/signals
    network/         NetworkManager mirror, borrowed Wi-Fi/Ethernet/VPN, async commands, active-network identity (profile + SSID or gateway MAC) with change flag, optional Secret Service agent
    announce/        name a device announces (Bonjour/NetBIOS/LLMNR), asked of the device only, with a timeout; safe-name cleaning
    bluetooth/       BlueZ mirror, borrowed adapters/devices, outgoing pairing agent
    upower/          battery aggregation/snapshot ownership
    udisks/          filtered UDisks2 mirror, async mount, sequential unmount/power-off
    login/           accounts/session lookup, seat/device leases, sleep inhibitors/logind
    polkit/          authority/session registration, identity expansion, helper dialogue
    greetd/          framed greetd JSON requests/PAM replies
    backlight/       sysfs discovery/cache/scaling/change FD
    config/          lexer/diagnostics/value parsers; Look colors/fonts over stilra-color Theme; layout-preserving edits, atomic defaults/component blocks
    pulse/           sinks/sources/playback; source_mute changes on write acknowledgment
  facade/
    lock-screen/     lock/greeter wallpaper, identity/paint/sign-in through stilra-app
    app/             views/frost, runtime/services, worker delivery
  support/
    log/             session markers, diagnostics/app logs, rotation/crash reports
    trace/           journey/bench trace, thread profiling, Chrome export/profile control
    test/            test-only sandbox/process cleanup, FD waits, capture fixtures/parser robustness
    json/            ordered JSON, Python-compatible profiler output; strict parse (last duplicate key wins, depth 128, 64-byte numbers, no lone surrogates)
    keyfile/         shared key-file parser for desktop entries/config/MIME
    fakes/           test-only lib/bin: D-Bus peers (NM/UDisks/polkit/keyring/Pulse/greetd/file chooser), X11 clients
    journey/         test-only tier-1 Rust journeys; private compositor/virtual clock
    journey-boot/    test-only lib; bin journey-boot: real-session greeter/lock/terminal/notifications/profiler/Firefox/dmabuf, gate/ram
tools/
  dev/               bin stilra-dev; depends only on stilra-tool-common
    src/checks/      check-* / lint / documentation links
    src/ops/         read/section/layout/ctx, gate/verdict/test-crates/review
    src/tables/      `tables` command: checked-in keysym and filename-fold generators (just tables)
    tests/           tooling/launcher tests
  common/            stilra-tool-common: cargo/git/JSON/TOML/regex-lite/process helpers
  launch/            bin stilra-launch: private sessions/sandboxes, target seeding
  bench/             bin stilra-bench: stress, crate benches; no stilra-dev dependency on it
scripts/             thin wrappers; logic in stilra-dev/stilra-bench
  dev/               dev shell, ctx/read/layout wrappers, private session/sandbox, cloud-setup, tty-check
  checks/            lint baselines/allowlists/caps, dependency register, shader pin; checks implemented in tools/dev
nix/                 packages, NixOS/Home Manager modules, VM test: nix/tests/session.nix
  sunity-cursors.nix  compositor cursor theme
  rust-toolchain.toml  pinned Rust toolchain
docs/                usage guides, contributor guides and exact reference data
  usage/             installation, CLI, configuration and desktop behavior
  development/       build, checks, design, maintenance and scoped agent policies
  reference/         source map, trace format, profiler rules and benchmark weights
```

## Buffer path

The compositor uses [lazy uploads](../../packages/stilra-wm/wm/src/state/lazy.rs), [GPU-held SHM buffers](../../packages/stilra-wm/wm/src/render/gpu/shm_holds.rs) where supported, and CPU readback for consumers that need pixels. [Commit handling](../../packages/stilra-wm/wm/src/state/commit_fast.rs) and [renderer setup](../usage/display.md#renderer-selection-and-recovery) define the current paths.
