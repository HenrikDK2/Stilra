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
- Held pointer grabs move an output-sized stock window, drag a half-sized floating client over a tiled client, or resize that floating client with its right edge inside the output.
- Latency comes from wm's trace `frame` events.

- A/B: `nix develop -c scripts/bench-ab REV_A REV_B client-commit -n 5 --size 5120x1440`. Accepts release directories or `wm` paths too. Both sides share `--helper`, the `wm-bench` beside A, or a fresh helper build.
- Scenarios: `client-commit`, `client-commit-hdr-sdr`, `client-commit-hdr-pq`, `focus`, `launch`, `drag`, `drag-over-tile` and `resize-visible-edge`. Use `--help` for options.
- Pairs alternate A/B and B/A. The report shows medians of run p50, run p99 and run CPU/frame, plus the range of run p99 values.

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

## Desktop ranking

Full and quick runs also measure the [usage profile](usage-profile.md) in three fresh runs per operation at 1920×1080 and 5120×1440. Effects on sets window opacity to 80% and blur radius to 20. The headless callback target is 120 Hz. Slow frames can lower the delivered rate.

- Fixed effects rows measure compositor compose time over wallpaper at 75% opacity, blur radius 24 and 20% frost. Redraw uses a still wallpaper. Fade counts frames that rebuild blur. Each run takes the first five qualifying frames after window map for cold max and uses the rest for percentiles. Both full and quick use 512 client callbacks per run. The separate `just bench effects` command keeps its 80% opacity, blur radius 20 and 0% frost defaults.
- Full desktop runs use 100 samples per run. Quick uses eight. Continuous metrics use five windows per run. Small samples give coarse tails.
- Input uses private virtual devices. Key press ends at the client's pressed event. Free pointer motion ends when the driver reads the pointer helper's sync acknowledgement and includes its pipe and scheduling overhead. Grab motions, focus, layout and workspace shortcuts end at frame submission.
- Client commit/frame spans full-damage shm commit to submission. HDR-on alternatives use SDR shm or the PQ flow client with effects off, at the same commit frequency. Window map starts at the compositor map event. Unmap starts at the driver's termination signal and includes client teardown.
- Config reload spans atomic rename to successful apply. Autostart spans valid config application to spawning a newly due shell command. Startup spans process creation to readiness plus a socket connect.
- Wallpaper runs an actual two-image fade. Client protocol timestamps span frame callback delivery to the next commit, including protocol logging overhead. This excludes compositor time.
- Idle wakeups use voluntary context switches per second with one static client. PSS uses endpoint snapshots from those windows. Active CPU sums scheduler time across compositor threads and divides by wall time over 120 callbacks with one full-output SDR client. The HDR-on alternative runs with effects off.
- The full run refreshes [cost-ranking.md](cost-ranking.md). Quick runs write a separate dated ranking. Set `WM_BENCH_LABEL` to record machine conditions. Regenerate from a saved report with `python3 crates/wm/bench/src/cost_ranking.py REPORT.json --label "loaded machine, indicative"`.
