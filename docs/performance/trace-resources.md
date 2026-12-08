# Services and resources
Numeric keys occupy `args.arg0`–`arg3` (unspecified zero). Requests scoped to process generation. Facade spans use Linux TID in arg3, including exit tails; image read uses recorder lane. Never equate `args.trace_lane` with TID.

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

- `services.analyze_services(records)` uses one validated capture; `component_records(trace, component)`/`exit_records(tail)` adapt producer evidence. Join wallpaper read/decode on same lane within prepare span; startup/overlay to earliest confirmed `surface-presented` by owner generation; capture/portal readiness by unique object ID, sequence and PTS. Require known nonoverlapping time uncertainty. Rejected Files submissions may have no worker; PipeWire publish does not prove consumer use.
- `resources.write_service_evidence(directory, events, capture, session, coverage, frames)` writes `services.evidence.json`; `service-latency` carries `args.origin`/`target`, origin process/time and target frame/output, `duration_ns`.
- `resources.summarize_resources(samples, frames, ticks)` joins pid/started; `mean_runqueue_ns_per_schedule` is scheduler delay, `wakeups_per_s` voluntary-switch proxy. Energy intervals: domain, monotonic start/end ns, microjoules; reset/missing unknown, domains overlap.
- `memory.summarize(samples, events, surfaces, idle_periods=())`: retained byte gauges `memory:<owner>`, `memory:Sample` completes inventory. Allocation/free lifetimes join by generation and allocation ID.

# Legacy event stream
`wm --trace <file>` writes `<CLOCK_MONOTONIC ns> <event> <arg>` on exit.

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

KMS `present_kernel_ns` follows `present`, using DRM monotonic timestamp. `wm-bench` stamps virtual keyboard sends with `stilra_sys::time::monotonic_ns()`.

| Metric | Span |
| --- | --- |
| Shortcut dispatch | `key_in` -> `action` |
| Focus, key to visible | send -> first `frame` after `focus` |
| Launch, key to first frame | send -> first `frame` after `map` |
| Launch: dispatch | `key_in` -> `spawn` |
| Launch: terminal startup | `spawn` -> `map` |
| Launch: composition | `map` -> `frame` |

Label timing proxies: exclude keyboard hardware, kernel input, scanout and panel response.
