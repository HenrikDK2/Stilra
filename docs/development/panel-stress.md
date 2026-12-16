# Panel stress

`just bench-stress` mixed runs report CPU and wakeups per phase for the panel, beside the compositor. Wakeups are voluntary context switches from procfs, so threads that exit mid-phase can lower them.

## Quick and single runs

`just bench-stress --quick` runs 16 windows on 2 workspaces, one round, no perf recording and no probe sessions (desktop binding probe, Firefox focus run), for iterating. `--only NAME` runs one part alone: `mixed` (no probes), `desktop`, `focus`, or one service workload (`panel`, `zerotier`, `notify`). `--no-probes` skips the probes on any mixed run. Later flags override `--quick`.

## Service workloads

Mixed runs with `--rounds` above zero start all three workloads by default. `--no-services` turns the defaults off; combine it with a flag to keep only that workload.

```sh
just bench-stress --panel-services --zerotier --notify-burst
just stress HEAD --runs 1 -- --panel-services --zerotier --notify-burst
```

Flags combine. They start private system and session buses before the compositor, so each requires the mixed run with `--rounds` above zero. Hidden, desktop-only and focus-only runs reject them. The recipe builds `panel-fixtures` only for `--panel-services`.

- `--panel-services`: `panel-fixtures` (NetworkManager, BlueZ, MPRIS, UPower, logind). A driver calls its hooks every few seconds: scan strengths, battery, track and play/pause. BlueZ serves only its initial state.
- `--zerotier`: `stilra-fakes zerotier` owns the systemd unit and cycles active, deactivating, inactive, activating with `PropertiesChanged` signals every 1.5 s. It also rewrites the network files (join, configure, deny, leave) behind `systemctl` and `zerotier-cli` stand-ins. The panel reads networks only with its popup open, so the run covers unit events, not member lists.
- `--notify-burst`: `stilra-notify` plus a `gdbus` sender. Each burst sends plain, image, action and urgent toasts, a replacement and a close, then rests 3.5 s. Toasts expire after 3 s; urgent ones stay. The sender stops and closes every toast before the settle phase, so settle and idle measure an empty daemon (about 0.5 wakeups/s, the profiler endpoint). Clicks and `ActionInvoked` are not driven.

The table adds both buses, `panel-fixtures`, `zerotier-fake` and `notifications`. Fixture and fake CPU is harness work, not product cost. Compare only runs with matching flags.
