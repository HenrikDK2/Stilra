# Trace contract

For component logs and crash reports, see [Diagnostics](behavior.md#diagnostics).

## Profiler evidence v1

Each producer or offline analyzer owns a separate `<source>.evidence.json` in the capture directory. The JSON object contains `schema_version: 1`, `capture_id` (opaque capture identifier), `boot_id` (Linux boot UUID), `clock_domain: "linux-clock-monotonic"`, `source` (stable producer or analyzer name), `coverage` (map keyed by capability), and `records` (array). Offline analyzers copy the capture and clock identity from their inputs and write their own sidecars. Chrome exports remain visualization artifacts.

| Record field | Meaning |
| --- | --- |
| `kind` | Stable record name. Kind-specific fields live in `args`. |
| `timestamp_ns`, `duration_ns` | Integer monotonic start and optional interval length, in nanoseconds. |
| `uncertainty_ns` | Conservative absolute error bound for each endpoint. Zero denotes a native clock reading. Missing means unknown. |
| `pid`, `process_start_ticks` | Linux PID in the collector namespace and field 22 of `/proc/PID/stat` in clock ticks. Both required for process joins. |
| `tid`, `thread_start_ticks` | Linux TID and optional field 22 of `/proc/PID/task/TID/stat`. Use both for joins across thread lifetimes. |
| `output_id`, `frame_id`, `input_id` | Compositor output generation, frame sequence within that output, input sequence within the compositor generation. |
| `submit_id`, `allocation_id` | Submit or allocation lifetime sequence within the owning process generation. |

Correlation IDs are unsigned 64-bit integers. Within their scope they must never be reused during a capture. Cross-process records carry the original owner's keys and name its process generation in `args.owner_pid` and `args.owner_process_start_ticks`. Missing or null fields mean unknown or inapplicable. Zero remains a valid ID. Synthetic Chrome thread lanes are distinct from Linux TIDs.

Coverage entries contain `status` (`complete`, `partial`, `unavailable`), `reason` for incomplete coverage, and `loss` with integer counts `dropped`, `overwritten`, and `lane_exhausted`. Optional `start_ns` (inclusive) and `end_ns` (exclusive) bound the covered window. Missing bounds mean unknown. Counts describe loss affecting that window. Zero requires evidence that no loss occurred or the mechanism is inapplicable. Unknown counts are null or absent. Absence of an event supports a negative outcome only inside a covered window with complete coverage and all loss counts zero.

Convert GPU and external timestamps only with a measured clock mapping and error bound. Leave uncalibrated source ticks in `args` and omit the monotonic timestamp. Join only matching capture, boot and clock identities. Infer order only when the endpoint uncertainty intervals do not overlap.

Version 1 changes are additive. Readers ignore unknown fields and record kinds. Existing names, types, units, scopes and meanings remain stable. Incompatible changes require a new version. Unsupported versions and mismatched identities invalidate dependent evidence.

### Process exit tails

`stilra_trace::profile::flush_on_exit(component)` returns a guard that flushes the active process ring on normal exit. Use it on the process's profile control thread. The guard writes to `$XDG_RUNTIME_DIR/stilra/profile/exit/<component>-<pid>-<process_start_ticks>.trace`. The spool holds up to 64 tails, each with up to 512 records and 128-byte event names. An exit tail uses the v1 envelope with `capture_id: null` until bound by the collector. It also carries top-level `pid`, `process_start_ticks` and monotonic `exit_ns`. Eviction can remove a whole process tail. Treat the spool as partial evidence of which processes exited.

Timed and rolling captures bind same-boot tails within the requested interval, trim records outside it, and publish them as sidecars. When a live export and an exit tail carry the same PID and start ticks, the live export takes precedence. Captures keep copies, so offline analysis does not depend on spool retention.

## Seams

The collector writes `capture.json` with `capture_id`, `boot_id`, `clock_domain`
and `schema_version`, plus `wm_pid` and `process_start_ticks` from the compositor export. Chrome
exports carry `processId`, `processStartTicks` and a `profile` object with
clock provenance, window endpoints, lane exhaustion and snapshot copy time.

Register offline analyzers in `stilra_profile.report.ANALYZERS` with their
required compositor event kinds and a callback accepting the directory,
grouped events, capture, session, native coverage and decoded frames.
Write each analyzer's sidecar before the report indexes the evidence.

### Services and resources

Component records use raw numeric keys in `args.arg0` through `args.arg3`.
Unspecified arguments are zero. Request keys are scoped to a process generation.
Facade app spans carry the Linux thread ID in `arg3`, including in exit tails.
The analyzer exposes that ID as `tid`. The image read span uses its recorder lane.

| Kind | arg0 | arg1 | arg2 | arg3 |
| --- | --- | --- | --- | --- |
| `service:wayland-connect`, `service:panel-clock`, `service:image-read` | — | — | — | — |
| `service:image-decode` (adapted wallpaper `decode` span) | input bytes | — | — | — |
| `service:minute-clock-fire` | armed deadline in monotonic ns | — | — | — |
| `service:files-submit` | request | priority | — | — |
| `service:files-enumerate`, `service:files-stat`, `service:files-thumbnail` | request | — | — | — |
| `service:wallpaper-prepare` | configuration generation | output | — | — |
| `service:greeter-auth`, `service:lock-auth`, `service:overlay-show`, `service:overlay-menu-ready` | — | — | — | — |
| `service:screenshot-queued`, `service:screenshot-encode`, `service:screenshot-write` | screenshot key | — | — | — |
| `service:portal-start`, `service:portal-picker-result`, `service:pipewire-connect` | portal ticket | — | — | — |
| `service:pipewire-bound` | portal ticket | PipeWire global ID | — | — |
| `service:pipewire-buffer-ready`, `service:pipewire-published` | portal ticket | PTS in ns | frame sequence | slot |
| `service:portal-name-state` | reply serial, or 0 for signal | — | — | — |
| `service:portal-ensure` | — | — | — | — |
| `service:capture-ready` | compositor stream ID | Wayland object ID | frame sequence | PTS in ns |
| `service:portal-frame-ready` | portal ticket | Wayland object ID | frame sequence | PTS in ns |

`services.analyze_services(records)` accepts contract records from one
validated capture. `services.component_records(trace, component)` adapts one
native-clock component Chrome export with recorded process generation.
`services.exit_records(tail)` adapts ingested process-exit records to the same kinds.
`args.trace_lane` identifies the recorder lane. It cannot be used as a Linux TID.
Wallpaper prepare joins to reads and decodes on the same lane within the span.
Startup joins `service:wayland-connect` to the earliest
confirmed `surface-presented` by `args.owner_pid` and
`args.owner_process_start_ticks`. The latest preceding `service:overlay-show`
joins to the same owner's first presentation. Capture ready joins on object ID, sequence and
PTS only when the pair is unique in the capture. Joined durations require known,
nonoverlapping timestamp uncertainty bounds. A Files submit can be rejected
and may therefore have no worker stage. PipeWire publication is evidence that
the node supplied a buffer to its graph, with consumer use unmeasured.

`resources.write_service_evidence(directory, events, capture, session, coverage, frames)`
publishes `services.evidence.json` for the collector analyzer registry.
`service-latency` records carry the joined records in `args.origin` and `args.target`.
Their process is the origin and their output and frame identify the target.
The latency is `duration_ns` from the origin's monotonic timestamp.

`resources.summarize_resources(samples, frames, ticks)` keeps its existing
signature. Process entries join by `pid` and `started` (process start ticks).
`mean_runqueue_ns_per_schedule` is sampled Linux scheduler delay per dispatch,
and `wakeups_per_s` is a voluntary-context-switch proxy. The idle energy
intervals contain domain, start and end monotonic nanoseconds, and microjoules.
Missing or reset energy counters have unknown deltas. Power domains can
overlap.

`memory.summarize(samples, events, surfaces, idle_periods=())` accepts idle
windows from the resource summary. Existing `memory:<owner>` counters retain
their names and byte units, with `memory:Sample` completing an owner inventory.
These are retained byte gauges. Allocation and free lifetimes come from the
stack producer and can be joined by process generation and allocation ID.

## Legacy event stream

`wm --trace <file>` buffers events and writes them on exit: `<CLOCK_MONOTONIC ns> <event> <arg>` per line.

| Event | Arg | When |
| --- | --- | --- |
| `dmabuf` | `surface=<id> fmt=<fourcc> mod=<hex> exporter=<name> path=cpu\|gpu-needed` | surface imports a DMA-BUF |
| `activation` | `surface=<id> focus\|urgent` | `xdg_activation_v1.activate` on a toplevel |
| `cursor-shape` | `<name> size=<w>x<h> hotspot=<x>,<y>` | pointer cursor shape changes |
| `cursor-surface` | `size=<w>x<h> hotspot=<x>,<y> pixel=<argb hex>` | a client cursor surface became the pointer image (`set_cursor`, or a commit of that surface) |
| `pointer-cursor` | `shape\|surface\|hidden` | the client under the pointer asked for a cursor: `wp_cursor_shape_v1.set_shape`, or `wl_pointer.set_cursor` with or without surface; every request |
| `pointer-hint` | `<x> <y>` | `zwp_locked_pointer_v1.set_cursor_position_hint` (not used by the wm; traced for nested tests) |
| `flip` | `vsync\|async` | direct presentation policy changes or first frame |
| `security-context` | `app=<id> engine=<name> instance=<id> listen\|close` | sandbox listener started on commit, or stopped on close fd hangup |
| `bell` | `surface=<id\|->` | `xdg_system_bell_v1.ring` |
| `content-type` | `surface=<id> none\|photo\|video\|game` | `wp_content_type_v1` hint changes on commit |
| `idle` | `dim\|lock\|screen-off\|suspend\|resume`, `notify <ms> idled\|resumed` | idle stage ran, input or an inhibitor ended idle, a client notification changed state |
| `output-power` | `on\|off` | output power changed (stage, client request or wake) |
| `toplevel-icon` | `surface=<id> name=<name\|-> sizes=<list\|->` | `xdg_toplevel_icon_manager_v1.set_icon` on a toplevel |
| `planes` | `primary=scanout:<id>\|compose overlays=-\|<plane>:<id>,… cursor=plane\|compose\|hidden composed=<n>` | `--planes` plan changes; overlays topmost first |
| `kms` | `primary=client\|gpu\|composed <plane>#<id>:<PROP>=<value>,…` | `--kms-fake` request changes; `IN_FENCE_FD=fence\|-1` |
| `kms-gpu-targets` | `<FOURCC>:<MOD> <count>\|off: <reason>` | GPU scanout targets created, or refused for good |
| `dmabuf-import` | surface id | dma-buf pixels copied into surface pixels |
| `dmabuf-scanout-latch` | surface id | dma-buf commit latched for a KMS plane (primary or overlay), no CPU fence wait, no Vulkan copy |
| `syncobj-wait` | surface id | explicit sync commit queued until its acquire point (or its fence) signals on epoll |
| `dmabuf-lease-import` | surface id | GPU dma-buf left its plane; asynchronous Vulkan import into surface pixels started |
| `dmabuf-gpu-texture` | surface id | Vulkan renderer imports a client dma-buf for sampling in place |
| `gpu-device-lost` | frame seq | Vulkan renderer dropped after a lost device; software composes |
| `gpu-restored` | frame seq | Vulkan reopened after the retry delay |
| `kms-test` | `<assignment count>` | TEST_ONLY of a new plane layout |
| `kms-reject` | `<plane> <fourcc>:<modifier>` | import or TEST_ONLY refusal, blacklisted |
| `color-repr` | `surface=<id> alpha=<m> coeffs=<c> range=<r>` | commit changes effective color representation |
| `color` | `surface=<id> primaries=<p> tf=<tf> max=<nits>` | commit changes effective color description |
| `output-scale` | `<scale>@<logical w>x<h>` | primary output scale at startup, and each reload that changes a scale or position |
| `surface-scale` | `<surface id> <scale>` | a surface moved to another scale (output change or reload) |
| `output` | `<name> canvas <x>,<y> <w>x<h> logical <x>,<y> scale <scale>` | per output after the output set changed (`--outputs`, enable, disable) |
| `output-focus` | output name | pointer crossed onto another output, which takes keyboard focus |
| `output-move` | `<window id> <output name>` | floating window dropped on another output joined its workspace |
| `output-removed` / `output-added` | output name | output turned off / on (`output NAME { enabled }`) |
| `key_in` | `<evdev keycode>:<0\|1>` | key read from backend |
| `config` | `ok` or `error` | saved configuration applied or rejected |
| `pass` | window id | key forwarded to an unfocused keyboard |
| `action` | action name | dispatch finished (spawn: `exec` requested); also a workspace activate committed over `ext_workspace_manager_v1` (`workspace`) |
| `spawn` | child pid | child created |
| `autostart` | child pid | configured start command spawned |
| `session-lock` | `1\|0` | session locked, unlocked by the owner |
| `lock-client` | `1\|0` | a lock client took the lock, its connection ended |
| `x_map_request` | XID | WM received X11 MapRequest |
| `map` | window id | first buffer commit of a new toplevel |
| `animation` | `<kind>:<window id>:start\|end` | animation started or finished; kinds `open`, `close`, `retile`, `workspace`, `focus` |
| `focus` | surface id, or 0 for no focus | keyboard focus changed |
| `float` | window id:0 or 1 | returned to tiling or became floating |
| `tile-drop` | `<window id> <x> <y> <width> <height>` | interactive drop placed a tile in canvas pixels |
| `blur` | surface id | backdrop recomputed for the surface |
| `blur-tiles` | count | output-aligned 128 × 128 tiles built for that paint |
| `blur-quality` | cache row spacing | costly damage enables compact blur rows |
| `compose-ns`, `compose-idle-ns` | ns | measured headless composition with damage or idle, respectively (`WM_BENCH_COMPOSE=1`) |
| `gpu-damage-px` | pixels | total area of headless Vulkan paint rectangles, including target catch-up (`WM_BENCH_COMPOSE=1`) |
| `gpu-compose-stages` | `upload_ns=<n> blur_ns=<n> draw_ns=<n> submit_ns=<n> fence_export_ns=<n> wait_ns=<n> blur_rects=<n>` | CPU stage times and number of refiltered backdrop rectangles for a successful Vulkan compose (`WM_BENCH_COMPOSE_STAGES=1`) |
| `blur-ns`, `blur-bytes` | ns, bytes | tile construction time and retained tile storage on measured rebuilds |
| `blur-prewarm-pending` | surface id | a software paint used the solid backdrop while a wallpaper build ran |
| `blur-prewarm-ns` | ns | snapshot and filter time for a published wallpaper batch |
| `frame` | frame seq | composed frame handed to backend |
| `callback-tick` | scheduled CLOCK_MONOTONIC ns | headless callback timer consumed |
| `present` | frame seq | host presentation/frame done or KMS flip completion |
| `presentation-presented` | surface id | a feedback object reports presentation |
| `presentation-discarded` | surface id | a feedback object reports discard |
| `capture-session` | `id=<n> src=output:<name>\|toplevel:<id>\|region:<x,y,w,h> via=portal\|direct` | session created (ultrawide traces as its region; switchable as its current source; thumbnail and still not traced) |
| `capture-format` | `id=<n> fmt=<fourcc> max=<w>x<h> mod=<hex>\|shm` | buffers pooled or renegotiated; `shm` for memfd and shm buffers, `<hex>` for dma-buf |
| `capture-frame` | `id=<n> seq=<seq> rects=<k> crop=<w>x<h> copy-ns=<main-thread ns> worker-ns=<ns>` | `ready` (or direct-protocol equivalent) sent |
| `capture-idle` | `id=<n>` | capture pending, no damage, nothing scheduled |
| `capture-skip` | `id=<n> reason=busy` | frame skipped: no free slot (rate caps are the portal's) |
| `capture-stop` | `id=<n> reason=client\|user\|denied\|source-gone\|version\|error` | session ended |
| `capture-consent` | `id=<n> exe=<path> answer=once\|session\|always\|deny` | consent answered (`id`: the direct session) |

KMS records `present_kernel_ns` immediately after `present`, with the DRM event timestamp in monotonic nanoseconds.

`wm-bench` injects via virtual keyboard and stamps sends with `stilra_sys::time::monotonic_ns()`.

| Metric | Span |
| --- | --- |
| Shortcut dispatch | `key_in` -> `action` |
| Focus, key to visible | send -> first `frame` after `focus` |
| Launch, key to first frame | send -> first `frame` after `map` |
| Launch: dispatch | `key_in` -> `spawn` |
| Launch: terminal startup | `spawn` -> `map` |
| Launch: composition | `map` -> `frame` |

Software timing proxies: exclude keyboard hardware, kernel input, scanout, panel response. Reports must say so.
