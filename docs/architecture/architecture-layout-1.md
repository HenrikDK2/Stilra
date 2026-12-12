# Layout — part 1

`nix/sunity-cursors.nix`: compositor cursor theme from upstream.

```
packages/<component>/<crate>/
  wm/                compositor tiers (lowest first): wm-core, wm-portal-picker, wm-output, wm-effects, wm-gpu, wm-kms, wm-capture, wm-session, wm-profile-probe, wm-input, wm-xwayland, then wm
    stilra-session.target  systemd graphical user target
    stilra.desktop   Wayland session entry
    wm/              bins `wm` (compositor: I/O, protocols, devices, surfaces, State glue), `stilra` (report/shortcuts CLI), `stilra-session` (session launcher)
    wm-core/         lib `wm-core`: WM model: config/layout/focus/actions, trace, damage, output pixels; no unsafe
    wm-output/       lib `wm-output`: output list, scale/apply, surface placement/resampling
    wm-effects/      lib `wm-effects`: blur grid/regions, paint order, backdrop damage history
    wm-gpu/          lib `wm-gpu`: Vulkan canvas, damage/upload, readback, SHM import, staging, recovery, profiling, dumb buffers
    wm-kms/          lib `wm-kms`: KMS plans/options, planes, scanout requests/retry/caps, flip timing, color persistence
    wm-capture/      lib `wm-capture`: capture targets, FD resolver, damage/copy/downscale, exclusions, share rings, frames/trace
    wm-session/      lib `wm-session`: session command/companion lifecycle; `report`: sole issue-report ZIP writer (logs/facts/config), std only
    wm-input/        lib `wm-input`: seat state, key routing/delivery, modifiers, layouts, touch, pointer space, cursor themes
    wm-profile-probe/  lib `wm-profile-probe`: profiler sink (motion/surface/app-id instants; no State)
    wm-xwayland/     lib `wm-xwayland`: Xwayland lifecycle, X11 WM, clipboard; compositor `XwmHost`
    wm-bench/        bin `wm-bench`: key/pointer injection, delivery/fake KMS flip latency, resources, surface workloads
    stilra-profile/  bin `stilra-profile`: desktop profiling, offline reports, sandbox, A/B, rolling dumps, token names
    wm-portal/       bin `wm-portal`: xdg-desktop-portal backend (Access, ScreenCast, Screenshot, GlobalShortcuts, Settings), grants, PipeWire stream producer, picker
    wm-portal-picker/  lib `wm-portal-picker`: picker, consent/shortcut overlays; grant source types, SlotPixels, triggers/globs (portal re-exports)
    wm-wallpaper/    bin `wallpaper` (crate `wm-wallpaper`): layer-shell background, slideshow/transitions
  notifications/
    stilra-notifications-daemon/  bin `stilra-notify`: session notifications, native toasts
  panel/
    panel/           bin `panel`: layer-shell panel
    panel-media/     lib `panel-media`: notification history, player/artwork policy (stilra-mpris), audio (stilra-pulse)
    panel-system/    lib `panel-system`: service state/controls (stilra-network, stilra-bluetooth, stilra-upower)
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
    image-viewer/    bin `image-viewer`: still viewer/Files picker client; decode/input here, view/layout/paint in stilra-ui
  file-manager/
    files/           bin `files`: standalone file manager, native selection windows, activatable FileChooser backend
    files-core/      lib `files-core`: compact directory listings, views/selection, navigation history, undo, bookmarks, operation names
    files-ops/       lib `files-ops`: loader/operation lanes
```
