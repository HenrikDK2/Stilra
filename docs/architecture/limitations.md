# Known limitations

Stilra is early software. Live KMS supports one connected display; physical multi-monitor support is not ready. HDR, direct scanout and other display paths still need [hardware verification](../testing/hardware-test.md).

## Elapsed spans and CPU attribution

Some profiler fields labelled CPU are calculated from elapsed spans. They can include blocking and time spent waiting to run, so they may exceed measured process CPU. Use the process samples alongside the report; see [time attribution](profiler-diagnosis.md#time-attribution).

## Measurement limits

Headless and software-rendering tests do not establish physical display latency or hardware GPU behavior. Missing input clocks, presentation feedback or samples leave gaps in the evidence. Memory ownership estimates, process PSS and GPU allocations describe different things and should be compared carefully.

## Reporting a problem

Reproduce the issue on the current revision, then include your hardware, steps and a reviewed diagnostic report. Earlier captures and fixes do not establish the behavior of the current code. See [diagnostics](../behavior/behavior-diagnostics.md) for collecting a report.
