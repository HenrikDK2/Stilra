# Layout — part 1

`nix/sunity-cursors.nix` packages the upstream cursor theme used by the compositor. `bench/dependency-bench/` is a standalone workspace of own-versus-library benches ([dependencies](dependencies.md)).

```
packages/<component>/<crate>/
  wm/                compositor component; tier order (lowest first) wm-core, wm-portal-picker, wm-output, wm-effects, wm-gpu, wm-kms, wm-capture, wm-session, wm-profile-probe, wm-input, wm-xwayland, then wm
    stilra-session.target  systemd user target for the graphical session
    stilra.desktop   Wayland session entry
    wm/              bins `wm` (compositor: I/O, protocols, devices, surfaces, State glue), `stilra` (CLI: report, shortcuts) & `stilra-session` (session launcher)
      src/bin/stilra-session.rs and stilra-session/  launcher, activation environment import, crash bundle spawn, exit cause, teardown
      src/bin/stilra/report.rs  `stilra report [--crash|--profile DIR]`: the one zip writer's CLI
      src/diagnostics/  renderer, output, client, surface & frame diagnostics
      src/backend/kms/pacing.rs  fixed-refresh repaint & standalone vblank scheduling
      src/backend/kms/fake_clock/refresh.rs  headless callback & flip completion clock
      src/profile/memory.rs  compositor owner counters for the profile collector
      src/profile/retention.rs  priority events for wm profile ring
      src/handlers/desktop/panel/launch.rs  panel launch ID correlation with activation & X11 startup IDs
      src/render/gpu/  wm side of the Vulkan renderer: scene caches, State glue, KMS targets, dmabuf import
      src/render/gpu/compose.rs  Vulkan scene recording & compose stage timing
      src/render/gpu/pinned.rs  Texture uploads read large surface pixels in place
      src/render/gpu/lazy.rs  Renderer side of commit-time staging copies
      src/render/gpu/shm_holds.rs  GPU copy of lazy SHM commits from the client's pages
      src/render/gpu/dmabuf/color.rs  in-place dma-buf color gain & copier fallback
      src/render/outline.rs  client corner inference & shared outline geometry
      src/state/lazy.rs  Textured surfaces without CPU pixels; readback on demand
      src/xwayland/  wm side of the X11 WM: `XwmHost` implementation, buttons, interaction, reconcile, visibility
      protocols/blur.xml  KDE blur protocol from plasma-wayland-protocols (LGPL-2.1-or-later)
      tests/  `journey_*.rs` journey cases, in-process fixture tests
    wm-core/         lib `wm-core`: WM model (config, layout, focus, actions), trace Event & sink, Damage, output pixel storage (no unsafe)
      src/focus/minimized.rs  hidden window placement & slot restoration
    wm-output/       lib `wm-output`: output list, scale, surface placement & resampling, scale apply
    wm-effects/      lib `wm-effects`: blur grid, client blur regions, scene paint order, backdrop damage history
    wm-gpu/          lib `wm-gpu`: Vulkan renderer core (canvas, upload damage, capture readback, staging, shm import, device-lost recovery, GPU profiling, dumb-buffer mirror, `--renderer` selection)
      src/staging.rs  Idle Vulkan upload staging reclamation
      src/profile_jobs.rs  Vulkan submit identity & joined GPU timing events
      src/profile_probe.rs  Private headless GPU profile perturbations
    wm-kms/          lib `wm-kms`: KMS plan & options, plane planner, scanout requests/retry/caps, flip timing, color persistence
    wm-capture/      lib `wm-capture`: capture targets (client-buffer views, fd resolver by function pointer), damage, copies, downscale, exclusion overlays, share rings, frame objects, trace rows
    wm-session/      lib `wm-session`: session programs (commands, companions, polkit agent, wm-portal, screenshot tool): resolve, spawn, respawn, reap; `report`: the one issue-report zip writer (session logs, facts, config), std only
    wm-input/        lib `wm-input`: seat state, key routes & delivery, modifiers, layouts, touch, pointer space, cursor themes
    wm-profile-probe/  lib `wm-profile-probe`: profiler probe sink (motion, surface, app-id instants; no State)
    wm-xwayland/     lib `wm-xwayland`: Xwayland process, X11 WM connection, clipboard bridge; `XwmHost` (src/host.rs, 25 methods) reaches the compositor
      src/manager/window_state.rs  X11 window geometry & visibility state exchange
    wm-bench/        bin `wm-bench`: key & pointer injection, delivery & fake KMS flip latency, resource metrics, surface workloads
      src/xsurface/display.rs  private X11 benchmark display discovery & auth
      src/surface_probe.rs  pending frame callback workload
    stilra-profile/  bin `stilra-profile`: desktop capture, analysis & offline report command (Rust; sandbox, A/B, rolling dumps, token names)
    wm-portal/       bin `wm-portal`: xdg-desktop-portal backend (Access, ScreenCast, Screenshot, GlobalShortcuts, Settings), grants, PipeWire stream producer, picker
      src/dbus/portal/settings.rs  appearance snapshot for the Settings portal
    wm-portal-picker/  lib `wm-portal-picker`: portal picker, consent and bind-shortcut overlays; also owns grant `source` types, `SlotPixels`, trigger parsing & title globs that wm-portal re-exports
      src/host_configure.rs  picker surface configure handling
      src/host_cursor.rs  cursor routing for portal picker & consent surfaces
    wm-wallpaper/    bin `wallpaper` (crate `wm-wallpaper`): layer-shell background client, slideshow, transitions
  notifications/
    stilra-notifications-daemon/  bin `stilra-notify`: session notification service, native toasts
  panel/
    panel/           bin `panel`: layer-shell panel
      src/dashboard/resources.rs  on-demand sampling & refresh policy for the full dashboard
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
    osd/             bin `osd`: command & device policy for TimedOverlay indicators & an Overlay power menu
  greeter/
    stilra-greeter/  greetd login screen
      src/pointer.rs  sign-in cursor, action routing & tint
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
```
