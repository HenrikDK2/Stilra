# Startup benchmarks

Measure how long each app takes from exec to its first mapped frame, split by phase.

```sh
just bench-stress --startup                      # every app, five warm runs
just bench-stress --startup --apps files,panel   # a subset
just bench-stress --startup --cold-runs 2        # add cold runs
just bench-stress --startup --base OLD_BIN_DIR   # head against base, interleaved ABBA
just bench stilra-icons                          # icon lookup and decode, seconds
```

Apps: panel, wallpaper, launcher, files, task-manager, image-viewer. Each runs in a private headless compositor with the standard config and wallpaper. Panel (switched on) and wallpaper start with the compositor, so they are timed from compositor start.

## Cold and warm

Warm launches reuse the session and XDG cache after one unmeasured launch; the median of `--runs N` (default 5) is shown. Cold launches (`--cold-runs N`, default 0) use a fresh session and cache and drop the page cache where permitted. Noise is half the interquartile range; a change counts beyond twice the larger noise, at least 1%.

## Phases

Set `STILRA_STARTUP_MARKS=FILE` and apps append one line per mark (`stilra_trace::profile::phase`): name, clock, process CPU and user instructions. Without it a mark costs one cached check. A phase is the time since the previous mark: `exec+ld.so` (spawn to entry), `wayland`, `bus`, `window`, `first-commit` (first buffer handed to the compositor), then `commit→mapped` (compositor map, composite and scene-dump latency, with the client idle). Apps without a commit mark end in `unaccounted`. Each phase shows wall ms, noise, CPU ms, Minstr (needs perf counters) and share of the total.

The total ends at the first mapped frame in the compositor. In-app first-frame timers stop at the commit, so they read lower by `commit→mapped`.

With `--base`, each phase prints `base -> head` with a verdict. `--json` prints raw samples.

Add a mark where a loading step begins.
