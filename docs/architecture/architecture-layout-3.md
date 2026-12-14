# Layout — part 3

Library crate names remain `stilra-<directory>` except `polkit` → `stilra-polkit-agent`. Continues the `libs/services` tree from [part 2](architecture-layout-2.md).

```text
    mpris/           session-bus players, borrowed snapshots, on-demand position/transport
    tray/            StatusNotifier watcher/host, item snapshots/actions
    notifications/   protocol/bounded history/hints, panel snapshots
    dbusmenu/        remote menu pages/actions/signals
    network/         NetworkManager mirror, borrowed Wi-Fi/Ethernet/VPN, async commands, optional Secret Service agent
    bluetooth/       BlueZ mirror, borrowed adapters/devices, outgoing pairing agent
    upower/          battery aggregation/snapshot ownership
    udisks/          filtered UDisks2 mirror, async mount, sequential unmount/power-off
    login/           accounts/session lookup, seat/device leases, sleep inhibitors/logind
    polkit/          authority/session registration, identity expansion, helper dialogue
    greetd/          framed greetd JSON requests/PAM replies
    backlight/       sysfs discovery/cache/scaling/change FD
    config/          lexer/diagnostics/value parsers; Look colors/fonts over stilra-color Theme; layout-preserving edits, atomic defaults/component blocks
    pulse/           sinks/sources/playback; source_mute changes on write acknowledgment
  facade/
    lock-screen/     lock/greeter wallpaper, identity/paint/sign-in through stilra-app
    app/             views/frost, runtime/services, worker delivery
  support/
    log/             session markers, diagnostics/app logs, rotation/crash reports
    trace/           journey/bench trace, thread profiling, Chrome export/profile control
    test/            test-only sandbox/process cleanup, FD waits, capture fixtures/parser robustness
    json/            ordered JSON, Python-compatible profiler output
    keyfile/         shared key-file parser for desktop entries/config/MIME
    fakes/           test-only lib/bin: D-Bus peers (NM/UDisks/polkit/keyring/Pulse/greetd/file chooser), X11 clients
    journey/         test-only tier-1 Rust journeys; private compositor/virtual clock
    journey-boot/    test-only lib; bin journey-boot: real-session greeter/lock/terminal/notifications/profiler/Firefox/dmabuf, gate/ram
tools/
  dev/               bin stilra-dev; depends only on stilra-tool-common
    src/checks/      check-* / lint / documentation links
    src/ops/         read/explore/section/layout/ctx, gate/verdict/test-crates/review
    tests/           tooling/launcher tests
  common/            stilra-tool-common: cargo/git/JSON/TOML/regex-lite/process helpers
  launch/            bin stilra-launch: private sessions/sandboxes, target seeding
  tables/            bin stilra-tables: checked-in generators; just tables
  bench/             bin stilra-bench: suites/analysis; no stilra-dev dependency on it
```
