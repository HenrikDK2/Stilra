# 0005: Worker lanes in the files process

2026-12-04, accepted (lead, owner-approved design: `docs/design/files/README.md`). Behavior: `docs/behavior.md` `## Files`.

## Decision

- `files` is its own process; its threads never share memory with wm. ADR 0002 (compositor pixel pool) does not apply.
- Main thread: one epoll loop owns the model, Wayland, inotify, mountinfo, D-Bus, signals and timers. Its only file I/O: config (start and change), fonts at start, procfs mountinfo. Everything else, including the archiver `PATH` lookup, runs on a lane.
- Two plain `std::thread` lanes, started at launch:
  - loader: listing, stat batches, statvfs, thumbnails, MIME/apps, property sums, archiver lookup;
  - operations: copy, move, trash, delete, fsync, and the archiver child (extract, compress).
- Slow filesystem: a loader job blocked > 300 ms on one filesystem moves that filesystem's pending jobs to an extra lane; at most 2 extra (4 lanes total); an extra lane exits when drained.
- Lanes block on a futex-backed channel while idle (0 wakeups); results return through a bounded queue plus one completion eventfd watched by the main loop.
- Pixel work on a lane runs single-threaded: `stilra-image` calls pass worker count 1.

## Why

A slow disk, network mount or long copy must never delay a frame or a listing of another filesystem. Separate lanes isolate those waits; the cap keeps memory and idle cost bounded.

## Consequences

- Threads come from `std`; any new sync primitive with unsafe lives in `libs/platform/sys`.
- Benches report idle wakeups and CPU per lane; lanes must not raise idle wakeups above 0.
