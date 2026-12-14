# Work counters

The profiler's `report.json` groups observed work under `work_costs`, with counts, totals and peaks. Use these counters to identify where to investigate, alongside timings and resource samples.

## Scene and client pixels

Rendering counters describe damage, painted areas, uploads and scaling. Areas can overlap; pixel counts do not directly measure GPU time or prove that work can be removed.

## Readback and capture

Readback counters distinguish requested work, transfer stages and completed payloads. A planned transfer does not prove device completion. Host timings can include waiting.

## Storage, services and startup

Storage observations show retained buffers at recorded transitions. Repeated observations are not additive and do not establish a leak or process PSS. Startup markers describe the compositor's progress; they do not prove that every companion app is ready.

## Input timing

Input response measurements need a source timestamp, a matching surface update and presentation feedback. Missing clocks remain unknown, and headless rendering is separate from physical presentation.

See the [trace contract](trace-contract.md), [profiler guide](profiler.md) and [known limitations](limitations.md) when interpreting a capture.
