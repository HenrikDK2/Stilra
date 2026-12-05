# Second desktop API reuse audit, 2026-12-05

Base `a78d0b7e`. Rank uses estimated **total caller lines removed × current independent call sites/workflows**. A handler or workflow counts once even when several formats exercise it. Counts below are inclusive physical source spans, including blanks. After counts estimate formatted replacements in those same spans, excluding the shared implementation. They are migration estimates, not measured net repository savings. Files is a prospective caller and earns no points. No new runtime dependency between packages.

| Rank | Slice | Caller lines before → after | Callers | Score | Start |
|---:|---|---:|---:|---:|---|
| 1 | Directory events | 100 → 22 | 3 | 234 | Now |
| 2 | Scenario watchdog | 56 → 30 | 6 | 156 | Now |
| 3 | Capture dump | 51 → 6 | 3 | 135 | Now |
| 4 | Surface extension claim | 75 → 43 | 4 | 128 | Now |
| 5 | Rectangle operations | 49 → 8 | 3 | 123 | Now |
| 6 | Selectable rows | 52 → 22 | 4 | 120 | Wait |
| 7 | Capture damage scenario | 26 → 2 | 2 | 48 | Now |
| 8 | Private state publication | 27 → 6 | 2 | 42 | Now |
| 9 | SPA region bounds | 28 → 16 | 2 | 24 | Now |

### 1. Observe directory events once

Exclusive writes: `scripts/lib/directory_events.py`, `scripts/flows/session_io.py` (10–38, 41–76), `scripts/bench/share_real_sandbox.py` (80–114). Each reader sets up inotify and decodes padded names. Extract a Python context manager into the shared script library. Caller chooses mask and matches names as bytes. Register immediately, including for the iterator returned by recorded_frames. Close the fd on add-watch failure, early iterator close and exceptions. Preserve every event in a batch across yields. A benchmark timeout uses one absolute deadline even if unrelated files arrive.

```python
with DirectoryEvents(path.parent, MOVED_TO) as events:
    signal.pidfd_send_signal(pidfd, signal.SIGUSR1)
    for name in events.names():
        if name == os.fsencode(path.name):
            return path.read_bytes()
```

Flow frame dumps need rename, screenshot sandbox needs create. Watch before trigger in both. One blocking fd, existing buffers only, no compositor work.

### 2. Bound a benchmark scenario

Exclusive writes: new `scripts/bench/bench_deadline.py` and `bench-{capture,effects,hdr-surfaces,output-color,panel,panel-blur}` there. Measured 19, 4, 4, 12, 4, 4 lines respectively matching alarm calls, SIGALRM installation and timeout/stalled declarations, plus handler bodies and adjacent separators (56-line estimated envelope). Group each existing bounded scenario, retaining its seconds, exception and message. A context manager installs once per outer scope and cancels in finally. Treat the process-global alarm as single owner. Preserve any outer budget across nested work or forbid nesting before arming. Leave the competitors worker's process-kill deadline separate.

```python
for size in sizes:
    for mode in modes:
        with scenario_deadline(SCENARIO_ALARM_SECONDS, label=mode):
            samples = measure(size, mode)
        report(samples)
```

Runs on the Python driver main thread outside measured work. No timer thread, polling or periodic wake. Check timeout exit and cleanup with a private blocked child.

### 3. Publish raw capture fixtures

Exclusive writes: `libs/support/test/src/{lib,capture_dump}.rs`, its manifest if needed, and `packages/compositor/wm/wm/tests/support/{capture_client.rs:235–248,capture_cursor_client.rs:135–142,screencopy_client.rs:249–277}`. Expose a test-only borrowed-file writer with explicit disk representation. Keep fixture encoding independent of production frame conversion so channel-order regressions remain detectable. RGB10 stores three little-endian u16 samples, raw cursor preserves all bytes. Validate lengths and frame dimension multiplication; publish by rename after a complete offset-zero read. Reuse os atomic writer without sync for disposable fixtures. Parent keeps fd ownership.

```rust
let encoding = match hdr {
    true => DumpFormat::Rgb10Le,
    false => DumpFormat::Rgb8,
};
CaptureDump::new(file, byte_len).write(out, encoding)?;
```

No release timing change or new work in wm. A bounded reusable row buffer can replace two frame-sized vectors. Verify exact bytes, file arrival and short-read failure.

### 4. Declare one surface extension per manager

