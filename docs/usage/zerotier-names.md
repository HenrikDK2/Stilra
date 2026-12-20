# ZeroTier names and live data

The panel reads ZeroTier when you open it and when the service or a ZeroTier interface changes. Closed, it runs no timers, probes or helper processes unless rebuilding a lost event source. Opening a network's member list adds a 2-second refresh; leaving stops it.

## Device names

A device shows the first available of your nickname, the [directory](zerotier-directory.md) name, a name it announces when asked directly (NetBIOS, Bonjour, LLMNR), then the first six digits of its ID. A quiet label after the name says which. A dot on the icon shows whether the device answers: green yes, red no, a ring unknown.

Hover a device's address and click it to copy; clicking elsewhere on the row opens the device. Press **F2** on a focused or hovered row, or right-click it for **Rename**, **Reset name** and **Copy virtual IP**. The name is edited in place. **Enter** or clicking away saves, **Esc** restores, and clearing it brings back the discovered name. Hidden characters are dropped and names stop at 48 characters. A save that fails shows a desktop notification and the row keeps its name.

Nicknames stay on this computer, apply to every network and live in `~/.config/stilra/zerotier-nicknames` (`$XDG_CONFIG_HOME/stilra/`): a 10-digit ID, a Tab, then the name per line. Sessions lock a sibling file and merge edits before an atomic save with mode 0600. Files with more than 4,096 distinct valid IDs stay untouched.

## Member list refresh

Each refresh reads ZeroTier’s path counters and the kernel neighbor table. While the member list is open, a file-sharing connection check and name queries also go to each member; closing the list or a device page stops them. Nothing is sent from other pages.

A refused connection means the device is up but not sharing; silence proves nothing, because Windows and macOS firewalls drop connections. Announced names are unauthenticated hints, not identity.

## NixOS metrics

Path counters come from ZeroTier’s `metrics.prom`, which ZeroTier 1.16.1 and later no longer writes by default. NixOS sets `enableMetrics` unless you set `programs.stilra.zerotierMetrics = false;`. NixOS then manages `local.conf` and moves a hand-written one to `local.conf.bak`.

A missing or older-than-30-second file means counters are unavailable, never that devices are offline.
