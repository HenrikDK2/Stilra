# GPU diagnostics for the three-agent stress run

## Reproduce the baseline

Read the owner goal, replay the journal and confirm the common product SHA with the lead. Reconcile all three research files and reserve a clean linked worktree with its own `.target`. Wait for exclusive machine access. Record the revision, flake.lock digest, CPU model and limits, current affinity and actual benchmark slot. The launcher can narrow inherited affinity to one CPU. Log kernel, Mesa, LLVM, app versions, SHM import and copy method, refresh, renderer and scale. Never mix a test-only SHM fallback with native samples.

```sh
git rev-parse HEAD
sha256sum flake.lock
grep -m1 'model name' /proc/cpuinfo
grep Cpus_allowed_list /proc/self/status
cat /sys/fs/cgroup/cpu.max /sys/fs/cgroup/memory.max
python3 .codex/optimization/state.py
python3 .codex/optimization/stress.py gpu 1
```

Use the current cycle in place of 1 after a restart. The wrapper takes the lock and requests release mode. Keep the matching `.target/logs/bench-stress.log` before the next command overwrites it. Verify the actual release artifacts and harness log because the wrapper writes its requested profile into the header. Preserve the mixed and Firefox capture directories under `.target/stress/<run>/` for local analysis. Archive digests, reviewed evidence and aggregate samples per cycle. The five published reports alone cannot reconstruct every sample.

## Coverage audit

- Require 100 windows comprising three Firefox, four Files, six foot and 87 fillers on five workspaces, 5120×1440 at scale 1.15. Check 48 cursor moves, 12 focus taps and six workspace taps. Verify exact switching and reversals separately. An incomplete pair cannot support a comparison.
- Require Dashboard focus restoration, Super+W, preview hover, two rounds of animation reversals (50 inputs including setup), recovery, mixed actions, settle and idle. Inspect overlapping motion, a resting recovery frame, no idle WM motion and late input. Check every phase's CPU, PSS and frame table. No frame during rest is distinct from missing evidence.
- Require `desktop.md` to confirm all bindings and mapped roles and the fixture completion line. Require `firefox-focus.md` to confirm both PIDs and 32 exact crossings versus 32 within-window control motions, stationary and settle. Do not treat skipped mixed-only trials inside this separate Firefox report as failures.
- Check zero dropped and overwritten events in `session.json`, `profiler.json`, `wm.trace.json` and report warnings where reported. Reject missing frame logs, frame counts inconsistent with output-frame events and incomplete traces. Preserve focus and animation gaps even when the stress process exits successfully. The journal's digest check proves artifact integrity but cannot prove these semantic conditions.

## Identify the renderer

[Selection::open](../../packages/wm/wm-gpu/src/options.rs) defaults to auto. Headless auto opens node 0, which selects lavapipe. A virtual display can therefore report `renderer · vulkan`. Verify `gpu · llvmpipe` or the explicit selected device in compositor startup metadata for each capture. Missing device identity is a gap. [Mixed panel](../../tools/bench/src/stress/shell.rs) consumes stderr and discards unrelated messages. The Firefox session forwards its own stderr. Independent device enumeration confirms availability only. Record the actual dev-shell ICD path and digest, not a separately installed Mesa package.

