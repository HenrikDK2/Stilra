# Stage 2 renderer comparison

Keep software as the default. Vulkan still loses startup at both outputs and commit-to-frame latency for composition without effects. Idle startup medians were 58.301 / 104.482 ms at 1920×1080 and 59.271 / 102.382 ms at 5120×1440. Effects-off composition p99 was 1.767 / 3.353 ms and 8.641 / 15.400 ms, respectively. Software was faster even when comparing the slowest software session with the fastest Vulkan session on those p99 rows. Numbers read software / Vulkan throughout.

Vulkan lowered p99 and CPU time for composition with effects and scaled composition at both sizes. Effects-on p99 was 6.432 / 4.630 ms at 1920×1080 and 21.021 / 13.226 ms at 5120×1440. Scaled composition without effects was 10.998 / 1.800 ms and 33.699 / 4.300 ms, respectively. The scale path samples on the GPU and avoids software resampling. Fixed direct presentation used no measured GPU engine time. The wide fixed-game repeat tied flip-interval p99 at 8.333 ms idle and 16.666 ms loaded.

The wide loaded full-damage key-to-flip p99 was 16.603 / 24.874 ms in the first batch and 16.598 / 16.599 ms in the repeat. Across 16 pairs it was 16.602 / 16.601 ms. In the repeat, software and Vulkan sessions had medians of 853 and 834 client commits after the target vblank per 1,000 cycles. Neither armed the compositor repaint timer for that path. Loaded cell-damage key-to-flip p99 stayed at one refresh, 8.276 ms for both renderers.

## Retained changes

- The render node's matching ICD loads first, with device identity validation and ordinary loader discovery on a miss. Idle startup medians went from 190.275 to 104.630 ms at 1920×1080 and from 192.456 to 102.504 ms at 5120×1440. Driver mapping snapshots lost about 9 MiB from the unused lavapipe and dzn mappings. RADV still maps LLVM. Before/after gates passed for idle and keys at both outputs, with a wide idle repeat. The fallback test hid the matching ICD manifest in a private mount namespace. Explicit lavapipe also passed. Release size grew by 7,536 B on matching workspace build flags, which supersedes the earlier figure in commit `0d060208`.
- The first Vulkan SHM fallback import returns source pages after the copy completes and the fallback owns the pixels. Median idle PSS fell from 73.250 to 65.611 MiB at 1920×1080 and from 114.811 to 95.262 MiB at 5120×1440. Idle and key gates passed in repeated eight-pair runs at both sizes. Release size grew by 408 B, as approved by the lead.

## Remaining costs

- Startup includes Vulkan instance, device and renderer setup. The copier also opens a logical device to announce tiled DMA-BUF capabilities. A shared instance passed the targeted gate, but once ICD selection was in place, the fastest startup was 94.875 to 92.440 ms at 1920×1080 and 92.163 to 93.038 ms at 5120×1440. That trial was dropped. Profile pipeline creation and copier device setup separately before changing startup order.
- Effects-off composition still pays GPU submission and completion overhead. At 1920×1080 it used 752.486 ms of GPU engine time and 3,027 voluntary context switches per 1,000 frames, versus 2,009 switches in software. A signalled sync file can already be consumed immediately by the wait. Pending fences need to wake the compositor before releasing buffers, publishing capture and completing frames. Folding those completions into the next 120 Hz callback could add a full refresh interval. No fence scheduling change was retained. Resize also pays this completion cost, with substantial run-to-run variance in client SHM allocation, fill and callback pacing.
- PSS includes file-backed RADV and LLVM pages, whose cost is divided among processes that map them. With a second Vulkan client resident, combined RADV and LLVM PSS was 19.156 MiB in both Vulkan idle rows. Anonymous RSS was 6.955 MiB above software at 1920×1080 and 6.528 MiB at 5120×1440. The comparison with the earlier idle batch also reflects other clients mapping shared pages on the node. Resource traces showed the mapped DRM staging region had zero RSS and PSS. GPU residency is accounted for separately. Shared-library PSS is excluded as a standalone reason to hold the default.


## Method

Headless AMD render node `/dev/dri/renderD128` (`1002:744c`), pinned to CPUs `4,12`. Revision `f350e19d`. Stage 2 workloads use their normal session helpers with 1,000 latency samples per active session and eight pairs per batch in alternating software/Vulkan and Vulkan/software order. The table pools completed repeat batches and shows how many complete pairs each row has.

Kernel `7.3.7-cachyos-lto`, host `6ed332bc`, wm SHA-256 `110b556dc7ebc0905bc1ef4a808321925dc9e6bd67dc11238c214b16f7ede6c9`.
Includes the software-only stock fixtures under explicit Vulkan as well. The optional `--gpu-dmabuf` supplement is a separate Vulkan workload and is outside the baseline.
Frozen binaries use `f350e19d`. Measurement branch `57ffef0a` differs only in documentation.

Cells read software / Vulkan. CPU time, DRM engine time and voluntary context switches cover each measurement window, including setup and warmup in active workloads. PSS is the endpoint snapshot. Startup runs from spawn until the socket accepts a connection. A dash means no sample or counter was available. Rows that split one workload into latency stages repeat its shared resource counters.

The frozen idle collector starts after the first callback. Main subsequently added a 100 ms settle window. An initial wake can land in the frozen idle sample. The run shared the node with other agents. Wide fixed-game idle, loaded and key workloads were repeated because load varied across sessions.

## Medians across sessions

