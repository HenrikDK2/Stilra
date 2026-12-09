# Layout — part 4

```
    seek.py          XDG apps, image thumbnails, default handlers, clipboard & focus restoration
    files_launch.py  launch & trace Files, run scripts, AppImages & a real terminal
    files_custom.py  custom menu action & editor launches with hostile paths
    files_menu_restart.py  configured background menu order restored after a Files restart
    files_feedback.py  Files pointer action & cancellation assertions
    files_removable.py  Files sidebar & Flash interactions with a private UDisks peer
    files_scroll.py  retained Files rows after wheel input
    files_scroll_feel.py  per-frame Files offsets for wheel bursts & touchpad flings, idle after settle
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
    bench_files_ram.py  isolated thumbnail residency, frame pixels & fill time across Files views
    bench_color.py   matched ICC, night-light & uncorrected output workloads
    bench_ram.py     paired desktop workloads & per-process memory reports
    bench_ram_capture.py  screenshot editor & clipboard memory milestones
    bench_ram_greeter.py  isolated greeter residency & private greetd handoff
    bench_ram_services.py  private service reply milestones for desktop trials
    bench_wallpaper_ram.py  paired slideshow residency & rotation metrics
    bench_components.py  Stage 2 wallpaper kernel rows
    bench_idle.py    desktop companion setup for settled process counters
    idle-desktop     sustained full-desktop idle CPU, wakeups and PSS per process
    bench_stage2_host.py  host CPU slot & sandbox report publication
    bench_startup.py  private cache & first frame metrics for app launches
    bench_startup_desktop.py  greeter, login, desktop frame & session service metrics
  lib/               script helpers
  checks/            lint policies & caches
    check-packages.py  isolated Cargo checks for binary crates & libraries, run by `just check`
  hooks/             agent & git hooks
  dev/               development, review, merge & session helpers
    stilra-logs      log reader & support bundler installed by the wm package
```
