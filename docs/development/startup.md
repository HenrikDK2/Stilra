# Startup benchmarks

Measure how long each app takes from exec to its first mapped frame, split by phase.

```sh
just bench-stress --startup                      # every app, five warm runs
just bench-stress --startup --apps files,panel   # a subset
just bench-stress --startup --base OLD_BIN_DIR   # head against base, interleaved ABBA
just bench stilra-icons                          # icon lookup and decode, seconds
```

Apps: panel, wallpaper, launcher, files, task-manager, image-viewer. Each runs in a private headless compositor with the standard config and wallpaper. Panel (switched on) and wallpaper start with the compositor, so they are timed from compositor start.

## Cold and warm

A cold launch uses a fresh session and XDG cache, and drops the page cache where the kernel permits. Warm launches reuse both after one unmeasured launch. Medians of `--runs N` warm (default 5) and `--cold-runs N` cold (default 3) launches; noise is half the interquartile range. A change counts beyond twice the larger noise, at least 1%.

## Phases

Apps log `startup-phase` marks (`stilra_trace::profile::phase`; also trace instants). A phase is the time since the previous mark. Rows: `exec+ld.so` (spawn to entry), `wayland`, `fonts` (background thread), `first-layout`, `first-paint`, then `unaccounted` (last mark to the mapped frame). Each shows wall ms, noise, CPU ms and share of the total. Instructions come from `perf stat` per launch when perf exists; otherwise cost is CPU time.

With `--base`, each phase prints `base -> head` with a verdict. `--json` prints raw samples.

Add a phase mark where a new loading step begins; it costs one level check when logging is off. `icon-stats` lines give icon lookup hit rate and load time.
