# Layout — part 2

```
      src/widgets/calendar_day.rs  day cell with today, selection & adjacent-month states
      src/widgets/crop_frame.rs  selection outline, resize handles & optional pixel readout
      src/widgets/destination_dialog.rs  compact folder destination dialog & action bounds
      src/widgets/dock_mark.rs  running, minimized & focused dock marks
      src/widgets/menu/popup.rs  shared context menu geometry, keyboard focus & painting
      src/widgets/menu/popup/item.rs  context menu item & icon types
      src/widgets/menu/submenu.rs  submenu hover delay & aim tolerance shared by Files & panel menus
      src/widgets/{checkbox,dialog,dialog_form,picker,choice}.rs  themed checkbox, dialog, aligned form row, picker & tab controls
      src/widgets/pulse_glow.rs  frame-sampled themed icon pulse & fade
      src/widgets/insert_gap.rs  frame-sampled tile offsets & drag ghost bounds
      src/widgets/views/selection.rs  Details row fills, Grid item selection & press animation
      src/widgets/views/columns.rs  Details column fitting, divider drags & sortable headings
      src/widgets/button{.rs,/toolbar.rs}  caption, icon, toolbar, split & palette actions
      src/widgets/{dialog_controls,disclosure,dropdown}.rs  dialog headings & actions, expanders & choice lists
      src/widgets/{settings_group.rs,dropdown/search.rs}  boxed settings rows & searchable grouped choice lists
      src/widgets/settings_popover.rs  compact settings rows with an anchored dropdown, switch & destination
      src/widgets/settings_tile.rs  dashboard settings tiles with expanders or media transport actions
      src/widgets/slider.rs  horizontal level bars, settings slider controls & input geometry
      src/widgets/status_chip.rs  live-status chip with a dot, label & count badge
      src/widgets/workspace_preview.rs  miniature workspace window outlines
      src/widgets/workspace_overview.rs  centered grid & animated preview controls
      src/widgets/preview_tile.rs  selectable thumbnail with aspect-fit image & caption
    color/           lib `stilra-color`: pure color model & transforms (HDR/SDR)
  services/
    desktop/         lib `stilra-desktop`: key-file parser (`ini`), `.desktop` entries (localized Name, NoDisplay, Exec field codes, StartupWMClass), `Applications` (app ID lookup, menu, MIME handlers), `MimeParents` (`subclasses` parent-type walk), `AppGroups` (bookmark & window grouping, detached launches), `wayland_sessions` (installed session entries), `MimeGlobs` (globs2), `file_picker` (native Files requests, selection results & child lifecycle), `Launch` + `Children` (clean-env spawn, optional setsid & activation token, captured app output, reaping)
      src/appimage.rs  type 2 AppImage icon provider over unsquashfs
      src/pin.rs       dropped desktop entry resolution & launcher installation
      src/launch/independent.rs and src/scope.rs  independent desktop app launches & systemd scopes
      src/search.rs and src/search/  cancellable app & incremental file-name search
      src/search/steam.rs  Steam library discovery & bounded library config parsing
      src/search/rank.rs  query matching & bounded incremental path ranking
      src/search/usage.rs  private launch & successful Files visit counts
      src/arithmetic.rs  bounded arithmetic evaluation & display formatting
    mpris/           lib `stilra-mpris`: session bus player discovery, borrowed snapshots, on-dem& position & transport commands
      examples/mpris-events.rs  private-bus fixture for decoded property event timings
    tray/            lib `stilra-tray`: session-scoped StatusNotifier watcher, host, item snapshots & activation
    notifications/   lib `stilra-notifications`: standard notification protocol, bounded history, hint handling & Panel snapshot client
    dbusmenu/        lib `stilra-dbusmenu`: signal-driven remote menu pages & action delivery
    network/         lib `stilra-network`: NetworkManager mirror, borrowed Wi-Fi, Ethernet & VPN models, asynchronous commands & optional Secret Service-backed secret agent
      src/secret_agent/openvpn.rs  OpenVPN external UI subprocess & key-file replies
      src/secret_agent/profile/fields.rs  Credential fields & secret flags
      src/secret_agent/prompt.rs    Prompt state & credential submission
      src/secret_agent/identity.rs  Profile identity edits over NetworkManager Settings
      src/secret_agent/restart.rs   Activation cancellation & restart with transient credential reuse
    bluetooth/       lib `stilra-bluetooth`: BlueZ mirror, borrowed adapter & device models, & outgoing pairing agent
    upower/          lib `stilra-upower`: aggregate battery snapshot & ownership tracking
    udisks/          lib `stilra-udisks`: filtered UDisks2 drive & filesystem mirror, asynchronous mount & sequential unmount/power-off commands
    login/           lib `stilra-login`: local accounts, session lookup, seat control & device leases, sleep inhibitors & logind action requests
    polkit/          lib `stilra-polkit-agent`: authority messages, session registration, local identity expansion & helper conversation
    greetd/          lib `stilra-greetd`: framed greetd JSON requests & PAM conversation replies
    backlight/       lib `stilra-backlight`: sysfs discovery, cached brightness, level conversion & change FD
    config/          lib `stilra-config`: lexer, UTF-8 & parser diagnostics, value parsers, shared `Theme` tokens & defaults, layout-preserving edits, atomic default file creation & component block insertion
      src/managed.rs   Home Manager defaults & writable setting overlays
    pulse/           lib `stilra-pulse`: Pulse native sinks, sources & playback streams; source_mute confirms default-source toggles after write acknowledgement
  facade/
    app/             lib `stilra-app`: shell views, rounded background effects, shared runtime, service subscriptions, worker delivery & the screenshot editor
      src/image_view.rs  shared standalone & embedded viewer state & decode worker
      src/image_view/motion.rs  `image-viewer` transition setting & reversible slide or fade progress
      src/profiling.rs  component milestones, worker request keys & toolkit owner counters
      src/drag_icon.rs  Wayl& drag icon surface & repaint
      src/overlay.rs   Shared layer menu & window dialog presentation
      src/overlay/draw.rs  Buffered overlay painting & frost regions
      src/overlay/place.rs  top-anchored dialog placed a fraction down the measured output
      src/overlay/role.rs  surface role & window dialog description
      src/overlay/activation.rs  fresh activation tokens on menu confirmation
      src/overlay/clipboard.rs  clipboard dispatch for overlays
      src/overlay/menu/input.rs  menu input dispatch & editable fields
      src/overlay/menu/pointer.rs  required overlay hit routing & feedback invalidation
      src/pointer.rs  Wayl& cursor mapping & pointer frame pacing
      src/animations.rs  shared animation preference
      src/motion.rs  motion preferences & finite transitions
      src/result_artwork.rs  worker-loaded desktop icons & fitted image thumbnails
      src/named/region.rs  named surface painting over a uniform backdrop
      src/text_field/  Wayl& clipboard transfers for toolkit text fields
      src/text_field.rs  Wayl& editing input & credential storage
  support/
    log/             lib `stilra-log`: session marker, component diagnostics, app append files, rotation & crash reports
    trace/           lib `stilra-trace`: bench trace, per-thread profiling, Chrome export & profile control
      src/profile/contract.rs  versioned profiler evidence fields
      src/profile/exit.rs  bounded short-lived process exit spool
    test/            lib `stilra-test` (dev only): sandbox, process cleanup, fd waits, capture fixtures, parser robustness
    profile/         Python stdlib profile library: live & sandbox capture, rolling dumps, guided capture, live bisect, procfs & AMD DRM sampling, Perfetto merge, frame miss attribution, GPU/client analysis
      stilra_profile/contract.py  profiler evidence reader & coverage predicate
      stilra_profile/compare.py  paired profile diff & gate
      stilra_profile/evidence.py  capture identity & exit spool ingestion
      stilra_profile/frame_evidence.py  collector registration & coverage for frame attribution
      stilra_profile/memory.py  procfs mapping attribution & retained allocation ranking
      stilra_profile/gpu_jobs.py  Joined queue, pass, dependency & budget records
      stilra_profile/perf.py  opt-in perf subprocesses & build-ID-checked callchain decoding
      stilra_profile/perf_symbols.py  mapped file offsets & split DWARF inline symbol lookup
      stilra_profile/repaint.py  repaint wait coverage, deadline evidence & surface paths
      stilra_profile/stack_windows.py  stack window joins & exclusive CPU attribution
      stilra_profile/stacks.py  stack report & retained heap evidence
      stilra_profile/services.py  observed service stages & process, request & surface joins
scripts/             entry points behind `just` recipes, grouped by purpose
  journey/           private host & guest logins, app interactions & frame assertions
    focus_geometry.py  focus marks & floating outlines in recorded frames
    panel_sections.py  Quick Settings section & full dashboard interactions
    panel_calendar.py  Calendar input, frost & reversible reveal interactions
    panel_resources.py  Quick Settings resource readings & private kernel counters
    vpn_prompt.py    VPN activation cancellation & movable dialog interactions
    sharing_picker.py  ScreenCast picker input & frame checks in the WebRTC journey
    portal_feedback.py  Portal action, disabled state & region cursor & frame assertions
    shot.py, shot_surfaces.py  default-theme capture comm& & surface states
    screenshot_destination.py  screenshot journey export & Files picker probes
    launch_survival.py  app lifetime across Files & panel exits
    dock_launch.py   dock launch pulse, restart survival, Do Not Disturb restoration & no-window expiry
    dock_drag.py     dock drop negotiation, insertion frames, saved order & launch
    dock_drag_fixture.py  Files drag input & dock app artwork fixtures
    dock_menu_pin.py  running portable & installed app menu pins across panel restarts
    dock_preview_grid.py  live overflow thumbnails, keyboard focus & scrolling
    apps.py          terminal, launcher, browser & app logs
    seek.py          XDG apps, image thumbnails, default handlers, clipboard & focus restoration
    files_launch.py  launch & trace Files, run scripts, AppImages & a real terminal
    files_custom.py  custom menu action & editor launches with hostile paths
    files_menu_restart.py  configured background menu order restored after a Files restart
    files_feedback.py  Files pointer action & cancellation assertions
    files_removable.py  Files sidebar & Flash interactions with a private UDisks peer
    files_scroll.py  retained Files rows after wheel input
    files_submenu.py  Files submenu hover, aim & keyboard assertions
    files_open.py  Files folder opening from the keyboard & sidebar
    files_views.py   Files tile & details frames at fractional scale
    files_marquee.py Files gesture selection frames at fractional scale
    files_grid_caption.py  Files artwork backing & caption clearance at fractional scale
    files_details.py  Files Details text, sort & resize probes
    panel_tray.py    StatusNotifier registration, activation, menu & disappearance
    panel_tray_preferences.py  Tray order, visibility, overflow & managed config restart
    profile_stacks.py  stack capabilities & symbol build identity in the terminal journey
    profile_wrap.py  rolling profile retention & compositor residency with keyboard input
    profile_gpu.py  GPU attribution through profiled terminal repaints
    profile_services.py  component milestones & exit evidence from desktop interactions
    visuals.py       wallpaper, frame predicates & config reload
    config_reload.py  visible managed config reloads & generation changes
    windows.py       window actions & drag frame observations
    window_retile.py  terminal outline checks during layout changes
    window_reservations.py  silent app mapping, numbered tile & X11 activation checks
    x11_activate.py  raw X11 client that maps a window & requests its activation
  fixtures/          headless display & input helpers
    demo-wallpaper.png  default wallpaper for private demos & shots
  bench/             benchmark scenarios, desktop procfs sampling, shell frost, Stage 2 capture & comparisons
```
