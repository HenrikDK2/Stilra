# wm Phase 1 quick check · 2026-12-04 · 6ed332bc

**SOFTWARE TIMING PROXIES exclude keyboard hardware, the kernel input path, scanout and panel response.**

AMD Ryzen 7 5800X3D 8-Core Processor · 8 physical cores · 16 available logical CPUs · 24520112 kB RAM  
Linux 7.3.7-cachyos-lto · governor performance · headless software renderer, 800×600 · refresh N/A  
6c890271f83eb46909f5f2a9e95799dd1f77fc35 (uncommitted) · rustc 1.100.1 (20ddd0171 2026-11-25)

## Latency

Nearest-rank percentiles. All times in µs. Four warm-up iterations. Keyboard enter/leave events pace injections. Load adds two CPU spin workers and one immutable 320×240 XRGB8888 shm surface damaged in full on each frame callback. No disk writer. Launch uses foot with an idle cat child. Intervals end before cleanup shortcuts.

| Run | Metric | n | min | p50 | p95 | p99 | max |
| --- | --- | --- | --- | --- | --- | --- | --- |
| focus idle 1 | dispatch | 12 | 0.820 | 0.850 | 0.880 | 0.880 | 0.880 |
| focus idle 1 | send_frame | 12 | 17.440 | 17.640 | 18.120 | 18.120 | 18.120 |
| focus idle 1 | key_frame | 12 | 11.430 | 11.570 | 11.860 | 11.860 | 11.860 |
| focus idle 2 | dispatch | 12 | 1.010 | 1.040 | 1.110 | 1.110 | 1.110 |
| focus idle 2 | send_frame | 12 | 17.570 | 21.100 | 22.520 | 22.520 | 22.520 |
| focus idle 2 | key_frame | 12 | 11.400 | 13.720 | 13.770 | 13.770 | 13.770 |
| focus idle 3 | dispatch | 12 | 0.860 | 0.930 | 1.190 | 1.190 | 1.190 |
| focus idle 3 | send_frame | 12 | 17.000 | 17.190 | 20.931 | 20.931 | 20.931 |
| focus idle 3 | key_frame | 12 | 11.130 | 11.240 | 14.011 | 14.011 | 14.011 |
| launch idle 1 | dispatch | 4 | 484.377 | 553.428 | 642.560 | 642.560 | 642.560 |
| launch idle 1 | send_frame | 4 | 29823.149 | 29902.059 | 30526.188 | 30526.188 | 30526.188 |
| launch idle 1 | key_spawn | 4 | 483.337 | 552.148 | 641.500 | 641.500 | 641.500 |
| launch idle 1 | spawn_map | 4 | 27939.201 | 28135.565 | 28830.914 | 28830.914 | 28830.914 |
| launch idle 1 | map_frame | 4 | 1173.786 | 1193.657 | 1305.829 | 1305.829 | 1305.829 |
| focus load 1 | dispatch | 12 | 1.040 | 1.190 | 3.230 | 3.230 | 3.230 |
| focus load 1 | send_frame | 12 | 111.792 | 114.511 | 174.373 | 174.373 | 174.373 |
| focus load 1 | key_frame | 12 | 26.240 | 26.770 | 42.591 | 42.591 | 42.591 |
| launch load 1 | dispatch | 4 | 474.186 | 496.677 | 512.027 | 512.027 | 512.027 |
| launch load 1 | send_frame | 4 | 29812.971 | 30574.552 | 31946.821 | 31946.821 | 31946.821 |
| launch load 1 | key_spawn | 4 | 473.266 | 494.267 | 511.307 | 511.307 | 511.307 |
| launch load 1 | spawn_map | 4 | 28170.569 | 28930.509 | 30129.356 | 30129.356 | 30129.356 |
| launch load 1 | map_frame | 4 | 1036.554 | 1047.854 | 1211.877 | 1211.877 | 1211.877 |

All requested iterations joined. Zero timeouts, missing events or malformed trace lines.

## Back-to-back idle focus noise

Spread across three runs for send to frame, relative to the smallest run estimate.

| Rank | Run 1 µs | Run 2 µs | Run 3 µs | Range µs | Range % |
| --- | --- | --- | --- | --- | --- |
| p50 | 17.640 | 21.100 | 17.190 | 3.910 | 22.7% |
| p95 | 18.120 | 22.520 | 20.931 | 4.400 | 24.3% |
| p99 | 18.120 | 22.520 | 20.931 | 4.400 | 24.3% |

## Resources

Startup (20 fresh processes, warm filesystem cache allowed): first 1.978 ms, median 1.932 ms. Parent connects upon receiving the compositor readiness line.

RSS/PSS are endpoint snapshots. CPU is summed user and system ticks converted to ms. Context switches approximate wakeups. I/O counts kernel-attributed storage bytes, with N/A for inaccessible counters. Bench clients include the measurement driver. Foot includes its child.

| Window | Process | CPU ms | Voluntary | Involuntary | RSS KiB | PSS KiB | Read B | Write B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| idle 30.00s | wm | 0.0 | 1 | 0 | 9176 | 6297 | 0 | 0 |
| idle 30.00s | foot+child (284445) | 0.0 | 11 | 1 | 30228 | 14130 | 0 | 0 |
| idle 30.00s | bench clients | 0.0 | 1 | 0 | 25144 | 14848 | 0 | 0 |
| active 0.06s | wm | 60.0 | 512 | 10 | 9344 | 6912 | 0 | 0 |
| active 0.06s | foot+child (284445) | 0.0 | 1 | 0 | 29352 | 13701 | 0 | 0 |
| active 0.06s | bench clients | 120.0 | 527 | 27 | 32424 | 15455 | 0 | 0 |

| Release artifact | Bytes |
| --- | --- |
| wm | 1066720 |
| wm-bench | 634384 |

[Machine-readable results and measured binary hashes](2026-12-04-6ed332bc-quick.json)
