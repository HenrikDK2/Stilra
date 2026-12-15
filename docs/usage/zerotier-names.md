# ZeroTier names and live data

The panel reads ZeroTier when you open it and when the service or a ZeroTier interface changes. Closed, it runs no timers, probes or helper processes. Opening a network's member list adds a 2-second refresh; leaving it stops that.

## Device names

A device shows the first available of your nickname, the [directory](zerotier-directory.md) name, then its ID. Nicknames stay on this computer and apply to every network.

Edit `~/.config/stilra/zerotier-nicknames` (`$XDG_CONFIG_HOME/stilra/`): one line per device, a 10-digit ID, a Tab, then the name. Names have at most 48 characters and no control characters; an empty name clears the nickname, and a still-invalid one is refused with a desktop notification while the old name stays. Saves replace the file atomically with mode 0600 and never leave this computer.

## Member list refresh

Each refresh reads ZeroTier’s path counters and the kernel neighbor table. It sends nothing to other members: file-sharing connection checks and name queries (NetBIOS, mDNS, LLMNR, reverse DNS) stay off until the member list shows their results.

When enabled, a refused connection will mean the device is up but not sharing; silence proves nothing, because Windows and macOS firewalls drop connections. Announced names are unauthenticated hints, not identity.

## NixOS metrics

Path counters come from ZeroTier’s `metrics.prom`, which ZeroTier 1.16.1 and later no longer writes by default. NixOS sets `enableMetrics` unless you set `programs.stilra.zerotierMetrics = false;`. NixOS then manages `local.conf` and moves a hand-written one to `local.conf.bak`.

A missing or older-than-30-second file means counters are unavailable, never that devices are offline.