| Output | Workload | Effects | Pairs | p50 ms | p99 ms | CPU ms | PSS MiB | Wakeups | Startup ms | GPU ms | Vulkan losses |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| 1920x1080 | Idle | off | 8 | — / — | — / — | 0.000 / 0.000 | 20.791 / 55.250 | 0.000 / 0.000 | 58.301 / 104.482 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Idle | off | 8 | — / — | — / — | 3.105 / 0.000 | 61.149 / 88.754 | 1.000 / 0.000 | 59.271 / 102.382 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Key press | off | 8 | 0.025 / 0.024 | 0.031 / 0.030 | 23.390 / 30.158 | 20.789 / 48.854 | 1007.000 / 1020.500 | 61.358 / 113.962 | — / 1.101 | cpu_ns, pss_kib, startup_ns |
| 5120x1440 | Key press | off | 8 | 0.025 / 0.024 | 0.050 / 0.050 | 42.897 / 63.245 | 61.151 / 88.779 | 1005.500 / 1022.000 | 58.894 / 99.224 | — / 4.211 | cpu_ns, pss_kib, startup_ns |
| 1920x1080 | Fixed game commit->flip | off | 8 | 7.133 / 7.073 | 7.409 / 7.360 | 46.782 / 49.432 | 22.909 / 63.796 | 3016.000 / 3016.000 | 57.979 / 100.054 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game flip interval | off | 8 | 8.333 / 8.333 | 8.333 / 8.333 | 46.782 / 49.432 | 22.909 / 63.796 | 3016.000 / 3016.000 | 57.979 / 100.054 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game previous flip->client commit | off | 8 | 1.200 / 1.260 | 2.853 / 2.940 | 46.782 / 49.432 | 22.909 / 63.796 | 3016.000 / 3016.000 | 57.979 / 100.054 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game commit->flip | off | 16 | 4.442 / 4.192 | 5.236 / 5.438 | 55.808 / 58.128 | 63.276 / 79.428 | 3013.500 / 3009.500 | 62.504 / 101.599 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game flip interval | off | 16 | 8.333 / 8.333 | 8.333 / 8.333 | 55.808 / 58.128 | 63.276 / 79.428 | 3013.500 / 3009.500 | 62.504 / 101.599 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game previous flip->client commit | off | 16 | 3.892 / 4.140 | 6.890 / 7.027 | 55.808 / 58.128 | 63.276 / 79.428 | 3013.500 / 3009.500 | 62.504 / 101.599 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game commit->flip (CPU load) | off | 8 | 5.222 / 7.012 | 7.379 / 7.562 | 43.032 / 44.437 | 22.905 / 43.042 | 2997.000 / 2991.500 | 61.622 / 98.948 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game flip interval (CPU load) | off | 8 | 8.333 / 8.333 | 8.333 / 8.333 | 43.032 / 44.437 | 22.905 / 43.042 | 2997.000 / 2991.500 | 61.622 / 98.948 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game previous flip->client commit (CPU load) | off | 8 | 3.111 / 1.316 | 5.441 / 4.737 | 43.032 / 44.437 | 22.905 / 43.042 | 2997.000 / 2991.500 | 61.622 / 98.948 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game commit->flip (CPU load) | off | 16 | 5.862 / 5.065 | 9.638 / 9.719 | 57.921 / 58.568 | 63.249 / 71.664 | 2829.500 / 2850.000 | 61.563 / 101.559 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game flip interval (CPU load) | off | 16 | 16.666 / 16.666 | 16.666 / 16.666 | 57.921 / 58.568 | 63.249 / 71.664 | 2829.500 / 2850.000 | 61.563 / 101.559 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game previous flip->client commit (CPU load) | off | 16 | 8.369 / 7.902 | 14.086 / 13.925 | 57.921 / 58.568 | 63.249 / 71.664 | 2829.500 / 2850.000 | 61.563 / 101.559 | — / 0.000 | startup_ns |
| 1920x1080 | Fixed game virtual key->dispatch (CPU load) | off | 8 | 0.013 / 0.013 | 0.048 / 0.048 | 61.661 / 63.609 | 22.845 / 48.108 | 4009.000 / 4010.000 | 61.082 / 103.641 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game dispatch->received (CPU load) | off | 8 | 0.016 / 0.015 | 0.579 / 0.549 | 61.661 / 63.609 | 22.845 / 48.108 | 4009.000 / 4010.000 | 61.082 / 103.641 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game received->commit (CPU load) | off | 8 | 2.544 / 1.538 | 6.515 / 5.478 | 61.661 / 63.609 | 22.845 / 48.108 | 4009.000 / 4010.000 | 61.082 / 103.641 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game commit->frame (CPU load) | off | 8 | 3.934 / 4.901 | 6.187 / 6.217 | 61.661 / 63.609 | 22.845 / 48.108 | 4009.000 / 4010.000 | 61.082 / 103.641 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game frame->flip (CPU load) | off | 8 | 0.991 / 0.990 | 0.992 / 0.991 | 61.661 / 63.609 | 22.845 / 48.108 | 4009.000 / 4010.000 | 61.082 / 103.641 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game virtual key->flip (CPU load) | off | 8 | 8.266 / 8.266 | 8.273 / 8.274 | 61.661 / 63.609 | 22.845 / 48.108 | 4009.000 / 4010.000 | 61.082 / 103.641 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game flip->callback (CPU load) | off | 8 | 0.015 / 0.015 | 0.183 / 0.214 | 61.661 / 63.609 | 22.845 / 48.108 | 4009.000 / 4010.000 | 61.082 / 103.641 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game virtual key->dispatch (CPU load) | off | 16 | 0.015 / 0.016 | 0.052 / 0.054 | 79.055 / 82.979 | 63.247 / 68.991 | 3934.500 / 3924.500 | 66.277 / 104.383 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game dispatch->received (CPU load) | off | 16 | 0.016 / 0.017 | 0.561 / 0.554 | 79.055 / 82.979 | 63.247 / 68.991 | 3934.500 / 3924.500 | 66.277 / 104.383 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game received->commit (CPU load) | off | 16 | 9.657 / 10.422 | 13.535 / 14.730 | 79.055 / 82.979 | 63.247 / 68.991 | 3934.500 / 3924.500 | 66.277 / 104.383 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game commit->frame (CPU load) | off | 16 | 5.398 / 4.792 | 8.242 / 8.165 | 79.055 / 82.979 | 63.247 / 68.991 | 3934.500 / 3924.500 | 66.277 / 104.383 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game frame->flip (CPU load) | off | 16 | 0.988 / 0.986 | 0.991 / 0.990 | 79.055 / 82.979 | 63.247 / 68.991 | 3934.500 / 3924.500 | 66.277 / 104.383 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game virtual key->flip (CPU load) | off | 16 | 16.588 / 16.582 | 16.602 / 16.601 | 79.055 / 82.979 | 63.247 / 68.991 | 3934.500 / 3924.500 | 66.277 / 104.383 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game flip->callback (CPU load) | off | 16 | 0.017 / 0.018 | 1.432 / 1.304 | 79.055 / 82.979 | 63.247 / 68.991 | 3934.500 / 3924.500 | 66.277 / 104.383 | — / 0.000 | startup_ns |
| 1920x1080 | Fixed game virtual key->dispatch | off | 8 | 0.014 / 0.014 | 0.023 / 0.028 | 67.144 / 70.647 | 22.845 / 63.799 | 4019.000 / 4020.500 | 56.602 / 95.918 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game dispatch->received | off | 8 | 0.021 / 0.022 | 0.029 / 0.030 | 67.144 / 70.647 | 22.845 / 63.799 | 4019.000 / 4020.500 | 56.602 / 95.918 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game received->commit | off | 8 | 1.144 / 1.359 | 2.174 / 2.310 | 67.144 / 70.647 | 22.845 / 63.799 | 4019.000 / 4020.500 | 56.602 / 95.918 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game commit->frame | off | 8 | 6.091 / 5.873 | 6.427 / 6.451 | 67.144 / 70.647 | 22.845 / 63.799 | 4019.000 / 4020.500 | 56.602 / 95.918 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game frame->flip | off | 8 | 0.990 / 0.989 | 0.991 / 0.990 | 67.144 / 70.647 | 22.845 / 63.799 | 4019.000 / 4020.500 | 56.602 / 95.918 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game virtual key->flip | off | 8 | 8.261 / 8.260 | 8.265 / 8.265 | 67.144 / 70.647 | 22.845 / 63.799 | 4019.000 / 4020.500 | 56.602 / 95.918 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game flip->callback | off | 8 | 0.018 / 0.018 | 0.031 / 0.032 | 67.144 / 70.647 | 22.845 / 63.799 | 4019.000 / 4020.500 | 56.602 / 95.918 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game virtual key->dispatch | off | 8 | 0.016 / 0.016 | 0.024 / 0.023 | 86.792 / 84.762 | 63.259 / 72.968 | 3849.500 / 3965.000 | 63.339 / 102.265 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game dispatch->received | off | 8 | 0.022 / 0.022 | 0.035 / 0.031 | 86.792 / 84.762 | 63.259 / 72.968 | 3849.500 / 3965.000 | 63.339 / 102.265 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game received->commit | off | 8 | 6.418 / 6.163 | 10.647 / 10.743 | 86.792 / 84.762 | 63.259 / 72.968 | 3849.500 / 3965.000 | 63.339 / 102.265 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game commit->frame | off | 8 | 2.142 / 2.762 | 7.309 / 7.088 | 86.792 / 84.762 | 63.259 / 72.968 | 3849.500 / 3965.000 | 63.339 / 102.265 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game frame->flip | off | 8 | 0.989 / 0.987 | 0.992 / 0.991 | 86.792 / 84.762 | 63.259 / 72.968 | 3849.500 / 3965.000 | 63.339 / 102.265 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game virtual key->flip | off | 8 | 8.259 / 8.260 | 16.596 / 16.593 | 86.792 / 84.762 | 63.259 / 72.968 | 3849.500 / 3965.000 | 63.339 / 102.265 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game flip->callback | off | 8 | 0.019 / 0.019 | 0.034 / 0.032 | 86.792 / 84.762 | 63.259 / 72.968 | 3849.500 / 3965.000 | 63.339 / 102.265 | — / 0.000 | startup_ns |
| 1920x1080 | Fixed game virtual key->dispatch (cell) | off | 8 | 0.015 / 0.016 | 0.039 / 0.039 | 77.178 / 83.409 | 22.840 / 49.378 | 4012.500 / 4009.500 | 64.751 / 105.303 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game dispatch->received (cell) | off | 8 | 0.022 / 0.023 | 0.049 / 0.049 | 77.178 / 83.409 | 22.840 / 49.378 | 4012.500 / 4009.500 | 64.751 / 105.303 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game received->commit (cell) | off | 8 | 0.024 / 0.024 | 0.038 / 0.038 | 77.178 / 83.409 | 22.840 / 49.378 | 4012.500 / 4009.500 | 64.751 / 105.303 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game commit->frame (cell) | off | 8 | 7.205 / 7.202 | 7.231 / 7.229 | 77.178 / 83.409 | 22.840 / 49.378 | 4012.500 / 4009.500 | 64.751 / 105.303 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game frame->flip (cell) | off | 8 | 0.989 / 0.987 | 0.991 / 0.989 | 77.178 / 83.409 | 22.840 / 49.378 | 4012.500 / 4009.500 | 64.751 / 105.303 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game virtual key->flip (cell) | off | 8 | 8.256 / 8.252 | 8.264 / 8.263 | 77.178 / 83.409 | 22.840 / 49.378 | 4012.500 / 4009.500 | 64.751 / 105.303 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game flip->callback (cell) | off | 8 | 0.019 / 0.019 | 0.043 / 0.040 | 77.178 / 83.409 | 22.840 / 49.378 | 4012.500 / 4009.500 | 64.751 / 105.303 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game virtual key->dispatch (cell) | off | 8 | 0.014 / 0.015 | 0.025 / 0.027 | 79.362 / 82.111 | 63.257 / 65.803 | 4014.500 / 4011.500 | 59.676 / 102.228 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game dispatch->received (cell) | off | 8 | 0.022 / 0.022 | 0.035 / 0.034 | 79.362 / 82.111 | 63.257 / 65.803 | 4014.500 / 4011.500 | 59.676 / 102.228 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game received->commit (cell) | off | 8 | 0.022 / 0.021 | 0.031 / 0.030 | 79.362 / 82.111 | 63.257 / 65.803 | 4014.500 / 4011.500 | 59.676 / 102.228 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game commit->frame (cell) | off | 8 | 7.213 / 7.212 | 7.231 / 7.232 | 79.362 / 82.111 | 63.257 / 65.803 | 4014.500 / 4011.500 | 59.676 / 102.228 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game frame->flip (cell) | off | 8 | 0.990 / 0.989 | 0.991 / 0.990 | 79.362 / 82.111 | 63.257 / 65.803 | 4014.500 / 4011.500 | 59.676 / 102.228 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game virtual key->flip (cell) | off | 8 | 8.260 / 8.259 | 8.265 / 8.265 | 79.362 / 82.111 | 63.257 / 65.803 | 4014.500 / 4011.500 | 59.676 / 102.228 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game flip->callback (cell) | off | 8 | 0.018 / 0.018 | 0.036 / 0.033 | 79.362 / 82.111 | 63.257 / 65.803 | 4014.500 / 4011.500 | 59.676 / 102.228 | — / 0.000 | startup_ns |
| 1920x1080 | Fixed game virtual key->dispatch (cell) (CPU load) | off | 8 | 0.012 / 0.013 | 1.390 / 1.432 | 50.417 / 51.395 | 22.844 / 63.787 | 3440.000 / 3498.000 | 56.118 / 94.534 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game dispatch->received (cell) (CPU load) | off | 8 | 0.014 / 0.013 | 0.299 / 0.340 | 50.417 / 51.395 | 22.844 / 63.787 | 3440.000 / 3498.000 | 56.118 / 94.534 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game received->commit (cell) (CPU load) | off | 8 | 0.015 / 0.015 | 0.019 / 0.020 | 50.417 / 51.395 | 22.844 / 63.787 | 3440.000 / 3498.000 | 56.118 / 94.534 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game commit->frame (cell) (CPU load) | off | 8 | 7.221 / 7.221 | 7.955 / 7.938 | 50.417 / 51.395 | 22.844 / 63.787 | 3440.000 / 3498.000 | 56.118 / 94.534 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game frame->flip (cell) (CPU load) | off | 8 | 0.992 / 0.991 | 0.992 / 0.992 | 50.417 / 51.395 | 22.844 / 63.787 | 3440.000 / 3498.000 | 56.118 / 94.534 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game virtual key->flip (cell) (CPU load) | off | 8 | 8.270 / 8.269 | 8.275 / 8.275 | 50.417 / 51.395 | 22.844 / 63.787 | 3440.000 / 3498.000 | 56.118 / 94.534 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game flip->callback (cell) (CPU load) | off | 8 | 0.014 / 0.014 | 0.640 / 0.641 | 50.417 / 51.395 | 22.844 / 63.787 | 3440.000 / 3498.000 | 56.118 / 94.534 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game virtual key->dispatch (cell) (CPU load) | off | 8 | 0.012 / 0.012 | 1.328 / 1.322 | 55.915 / 58.852 | 63.261 / 83.050 | 3428.000 / 3327.000 | 57.892 / 94.349 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game dispatch->received (cell) (CPU load) | off | 8 | 0.013 / 0.014 | 0.277 / 0.042 | 55.915 / 58.852 | 63.261 / 83.050 | 3428.000 / 3327.000 | 57.892 / 94.349 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game received->commit (cell) (CPU load) | off | 8 | 0.014 / 0.015 | 0.019 / 0.019 | 55.915 / 58.852 | 63.261 / 83.050 | 3428.000 / 3327.000 | 57.892 / 94.349 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game commit->frame (cell) (CPU load) | off | 8 | 7.221 / 7.227 | 7.948 / 7.951 | 55.915 / 58.852 | 63.261 / 83.050 | 3428.000 / 3327.000 | 57.892 / 94.349 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game frame->flip (cell) (CPU load) | off | 8 | 0.992 / 0.991 | 0.992 / 0.992 | 55.915 / 58.852 | 63.261 / 83.050 | 3428.000 / 3327.000 | 57.892 / 94.349 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game virtual key->flip (cell) (CPU load) | off | 8 | 8.270 / 8.270 | 8.276 / 8.276 | 55.915 / 58.852 | 63.261 / 83.050 | 3428.000 / 3327.000 | 57.892 / 94.349 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game flip->callback (cell) (CPU load) | off | 8 | 0.014 / 0.014 | 0.638 / 0.641 | 55.915 / 58.852 | 63.261 / 83.050 | 3428.000 / 3327.000 | 57.892 / 94.349 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Client commit/frame | off | 8 | 0.882 / 2.112 | 1.767 / 3.353 | 939.636 / 1448.563 | 38.491 / 80.417 | 2009.000 / 3027.000 | 56.205 / 102.051 | — / 752.486 | p50, p99, cpu_ns, pss_kib, wakeups, startup_ns |
| 5120x1440 | Client commit/frame | off | 8 | 3.984 / 8.689 | 8.641 / 15.400 | 4224.426 / 6721.513 | 119.053 / 144.755 | 2011.000 / 3040.000 | 62.606 / 103.404 | — / 2353.365 | p50, cpu_ns, pss_kib, wakeups, startup_ns |
| 1920x1080 | Client commit/frame | on | 8 | 2.388 / 2.414 | 6.432 / 4.630 | 2772.170 / 1754.037 | 54.822 / 73.840 | 2011.000 / 3031.500 | 59.362 / 106.255 | — / 795.184 | pss_kib, wakeups, startup_ns |
| 5120x1440 | Client commit/frame | on | 8 | 12.538 / 8.047 | 21.021 / 13.226 | 12544.163 / 5953.863 | 177.273 / 161.689 | 2009.500 / 3032.000 | 62.391 / 108.055 | — / 2248.850 | wakeups, startup_ns |
| 1920x1080 | Client commit/frame (scale 1.5) | off | 8 | 8.833 / 1.252 | 10.998 / 1.800 | 9100.744 / 878.669 | 44.500 / 71.671 | 2011.000 / 3029.000 | 57.753 / 101.783 | — / 414.686 | pss_kib, wakeups, startup_ns |
| 5120x1440 | Client commit/frame (scale 1.5) | off | 8 | 29.758 / 2.676 | 33.699 / 4.300 | 30068.745 / 1936.482 | 140.887 / 128.146 | 2010.000 / 3026.500 | 58.077 / 100.549 | — / 976.779 | wakeups, startup_ns |
| 1920x1080 | Float resize | off | 8 | 13.983 / 14.926 | 23.160 / 22.736 | 6690.836 / 6708.218 | 22.634 / 68.360 | 4020.500 / 5540.500 | 58.910 / 104.712 | — / 646.313 | pss_kib, wakeups, startup_ns |
| 5120x1440 | Float resize | off | 8 | 49.541 / 55.195 | 66.399 / 67.807 | 23801.539 / 24418.300 | 107.005 / 139.502 | 4021.500 / 5510.000 | 69.714 / 121.147 | — / 2488.730 | pss_kib, wakeups, startup_ns |
| 1920x1080 | Float resize | on | 8 | 13.848 / 14.437 | 18.116 / 17.472 | 6930.177 / 6225.315 | 54.260 / 81.805 | 4018.000 / 6028.500 | 57.009 / 101.575 | — / 621.130 | pss_kib, wakeups, startup_ns |
| 5120x1440 | Float resize | on | 8 | 61.529 / 55.665 | 84.170 / 71.160 | 33916.973 / 24865.896 | 166.057 / 134.719 | 4019.000 / 6064.000 | 61.325 / 108.430 | — / 3049.686 | wakeups, startup_ns |
| 1920x1080 | Game commit->present | off | 8 | 0.069 / 0.081 | 0.196 / 0.455 | 59.411 / 64.454 | 22.671 / 55.770 | 2009.000 / 2010.000 | 60.464 / 113.278 | — / 0.000 | p50, pss_kib, startup_ns |
| 5120x1440 | Game commit->present | off | 8 | 0.056 / 0.059 | 0.186 / 0.230 | 52.479 / 52.371 | 63.093 / 75.223 | 2012.500 / 2012.500 | 64.139 / 99.600 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Game commit->present (CPU load) | off | 8 | 0.631 / 0.748 | 1.895 / 1.911 | 37.339 / 37.186 | 22.673 / 55.001 | 1952.500 / 1952.500 | 59.849 / 100.591 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Game commit->present (CPU load) | off | 8 | 0.065 / 0.065 | 1.717 / 1.723 | 47.849 / 48.289 | 63.090 / 74.957 | 2010.000 / 2009.000 | 64.432 / 97.074 | — / 0.000 | pss_kib, startup_ns |