[LLVMpipe](https://docs.mesa3d.org/drivers/llvmpipe.html) rasterizes on host CPUs. Report CPU scheduling, driver PSS and host memory, upload volumes and simulated composition timing. Keep real GPU busy time, resident VRAM, physical frame pacing and input-to-photon unavailable until independently measured on hardware. Headless compose overruns, callback times and focus dispatch are proxies. A virtual frame completion cannot establish presentation.

## Attribute costs before selecting an area

Join monotonic phase intervals to [trace events](../../docs/performance/trace-contract.md) in `wm.trace.json` (microseconds) and `frames.jsonl` (nanoseconds). Count empty phases and samples explicitly. Keep raw values for means, P95, P99 and maxima. Attribute memory peaks separately from post-recovery retention.

| Signal | Interpretation and limits |
|---|---|
| `frame-paint-area` | Compare painted and damaged pixels (args 1 and 2) by frame and output. Overlap, alpha and effects can require multiple paints. |
| `commit-copy`, `surface-upload-path`, `surface-*-upload` | Separate retained-copy bytes, staged and pinned bytes, rectangle counts and staging pool hits/misses. These are different views of work. Never add duplicate observations of the same transfer. |
| `gpu-job-submit`, `gpu-job-fence`, `gpu-job-pass-clock` | Join submit IDs and frame IDs. Keep host queuing, fence dispatch and calibrated GPU intervals separate. Raw pass ticks lack a common host-clock origin. |
| `gpu-job-memory`, `gpu-job-allocation` | Track estimated usage and budget by heap and backing bytes per job when available. They cannot establish resident VRAM. |
| `gpu-pipeline-create`, `gpu-pipeline-cache` | Compare cold and warm creation and misses by format and modifier separately. |

GPU-specific profiling can require extra instrumentation. The stress sandbox passes only an allowlist of variables. Never assume optional events were enabled or report missing counters as zero. Use a separate diagnostic capture when necessary. Confirm any proposed change on the original workload with repeated alternating pairs, frozen variance thresholds, exact output, matched coverage and independent reproduction. See [the acceptance procedure](README.md).

## Software resource transfer

| Source | Available without hardware counters | Limits and transfer rule |
|---|---|---|
| `samples.jsonl`, `capture.json` | Per-process CPU, faults, I/O, PSS/USS/RSS, queue waits and context switches where sampled | Match adjacent equal PID/start-time generations and monotonic sample times. Use Δ(user+system ticks)/clock ticks for CPU seconds. Divide by observed wall time to report cores. Thread churn can skew scheduler deltas. Keep sample interval counts and interrupted coverage. |
| `report.json` → `processes` | CPU%, user/system split, peak memory, mean run-queue delay per schedule, voluntary switch rate as a wake proxy | CPU covers observed intervals only. Peak process values can occur at different times. Sum PSS only at the same tick and report which clients the sampler saw. |
| `wm.wakeups.json`, `profiler.json` | Actual ready tokens by source, no-work dispatches, handler CPU, profile ring footprint and sampler overhead | Retain token counts separately from the voluntary-switch proxy. Record overhead separately. Collect unprofiled comparisons with the same setup. |
| `memory.snapshot.json`, `samples.jsonl` | Pixel holders and sizes, host anonymous, file and shared PSS, mapping growth by component | A surface can have multiple holders. Never total overlapping categories as unique bytes. Ignore repeated cached memory readings for statistical independence. Compare retained PSS after matched recovery intervals. |
| `frames.jsonl`, `wm.trace.json` | Compose duration, headless frame rate, frame gaps, upload routes, motion and focus dispatch | Assign a frame by its monotonic frame timestamp. Compute intervals only between adjacent frames in one phase. Divide counts by the matching wall time. Keep incomplete phases isolated from baseline comparisons. |

Use the [benchmark percentile convention](../../tools/bench/src/stats.rs) for raw observations. Sort ascending and select zero-based index min(floor(p × count), count − 1). Empty sets stay unavailable. A single phase total is one observation per run. Do not treat cached samples or overlapping phases as independent runs.

The [resource aggregator](../../packages/wm/stilra-profile/src/resources/mod.rs) skips unavailable engines and substitutes allocated bytes for missing resident measurements. Thus a populated aggregate alone cannot certify VRAM residency. Require per-device, per-client, per-region `drm-resident-*` evidence on a dedicated GPU, plus `drm-engine-*` deltas, explicit engine capacity and clock coverage. An absent engine map or empty heap sidecar is unknown. A headless llvmpipe sample showing no device FDs does not quantify physical GPU cost.

For transfer, provide both reviewers with the same release artifact provenance, environment and workload, retained mixed and Firefox capture digests, sample counts and duration by phase, raw paired observations and all missing fields. Check `report.json` coverage and `gpu.evidence.json` per capability. Never promote a smoke, partial or software-only result to a full cross-metric pass.

## Locate startup failures without touching the live desktop

1. Confirm the outer namespace provides a writable private `/tmp` and exposes the pinned Nix store. Keep the [inner sandbox](../../tools/launch/src/sandbox.rs) intact with its isolated network, process and IPC namespaces, empty HOME, private runtime directory and writable `/dev/shm`. [Bubblewrap](https://github.com/containers/bubblewrap/blob/main/README.md) creates filesystem visibility from explicit mounts. Do not copy host display sockets, D-Bus addresses, user profiles or browser caches.
2. An initial rail timeout occurs before mixed clients start. The [panel parser](../../tools/bench/src/stress/shell.rs) requires an actual `rail-frame` line within eight seconds. Confirm a matching revision of panel and wm containing the test switches, valid fonts/ICD, a working Wayland SHM copy path and visible first buffer. Mixed stderr is filtered, so preserve the independent startup log or use a separate isolated diagnostic after releasing benchmark access.
3. [Session setup](../../tools/bench/src/env.rs) uses a private `wm-test` socket, clears inherited `WAYLAND_SOCKET` and `DISPLAY`, and points HOME and XDG directories into the fixture. The [Wayland client API](https://wayland.freedesktop.org/docs/html/apb.html) resolves WAYLAND_DISPLAY in XDG_RUNTIME_DIR, with inherited socket descriptors taking precedence. Do not replace missing clients with synthetic windows.
4. Mixed and focus Firefox launches have different profiles and environment. The focus phase uses a fresh offline browser and validates both surface owners. [Firefox's namespace probe](https://github.com/mozilla-firefox/firefox/blob/main/security/sandbox/linux/SandboxInfo.cpp) explicitly checks user and PID namespace availability. A namespace warning alone cannot diagnose a launch failure. Check the first incomplete stage, executable PID after wrapper exec, two mapped nonfloating windows, lack of transient prompts, app IDs and final focus. Preserve browser security settings. A separate `--focus-only` attempt uses a longer deadline and can diagnose slow mapping but cannot qualify the full run.
5. The desktop probe uses its own private test devices, build-directory-first PATH and fixture D-Bus. Verify Nix paths for foot, dbus-daemon, a shell, keymap, fonts and the test peers before investigating missing outcomes. Keep real devices, authentication and power actions out of every test. Record incomplete cases by binding and mapped role, not just exit code.

## Cloud observations and memory attribution

The cycle 1 mixed diagnostic reached the 100-window scene and cursor targets. The 16 GiB cgroup recorded 12 OOM kills before termination. The diagnostic produced no complete profile. A separate nested desktop-only diagnostic confirmed 59 of 59 bindings and 23 mapped roles. In the focus diagnostic, the selected compositor device was llvmpipe with LLVM 21.1.8. Both applications mapped despite an accessibility bus warning. The trial then failed waiting for a settled dump. Inspect [the dump barrier](../../packages/wm/wm/src/backend/headless/events.rs) and re-submission before attributing this to Firefox startup. These are isolated diagnostics, excluded from the release baseline.

The [filler sizes](../../tools/bench/src/stress_load.rs) are initial buffer pixels. Scale 2 applies to subsequent toplevel configure dimensions. A synthetic SHM client does not own its own LLVM device. Before resizing, 87 fillers model 493.72 MiB of atlas storage plus 953.60 MiB of two-slot SHM storage. This excludes temporary construction copies, renderer textures, real clients and the profiler. Compute 4 × width × (height + scroll) atlas bytes and 8 × width × height slot bytes for each client. The 22 animated video clients have 126 scroll rows. If either dimension outgrows its atlas, both dimensions grow geometrically up to the configured caps. At shrink the logical frame can use a much larger retained stride.

Measure [cgroup memory](https://docs.kernel.org/admin-guide/cgroup-v2.html) before and after each run. Reject runs with new OOM kills. Track anonymous, file, kernel and shmem values over time, remembering that shmem is included in file. In a separate diagnostic sample only the named launcher's descendants. Group [RssAnon](https://docs.kernel.org/filesystems/proc.html) by program name and inspect the peak individual process. Match PID and start ticks. Do not sum file or shared RSS across processes. Unmapped client SHM file pages can consume cgroup memory outside client RSS.

An exact disk-backed static atlas preserves the logical dimensions, bytes, seed, stride and two slots. Compact dimensions can change terminal glyph extents, video gradients and bytes written per scroll. Verify growth, shrink, padding, shadows, prompts and error handling. Freeze disk backing and SHM mode identically on both sides, including file system type and available space. Characterize client CPU, writeback and stalls and never count this fixture change as a product gain.

## Resume checks after cloud diagnostics

The later focus diagnostic returned a settled scene with a 9 px gutter, which the previous exact-touch check rejected. The configured 8 px gap at 138/120 scale rounds to 9 px. Accounting for that gap with the same 48 px displacement for both trajectories gave 32 exact crossings and no within-window switches. Preserve the dump barrier. The isolated capture's session identified Vulkan on llvmpipe with LLVM 21.1.8 and no calibrated GPU or heap counters. Its reported build revision was `b43a9997`. This was a fixture diagnostic only.

Before a release run, check the following while holding the common Git lock on the host.

- Resolve `git rev-parse --path-format=absolute --git-common-dir` outside Nix. Use one `optimization.lock` for all linked worktrees and commands. Do not acquire it again inside `stress.py`. The Nix bootstrap lock protects only setup. The benchmark slot lock permits parallel runs on other cores.
- Clear stale inherited slot and revision overrides, select the same available `WM_BENCH_SLOT` and record actual CPUs from the full slot log. Verify the selected binaries embed the exact planned SHA. Keep the host supervisor alive through child cleanup. After interruption verify no surviving benchmark or build before resuming.
- Retain the full log outside the 220-line digest. Match the precise mixed and Firefox paths in it to the capture directories. Read both `report.json` session objects before flattening and compare `git_rev`, `renderer`, `gpu`, `outputs` and `shm_import`. Compare revision to the intended base or candidate for each side. Compare every other identity field across the pair.
- Preserve a digest of those identity records, the flake lock, CPU model, CPU quota and affinity, memory limit, slot, emulation label and verified fixture modes. A requested flag cannot prove activation. The SHM import field alone does not distinguish positional reads from native copies. Verify the actual path in a separate private same-build preflight.