Exclusive writes under `packages/compositor/wm/wm/src/handlers/`: `mod.rs` and manager dispatch invocations in `alpha_modifier.rs:71–88`, `content_type.rs:65–82`, `background_effect.rs:16–33`, `tearing_control.rs:36–55` (74 lines plus separator). Extend the existing wm dispatch macros with one narrow manager declaration. A claim closure mutates the field and returns success. The macro initializes the child with its surface first, looks up the surface, and posts the protocol-specific duplicate error only on a failed claim. Missing surface preserves current init behavior. Child requests, blur capabilities, enum validation, destroy/reset and cached subsurface commits stay explicit.

```rust
surface_extension!(
    manager::WpContentTypeManagerV1, GetSurfaceContentType,
    |surface| surface.content_type.claim(),
    manager::Error::AlreadyConstructed,
    "surface already has a content type object",
);
```

Use a private wm macro: its lookup needs wm State and generated Dispatch types. Portal is a client. No per-surface record, second lookup, heap allocation or change to commit/teardown ordering. Exercise duplicate creation, destruction and recreation before parent commit.

### 5. Use existing compositor rectangle operations

Exclusive writes: `packages/compositor/wm/wm/src/{effects/region.rs:44–76,capture/damage.rs:96–103,render/animated.rs:258–265}` and direct users of the removed render helper. Existing `wm-core/src/layout/rect.rs::{Rect::subtract,Rect::union}` already covers these callers. Subtract returns at most four ordered pieces in inline storage. The two local unions add signed edges directly. Core saturates edges and ignores empty operands. Check whether each caller uses an empty rect as an origin sentinel before replacing it. Keep a local adapter where old empty behavior is observable.

```rust
let old = std::mem::take(&mut self.0);
for rect in old {
    for piece in rect.subtract(cut) {
        self.add(piece);
    }
}
```

No new public API or crate. Preserve destination vector capacity policy, overdraw and exact exclusion coverage. Exercise disjoint, fully covered, adjacent and extreme coordinates. Core rects have signed extents; SPA metadata belongs to slice 9.

### 6. Traverse selectable rows independently of key bindings

Exclusive writes: `libs/toolkit/ui/src/interact.rs`, `packages/shell/panel/panel/src/{app_menu.rs:152–163,details.rs:104–112,drawer/tiles.rs:62–84}` and `packages/shell/osd/osd/src/power/menu.rs:127–134`. Add a pure traversal function alongside Focus. Accept sorted eligible indices as a borrowed double-ended iterator, optional current index, direction and boundary policy. Return None if empty. Preserve drawer's first row on initial backward traversal, asymmetric wrapping, menu's disabled rows and OSD's repeat handling. Caller owns focus and invalidation. Files can use this for list selection without a new list widget.

```rust
let eligible = self.slots();
let next = interact::step_row(
    eligible, current, Direction::Forward, Edge::Wrap,
);
let change = focus.set(next);
```

No collected Vec, paint work or new wake. Wait for reuse-wave-2's OSD menu adapter; recount surviving duplication before landing. Keep grid row/column movement separate.

### 7. Assert the shared first two capture frames

Exclusive writes: `scripts/flows/{capture_flow.py:59–71,screencopy_flow.py:26–38}`. Put a callable helper beside the existing background fixture, with the capture factory supplied by each protocol. It checks full-frame damage, pixel equality, then one patched rectangle and an interior sample. Return the same live client so the caller still tests image-copy idle versus screencopy's unconditional plain copy. Preserve the setup order (background before client) and existing trace assertions.

```python
with session() as s:
    capture = assert_damage_pair(s, lambda: Screencopy(s, mode))
    capture.request("c")
    rects, pixels = capture.frame()
    assert rects == "" and pixels == s.pixels()
```

Only the test runner reads full frames. No extra capture, trace wait or sleep. Slice 3 changes the producer independently.

### 8. Publish private state through os

Exclusive writes: `libs/platform/os/src/atomic.rs`, `packages/portals/wm/wm-portal/src/grants/file.rs:28–35,111–129`, portal manifest if needed. Grants and shortcuts already share these local helpers. New evidence for migration: the portal uses a fixed .tmp path, while AtomicWrite reserves unique sibling files. Its current mode builder only sets creation permissions and finish copies existing destination permissions. Add a private-file constructor enforcing 0600 even over a permissive old destination. Preserve fsync and rename; concurrent complete writers still have last-writer-wins semantics. Use existing xdg::state_home after checking empty HOME fallback. Keep text formats, retention and logging in portal.

