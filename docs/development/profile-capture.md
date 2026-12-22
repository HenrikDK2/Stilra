# Profile capture

What a finished `stilra-profile` capture holds and how to control it. See [profiling](profiling.md).

## Workload

`stop` asks for a one-line description of the workload: a prompt on a terminal, a `zenity` or `kdialog` dialog otherwise. Enter, cancel or 60 s skips it. The hotkey stop asks after saving.

`start --workload TEXT` or `stop --workload TEXT` gives it up front. `STILRA_PROFILE_NO_PROMPT=1` never asks (the bench collector sets it).

The text is stored as `workload` in `capture.json` and `report.txt`, and shown under the title of `report.md`. The prompt runs while the collector finalizes, outside the recorded window.

## Heap sites

Every recording (start, hotkey, `STILRA_PROFILE=1`) samples live heap call sites in the compositor (512 KiB mean interval) and in each component (16 KiB). `STILRA_HEAP_SAMPLE_KIB` overrides; `0` turns it off.

Cost: one thread-local compare per allocation; tables sit in static storage and only touch used pages.

`session.recording.json` is not the heap sampler. It reports the disk-backed recording; `{"enabled":false}` there means the events stayed in RAM.

## Lost events

Every capture starts with `profile::start_with(Settings)`: heap sites on, and (switch `profile-capture-spill`) full lanes spilled to disk. The compositor then holds about 4 MiB of events, keeps the whole window in `session-segments/` and decodes the newest 1.3 M into `wm.trace.json`. Dump before stopping: a stop frees the segments.

Without spill the ring keeps the newest 64 MiB (`STILRA_PROFILE_RING_MIB`, at most 256). When events were lost, the hotkey notice warns, `stop` warns on stderr and `report.md` notes `overwritten_events`. `STILRA_PROFILE=1` spills the whole session.

## Symbols

Split debug info is found by build id in `STILRA_DEBUG_DIRS` and `NIX_DEBUG_INFO_DIRS`. A capture from another machine has no mapped files: `STILRA_SYMBOL_MODULES=DIR[:DIR]` supplies same-named binaries built from the commit in `capture.json`. One is used only when at least 98% of the sampled return addresses sit after call instructions in it (a differing build is rejected and noted under problems).

## Full data

`report.json` and `scores.json` keep every entry, with no top-N or share cutoff. `report.md` shows the top rows of each table and says how many more `report.json` holds.

`perf script` output is read up to 64 MiB. Past that, `stacks.md` marks the source partial and says from when on stacks are missing.
