# Layout — part 1

Packages own product behavior. Directory names are crate names unless noted. [Tier definitions](../../tools/dev/src/checks/crates.rs).

```text
packages/<component>/<crate>/
  wm/                tiers, lowest first: wm-core, wm-portal-picker, wm-output, wm-effects, wm-gpu, wm-kms, wm-capture, wm-session, wm-profile-probe, wm-input, wm-xwayland; then wm
    stilra-session.target  systemd graphical user target
    stilra.desktop   Wayland session entry
    wm/              bins: wm (I/O/protocols/devices/surfaces/State), stilra (report/shortcuts), stilra-session (launcher)
    wm-core/         config, layout, focus, actions, trace Event/sink, Damage/output pixels; no unsafe
    wm-output/       outputs, scale/apply, surface placement/resampling
    wm-effects/      blur grids/regions, paint order, backdrop damage history
    wm-gpu/          Vulkan canvas, upload damage, capture readback, staging, SHM import, device-loss recovery, GPU profiling, dumb-buffer mirror, --renderer
    wm-kms/          KMS plans/options, planes, scanout requests/retry/caps, flip timing, color persistence
    wm-capture/      client-buffer views/function-pointer FD resolver, damage/copies/downscale, exclusion overlays, share rings/frames/trace
    wm-session/      resolve/spawn/respawn/reap commands/companions; report writes session logs/facts/config as DEFLATE ZIP
    wm-input/        seat, key routing/delivery, modifiers/layouts, touch, pointer space, cursor themes
    wm-profile-probe/  motion/surface/app-id profiler instants; no State
    wm-xwayland/     Xwayland process, X11 WM, clipboard; compositor boundary: src/host.rs::XwmHost
    wm-bench/        bin: key/pointer injection, delivery/fake-KMS latency, resources, surface workloads
    stilra-profile/  bin: desktop capture/analysis/offline reports; sandbox, A/B, rolling dumps, token names
    wm-portal/       bin: xdg-desktop-portal backend (Access, ScreenCast, Screenshot, GlobalShortcuts, Settings); grants/PipeWire producer/picker
    wm-portal-picker/  consent/shortcut overlays; source grants, SlotPixels, trigger parsing/title globs; re-exported by wm-portal
    wm-wallpaper/    bin wallpaper: layer-shell background, slideshow/transitions
  notifications/
    stilra-notifications-daemon/  bin stilra-notify: session notifications/native toasts
  panel/
    panel/           bin: layer-shell panel
    panel-media/     notification history, player/artwork via stilra-mpris, audio via stilra-pulse
    panel-system/    controls/state via stilra-network, stilra-bluetooth, stilra-upower
  launcher/
    stilra-seek/     bin: keyboard overlay for apps, filenames, arithmetic
  polkit-auth/
    stilra-polkit/   PolicyKit challenges, NetworkManager secrets, SSH askpass
  on-screen-display/
    osd/             bin: command/device policy, TimedOverlay indicators, Overlay power menu
  greeter/
    stilra-greeter/  greetd login screen
  lock-screen/
    lock/            bin: LockViews/Runtime::run_lock; PAM validates unlock/auth/account
  screenshot/
    screenshot/      bin: still capture/annotation
    editor/          stilra-screenshot-editor: annotations/toolbar/export through stilra-app
  image-viewer/
    image-viewer/    bin: still viewer/Files picker; decode/input here, view/layout/paint in stilra-ui
  task-manager/
    task-manager/    crate/bin stilra-task-manager: resources/process control
  file-manager/
    files/           bins files (manager/native selection), files-portal (activatable FileChooser)
    files-core/      compact listings, views/selection, history/undo/bookmarks, operation names
    files-ops/       loader/operation lanes
```

The compositor's upstream cursor theme is packaged by [`nix/sunity-cursors.nix`](../../nix/sunity-cursors.nix).

## Buffer path

[Callback-only commits](../../packages/wm/wm/src/state/commit_fast.rs) skip full apply only when pending state, scale, tile, subsurfaces and in-flight work are settled. [Request handlers](../../packages/wm/wm/src/handlers/pending.rs) mark pending state dirty when client requests can change it.

[Texture-backed SHM](../../packages/wm/wm/src/state/lazy.rs) copies damaged client pixels straight to upload staging, leaving `Surface::pixels` empty. With usable `/dev/udmabuf` and a passing startup self-test, [held buffers](../../packages/wm/wm/src/render/gpu/shm_holds.rs) instead let the GPU copy client pages at the frame. A refused buffer uses normal copying; `STILRA_SHM_IMPORT=0` forces it.

[SHM residency](../../packages/wm/wm/src/handlers/surface/shm/warm.rs) follows reads: a 2 s sweep drops local page-table entries with `MADV_DONTNEED` after a full quiet period. The mapping and file contents remain available for later reads.

CPU readers—capture, close ghosts, effects, HDR, banners and non-SHM paths—use `State::materialize_pixels` readback. Device loss repaints from the next commit. [Renderer contract](../behavior/behavior-backends.md#renderer-selection-and-recovery).

Shared compositor policy stays independent of `State`; field-context extractions remain partial.
