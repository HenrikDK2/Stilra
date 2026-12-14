# Services and resources

Companion to [core evidence](trace-contract.md): service joins, sampled resources and the [legacy stream](#legacy-event-stream).

Numeric keys: `args.arg0`–`arg3` (default 0); requests scoped by process generation. Facade spans/exit tails: Linux TID in arg3; image read: recorder lane. `args.trace_lane` ≠ TID.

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

- [`services::join::analyze`](../../packages/wm/stilra-profile/src/services/join.rs): one validated capture; `services::component_records`/`exit_records` adapt producers. Joins: wallpaper read/decode within same-lane prepare span; startup/overlay→first confirmed `surface-presented` by owner generation; capture/portal readiness by unique object ID/sequence/PTS. Known disjoint uncertainty intervals establish order. Rejected Files submissions may lack worker; PipeWire publish ≠ consumer use.
- [`services::write_service_evidence`](../../packages/wm/stilra-profile/src/services/mod.rs) → `services.evidence.json`; `service-latency`: `args.origin`/`target`, origin process/time, target frame/output, `duration_ns`.
- [`resources::summarize_resources`](../../packages/wm/stilra-profile/src/resources/summary.rs): identity = pid/started; `mean_runqueue_ns_per_schedule` scheduler delay, `wakeups_per_s` voluntary-switch proxy. Energy: domain, monotonic start/end ns, µJ; reset/missing = unknown, domains overlap.
- [`memory::summarize`](../../packages/wm/stilra-profile/src/memory/mod.rs): `memory:<owner>` retained bytes, `memory:Sample` completes inventory. Allocation/free joins use generation/allocation ID.

# Legacy event stream

`wm --trace <file>` writes `<CLOCK_MONOTONIC ns> <event> <arg>` on exit.

| Event | Arg | When |
| --- | --- | --- |
| `dmabuf` | `surface=<id> fmt=<fourcc> mod=<hex> exporter=<name> path=cpu\|gpu-needed` | surface DMA-BUF import |
| `activation` | `surface=<id> focus\|urgent` | toplevel `xdg_activation_v1.activate` |
| `cursor-shape` | `<name> size=<w>x<h> hotspot=<x>,<y>` | cursor shape change |
| `cursor-surface` | `size=<w>x<h> hotspot=<x>,<y> pixel=<argb hex>` | client cursor becomes pointer image (`set_cursor` or cursor commit) |
| `pointer-cursor` | `shape\|surface\|hidden` | every cursor request under pointer: `wp_cursor_shape_v1.set_shape` or `wl_pointer.set_cursor` (surface or none) |
| `pointer-hint` | `<x> <y>` | `zwp_locked_pointer_v1.set_cursor_position_hint` (traced, unused) |
| `flip` | `vsync\|async` | direct present policy change/first frame |
| `security-context` | `app=<id> engine=<name> instance=<id> listen\|close` | sandbox listener start on commit/stop on close fd hangup |
| `bell` | `surface=<id\|->` | `xdg_system_bell_v1.ring` |
| `content-type` | `surface=<id> none\|photo\|video\|game` | `wp_content_type_v1` hint change on commit |
| `idle` | `dim\|lock\|screen-off\|suspend\|resume`, `notify <ms> idled\|resumed` | idle stage, input/inhibitor ends idle, client notification state change |
| `output-power` | `on\|off` | output power change (stage/client/wake) |
| `toplevel-icon` | `surface=<id> name=<name\|-> sizes=<list\|->` | toplevel `xdg_toplevel_icon_manager_v1.set_icon` |
| `planes` | `primary=scanout:<id>\|compose overlays=-\|<plane>:<id>,… cursor=plane\|compose\|hidden composed=<n>` | `--planes` plan change; overlays topmost first |
| `kms` | `primary=client\|gpu\|composed <plane>#<id>:<PROP>=<value>,…` | `--kms-fake` request change; `IN_FENCE_FD=fence\|-1` |
| `kms-gpu-targets` | `<FOURCC>:<MOD> <count>\|off: <reason>` | GPU scanout targets created/permanently refused |
| `dmabuf-import` | surface id | dma-buf copy into surface pixels |
| `dmabuf-scanout-latch` | surface id | dma-buf commit latched for KMS primary/overlay; no CPU fence wait/Vulkan copy |
| `syncobj-wait` | surface id | explicit-sync commit queued until acquire point/fence signals on epoll |
| `dmabuf-lease-import` | surface id | GPU dma-buf leaves plane; starts async Vulkan import into surface pixels |
| `dmabuf-gpu-texture` | surface id | Vulkan client dma-buf import for in-place sampling |
| `gpu-device-lost` | frame seq | Vulkan device lost; rebuild on lavapipe |
| `gpu-restored` | frame seq | Vulkan reopened after retry delay |
| `kms-test` | `<assignment count>` | new plane layout TEST_ONLY |
| `kms-reject` | `<plane> <fourcc>:<modifier>` | import/TEST_ONLY refusal; blacklisted |
| `color-repr` | `surface=<id> alpha=<m> coeffs=<c> range=<r>` | effective color representation change on commit |
| `color` | `surface=<id> primaries=<p> tf=<tf> max=<nits>` | effective color description change on commit |
| `output-scale` | `<scale>@<logical w>x<h>` | primary scale at startup/reload changing scale or position |
| `surface-scale` | `<surface id> <scale>` | surface scale change (output/reload) |
| `output` | `<name> canvas <x>,<y> <w>x<h> logical <x>,<y> scale <scale>` | per output after set change (`--outputs`, enable/disable) |
| `output-focus` | output name | pointer crosses output; keyboard focus follows |
| `output-move` | `<window id> <output name>` | floating drop onto other output joins its workspace |
| `output-removed` / `output-added` | output name | output off/on (`output NAME { enabled }`) |
| `key_in` | `<opaque event id>:<0\|1>` | key read from backend |
| `config` | `ok` or `error` | saved config applied/rejected |
| `pass` | window id | key sent to unfocused keyboard |
| `action` | action name | dispatch done (spawn: `exec` requested); also `ext_workspace_manager_v1` committed activate (`workspace`) |
| `spawn` | child pid | child created |
| `autostart` | child pid | configured startup command spawned |
| `session-lock` | `1\|0` | session lock/owner unlock |
| `lock-client` | `1\|0` | client took lock/connection ended |
| `x_map_request` | XID | WM X11 MapRequest |
| `map` | window id | new toplevel first buffer commit |
| `animation` | `<kind>:<window id>:start\|end` | animation start/end; kinds `open`, `close`, `retile`, `workspace`, `focus` |
| `focus` | surface id, or 0 for no focus | keyboard focus change |
| `float` | window id:0 or 1 | tiling/floating change |
| `tile-drop` | `<window id> <x> <y> <width> <height>` | tile drop in canvas px |
| `blur` | surface id | surface backdrop recomputed |
| `blur-tiles` | count | 128 × 128 output-aligned tiles built for paint |
| `blur-quality` | cache row spacing | costly damage → compact blur rows |
| `compose-ns`, `compose-idle-ns` | ns | headless composition with damage/idle, respectively (`WM_BENCH_COMPOSE=1`) |
| `gpu-damage-px` | pixels | headless Vulkan paint area incl. target catch-up (`WM_BENCH_COMPOSE=1`) |
| `gpu-compose-stages` | `upload_ns=<n> blur_ns=<n> draw_ns=<n> submit_ns=<n> fence_export_ns=<n> wait_ns=<n> blur_rects=<n>` | successful Vulkan compose: elapsed host stages, refiltered backdrop rects (`WM_BENCH_COMPOSE_STAGES=1`) |
| `blur-ns`, `blur-bytes` | ns, bytes | measured rebuild tile time/retained storage |
| `blur-prewarm-pending` | surface id | solid backdrop paint during wallpaper build |
| `blur-prewarm-ns` | ns | published wallpaper batch snapshot/filter time |
| `frame` | frame seq | composed frame sent to backend |
| `callback-tick` | scheduled CLOCK_MONOTONIC ns | headless callback timer consumed |
| `present` | frame seq | host presentation/frame done or KMS flip complete |
| `presentation-presented` | surface id | feedback reports presentation |
| `presentation-discarded` | surface id | feedback reports discard |
| `capture-session` | `id=<n> src=output:<name>\|toplevel:<id>\|region:<x,y,w,h> via=portal\|direct` | session created (ultrawide as region; switchable as current source; no thumbnail/still) |
| `capture-format` | `id=<n> fmt=<fourcc> max=<w>x<h> mod=<hex>\|shm` | pool/renegotiation; `shm` for memfd/shm, `<hex>` for dma-buf |
| `capture-frame` | `id=<n> seq=<seq> rects=<k> crop=<w>x<h> copy-ns=<main-thread ns> worker-ns=<ns>` | `ready`/direct equivalent sent |
| `capture-idle` | `id=<n>` | pending, no damage or scheduled work |
| `capture-skip` | `id=<n> reason=busy` | skip: no free slot (portal owns rate caps) |
| `capture-stop` | `id=<n> reason=client\|user\|denied\|source-gone\|version\|error` | session ended |
| `capture-consent` | `id=<n> exe=<path> answer=once\|session\|always\|deny` | consent reply (`id`: direct session) |

KMS `present_kernel_ns` after `present` = DRM monotonic timestamp. `wm-bench` virtual keys: `stilra_sys::time::monotonic_ns()`.

| Metric | Span |
| --- | --- |
| Shortcut dispatch | `key_in` -> `action` |
| Focus, key to visible | send -> first `frame` after `focus` |
| Launch, key to first frame | send -> first `frame` after `map` |
| Launch: dispatch | `key_in` -> `spawn` |
| Launch: terminal startup | `spawn` -> `map` |
| Launch: composition | `map` -> `frame` |

These latency proxies exclude keyboard hardware, kernel input, scanout and panel response.
