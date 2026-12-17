# Profile capture

How `stilra-profile` captures are completed. See [profiling](profiling.md).

## Workload

`stop` asks for a one-line description of the workload: a prompt on a terminal, a `zenity` or `kdialog` dialog otherwise. Enter, cancel or 60 s skips it. The hotkey stop asks after saving.

`start --workload TEXT` or `stop --workload TEXT` gives it up front. `STILRA_PROFILE_NO_PROMPT=1` never asks (the bench collector sets it).

The text is stored as `workload` in `capture.json` and `report.txt`, and shown under the title of `report.md`. The prompt runs while the collector finalizes, outside the recorded window.

## Heap sites

Every recording (start, hotkey, `STILRA_PROFILE=1`) samples live heap call sites in the compositor (512 KiB mean interval) and in each component (16 KiB). `STILRA_HEAP_SAMPLE_KIB` overrides; `0` turns it off.

Cost: one thread-local compare per allocation; tables sit in static storage and only touch used pages.

`session.recording.json` is not the heap sampler. It reports the disk-backed whole-session recording.

## Lost events

The compositor ring keeps the newest 128 MiB of events (`STILRA_PROFILE_RING_MIB`, at most 256). When `overwritten_events` in `session.json` is not zero, `stop` warns on stderr and `report.md` notes it. Start the session with `STILRA_PROFILE=1` to spill the whole window to disk instead.