## Minimums across sessions

Minimums help assess the effect of contention on the shared machine. Loss labels still use medians and the Stage 2 tolerance, with the CPU time floor applied to startup.

| Output | Workload | Effects | Pairs | p50 ms | p99 ms | CPU ms | PSS MiB | Wakeups | Startup ms | GPU ms | Vulkan losses |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| 1920x1080 | Idle | off | 8 | — / — | — / — | 0.000 / 0.000 | 20.789 / 48.776 | 0.000 / 0.000 | 57.005 / 98.887 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Idle | off | 8 | — / — | — / — | 1.825 / 0.000 | 61.148 / 88.709 | 1.000 / 0.000 | 58.897 / 99.096 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Key press | off | 8 | 0.025 / 0.024 | 0.030 / 0.029 | 22.846 / 28.052 | 20.787 / 48.782 | 1006.000 / 1006.000 | 56.598 / 101.374 | — / 1.045 | cpu_ns, pss_kib, startup_ns |
| 5120x1440 | Key press | off | 8 | 0.025 / 0.024 | 0.049 / 0.043 | 40.492 / 60.437 | 61.150 / 88.738 | 997.000 / 1020.000 | 58.281 / 98.819 | — / 3.535 | cpu_ns, pss_kib, startup_ns |
| 1920x1080 | Fixed game commit->flip | off | 8 | 6.379 / 6.443 | 7.229 / 7.206 | 44.023 / 47.670 | 22.905 / 43.019 | 3012.000 / 3012.000 | 55.930 / 94.831 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game flip interval | off | 8 | 8.333 / 8.333 | 8.333 / 8.333 | 44.023 / 47.670 | 22.905 / 43.019 | 3012.000 / 3012.000 | 55.930 / 94.831 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game previous flip->client commit | off | 8 | 1.065 / 1.088 | 1.553 / 1.888 | 44.023 / 47.670 | 22.905 / 43.019 | 3012.000 / 3012.000 | 55.930 / 94.831 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game commit->flip | off | 16 | 3.014 / 3.156 | 4.610 / 4.761 | 51.244 / 52.050 | 61.566 / 66.468 | 2885.000 / 2947.000 | 60.319 / 97.623 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game flip interval | off | 16 | 8.333 / 8.333 | 8.333 / 8.333 | 51.244 / 52.050 | 61.566 / 66.468 | 2885.000 / 2947.000 | 60.319 / 97.623 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game previous flip->client commit | off | 16 | 3.172 / 2.974 | 4.678 / 4.105 | 51.244 / 52.050 | 61.566 / 66.468 | 2885.000 / 2947.000 | 60.319 / 97.623 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game commit->flip (CPU load) | off | 8 | 4.013 / 5.261 | 6.953 / 7.296 | 38.851 / 40.445 | 22.903 / 42.766 | 2979.000 / 2972.000 | 55.536 / 92.549 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game flip interval (CPU load) | off | 8 | 8.333 / 8.333 | 8.333 / 8.333 | 38.851 / 40.445 | 22.903 / 42.766 | 2979.000 / 2972.000 | 55.536 / 92.549 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game previous flip->client commit (CPU load) | off | 8 | 1.020 / 1.118 | 4.699 / 3.908 | 38.851 / 40.445 | 22.903 / 42.766 | 2979.000 / 2972.000 | 55.536 / 92.549 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game commit->flip (CPU load) | off | 16 | 1.980 / 1.689 | 8.905 / 9.251 | 48.067 / 51.323 | 63.226 / 57.783 | 2676.000 / 2640.000 | 57.497 / 96.671 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game flip interval (CPU load) | off | 16 | 8.333 / 8.333 | 16.666 / 16.666 | 48.067 / 51.323 | 63.226 / 57.783 | 2676.000 / 2640.000 | 57.497 / 96.671 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game previous flip->client commit (CPU load) | off | 16 | 5.968 / 4.930 | 11.561 / 9.083 | 48.067 / 51.323 | 63.226 / 57.783 | 2676.000 / 2640.000 | 57.497 / 96.671 | — / 0.000 | startup_ns |
| 1920x1080 | Fixed game virtual key->dispatch (CPU load) | off | 8 | 0.011 / 0.012 | 0.040 / 0.039 | 55.709 / 58.498 | 22.842 / 42.044 | 3995.000 / 3972.000 | 56.919 / 94.858 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game dispatch->received (CPU load) | off | 8 | 0.014 / 0.015 | 0.087 / 0.046 | 55.709 / 58.498 | 22.842 / 42.044 | 3995.000 / 3972.000 | 56.919 / 94.858 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game received->commit (CPU load) | off | 8 | 1.302 / 1.257 | 4.683 / 4.577 | 55.709 / 58.498 | 22.842 / 42.044 | 3995.000 / 3972.000 | 56.919 / 94.858 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game commit->frame (CPU load) | off | 8 | 3.265 / 3.412 | 5.906 / 5.905 | 55.709 / 58.498 | 22.842 / 42.044 | 3995.000 / 3972.000 | 56.919 / 94.858 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game frame->flip (CPU load) | off | 8 | 0.991 / 0.989 | 0.992 / 0.991 | 55.709 / 58.498 | 22.842 / 42.044 | 3995.000 / 3972.000 | 56.919 / 94.858 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game virtual key->flip (CPU load) | off | 8 | 8.263 / 8.264 | 8.272 / 8.272 | 55.709 / 58.498 | 22.842 / 42.044 | 3995.000 / 3972.000 | 56.919 / 94.858 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game flip->callback (CPU load) | off | 8 | 0.015 / 0.015 | 0.027 / 0.035 | 55.709 / 58.498 | 22.842 / 42.044 | 3995.000 / 3972.000 | 56.919 / 94.858 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game virtual key->dispatch (CPU load) | off | 16 | 0.013 / 0.013 | 0.040 / 0.042 | 64.385 / 65.507 | 61.707 / 59.530 | 3748.000 / 3690.000 | 56.916 / 96.279 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game dispatch->received (CPU load) | off | 16 | 0.015 / 0.015 | 0.055 / 0.050 | 64.385 / 65.507 | 61.707 / 59.530 | 3748.000 / 3690.000 | 56.916 / 96.279 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game received->commit (CPU load) | off | 16 | 7.957 / 7.497 | 11.640 / 10.868 | 64.385 / 65.507 | 61.707 / 59.530 | 3748.000 / 3690.000 | 56.916 / 96.279 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game commit->frame (CPU load) | off | 16 | 4.327 / 1.811 | 7.555 / 7.255 | 64.385 / 65.507 | 61.707 / 59.530 | 3748.000 / 3690.000 | 56.916 / 96.279 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game frame->flip (CPU load) | off | 16 | 0.985 / 0.981 | 0.990 / 0.989 | 64.385 / 65.507 | 61.707 / 59.530 | 3748.000 / 3690.000 | 56.916 / 96.279 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game virtual key->flip (CPU load) | off | 16 | 16.339 / 8.266 | 16.597 / 16.595 | 64.385 / 65.507 | 61.707 / 59.530 | 3748.000 / 3690.000 | 56.916 / 96.279 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game flip->callback (CPU load) | off | 16 | 0.016 / 0.016 | 0.660 / 0.641 | 64.385 / 65.507 | 61.707 / 59.530 | 3748.000 / 3690.000 | 56.916 / 96.279 | — / 0.000 | startup_ns |
| 1920x1080 | Fixed game virtual key->dispatch | off | 8 | 0.014 / 0.014 | 0.018 / 0.019 | 65.166 / 67.787 | 22.841 / 61.834 | 3984.000 / 4010.000 | 56.187 / 95.165 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game dispatch->received | off | 8 | 0.021 / 0.021 | 0.027 / 0.029 | 65.166 / 67.787 | 22.841 / 61.834 | 3984.000 / 4010.000 | 56.187 / 95.165 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game received->commit | off | 8 | 0.870 / 0.916 | 1.298 / 1.831 | 65.166 / 67.787 | 22.841 / 61.834 | 3984.000 / 4010.000 | 56.187 / 95.165 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game commit->frame | off | 8 | 4.294 / 5.376 | 5.541 / 6.069 | 65.166 / 67.787 | 22.841 / 61.834 | 3984.000 / 4010.000 | 56.187 / 95.165 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game frame->flip | off | 8 | 0.987 / 0.986 | 0.990 / 0.989 | 65.166 / 67.787 | 22.841 / 61.834 | 3984.000 / 4010.000 | 56.187 / 95.165 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game virtual key->flip | off | 8 | 8.249 / 8.254 | 8.258 / 8.260 | 65.166 / 67.787 | 22.841 / 61.834 | 3984.000 / 4010.000 | 56.187 / 95.165 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game flip->callback | off | 8 | 0.017 / 0.017 | 0.028 / 0.028 | 65.166 / 67.787 | 22.841 / 61.834 | 3984.000 / 4010.000 | 56.187 / 95.165 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game virtual key->dispatch | off | 8 | 0.015 / 0.014 | 0.019 / 0.018 | 75.328 / 75.212 | 63.258 / 62.608 | 3759.000 / 3809.000 | 59.815 / 94.522 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game dispatch->received | off | 8 | 0.021 / 0.021 | 0.027 / 0.027 | 75.328 / 75.212 | 63.258 / 62.608 | 3759.000 / 3809.000 | 59.815 / 94.522 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game received->commit | off | 8 | 4.316 / 3.630 | 7.737 / 7.696 | 75.328 / 75.212 | 63.258 / 62.608 | 3759.000 / 3809.000 | 59.815 / 94.522 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game commit->frame | off | 8 | 1.080 / 1.465 | 4.111 / 3.779 | 75.328 / 75.212 | 63.258 / 62.608 | 3759.000 / 3809.000 | 59.815 / 94.522 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game frame->flip | off | 8 | 0.987 / 0.984 | 0.992 / 0.990 | 75.328 / 75.212 | 63.258 / 62.608 | 3759.000 / 3809.000 | 59.815 / 94.522 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game virtual key->flip | off | 8 | 8.252 / 8.256 | 8.270 / 8.274 | 75.328 / 75.212 | 63.258 / 62.608 | 3759.000 / 3809.000 | 59.815 / 94.522 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game flip->callback | off | 8 | 0.018 / 0.017 | 0.030 / 0.027 | 75.328 / 75.212 | 63.258 / 62.608 | 3759.000 / 3809.000 | 59.815 / 94.522 | — / 0.000 | startup_ns |
| 1920x1080 | Fixed game virtual key->dispatch (cell) | off | 8 | 0.014 / 0.015 | 0.025 / 0.029 | 71.019 / 76.394 | 22.838 / 49.328 | 3988.000 / 4007.000 | 59.017 / 101.031 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game dispatch->received (cell) | off | 8 | 0.021 / 0.022 | 0.031 / 0.034 | 71.019 / 76.394 | 22.838 / 49.328 | 3988.000 / 4007.000 | 59.017 / 101.031 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game received->commit (cell) | off | 8 | 0.023 / 0.022 | 0.032 / 0.035 | 71.019 / 76.394 | 22.838 / 49.328 | 3988.000 / 4007.000 | 59.017 / 101.031 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game commit->frame (cell) | off | 8 | 7.192 / 7.194 | 7.219 / 7.217 | 71.019 / 76.394 | 22.838 / 49.328 | 3988.000 / 4007.000 | 59.017 / 101.031 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game frame->flip (cell) | off | 8 | 0.987 / 0.984 | 0.990 / 0.988 | 71.019 / 76.394 | 22.838 / 49.328 | 3988.000 / 4007.000 | 59.017 / 101.031 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game virtual key->flip (cell) | off | 8 | 8.247 / 8.247 | 8.260 / 8.259 | 71.019 / 76.394 | 22.838 / 49.328 | 3988.000 / 4007.000 | 59.017 / 101.031 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game flip->callback (cell) | off | 8 | 0.018 / 0.018 | 0.031 / 0.034 | 71.019 / 76.394 | 22.838 / 49.328 | 3988.000 / 4007.000 | 59.017 / 101.031 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game virtual key->dispatch (cell) | off | 8 | 0.014 / 0.014 | 0.019 / 0.020 | 75.571 / 79.149 | 63.255 / 61.145 | 4003.000 / 4004.000 | 57.481 / 95.365 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game dispatch->received (cell) | off | 8 | 0.021 / 0.021 | 0.028 / 0.028 | 75.571 / 79.149 | 63.255 / 61.145 | 4003.000 / 4004.000 | 57.481 / 95.365 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game received->commit (cell) | off | 8 | 0.020 / 0.021 | 0.027 / 0.028 | 75.571 / 79.149 | 63.255 / 61.145 | 4003.000 / 4004.000 | 57.481 / 95.365 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game commit->frame (cell) | off | 8 | 7.205 / 7.204 | 7.225 / 7.222 | 75.571 / 79.149 | 63.255 / 61.145 | 4003.000 / 4004.000 | 57.481 / 95.365 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game frame->flip (cell) | off | 8 | 0.988 / 0.986 | 0.990 / 0.989 | 75.571 / 79.149 | 63.255 / 61.145 | 4003.000 / 4004.000 | 57.481 / 95.365 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game virtual key->flip (cell) | off | 8 | 8.254 / 8.254 | 8.264 / 8.262 | 75.571 / 79.149 | 63.255 / 61.145 | 4003.000 / 4004.000 | 57.481 / 95.365 | — / 0.000 | startup_ns |
| 5120x1440 | Fixed game flip->callback (cell) | off | 8 | 0.017 / 0.017 | 0.030 / 0.029 | 75.571 / 79.149 | 63.255 / 61.145 | 4003.000 / 4004.000 | 57.481 / 95.365 | — / 0.000 | startup_ns |
| 1920x1080 | Fixed game virtual key->dispatch (cell) (CPU load) | off | 8 | 0.012 / 0.012 | 1.087 / 1.052 | 48.032 / 49.155 | 22.839 / 42.956 | 3357.000 / 3289.000 | 55.099 / 86.983 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game dispatch->received (cell) (CPU load) | off | 8 | 0.013 / 0.013 | 0.044 / 0.044 | 48.032 / 49.155 | 22.839 / 42.956 | 3357.000 / 3289.000 | 55.099 / 86.983 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game received->commit (cell) (CPU load) | off | 8 | 0.013 / 0.013 | 0.018 / 0.016 | 48.032 / 49.155 | 22.839 / 42.956 | 3357.000 / 3289.000 | 55.099 / 86.983 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game commit->frame (cell) (CPU load) | off | 8 | 7.212 / 7.214 | 7.788 / 7.828 | 48.032 / 49.155 | 22.839 / 42.956 | 3357.000 / 3289.000 | 55.099 / 86.983 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game frame->flip (cell) (CPU load) | off | 8 | 0.991 / 0.990 | 0.992 / 0.991 | 48.032 / 49.155 | 22.839 / 42.956 | 3357.000 / 3289.000 | 55.099 / 86.983 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game virtual key->flip (cell) (CPU load) | off | 8 | 8.264 / 8.266 | 8.273 / 8.273 | 48.032 / 49.155 | 22.839 / 42.956 | 3357.000 / 3289.000 | 55.099 / 86.983 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Fixed game flip->callback (cell) (CPU load) | off | 8 | 0.014 / 0.014 | 0.618 / 0.614 | 48.032 / 49.155 | 22.839 / 42.956 | 3357.000 / 3289.000 | 55.099 / 86.983 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game virtual key->dispatch (cell) (CPU load) | off | 8 | 0.011 / 0.011 | 0.677 / 1.105 | 54.434 / 56.464 | 63.256 / 76.278 | 3302.000 / 3221.000 | 56.756 / 92.402 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game dispatch->received (cell) (CPU load) | off | 8 | 0.013 / 0.013 | 0.041 / 0.040 | 54.434 / 56.464 | 63.256 / 76.278 | 3302.000 / 3221.000 | 56.756 / 92.402 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game received->commit (cell) (CPU load) | off | 8 | 0.014 / 0.014 | 0.017 / 0.018 | 54.434 / 56.464 | 63.256 / 76.278 | 3302.000 / 3221.000 | 56.756 / 92.402 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game commit->frame (cell) (CPU load) | off | 8 | 7.218 / 7.222 | 7.795 / 7.910 | 54.434 / 56.464 | 63.256 / 76.278 | 3302.000 / 3221.000 | 56.756 / 92.402 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game frame->flip (cell) (CPU load) | off | 8 | 0.992 / 0.991 | 0.992 / 0.991 | 54.434 / 56.464 | 63.256 / 76.278 | 3302.000 / 3221.000 | 56.756 / 92.402 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game virtual key->flip (cell) (CPU load) | off | 8 | 8.269 / 8.269 | 8.275 / 8.275 | 54.434 / 56.464 | 63.256 / 76.278 | 3302.000 / 3221.000 | 56.756 / 92.402 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Fixed game flip->callback (cell) (CPU load) | off | 8 | 0.014 / 0.013 | 0.636 / 0.639 | 54.434 / 56.464 | 63.256 / 76.278 | 3302.000 / 3221.000 | 56.756 / 92.402 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Client commit/frame | off | 8 | 0.775 / 1.942 | 1.331 / 2.873 | 804.220 / 1337.999 | 38.485 / 70.637 | 2005.000 / 3026.000 | 54.195 / 95.809 | — / 653.716 | p50, p99, cpu_ns, pss_kib, wakeups, startup_ns |
| 5120x1440 | Client commit/frame | off | 8 | 2.506 / 7.035 | 6.830 / 12.259 | 2991.607 / 5110.243 | 117.324 / 114.886 | 2009.000 / 3026.000 | 59.594 / 99.667 | — / 2044.851 | p50, cpu_ns, pss_kib, wakeups, startup_ns |
| 1920x1080 | Client commit/frame | on | 8 | 2.158 / 2.198 | 4.482 / 3.234 | 2352.935 / 1572.129 | 54.818 / 68.005 | 2008.000 / 3024.000 | 58.296 / 102.086 | — / 751.452 | pss_kib, wakeups, startup_ns |
| 5120x1440 | Client commit/frame | on | 8 | 8.685 / 7.472 | 17.088 / 11.820 | 9377.727 / 5602.610 | 177.271 / 161.394 | 2008.000 / 3028.000 | 60.685 / 98.288 | — / 2033.197 | wakeups, startup_ns |
| 1920x1080 | Client commit/frame (scale 1.5) | off | 8 | 8.452 / 1.174 | 9.846 / 1.607 | 8590.000 / 807.655 | 42.771 / 58.586 | 1957.000 / 3025.000 | 56.976 / 98.622 | — / 357.639 | pss_kib, wakeups, startup_ns |
| 5120x1440 | Client commit/frame (scale 1.5) | off | 8 | 28.748 / 2.382 | 30.134 / 2.835 | 28946.824 / 1598.721 | 139.147 / 113.738 | 2007.000 / 3021.000 | 55.476 / 96.332 | — / 868.902 | wakeups, startup_ns |
| 1920x1080 | Float resize | off | 8 | 12.402 / 13.487 | 14.780 / 19.744 | 5904.649 / 5989.911 | 16.888 / 42.834 | 3448.000 / 5497.000 | 53.889 / 97.035 | — / 589.312 | pss_kib, wakeups, startup_ns |
| 5120x1440 | Float resize | off | 8 | 45.688 / 49.343 | 55.650 / 60.646 | 22692.689 / 21633.988 | 102.433 / 107.073 | 4017.000 / 5489.000 | 59.382 / 104.624 | — / 2288.755 | pss_kib, wakeups, startup_ns |
| 1920x1080 | Float resize | on | 8 | 13.045 / 13.522 | 16.097 / 16.165 | 6797.672 / 5837.147 | 54.231 / 79.754 | 4011.000 / 6023.000 | 56.732 / 98.444 | — / 608.535 | pss_kib, wakeups, startup_ns |
| 5120x1440 | Float resize | on | 8 | 54.899 / 53.790 | 66.680 / 66.932 | 29703.900 / 23734.589 | 147.516 / 83.955 | 3989.000 / 5949.000 | 59.797 / 101.192 | — / 2931.484 | wakeups, startup_ns |
| 1920x1080 | Game commit->present | off | 8 | 0.063 / 0.062 | 0.120 / 0.164 | 54.572 / 56.241 | 21.011 / 37.999 | 2004.000 / 2004.000 | 59.179 / 99.317 | — / 0.000 | p50, pss_kib, startup_ns |
| 5120x1440 | Game commit->present | off | 8 | 0.040 / 0.043 | 0.100 / 0.096 | 50.493 / 49.530 | 63.090 / 66.216 | 2012.000 / 2012.000 | 58.939 / 94.452 | — / 0.000 | pss_kib, startup_ns |
| 1920x1080 | Game commit->present (CPU load) | off | 8 | 0.071 / 0.151 | 1.685 / 1.692 | 34.788 / 35.291 | 22.671 / 54.738 | 1908.000 / 1924.000 | 57.941 / 96.227 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Game commit->present (CPU load) | off | 8 | 0.054 / 0.057 | 1.680 / 1.698 | 42.671 / 45.557 | 63.088 / 60.341 | 2007.000 / 2006.000 | 58.136 / 92.757 | — / 0.000 | pss_kib, startup_ns |

