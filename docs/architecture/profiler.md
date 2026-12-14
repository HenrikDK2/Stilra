# Profiler

Use `stilra-profile` to record desktop activity and investigate slow frames, CPU use and memory. For a general bug report, start with [`stilra report`](../cli.md).

## Record

```sh
stilra-profile record 30s
```

For manual control, use `stilra-profile start`, `stilra-profile status` and `stilra-profile stop`. Add `--perf` to `record` or `start` when you need stack samples.

The default **Mod+Shift+F12** shortcut records 30 seconds; press it again to save early. With `STILRA_PROFILE=1`, it saves the ongoing session recording instead.

## Results

Captures live in `~/.local/state/stilra/profiles/` (or `$XDG_STATE_HOME/stilra/profiles/`). The save command prints the report ZIP path. Review captures before sharing: they can contain app names, window titles and paths.

Start with `report.md`; `report.json` contains structured results and `trace.json` opens in [Perfetto](https://ui.perfetto.dev). Rebuild reports with `stilra-profile report DIR_OR_ZIP`.

## CPU and wakeups

Process CPU is expressed as a percentage of one core. Elapsed spans can include waiting and are not scheduler CPU time. Missing samples and unavailable sources stay unknown. See the [measurement limits](limitations.md#elapsed-spans-and-cpu-attribution).

## Report fields

Reports summarize frames, commits, wakeups and memory. Read their coverage notes before drawing conclusions; logical allocation sizes, PSS and GPU memory are separate measurements.

For report development, see [diagnosis rules](profiler-diagnosis.md), [trace formats](trace-contract.md), [service evidence](trace-resources.md), [work counters](trace-work.md) and [benchmark weights](benchmark-weights.md).
