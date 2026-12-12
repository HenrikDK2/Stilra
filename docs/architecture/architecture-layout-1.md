# Layout — part 1

`nix/sunity-cursors.nix` packages the upstream cursor theme used by the compositor.

```
packages/<component>/<crate>/
  wm/                compositor component; tier order (lowest first) wm-core, wm-portal-picker, wm-output, wm-effects, wm-gpu, wm-kms, wm-capture, wm-session, wm-profile-probe, wm-input, wm-xwayland, then wm
    stilra-session.target  systemd user target for the graphical session
    stilra.desktop   Wayland session entry
    wm/              bins `wm` (compositor: I/O, protocols, devices, surfaces, State glue), `stilra` (CLI: report, shortcuts) & `stilra-session` (session launcher)
    wm-core/         lib `wm-core`: WM model (config, layout, focus, actions), trace Event & sink, Damage, output pixel storage (no unsafe)
    wm-output/       lib `wm-output`: output list, scale, surface placement & resampling, scale apply
    wm-effects/      lib `wm-effects`: blur grid, client blur regions, scene paint order, backdrop damage history
    wm-gpu/          lib `wm-gpu`: Vulkan renderer core (canvas, upload damage, capture readback, staging, shm import, device-lost recovery, GPU profiling, dumb-buffer mirror, `--renderer` selection)
    wm-kms/          lib `wm-kms`: KMS plan & options, plane planner, scanout requests/retry/caps, flip timing, color persistence
    wm-capture/      lib `wm-capture`: capture targets (client-buffer views, fd resolver by function pointer), damage, copies, downscale, exclusion overlays, share rings, frame objects, trace rows
    wm-session/      lib `wm-session`: session programs (commands, companions, polkit agent, wm-portal, screenshot tool): resolve, spawn, respawn, reap; `report`: the one issue-report zip writer (session logs, facts, config), std only
    wm-input/        lib `wm-input`: seat state, key routes & delivery, modifiers, layouts, touch, pointer space, cursor themes
    wm-profile-probe/  lib `wm-profile-probe`: profiler probe sink (motion, surface, app-id instants; no State)
    wm-xwayland/     lib `wm-xwayland`: Xwayland process, X11 WM connection, clipboard bridge; `XwmHost` (src/host.rs, 25 methods) reaches the compositor
    wm-bench/        bin `wm-bench`: key & pointer injection, delivery & fake KMS flip latency, resource metrics, surface workloads
    stilra-profile/  bin `stilra-profile`: desktop capture, analysis & offline report command (Rust; sandbox, A/B, rolling dumps, token names)
    wm-portal/       bin `wm-portal`: xdg-desktop-portal backend (Access, ScreenCast, Screenshot, GlobalShortcuts, Settings), grants, PipeWire stream producer, picker
    wm-portal-picker/  lib `wm-portal-picker`: portal picker, consent and bind-shortcut overlays; also owns grant `source` types, `SlotPixels`, trigger parsing & title globs that wm-portal re-exports
    wm-wallpaper/    bin `wallpaper` (crate `wm-wallpaper`): layer-shell background client, slideshow, transitions
  notifications/
    stilra-notifications-daemon/  bin `stilra-notify`: session notification service, native toasts
  panel/
    panel/           bin `panel`: layer-shell panel
    panel-media/     lib `panel-media`: notification history client, active-player & artwork policy over `stilra-mpris`, audio via `stilra-pulse`
    panel-system/    lib `panel-system`: service state & controls over `stilra-network`, `stilra-bluetooth` & `stilra-upower`
  launcher/
    stilra-seek/     bin `stilra-seek`: apps, file names & arithmetic in a keyboard-first overlay
  polkit-auth/
    stilra-polkit/   PolicyKit challenge, NetworkManager secret dialog & standalone SSH askpass
  on-screen-display/
    osd/             bin `osd`: command & device policy for TimedOverlay indicators & an Overlay power menu
  greeter/
    stilra-greeter/  greetd login screen
  lock-screen/
    lock/            bin `lock`: session lock on stilra-app LockViews & Runtime::run_lock
                     PAM owns unlock authentication and account validation
  screenshot/
    screenshot/      bin `screenshot`: standalone still capture & annotation client
    editor/          lib `stilra-screenshot-editor`: capture editor, annotations, toolbar & export on stilra-app
  image-viewer/
    image-viewer/    bin `image-viewer`: standalone still image viewing & Files picker client (decode worker & input adaptor; view, layout & paint live in `stilra-ui`)
  file-manager/
    files/           bin `files`: standalone file manager, native selection windows & activatable FileChooser backend
    files-core/      lib `files-core`: compact directory listings, views & selection, navigation history, undo, bookmarks & operation names
    files-ops/       lib `files-ops`: loader & operations lanes
```
