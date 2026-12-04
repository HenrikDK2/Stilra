# Benchmarks

## Run

Tool: [wm-bench](../../crates/wm/bench/).

- `nix develop -c just bench`: 20 fresh starts, 30 s idle sample, launch and focus at idle and under load.
- `nix develop -c just bench quick`: same resource windows, fewer latency iterations; separate filename.
- One scenario: `nix develop -c target/release/wm-bench latency --scenario launch --iterations 100 --load --output launch.json` (after `just build`). `resources` takes `--output` too.
- Output: Markdown report + JSON (all timed runs, resource counters, SHA-256 of measured binaries). Same mode, host and day overwrites.
- Needs Linux procfs, Python 3, foot (dev shell). Each command uses a fresh 0700 runtime dir and private socket, removed at exit.

Default output: 1920x1080. Override with `WM_BENCH_SIZE=5120x1440 just bench` or `wm-bench latency --size 5120x1440 ...`. Load uses two spin workers and one immutable output-sized shm buffer damaged in full on each 120 Hz callback.

## Scenarios

- Focus: alternate Super+Right / Super+Left between two shm windows; paced by focus acknowledgements.
- Launch: Super+Return from one shm window; wait for its keyboard leave; Super+D closes foot before the next iteration.
- Load: two CPU spin processes + one output-sized shm window committing full damage every frame callback; starts before four warm-up iterations.
- Latency comes from wm's trace `frame` events.

## Method

- Join: half-open send-to-cutoff intervals; setup, warm-up, cleanup excluded.
- Incomplete or nonmonotonic sequences and timeouts are counted separately; any lost sample fails the run. A focus timeout stops injection.
- JSON records requested and attempted counts.
- Percentiles: nearest rank, sample `ceil(n * p / 100)` of the sorted set.
- Startup: process creation to readiness notification plus a successful socket connect; filesystem caches kept.
- Active resources: sampled until the load client's 512th frame callback.

## Limits

- Software timing proxies: exclude keyboard hardware, kernel input, scanout, panel response.
- A frame is a compositor submission; headless has no refresh rate.
- CPU resolves to kernel ticks; context switches approximate wakeups.
- Storage bytes can be zero on cache hits; PSS depends on other users of shared pages.
