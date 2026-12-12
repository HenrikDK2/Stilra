# Layout — part 3

```
      src/search.rs and src/search/  cancellable app & incremental file-name search
      src/search/steam.rs  Steam library discovery & bounded library config parsing
      src/search/rank.rs  query matching & bounded incremental path ranking
      src/search/usage.rs  private launch & successful Files visit counts
      src/arithmetic.rs  bounded arithmetic evaluation & display formatting
    mpris/           lib `stilra-mpris`: session bus player discovery, borrowed snapshots, on-demand position & transport commands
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
    config/          lib `stilra-config`: lexer, UTF-8 & parser diagnostics, value parsers, `Look` (theme tokens + font families) loading & defaults over the `stilra-color` `Theme`, layout-preserving edits, atomic default file creation & component block insertion
      src/managed.rs   Home Manager defaults & writable setting overlays
    pulse/           lib `stilra-pulse`: Pulse native sinks, sources & playback streams; source_mute confirms default-source toggles after write acknowledgement
  facade/
    lock-screen/     lib `stilra-lock-screen`: lock and greeter wallpaper, identity, paint & sign-in screen on stilra-app
    app/             lib `stilra-app`: shell views, rounded background effects, shared runtime, service subscriptions, worker delivery
      src/image_view.rs  decode worker & input adaptor of the shared standalone & embedded viewer (state, layout & paint are `stilra-ui` widgets)
      src/profiling.rs  component milestones, worker request keys & toolkit owner counters
      src/drag_icon.rs  Wayland drag icon surface & repaint
      src/overlay.rs   Shared layer menu & window dialog presentation
      src/overlay/draw.rs  Buffered overlay painting & frost regions
      src/overlay/place.rs  top-anchored dialog placed a fraction down the measured output
      src/overlay/role.rs  surface role & window dialog description
      src/overlay/activation.rs  fresh activation tokens on menu confirmation
      src/overlay/clipboard.rs  clipboard dispatch for overlays
      src/overlay/menu/input.rs  menu input dispatch & editable fields
      src/overlay/menu/pointer.rs  required overlay hit routing & feedback invalidation
      src/pointer.rs  Wayland cursor mapping & pointer frame pacing
      src/animations.rs  shared animation preference
      src/motion.rs  motion preferences & finite transitions
      src/result_artwork.rs  worker-loaded desktop icons & fitted image thumbnails
      src/named/region.rs  named surface painting over a uniform backdrop
      src/text_field/  Wayland clipboard transfers for toolkit text fields
      src/text_field.rs  Wayland editing input & credential storage
  support/
    log/             lib `stilra-log`: session marker, component diagnostics, app append files, rotation & crash reports
    trace/           lib `stilra-trace`: bench trace, per-thread profiling, Chrome export & profile control
      src/profile/contract.rs  versioned profiler evidence fields
      src/profile/exit.rs  bounded short-lived process exit spool
    test/            lib `stilra-test` (dev only): sandbox, process cleanup, fd waits, capture fixtures, parser robustness
    json/            lib `stilra-json`: insertion-ordered JSON value with Python `json` output, behind the profiler reports
    keyfile/         lib `stilra-keyfile`: the one key-file (ini) parser behind desktop entries, config & mime data
    fakes/           lib & bin `stilra-fakes` (dev only): fake session-bus services (NetworkManager, UDisks, polkit, keyring, Pulse, greetd, file chooser) & X11 clients for journeys
    journey/         lib `stilra-journey` (dev only): tier-1 Rust journey harness on a private compositor with a virtual clock
    journey-boot/    lib & bin `journey-boot` (dev only): tier-2 real-session cases (greeter, lock, terminal, notifications, profiler, Firefox, dmabuf), `gate`, `ram`
tools/
  dev/               bin `stilra-dev`: repository tool; depends only on `stilra-tool-common`
    src/checks/      lint rules & guard rails (`check-*`, `lint`), context index (`docs-context`, `task-context`)
    src/ops/         `read`, `explore`, `section`, `layout`, `ctx`, `gate`, `verdict`, `test-crates`, `merge`, `orchestrate`, `state`, `lead-event`, `token-ledger`, `transcript-stats`, `watch`, `start`
    src/hooks/       agent & git hooks (`stilra-dev hook NAME`), result digests, token & push guards
    tests/           hook & launcher tests
  common/            shared tool helpers (cargo, git, JSON, TOML, regex-lite, process)
  launch/            bin `stilra-launch`: private sessions, sandboxes and target seeding
  tables/            bin `stilra-tables`: checked-in table generators
  bench/             bin `stilra-bench`: the bench suite and analysis (`just bench` areas); `stilra-dev` never depends on it
```
