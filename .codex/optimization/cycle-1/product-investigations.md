# Cycle 1 product investigation

These are leads from a diagnostic run. No change has passed acceptance. Source capture `.target/focus-gap/firefox/20261213T010006Z-l0m6xttm` and `.target/focus-gap/firefox-focus.md` used bench-fast, llvmpipe LLVM 21.1.8 on CPU 3, positional SHM, headless 5120×1440 at scale 1.15 and 120 Hz, with profiling enabled. The WM identified itself as b43a9997 and the harness included local fixes. Do not mix these observations with release measurements.

| Specialist | Observation | Next product check |
|---|---|---|
| CPU/RAM | Task Manager spent about 116 of 322 sampled CPU ms in graph transpose and fade. A 28,960 KiB WM PSS increase was mostly SHM and the settle interval was too short to establish a leak. | Examine the shared sparkline mask pass. Require byte parity on missing values, partial tiles and fractional scales. Check retained memory after a full quiet period. |
| GPU | Firefox surface 5 uploaded 14 partial bands at 1248×512 and three full images at 1248×1412. These frames accounted for about 550 ms of submit spans. The overlap with CPU work is unknown. | Check changed rows before extending the full-image row comparison. Check incomplete damage, nonzero offsets, stale generations, strides and recovery. No opaque assumption for ARGB. |
| Latency | All 32 crossings switched focus. Input injection to WM focus p99 was 49.91 ms, dispatch p99 49.86 ms. During settle, 101 of 108 small handle redraws started less than a refresh interval after their predecessor. | Investigate refresh pacing of focus-only fades. Preserve retargeting, endpoint timing, unrelated damage, client callbacks and input responsiveness. |

Dispatch measurements end at the compositor. Physical display timing and GPU residency remain unmeasured. The GPU specialist owns SHM changes. The latency specialist owns scheduling. No area is reserved until full release stress evidence is available.

## Mixed preflight on b789e155f with local fixtures

Run .target/stress/disk-check/20261213T010045Z-v5337lau exited 1 after 408 seconds. Desktop coverage 59/59 with 23 roles. No new OOM kills. Placement, overlap and Firefox gates failed. The partial observations below cannot support comparisons. See docs/workflow/handoff.md and /workspace/scratch/capacity-review.md.

CPU is investigating retained images and software rendering costs. GPU is investigating 160.46 seconds in submit over 1,021 action frames, with 1,202 MP of background. Latency is investigating dispatch and scheduling under the same load. No area clock started.

## Local validation queue

Snapshot research/ holds the three specialists' independent notes. CPU is checking cleanup lookups after finding that 11,921 of 11,925 worker samples pass through software Vulkan. GPU is checking safe opaque bounds for animated tiles. Latency is evaluating a single ready event after GPU completion. In 97 action probes, a Wayland poll carrying the pointer followed an intervening compose. The 86.31 s of aggregate compose time is an exposure estimate, not a measured saving.

All patches in repairs/ are for isolated validation against b789e155f. The preflight patch contains positional SHM fixture support through the base, disk atlases, scaled Firefox gap and cold start checks, and workspace barriers. The isolated worktree /workspace/stress-preflight runs sandboxed stress tests followed on success by STILRA_BENCH_PROFILE=release just bench-stress under the common lock. See /workspace/scratch/verify-preflight.log, preflight.log and preflight-samples.jsonl. This dirty diagnostic cannot register a specialist run. No product integration.

## Cross-review on 20261213T010045Z-v5337lau

Run research/check_overlap.py on the capture directory with arguments 5120 1440. Of 1,021 action frames, 45 had summed clip area beyond one canvas (65,809,643 repeated pixels minimum). In 32, the largest clip left at most 131,072 pixels of the canvas outside it. One bounding rectangle over the reported clips therefore requires at least 43,036,854 fewer total scissored pixels in these frames. This is a geometric bound, conditional on equivalent rendering and the same scene path. It does not imply savings in upload volume, driver cost or frame time. Exact containment cannot be recovered from areas alone. Test alpha, blur, capture and output clipping before relying on a new merge strategy.

Release preflight passed all 28 filtered stress tests and entered the locked release build. Diagnostic samples are logged to /workspace/scratch/preflight-samples.jsonl and include free disk space. After release, /workspace/scratch/check-repairs.sh is queued under the same lock for Files sampling, disk atlas fidelity, opaque child red/green, indicator clock and docs checks. Keep incomplete evidence open. Recheck worker handoffs at each completion.

## Owner stop condition for this run

At a reliable alert or owner signal of 3% or less Codex usage remaining, freeze all workers, preserve each patch and research record, reconcile the local task changes, push once to origin/main, verify the remote SHA and stop. No meter is exposed to the lead here. No earlier remote writes. Keep unfinished experiments clearly labeled. No threshold signal received at this checkpoint.

## Exact union investigation

Independent enumeration of all factor pairs fitting the output confirmed 32 full-height final clips with 189 earlier clips. In 181 cases some overlap is certain. Trimming earlier clips only where subtraction leaves zero or one rectangle would eliminate at least 35,366,652 repeated scene pixels across these frames. It preserves the geometric union. Cursor blending, backdrop preparation, effects and actual frame pixels still require separate validation. The estimate uses a diagnostic capture with known coverage failures and does not measure a gain.

CPU is checking whether release code inspects pixel storage for already lazy or unmapped surfaces. Latency is evaluating bounded polling after slow GPU completion and its interaction with callback order. See research for hypotheses and outstanding controls.

## Fast iteration baseline

Use b789e155f56c565126af1b567684ae69ac5471ec for all three initial targeted comparisons. The earlier full diagnostic was interrupted at owner request. No release evidence qualified. Existing patch files are independent snapshots against that base and may overlap. Apply only the relevant patch to a clean worktree for reproduction. The disk atlas and Firefox gap fixtures are part of the publication snapshot. Keep repair work separate from product benchmarks.

Compare identical input streams and builds in alternating order after warmup. Require exact outputs and repeated paired samples. Record timings, changed work counts, uncertainty and regressions. Use the same frozen build, environment and CPU affinity for both sides. A queue entry is provisional until independent reproduction and the shared release gates pass.
