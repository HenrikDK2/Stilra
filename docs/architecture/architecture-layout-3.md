# Layout — part 3

```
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
    agent-cleanup.py  Paseo assignment reclamation after handoff verification, merge & startup
    agent_cleanup_cache.py  disposable tool cache classification for assignment reclamation
    agent_cleanup_fixture.py  private mock workspaces & assertions for cleanup tests
    agent_cleanup_state.py  Git checkout identity & Paseo workspace inventory for reclamation
    agent_lead_message.py  deliver handoff lines to the parent agent through Paseo
    agent_session_review.py  record per-session transcript findings before assignment cleanup
    session-digest.py  compact assignment timelines & indexed evidence lookup
    test-agent-cleanup.py  private daemon integration check for assignment cleanup
    stilra-logs      log reader & support bundler installed by the wm package
```
