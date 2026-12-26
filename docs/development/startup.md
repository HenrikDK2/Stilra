# Startup benchmarks

Measures exec to first mapped frame, split by phase.

```sh
just bench-stress --startup                      # every app, five warm runs
just bench-stress --startup --apps files,panel   # a subset
just bench-stress --startup --cold-runs 2        # add cold runs
just bench-stress --startup --base OLD_BIN_DIR   # head against base, interleaved ABBA
just bench stilra-icons                          # icon lookup and decode, seconds
```

Apps: panel, wallpaper, launcher, files, task-manager, image-viewer. Each runs in a private headless compositor with the standard config and wallpaper. Panel (switched on) and wallpaper start with the compositor, so they are timed from compositor start.

KMS answers queued wallpaper output binds after input setup, before the first composition.

## Cold and warm

Warm launches reuse the session and XDG cache after one unmeasured launch; the median of `--runs N` (default 5) shows. Cold launches (`--cold-runs N`, default 0) use a fresh session and cache and drop the page cache where permitted. Noise is half the interquartile range; a change counts beyond twice the larger noise.

## Phases

With `STILRA_STARTUP_MARKS=FILE`, apps append one line per mark (`stilra_trace::profile::phase`): name, clock, process CPU and user instructions. A phase is the time since the previous mark: `exec+ld.so` (spawn to entry), `wayland`, `bus`, `window`, `first-commit` (first buffer handed to the compositor), then `commit→mapped` (the compositor receiving and applying that commit, from the wm's own `surface-applied` mark). Apps without a commit mark end in `unaccounted`. Each phase shows wall ms, noise, CPU ms, Minstr (needs perf) and share.

The total ends when the compositor applies the first commit (an event, not a poll). `--settle` also waits for the scene dump and lists, excluded from the total: `wm frame pacing` (to the first frame callback), `app after callback` (to its second commit), `wm compose` and `wm waits: REASON` (idle, gpu, ...), `designed animation` (not a target), `dump polling` and `wm shader JIT` (at wm start; cold on an empty Mesa cache). In-app timers stop at the commit. Panel and wallpaper end at the same event.

With `--base`, each phase prints `base -> head` with a verdict. `--json` prints raw samples.

The launcher also marks `startup:first-file-result` (first query answered with a file); it needs a typed query, so the bench never reaches it. `just bench stilra-desktop search` times checking an unchanged index, then start to apps, first file and full walk with `launcher-index-cache` off and on.

Add a mark where a step begins.
