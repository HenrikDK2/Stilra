# wm Phase 1 quick check · 2026-12-04 · 6ed332bc

**SOFTWARE TIMING PROXIES exclude keyboard hardware, the kernel input path, scanout and panel response.**

AMD Ryzen 7 5800X3D 8-Core Processor · 8 physical cores · 16 available logical CPUs · 24520112 kB RAM  
Linux 7.3.7-cachyos-lto · governor performance · headless software renderer, 800×600 · refresh N/A  
46ad7e6e0279b4f1149830807bd367b913512d61 (uncommitted) · rustc 1.100.1 (20ddd0171 2026-11-25)

## Latency

Nearest-rank percentiles. All times in µs. Four warm-up iterations. Keyboard enter/leave events pace injections. Load adds two CPU spin workers and one immutable 320×240 XRGB8888 shm surface damaged in full on each frame callback. No disk writer. Launch uses foot with an idle cat child. Intervals end before cleanup shortcuts.

| Run | Metric | n | min | p50 | p95 | p99 | max |
| --- | --- | --- | --- | --- | --- | --- | --- |
| focus idle 1 | dispatch | 12 | 0.730 | 0.740 | 0.800 | 0.800 | 0.800 |
| focus idle 1 | send_frame | 12 | 20.900 | 21.290 | 21.420 | 21.420 | 21.420 |
| focus idle 1 | key_frame | 12 | 13.881 | 14.060 | 14.230 | 14.230 | 14.230 |
| focus idle 2 | dispatch | 12 | 0.620 | 0.660 | 2.150 | 2.150 | 2.150 |
| focus idle 2 | send_frame | 12 | 17.671 | 18.380 | 26.890 | 26.890 | 26.890 |
| focus idle 2 | key_frame | 12 | 11.691 | 11.770 | 18.400 | 18.400 | 18.400 |
| focus idle 3 | dispatch | 12 | 0.590 | 0.620 | 0.660 | 0.660 | 0.660 |
| focus idle 3 | send_frame | 12 | 16.810 | 17.000 | 18.720 | 18.720 | 18.720 |
| focus idle 3 | key_frame | 12 | 10.980 | 11.160 | 11.310 | 11.310 | 11.310 |
| launch idle 1 | dispatch | 4 | 493.098 | 536.089 | 570.119 | 570.119 | 570.119 |
| launch idle 1 | send_frame | 4 | 29316.236 | 29751.172 | 29960.037 | 29960.037 | 29960.037 |
| launch idle 1 | key_spawn | 4 | 492.008 | 534.719 | 569.019 | 569.019 | 569.019 |
| launch idle 1 | spawn_map | 4 | 27519.935 | 27919.603 | 28178.186 | 28178.186 | 28178.186 |
| launch idle 1 | map_frame | 4 | 1171.649 | 1242.041 | 1280.812 | 1280.812 | 1280.812 |
| focus load 1 | dispatch | 12 | 0.860 | 1.560 | 1.770 | 1.770 | 1.770 |
| focus load 1 | send_frame | 12 | 117.032 | 182.673 | 201.014 | 201.014 | 201.014 |
| focus load 1 | key_frame | 12 | 26.110 | 44.140 | 46.741 | 46.741 | 46.741 |
| launch load 1 | dispatch | 4 | 420.337 | 476.467 | 512.639 | 512.639 | 512.639 |
| launch load 1 | send_frame | 4 | 29165.654 | 29454.019 | 34573.004 | 34573.004 | 34573.004 |
| launch load 1 | key_spawn | 4 | 417.887 | 474.457 | 511.909 | 511.909 | 511.909 |
| launch load 1 | spawn_map | 4 | 27543.287 | 27856.963 | 32874.266 | 32874.266 | 32874.266 |
| launch load 1 | map_frame | 4 | 1032.237 | 1038.277 | 1096.138 | 1096.138 | 1096.138 |

All requested iterations joined. Zero timeouts, missing events or malformed trace lines.

## Back-to-back idle focus noise

Spread across three runs for send to frame, relative to the smallest run estimate.

| Rank | Run 1 µs | Run 2 µs | Run 3 µs | Range µs | Range % |
| --- | --- | --- | --- | --- | --- |
| p50 | 21.290 | 18.380 | 17.000 | 4.290 | 25.2% |
| p95 | 21.420 | 26.890 | 18.720 | 8.170 | 43.6% |
| p99 | 21.420 | 26.890 | 18.720 | 8.170 | 43.6% |

## Resources

Startup (20 fresh processes, warm filesystem cache allowed): first 2.059 ms, median 1.983 ms. Parent connects upon receiving the compositor readiness line.

RSS/PSS are endpoint snapshots. CPU is summed user and system ticks converted to ms. Context switches approximate wakeups. I/O counts kernel-attributed storage bytes, with N/A for inaccessible counters. Bench clients include the measurement driver. Foot includes its child.

| Window | Process | CPU ms | Voluntary | Involuntary | RSS KiB | PSS KiB | Read B | Write B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| idle 30.00s | wm | 0.0 | 1 | 0 | 9204 | 6325 | 0 | 0 |
| idle 30.00s | foot+child (286491) | 0.0 | 5 | 0 | 30260 | 14108 | 0 | 0 |
| idle 30.00s | bench clients | 10.0 | 1 | 0 | 25144 | 14849 | 0 | 0 |
| active 0.06s | wm | 60.0 | 512 | 8 | 9376 | 6944 | 0 | 0 |
| active 0.06s | foot+child (286491) | 0.0 | 1 | 0 | 29368 | 13662 | 0 | 0 |
| active 0.06s | bench clients | 130.0 | 526 | 7 | 32424 | 15457 | 0 | 0 |

| Release artifact | Bytes |
| --- | --- |
| wm | 1106704 |
| wm-bench | 634384 |

[Machine-readable results and measured binary hashes](2026-12-04-6ed332bc-quick.json)
