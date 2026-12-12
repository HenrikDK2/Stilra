# Layout — part 3

```
    mpris/           lib `stilra-mpris`: session bus player discovery, borrowed snapshots, on-demand position, transport
    tray/            lib `stilra-tray`: session StatusNotifier watcher/host, item snapshots/activation
    notifications/   lib `stilra-notifications`: notification protocol, bounded history, hints, Panel snapshot client
    dbusmenu/        lib `stilra-dbusmenu`: signal-driven remote menu pages/actions
    network/         lib `stilra-network`: NetworkManager mirror, borrowed Wi-Fi/Ethernet/VPN models, async commands, optional Secret Service secret agent
    bluetooth/       lib `stilra-bluetooth`: BlueZ mirror, borrowed adapter/device models, outgoing pairing agent
    upower/          lib `stilra-upower`: aggregate battery snapshot/ownership tracking
    udisks/          lib `stilra-udisks`: filtered UDisks2 drive/filesystem mirror, async mount, sequential unmount/power-off
    login/           lib `stilra-login`: local accounts, session lookup, seat control/device leases, sleep inhibitors, logind actions
    polkit/          lib `stilra-polkit-agent`: authority messages, session registration, identity expansion, helper conversation
    greetd/          lib `stilra-greetd`: framed greetd JSON requests/PAM replies
    backlight/       lib `stilra-backlight`: sysfs discovery, cached brightness, level conversion, change FD
    config/          lib `stilra-config`: lexer, UTF-8/parser diagnostics, value parsers, `Look` (theme tokens/font families) load/defaults over `stilra-color` `Theme`, layout-preserving edits, atomic defaults, component block insertion
    pulse/           lib `stilra-pulse`: native Pulse sinks/sources/playback; source_mute confirms default-source toggles after write ack
  facade/
    lock-screen/     lib `stilra-lock-screen`: lock/greeter wallpaper, identity, paint, sign-in via stilra-app
    app/             lib `stilra-app`: shell views, rounded background effects, shared runtime, service subscriptions, worker delivery
  support/
    log/             lib `stilra-log`: session marker, diagnostics, app append files, rotation, crash reports
    trace/           lib `stilra-trace`: bench trace, per-thread profiling, Chrome export, profile control
    test/            lib `stilra-test` (dev only): sandbox, process cleanup, fd waits, capture fixtures, parser robustness
    json/            lib `stilra-json`: insertion-ordered JSON, Python `json` output for profiler reports
    keyfile/         lib `stilra-keyfile`: sole key-file (ini) parser for desktop entries/config/MIME
    fakes/           lib & bin `stilra-fakes` (dev only): fake session-bus services (NetworkManager, UDisks, polkit, keyring, Pulse, greetd, file chooser), X11 journey clients
    journey/         lib `stilra-journey` (dev only): tier-1 Rust journeys, private compositor/virtual clock
    journey-boot/    lib & bin `journey-boot` (dev only): tier-2 real-session cases (greeter, lock, terminal, notifications, profiler, Firefox, dmabuf), `gate`, `ram`
tools/
  dev/               bin `stilra-dev`: repo tool; only `stilra-tool-common` dependency
    src/checks/      lint/guards (`check-*`, `lint`), context index (`docs-context`, `task-context`)
    src/ops/         `read`, `explore`, `section`, `layout`, `ctx`, `gate`, `verdict`, `test-crates`, `merge`, `orchestrate`, `state`, `lead-event`, `token-ledger`, `transcript-stats`, `watch`, `start`
    src/hooks/       agent/git hooks (`stilra-dev hook NAME`), result digests, token/push guards
    tests/           hook/launcher tests
  common/            shared tool helpers (cargo, git, JSON, TOML, regex-lite, process)
  launch/            bin `stilra-launch`: private sessions, sandboxes and target seeding
  tables/            bin `stilra-tables`: checked-in table generators
  bench/             bin `stilra-bench`: bench suite/analysis (`just bench` areas); `stilra-dev` never depends on it
```