## Variable rows

Shows rows whose p99 or PSS spans more than 30% of its median.

| Output | Workload | Effects | Renderer | p99 range in ms | PSS range in MiB |
|---|---|---|---|---:|---:|
| 1920x1080 | Idle | off | vulkan | — | 48.776–69.453 |
| 1920x1080 | Key press | off | software | 0.030–0.060 | 20.787–20.791 |
| 1920x1080 | Key press | off | vulkan | 0.029–0.056 | 48.782–48.907 |
| 1920x1080 | Fixed game commit->flip | off | vulkan | 7.206–7.599 | 43.019–63.882 |
| 1920x1080 | Fixed game flip interval | off | vulkan | 8.333–8.333 | 43.019–63.882 |
| 1920x1080 | Fixed game previous flip->client commit | off | software | 1.553–3.625 | 22.905–22.910 |
| 1920x1080 | Fixed game previous flip->client commit | off | vulkan | 1.888–4.414 | 43.019–63.882 |
| 5120x1440 | Fixed game commit->flip | off | software | 4.610–8.249 | 61.566–63.326 |
| 5120x1440 | Fixed game commit->flip | off | vulkan | 4.761–8.284 | 66.468–83.579 |
| 5120x1440 | Fixed game flip interval | off | software | 8.333–16.666 | 61.566–63.326 |
| 5120x1440 | Fixed game flip interval | off | vulkan | 8.333–16.666 | 66.468–83.579 |
| 5120x1440 | Fixed game previous flip->client commit | off | software | 4.678–10.634 | 61.566–63.326 |
| 5120x1440 | Fixed game previous flip->client commit | off | vulkan | 4.105–14.043 | 66.468–83.579 |
| 1920x1080 | Fixed game previous flip->client commit (CPU load) | off | software | 4.699–7.265 | 22.903–22.906 |
| 1920x1080 | Fixed game previous flip->client commit (CPU load) | off | vulkan | 3.908–5.497 | 42.766–49.219 |
| 5120x1440 | Fixed game commit->flip (CPU load) | off | vulkan | 9.251–9.834 | 57.783–83.479 |
| 5120x1440 | Fixed game flip interval (CPU load) | off | software | 16.666–24.999 | 63.226–63.330 |
| 5120x1440 | Fixed game flip interval (CPU load) | off | vulkan | 16.666–24.999 | 57.783–83.479 |
| 5120x1440 | Fixed game previous flip->client commit (CPU load) | off | software | 11.561–23.647 | 63.226–63.330 |
| 5120x1440 | Fixed game previous flip->client commit (CPU load) | off | vulkan | 9.083–19.629 | 57.783–83.479 |
| 1920x1080 | Fixed game virtual key->dispatch (CPU load) | off | software | 0.040–0.056 | 22.842–22.847 |
| 1920x1080 | Fixed game virtual key->dispatch (CPU load) | off | vulkan | 0.039–0.057 | 42.044–63.850 |
| 1920x1080 | Fixed game dispatch->received (CPU load) | off | software | 0.087–1.551 | 22.842–22.847 |
| 1920x1080 | Fixed game dispatch->received (CPU load) | off | vulkan | 0.046–0.951 | 42.044–63.850 |
| 1920x1080 | Fixed game received->commit (CPU load) | off | software | 4.683–7.318 | 22.842–22.847 |
| 1920x1080 | Fixed game received->commit (CPU load) | off | vulkan | 4.577–7.056 | 42.044–63.850 |
| 1920x1080 | Fixed game commit->frame (CPU load) | off | vulkan | 5.905–6.511 | 42.044–63.850 |
| 1920x1080 | Fixed game frame->flip (CPU load) | off | vulkan | 0.991–0.991 | 42.044–63.850 |
| 1920x1080 | Fixed game virtual key->flip (CPU load) | off | vulkan | 8.272–8.274 | 42.044–63.850 |
| 1920x1080 | Fixed game flip->callback (CPU load) | off | software | 0.027–0.641 | 22.842–22.847 |
| 1920x1080 | Fixed game flip->callback (CPU load) | off | vulkan | 0.035–0.639 | 42.044–63.850 |
| 5120x1440 | Fixed game virtual key->dispatch (CPU load) | off | software | 0.040–0.085 | 61.707–63.264 |
| 5120x1440 | Fixed game virtual key->dispatch (CPU load) | off | vulkan | 0.042–0.089 | 59.530–83.401 |
| 5120x1440 | Fixed game dispatch->received (CPU load) | off | software | 0.055–1.541 | 61.707–63.264 |
| 5120x1440 | Fixed game dispatch->received (CPU load) | off | vulkan | 0.050–0.906 | 59.530–83.401 |
| 5120x1440 | Fixed game received->commit (CPU load) | off | software | 11.640–17.903 | 61.707–63.264 |
| 5120x1440 | Fixed game received->commit (CPU load) | off | vulkan | 10.868–21.964 | 59.530–83.401 |
| 5120x1440 | Fixed game commit->frame (CPU load) | off | vulkan | 7.255–8.819 | 59.530–83.401 |
| 5120x1440 | Fixed game frame->flip (CPU load) | off | vulkan | 0.989–0.991 | 59.530–83.401 |
| 5120x1440 | Fixed game virtual key->flip (CPU load) | off | software | 16.597–24.920 | 61.707–63.264 |
| 5120x1440 | Fixed game virtual key->flip (CPU load) | off | vulkan | 16.595–24.926 | 59.530–83.401 |
| 5120x1440 | Fixed game flip->callback (CPU load) | off | software | 0.660–1.565 | 61.707–63.264 |
| 5120x1440 | Fixed game flip->callback (CPU load) | off | vulkan | 0.641–1.529 | 59.530–83.401 |
| 1920x1080 | Fixed game virtual key->dispatch | off | software | 0.018–0.055 | 22.841–22.849 |
| 1920x1080 | Fixed game virtual key->dispatch | off | vulkan | 0.019–0.058 | 61.834–63.852 |
| 1920x1080 | Fixed game dispatch->received | off | software | 0.027–0.059 | 22.841–22.849 |
| 1920x1080 | Fixed game dispatch->received | off | vulkan | 0.029–0.056 | 61.834–63.852 |
| 1920x1080 | Fixed game received->commit | off | software | 1.298–4.044 | 22.841–22.849 |
| 1920x1080 | Fixed game received->commit | off | vulkan | 1.831–3.100 | 61.834–63.852 |
| 5120x1440 | Fixed game virtual key->dispatch | off | software | 0.019–0.053 | 63.258–63.259 |
| 5120x1440 | Fixed game virtual key->dispatch | off | vulkan | 0.018–0.049 | 62.608–83.475 |
| 5120x1440 | Fixed game dispatch->received | off | software | 0.027–0.063 | 63.258–63.259 |
| 5120x1440 | Fixed game dispatch->received | off | vulkan | 0.027–0.065 | 62.608–83.475 |
| 5120x1440 | Fixed game received->commit | off | software | 7.737–11.988 | 63.258–63.259 |
| 5120x1440 | Fixed game received->commit | off | vulkan | 7.696–15.817 | 62.608–83.475 |
| 5120x1440 | Fixed game commit->frame | off | software | 4.111–7.342 | 63.258–63.259 |
| 5120x1440 | Fixed game commit->frame | off | vulkan | 3.779–7.303 | 62.608–83.475 |
| 5120x1440 | Fixed game virtual key->flip | off | software | 8.270–16.603 | 63.258–63.259 |
| 5120x1440 | Fixed game virtual key->flip | off | vulkan | 8.274–16.603 | 62.608–83.475 |
| 5120x1440 | Fixed game flip->callback | off | software | 0.030–0.069 | 63.258–63.259 |
| 5120x1440 | Fixed game flip->callback | off | vulkan | 0.027–0.056 | 62.608–83.475 |
| 1920x1080 | Fixed game virtual key->dispatch (cell) | off | software | 0.025–0.049 | 22.838–22.842 |
| 1920x1080 | Fixed game virtual key->dispatch (cell) | off | vulkan | 0.029–0.048 | 49.328–63.646 |
| 1920x1080 | Fixed game dispatch->received (cell) | off | software | 0.031–0.066 | 22.838–22.842 |
| 1920x1080 | Fixed game dispatch->received (cell) | off | vulkan | 0.034–0.066 | 49.328–63.646 |
| 1920x1080 | Fixed game flip->callback (cell) | off | software | 0.031–0.061 | 22.838–22.842 |
| 1920x1080 | Fixed game flip->callback (cell) | off | vulkan | 0.034–0.045 | 49.328–63.646 |
| 5120x1440 | Fixed game virtual key->dispatch (cell) | off | software | 0.019–0.042 | 63.255–63.261 |
| 5120x1440 | Fixed game virtual key->dispatch (cell) | off | vulkan | 0.020–0.041 | 61.145–83.454 |
| 5120x1440 | Fixed game dispatch->received (cell) | off | software | 0.028–0.043 | 63.255–63.261 |
| 5120x1440 | Fixed game dispatch->received (cell) | off | vulkan | 0.028–0.052 | 61.145–83.454 |
| 5120x1440 | Fixed game received->commit (cell) | off | vulkan | 0.028–0.034 | 61.145–83.454 |
| 5120x1440 | Fixed game commit->frame (cell) | off | vulkan | 7.222–7.236 | 61.145–83.454 |
| 5120x1440 | Fixed game frame->flip (cell) | off | vulkan | 0.989–0.990 | 61.145–83.454 |
| 5120x1440 | Fixed game virtual key->flip (cell) | off | vulkan | 8.262–8.265 | 61.145–83.454 |
| 5120x1440 | Fixed game flip->callback (cell) | off | software | 0.030–0.042 | 63.255–63.261 |
| 5120x1440 | Fixed game flip->callback (cell) | off | vulkan | 0.029–0.043 | 61.145–83.454 |
| 1920x1080 | Fixed game virtual key->dispatch (cell) (CPU load) | off | software | 1.087–1.637 | 22.839–22.847 |
| 1920x1080 | Fixed game virtual key->dispatch (cell) (CPU load) | off | vulkan | 1.052–1.567 | 42.956–63.936 |
| 1920x1080 | Fixed game dispatch->received (cell) (CPU load) | off | software | 0.044–1.248 | 22.839–22.847 |
| 1920x1080 | Fixed game dispatch->received (cell) (CPU load) | off | vulkan | 0.044–1.271 | 42.956–63.936 |
| 1920x1080 | Fixed game received->commit (cell) (CPU load) | off | vulkan | 0.016–0.023 | 42.956–63.936 |
| 1920x1080 | Fixed game commit->frame (cell) (CPU load) | off | vulkan | 7.828–8.018 | 42.956–63.936 |
| 1920x1080 | Fixed game frame->flip (cell) (CPU load) | off | vulkan | 0.991–0.992 | 42.956–63.936 |
| 1920x1080 | Fixed game virtual key->flip (cell) (CPU load) | off | vulkan | 8.273–8.276 | 42.956–63.936 |
| 1920x1080 | Fixed game flip->callback (cell) (CPU load) | off | vulkan | 0.614–0.644 | 42.956–63.936 |
| 5120x1440 | Fixed game virtual key->dispatch (cell) (CPU load) | off | software | 0.677–1.569 | 63.256–63.273 |
| 5120x1440 | Fixed game virtual key->dispatch (cell) (CPU load) | off | vulkan | 1.105–1.561 | 76.278–83.431 |
| 5120x1440 | Fixed game dispatch->received (cell) (CPU load) | off | software | 0.041–1.379 | 63.256–63.273 |
| 5120x1440 | Fixed game dispatch->received (cell) (CPU load) | off | vulkan | 0.040–1.068 | 76.278–83.431 |
| 5120x1440 | Fixed game received->commit (cell) (CPU load) | off | software | 0.017–0.027 | 63.256–63.273 |
| 5120x1440 | Fixed game received->commit (cell) (CPU load) | off | vulkan | 0.018–0.026 | 76.278–83.431 |
| 1920x1080 | Client commit/frame | off | software | 1.331–2.819 | 38.485–38.496 |
| 1920x1080 | Client commit/frame | off | vulkan | 2.873–5.997 | 70.637–80.648 |
| 5120x1440 | Client commit/frame | off | software | 6.830–9.678 | 117.324–119.183 |
| 5120x1440 | Client commit/frame | off | vulkan | 12.259–18.950 | 114.886–161.570 |
| 1920x1080 | Client commit/frame | on | software | 4.482–7.751 | 54.818–54.827 |
| 1920x1080 | Client commit/frame | on | vulkan | 3.234–5.897 | 68.005–81.575 |
| 5120x1440 | Client commit/frame | on | software | 17.088–39.771 | 177.271–177.275 |
| 1920x1080 | Client commit/frame (scale 1.5) | off | software | 9.846–14.982 | 42.771–44.503 |
| 1920x1080 | Client commit/frame (scale 1.5) | off | vulkan | 1.607–2.836 | 58.586–71.866 |
| 5120x1440 | Client commit/frame (scale 1.5) | off | vulkan | 2.835–5.347 | 113.738–128.397 |
| 1920x1080 | Float resize | off | software | 14.780–45.349 | 16.888–22.660 |
| 1920x1080 | Float resize | off | vulkan | 19.744–49.047 | 42.834–80.540 |
| 5120x1440 | Float resize | off | software | 55.650–79.971 | 102.433–107.900 |
| 5120x1440 | Float resize | off | vulkan | 60.646–92.594 | 107.073–151.542 |
| 1920x1080 | Float resize | on | software | 16.097–22.172 | 54.231–54.264 |
| 1920x1080 | Float resize | on | vulkan | 16.165–21.843 | 79.754–82.271 |
| 5120x1440 | Float resize | on | software | 66.680–153.982 | 147.516–166.130 |
| 5120x1440 | Float resize | on | vulkan | 66.932–107.368 | 83.955–155.128 |
| 1920x1080 | Game commit->present | off | software | 0.120–0.499 | 21.011–22.704 |
| 1920x1080 | Game commit->present | off | vulkan | 0.164–0.949 | 37.999–55.964 |
| 5120x1440 | Game commit->present | off | software | 0.100–0.253 | 63.090–63.097 |
| 5120x1440 | Game commit->present | off | vulkan | 0.096–0.339 | 66.216–75.297 |

