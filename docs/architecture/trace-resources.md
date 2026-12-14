# Services and resources

Profiler reports connect desktop actions with service activity and sampled resource use. This complements the [core trace format](trace-contract.md).

| Evidence | What it helps explain |
| --- | --- |
| Service spans | File loading, wallpaper preparation, authentication, screenshots and screen sharing |
| Process samples | CPU, scheduling delays, wakeups and memory over time |
| Memory snapshots | Retained allocations and their recorded owners |

Start with the generated report. For field definitions, use the [service join implementation](../../packages/wm/stilra-profile/src/services/join.rs), [resource summary](../../packages/wm/stilra-profile/src/resources/summary.rs) and [memory analysis](../../packages/wm/stilra-profile/src/memory/mod.rs).

Connections between events require matching identities and reliable clocks. A frame delivered to PipeWire does not establish when another app used it. Missing measurements stay unknown; overlapping energy or GPU counters should not be added as independent totals.

## Legacy event stream

`wm --trace FILE` writes a simple event log on exit. Each line contains a monotonic timestamp, event name and argument. It covers actions such as window focus, configuration reloads, rendering and capture.

These events help explain ordering. They do not measure keyboard hardware, display scanout or panel response time. Use the [profiler](profiler.md) for reports and coverage information.
