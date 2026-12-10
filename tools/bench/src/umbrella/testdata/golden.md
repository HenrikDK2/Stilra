T

**SOFTWARE TIMING PROXIES exclude keyboard hardware, the kernel input path, scanout and panel response.**

M

## Latency

Nearest-rank percentiles. All times in µs. Four warm-up iterations. Keyboard enter/leave events pace injections. Load adds two CPU spin workers and one scrolling photo-like XRGB8888 shm surface damaged in full on each frame callback. No disk writer. Launch uses foot printing a seeded corpus. Intervals end before cleanup shortcuts.

| Run | Metric | n | min | p50 | p95 | p99 | max |
| --- | --- | --- | --- | --- | --- | --- | --- |
| focus idle 1 | send_frame | 1000 | 51.234 | 120.456 | 180.000 | 250.999 | 910.000 |
| focus idle 1 | send_enter | 1000 | 1.000 | 2.000 | 3.000 | 4.000 | 5.000 |
| focus idle 2 | send_frame | 1000 | 50.234 | 118.456 | 190.000 | 240.999 | 880.000 |
| focus idle 3 | send_frame | 1000 | 52.234 | 125.456 | 175.000 | 260.999 | 990.000 |
| terminal output launch idle 1 | send_frame | 100 | 8000.000 | 9123.456 | 12000.000 | 15000.000 | 16000.001 |
| drag 5120x1440 #1 | send_frame | 1000 | 0.100 | 2.500 | 7.778 | 9.999 | 12.345 |

All requested iterations joined. Zero timeouts, missing events or malformed trace lines.

## Back-to-back idle focus noise

Spread across three runs for send to frame, relative to the smallest run estimate.

| Rank | Run 1 µs | Run 2 µs | Run 3 µs | Range µs | Range % |
| --- | --- | --- | --- | --- | --- |
| p50 | 120.456 | 118.456 | 125.456 | 7.000 | 5.9% |
| p95 | 180.000 | 190.000 | 175.000 | 15.000 | 8.6% |
| p99 | 250.999 | 240.999 | 260.999 | 20.000 | 8.3% |

terminal output launch idle 1 compositor CPU per motion: 4.322 µs.

drag 5120x1440 #1 compositor CPU per motion: 12.000 µs.

## Resources

Startup (20 fresh processes, warm filesystem cache allowed): first 234.568 ms, median 123.457 ms. Parent connects upon receiving the compositor readiness line.

RSS/PSS are endpoint snapshots. CPU is summed user and system ticks converted to ms. Context switches approximate wakeups. I/O counts kernel-attributed storage bytes, with N/A for inaccessible counters. Bench clients include the measurement driver. Foot includes its child.

| Window | Process | CPU ms | Voluntary | Involuntary | RSS KiB | PSS KiB | Read B | Write B |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| idle 5.01s | wm | 70.0 | 120 | 3 | 45678 | 40000 | 0 | 4096 |
| idle 5.01s | wm-bench clients | 0.0 | 12 | 0 | 9000 | N/A | N/A | N/A |
| active 2.00s | wm | 1230.0 | 2400 | 33 | 50000 | 45000 | 100 | 200 |

| Release artifact | Bytes |
| --- | --- |
| wm | 12345678 |
| wm-bench | 987654 |
| wallpaper | 5 |

## Fixed effects (75% opacity, blur 24, 20% frost)

Compositor frame costs in ms. Cold max is the largest of the first five qualifying frames.

| Operation | Output | Run | Frames | p50 | p95 | p99 | Cold max |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Effects redraw | 1920x1080 | 1 | 507 | 3.457 | 4.568 | 5.679 | 12.346 |
| Effects wallpaper fade | 5120x1440 | 3 | 100 | 13.457 | 14.568 | 15.679 | 22.346 |