## Settled idle memory

USS sums the private clean, dirty and huge pages. Anonymous RSS is the sum of resident anonymous pages. PSS divides shared pages among processes. [Linux proc documentation](https://docs.kernel.org/filesystems/proc.html).

One detailed map snapshot per output and renderer without a controlled peer.

| Output | Renderer | Samples | PSS MiB | USS MiB | Anonymous RSS MiB | RADV + LLVM PSS MiB |
|---|---|---:|---:|---:|---:|---:|
| 1920x1080 | software | 1 | 20.785 | 20.754 | 16.539 | 0.000 |
| 1920x1080 | vulkan | 1 | 55.073 | 40.633 | 23.535 | 27.619 |
| 5120x1440 | software | 1 | 61.146 | 61.113 | 56.898 | 0.000 |
| 5120x1440 | vulkan | 1 | 88.709 | 67.797 | 63.414 | 21.516 |

The second experiment kept `flow-client dma-gpu (320x240 GPU DMA-BUF, private compositor stopped after presentation, client holds Vulkan device on stdin barrier)` resident.

| Output | Renderer | Samples | PSS MiB | USS MiB | Anonymous RSS MiB | RADV + LLVM PSS MiB |
|---|---|---:|---:|---:|---:|---:|
| 1920x1080 | software | 8 | 20.636 | 20.602 | 16.539 | 0.000 |
| 1920x1080 | vulkan | 8 | 45.274 | 30.354 | 23.494 | 19.156 |
| 5120x1440 | software | 8 | 60.995 | 60.961 | 56.898 | 0.000 |
| 5120x1440 | vulkan | 8 | 85.208 | 70.301 | 63.426 | 19.156 |

| Output | Workload | Effects | Pairs | p50 ms | p99 ms | CPU ms | PSS MiB | Wakeups | Startup ms | GPU ms | Vulkan losses |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| 1920x1080 | Idle | off | 8 | — / — | — / — | 0.000 / 0.000 | 20.641 / 45.317 | 0.000 / 0.000 | 61.829 / 102.449 | — / 0.000 | pss_kib, startup_ns |
| 5120x1440 | Idle | off | 8 | — / — | — / — | 2.189 / 0.000 | 61.000 / 85.252 | 1.000 / 0.000 | 60.616 / 101.500 | — / 0.000 | pss_kib, startup_ns |