```rust
let Some(root) = xdg::state_home() else {
    return Ok(());
};
let path = root.join("stilra").join("share-grants");
AtomicWrite::private(path).write(text.as_bytes())?;
```

No periodic writes. Keep existing sync points on save only. Verify permissions, independent temporary names, old file on failure and no temporary left behind.

### 9. Give SPA regions one overflow-safe union

Exclusive writes: `libs/protocol/pipewire/src/meta.rs:127–142` and `packages/portals/wm/wm-portal/src/stream/damage.rs:60–72` (28 function lines excluding the doc comment). Promote the existing i64 intermediate and saturating extent conversion to Region::union. Portal currently narrows u32 widths to i32 before addition. Both consumers already use the identical Region type. Keep online collapse at rectangle 17 and writer collapse at actual metadata capacity independent.

```rust
let bounds = self.rects.iter()
    .copied()
    .fold(rect, Region::union);
self.rects[0] = bounds;
self.count = 1;
```

No allocation or extra traversal; unchanged frames do no work. Preserve empty filtering, end markers and partial metadata capacity. Test large negative origins and maximal unsigned widths at the metadata boundary.

### Lower-return paths examined

- Process launch already has `stilra_desktop::{Launch,Children}`. The companion reaper receives socket and signal state for restart; the portal reaper schedules its own timer, and Xwayland also tears down compositor state. Keep those transitions with their owners. Rust path watchers already have `stilra_sys::inotify::{Watch,DirectoryWatch}`; slice 1 removes Python wire decoding in the drivers.
- The drawer evaluates a cubic ease-out directly in `drawer/expand.rs:52`. The compositor solves configured Bézier control points in `wm-core/src/config/animations.rs:59–133`. Moving that solver to replace a single scalar expression has no positive caller-line return. Choice, toggle, password, slider and button already draw focus rings through Painter; selection traversal in slice 6 is the missing layer.
- Server serials represent different capabilities. Compare dnd_grab::drag_grab (seat/origin proof), state/size_sync.rs (configure/ack), and session_lock.rs (lock configure). Sharing an integer generator buys little; authorization and queue lifetime must remain visible. Clipboard data-control already has a manager macro and ControlSource/ControlDevice. Pool release in handlers/share/pool.rs handles stale allocation replies and replacement; generic Drop lacks poll and job ownership.
- Config section parsing already centralizes headers, uniqueness, diagnostics and close order in wm-core/config/parser.rs. Animation motion and idle stages have different validation and fallback. wm trace.rs buffers typed events until write, and handlers/protocol_trace.rs formats protocol payloads. Application stderr lacks the ring's retention and disabled-event cost contract.
- CLI parsing in lock/main.rs selects watch mode, while wm-bench/main.rs passes through driver arguments. A common error enum would erase actionable daemon/driver context. OSD instance.rs forwards commands; xwayland.rs reserves a display with two sockets and lock ownership. No second matching acquisition or stale-file contract found. Portal ensure.rs drives readiness across bus ownership changes; a process wrapper alone cannot decide restart. OS signal and fd primitives stay in sys.
- Tooltip arming in panel/app_tip.rs, password input in lock, and portal region interaction have different focus/dismiss rules. Revisit text editing when Files has a second implemented plain-text field. Drawer expansion retargets a height; sharing its timer with a stream frame deadline would alter wake ownership. No new theme, scroll container or animation runtime justified.
- Rust harness.rs already supplies connect, shm_file, file_buffer and solid_buffer. Keep fake service method replies and protocol-specific trace order in the existing fixtures. bench-panel uses nearest-rank percentiles, bench-planes selects floor(fraction × count); combining them changes historical numbers at exact ranks.

### Merge and measurement

Merge in rank order, skipping 6 until wave 2 lands. Each numbered write set has one owner; ranks express priority, not dependencies. Both test capture slices can start separately. Queue any shared manifest/format-list registrations through the lead. Actual net savings must subtract shared code and imports; discard an adapter if it only relocates repetition.

Use `nix develop -c just flow capture-shm screencopy-shm` for the capture pipeline, then `nix develop -c just check`. Compare warmed `nix develop -c just bench quick` before/after for runtime slices. Probe region add/collapse and fragmented effects damage at 1920×1080 and 5120×1440. Target zero extra frame copies, retained buffers, idle wakes and per-commit allocations; added compositor work below 10 µs (0.12% of 8.33 ms) at both sizes. These are acceptance targets; no runtime changes or comparative timings in this audit.
