# Layout — part 1

`nix/sunity-cursors.nix`: compositor cursor theme from upstream.

```
packages/<component>/<crate>/
  wm/                compositor tiers (lowest first): wm-core, wm-portal-picker, wm-output, wm-effects, wm-gpu, wm-kms, wm-capture, wm-session, wm-profile-probe, wm-input, wm-xwayland, then wm
    stilra-session.target  systemd graphical user target
    stilra.desktop   Wayland session entry
    wm/              bins `wm` (compositor: I/O, protocols, devices, surfaces, State glue), `stilra` (report/shortcuts CLI), `stilra-session` (session launcher)
    wm-core/         lib `wm-core`: WM model (config, layout, focus, actions), trace Event/sink, Damage, output pixels (no unsafe)
    wm-output/       lib `wm-output`: output list, scale/apply, surface placement/resampling
    wm-effects/      lib `wm-effects`: blur grid/regions, paint order, backdrop damage history
    wm-gpu/          lib `wm-gpu`: Vulkan renderer core: canvas, upload damage, capture readback, staging, shm import, device-loss recovery, GPU profiling, dumb-buffer mirror, `--renderer`
    wm-kms/          lib `wm-kms`: KMS plans/options, planes, scanout requests/retry/caps, flip timing, color persistence
    wm-capture/      lib `wm-capture`: capture targets (client-buffer views, function-pointer fd resolver), damage, copies, downscale, exclusion overlays, share rings, frames, trace
    wm-session/      lib `wm-session`: resolve/spawn/respawn/reap session commands/companions (polkit, wm-portal, screenshot); `report`: sole issue-report zip writer (session logs/facts/config), std only
    wm-input/        lib `wm-input`: seat state, key routing/delivery, modifiers, layouts, touch, pointer space, cursor themes
    wm-profile-probe/  lib `wm-profile-probe`: profiler sink (motion/surface/app-id instants; no State)
    wm-xwayland/     lib `wm-xwayland`: Xwayland process, X11 WM connection, clipboard bridge; compositor `XwmHost` (src/host.rs, 25 methods)
    wm-bench/        bin `wm-bench`: key/pointer injection, delivery/fake KMS flip latency, resources, surface workloads
    stilra-profile/  bin `stilra-profile`: desktop capture/analysis/offline reports (Rust; sandbox, A/B, rolling dumps, token names)
    wm-portal/       bin `wm-portal`: xdg-desktop-portal backend (Access, ScreenCast, Screenshot, GlobalShortcuts, Settings), grants, PipeWire stream producer, picker
    wm-portal-picker/  lib `wm-portal-picker`: portal picker, consent/bind-shortcut overlays; grant `source` types, `SlotPixels`, trigger parsing/title globs (wm-portal re-exports)
    wm-wallpaper/    bin `wallpaper` (crate `wm-wallpaper`): layer-shell background, slideshow/transitions
  notifications/
    stilra-notifications-daemon/  bin `stilra-notify`: session notifications, native toasts
  panel/
    panel/           bin `panel`: layer-shell panel
    panel-media/     lib `panel-media`: notification history, active-player/artwork policy via `stilra-mpris`, audio via `stilra-pulse`
    panel-system/    lib `panel-system`: service state/controls via `stilra-network`, `stilra-bluetooth` & `stilra-upower`
  launcher/
    stilra-seek/     bin `stilra-seek`: keyboard-first overlay: apps, filenames, arithmetic
  polkit-auth/
    stilra-polkit/   PolicyKit challenges, NetworkManager secret dialog, standalone SSH askpass
  on-screen-display/
    osd/             bin `osd`: command/device policy: TimedOverlay indicators, Overlay power menu
  greeter/
    stilra-greeter/  greetd login screen
  lock-screen/
    lock/            bin `lock`: session lock via stilra-app LockViews/Runtime::run_lock
                     PAM owns unlock auth/account validation
  screenshot/
    screenshot/      bin `screenshot`: standalone still capture/annotation
    editor/          lib `stilra-screenshot-editor`: capture editor/annotations/toolbar/export via stilra-app
  image-viewer/
    image-viewer/    bin `image-viewer`: standalone still viewer, Files picker client (decode worker/input adaptor; view/layout/paint in `stilra-ui`)
  task-manager/
    task-manager/    bin `stilra-task-manager`: system resource monitoring and process control
  file-manager/
    files/           bins `files` (file manager and native selection windows), `files-portal` (activatable FileChooser backend)
    files-core/      lib `files-core`: compact directory listings, views/selection, navigation history, undo, bookmarks, operation names
    files-ops/       lib `files-ops`: loader/operation lanes
```
