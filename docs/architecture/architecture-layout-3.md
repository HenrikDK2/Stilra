# Layout — part 3

```
    mpris/           lib `stilra-mpris`: session-bus player discovery, snapshots, on-demand position, transport
    tray/            lib `stilra-tray`: session StatusNotifier watcher/host, item snapshots/activation
    notifications/   lib `stilra-notifications`: notification protocol, bounded history, hints, Panel snapshot client
    dbusmenu/        lib `stilra-dbusmenu`: remote menu pages/actions via signals
    network/         lib `stilra-network`: NetworkManager Wi-Fi/Ethernet/VPN mirror, async commands, optional Secret Service agent
    bluetooth/       lib `stilra-bluetooth`: BlueZ adapter/device mirror, outgoing pairing agent
    upower/          lib `stilra-upower`: aggregate battery snapshot/ownership tracking
    udisks/          lib `stilra-udisks`: filtered UDisks2 drive/filesystem mirror, async mount, sequential unmount/power-off
    login/           lib `stilra-login`: local accounts, session lookup, seat control/device leases, sleep inhibitors, logind actions
    polkit/          lib `stilra-polkit-agent`: authority messages, session registration, identity expansion, helper dialogue
    greetd/          lib `stilra-greetd`: framed greetd JSON requests/PAM replies
    backlight/       lib `stilra-backlight`: sysfs discovery, cached brightness, level conversion, change FD
    config/          lib `stilra-config`: lexer/value parser/UTF-8 diagnostics; Look theme/fonts over stilra-color Theme; layout-preserving edits, atomic defaults, component blocks
    pulse/           lib `stilra-pulse`: native Pulse sinks/sources/playback; source_mute confirms default-source toggles on write ack
  facade/
    lock-screen/     lib `stilra-lock-screen`: lock/greeter wallpaper, identity, paint, sign-in via stilra-app
    app/             lib `stilra-app`: shell views/effects, runtime, service subscriptions, worker delivery
  support/
    log/             lib `stilra-log`: session marker, diagnostics, app append logs, rotation, crash reports
    trace/           lib `stilra-trace`: bench trace, per-thread profiling, Chrome export, profile control
    test/            lib `stilra-test` (dev only): sandbox, process cleanup, fd waits, capture fixtures, parser robustness
    json/            lib `stilra-json`: insertion-ordered JSON, Python `json` output for profiler
    keyfile/         lib `stilra-keyfile`: sole key-file (ini) parser for desktop entries/config/MIME
    fakes/           lib & bin `stilra-fakes` (dev only): fake session-bus services (NetworkManager, UDisks, polkit, keyring, Pulse, greetd, file chooser), X11 journey clients
    journey/         lib `stilra-journey` (dev only): tier-1 Rust journeys, private compositor/virtual clock
    journey-boot/    lib & bin `journey-boot` (dev only): tier-2 real-session journeys, gate/ram (see testing/journey.md)
tools/
  dev/               bin `stilra-dev`: repo tool; only `stilra-tool-common` dependency
    src/checks/      lint/guards (`check-*`, `lint`), context index (`docs-context`, `task-context`)
    src/ops/         `read`, `explore`, `section`, `layout`, `ctx`, `gate`, `verdict`, `test-crates`, `merge`, `orchestrate`, `state`, `lead-event`, `token-ledger`, `transcript-stats`, `watch`, `start`
    src/hooks/       agent/git hooks (`stilra-dev hook NAME`), result digests, token/push guards
    tests/           hook/launcher tests
  common/            shared tool helpers (cargo, git, JSON, TOML, regex-lite, process)
  launch/            bin `stilra-launch`: private sessions/sandboxes, target seeding
  tables/            bin `stilra-tables`: checked-in table generators
  bench/             bin `stilra-bench`: bench suite/analysis (`just bench`); no `stilra-dev` dependency on it
```
