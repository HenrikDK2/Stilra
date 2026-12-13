# Cycle 1 • Latency and frame pacing

At `303c0d169a54aacc85c8de7069f05d0af913042a`, the knowledge base held only the goal. Preflight stopped before area selection. No rounds completed, consecutive failures 0, no timing samples or changes.

## Evidence and open questions

- `scripts/dev/dev just start` failed at line 32 with `nix: command not found`. The shell also lacks just and cargo on PATH. No /dev/dri was present. A headless replay can isolate CPU delay but cannot establish input to first visible frame. Use a provisioned build environment and owner hardware for presentation.
- [Wayland presentation-time protocol](https://github.com/wayland-mirror/wayland-protocols/blob/309f384d8811c424cee01fd91612c0c1b176ae36/stable/presentation-time/presentation-time.xml#L220-L237) ties feedback to a content update. Match an input event to its first visible update on the intended output. Reconcile input and presentation clock domains, separate discarded updates and record timestamp quality flags. Validate estimated visibility against optical timing on hardware.
- [KWin render loop](https://github.com/KDE/kwin/blob/1ffc9ecb3f31ad1a6a7aa8899c7459a3eaaaae24/src/core/renderloop.cpp#L52-L149) estimates composition cost with a safety margin, caps the estimate at two refresh intervals and bounds pending frames. Compare deadline misses against queue depth. Extra buffering can trade fewer misses for higher response latency.

## Ranked hypotheses pending profiling

| Rank | Probe | Impact | Complexity | Confidence |
| --- | --- | --- | --- | --- |
| 1 | Trace focus input waiting behind background dispatch under 100-window load. Bound redundant work only if queue delay dominates. | High | Medium | Medium |
| 2 | Correlate compositor cost prediction errors and pending flips with missed refreshes. Compare a bounded adaptive margin to existing pacing on fixed refresh and VRR separately. | High | High | Low |
| 3 | Attribute repeated deadline recalculation during pointer bursts. Reuse unchanged calculations if expensive while preserving ordering. | Low | Low | Low |

## Resume

Review the latest ledger and academic sources before selecting an area with the lead. Request an exclusive slot. Follow [investigation](../../docs/performance/investigation.md) in release mode for idle, a single foreground focus transition, mixed stress and simultaneous retiles under load. Freeze the workload and input trace. Estimate noise with repeated unchanged pairs. Record mean, P95, P99 and maximum input-to-visible delay and frame intervals, missed refreshes, throughput and resource metrics. Keep headless proxy results separate. Coordinate render-cost attribution with GPU and dispatch costs with CPU. Require independent replay and hardware verification before acceptance.

## Academic evidence

- [Ng et al., UIST 2012](https://doi.org/10.1145/2380116.2380174) varied direct-touch delay on a demonstrator down to about 1 ms. Participants noticed improvements below 10 ms. Measure sub-frame differences even when throughput is unchanged. The study does not establish a desktop acceptance threshold. Keep full-quality rendering throughout.
- [Cattan et al., 2015](https://doi.org/10.1145/2817721.2817747) estimated delay by asking users to calibrate short-term finger-motion prediction until lag disappeared. This measures a perceptual proxy for continuous motion. For discrete focus switches, use timestamped input and the first matching optical change, with no prediction or interpolated events.

These conclusions use the published abstracts. Neither study measures Stilra.
