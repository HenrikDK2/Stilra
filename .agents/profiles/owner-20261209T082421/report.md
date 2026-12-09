# Stilra profile

30.14 s · collector 0.000% of one CPU during sampling

## At a glance
1. WM-1: 13/1826 frames missed with scanout; worst was frame 347 at 49.46 ms flip. Entry: backend/kms/timing.rs::complete. Class: deadline misses. Fix: Fix the stage named in the cause.
2. focus switching (keyboard): firefox #23 (pid 39398) damages 100% of 41 commits over its whole 10.9 Mpx buffer (42 MiB per full copy). Entry: profile/surfaces.rs::attachment; render/gpu/damage.rs::upload_damage. Class: full-surface damage on every commit. Fix: Client reports full-buffer damage; fix its damage or skip damage over an unchanged buffer.
3. focus switching (keyboard) 1.5 s: wm main thread 15% CPU; 85% is client-commit SHM ingest for firefox #23 (pid 39398) (4.67 ms/commit, 42 commits). Entry: handlers/surface/subcompositor.rs::commit; handlers/surface/shm.rs::copy_damage. Class: per-commit CPU copy on the main thread. Fix: Copy only damaged rows, move the copy to a worker, or sample the SHM pool in place.
4. focus switching (keyboard) 1.0 s: wm main thread 6% CPU; 53% is client-commit SHM ingest for steam #28 (pid 38862) (0.51 ms/commit, 67 commits). Entry: handlers/surface/subcompositor.rs::commit; handlers/surface/shm.rs::copy_damage. Class: per-commit CPU copy on the main thread. Fix: Copy only damaged rows, move the copy to a worker, or sample the SHM pool in place.
5. client activity: .firefox-wrappe #20 (pid 39398) commits 196/s on a 120 Hz display. Entry: handlers/surface/subcompositor.rs::commit; handlers/surface/shm.rs::copy_damage; handlers/surface/commit_timing.rs::schedule_commits. Class: client commit storm. Fix: Pace client commits by frame callbacks; coalesce replaceable commits in the compositor.
6. firefox #23: 14 MiB CPU pixel copy and 44 MiB Vulkan texture both retained. Entry: render/gpu/damage.rs::upload_damage. Class: duplicate CPU and GPU copies of one surface. Fix: Drop the CPU pixel copy once the Vulkan texture owns the pixels.
7. wallpaper #1: 28 MiB CPU pixel copy and 30 MiB Vulkan texture both retained. Entry: render/gpu/damage.rs::upload_damage. Class: duplicate CPU and GPU copies of one surface. Fix: Drop the CPU pixel copy once the Vulkan texture owns the pixels.
8. steam #28: 7 MiB CPU pixel copy and 8 MiB Vulkan texture both retained. Entry: render/gpu/damage.rs::upload_damage. Class: duplicate CPU and GPU copies of one surface. Fix: Drop the CPU pixel copy once the Vulkan texture owns the pixels.

## Episodes (main-thread CPU % · frames/s · commits/s · CPU ms | wait ms)
CPU ms is main-thread self time; wait ms (fence, syncobj-wait, repaint-wait) is not CPU.
- 0.0+5.5 s client activity · 0% · 36/s · 9/s · 51 | 5406 · top notifications #17 (pid 37688) 0.04% core · steamwebhelper 11.1%, .wm-wrapped 3.3%, .thunderbird-wr 1.1%
- 5.5+0.5 s video/game cadence · 1% · 104/s · 40/s · 10 | 494 · top panel #2 (pid 37689) 0.17% core · steamwebhelper 12.0%, .thunderbird-wr 4.0%, .wm-wrapped 2.0%
- 6.0+0.5 s video/game cadence · 0% · 70/s · 22/s · 5 | 489 · top panel #2 (pid 37689) 0.09% core · steamwebhelper 12.0%, .thunderbird-wr 4.0%, .wm-wrapped 2.0%
- 6.5+1.0 s focus switching (keyboard) · 1% · 117/s · 152/s · 43 | 939 · top panel #2 (pid 37689) 0.5% core · .wm-wrapped 7.0%, .panel-wrapped 1.0%, wm-portal 0.0%
- 7.5+7.0 s client activity · 1% · 51/s · 125/s · 102 | 6874 · top .firefox-wrappe #20 (pid 39398) 0.06% core · .firefox-wrappe 26.6%, steamwebhelper 10.2%, .wm-wrapped 2.7%
- 14.5+1.0 s focus switching (keyboard) · 6% · 94/s · 255/s · 59 | 898 · top steam #28 (pid 38862) 3.39% core · .Discord-wrappe 26.2%, .wm-wrapped 9.0%, .firefox-wrappe 2.7%
- 15.5+2.0 s client activity · 1% · 82/s · 201/s · 44 | 1950 · top .firefox-wrappe #20 (pid 39398) 0.12% core · .firefox-wrappe 110.5%, rundll32.exe 18.0%, .wm-wrapped 3.5%
- 17.5+0.5 s video/game cadence · 1% · 90/s · 136/s · 13 | 485 · top .firefox-wrappe #20 (pid 39398) 0.06% core · .firefox-wrappe 48.0%, rundll32.exe 20.0%, .wm-wrapped 6.0%
- 18.0+5.5 s client activity · 1% · 90/s · 202/s · 135 | 5349 · top .firefox-wrappe #20 (pid 39398) 0.11% core · .firefox-wrappe 81.5%, rundll32.exe 4.0%, .wm-wrapped 3.6%
- 23.5+0.5 s video/game cadence · 1% · 58/s · 158/s · 9 | 489 · top .firefox-wrappe #20 (pid 39398) 0.04% core · .firefox-wrappe 9.0%, .wm-wrapped 4.0%, wm-portal 0.0%
- 24.0+0.5 s video/game cadence · 1% · 54/s · 144/s · 7 | 494 · top .firefox-wrappe #20 (pid 39398) 0.05% core · .wm-wrapped 1.0%, .firefox-wrappe 1.0%, wm-portal 0.0%
- 24.5+0.5 s video/game cadence · 0% · 12/s · 122/s · 3 | 497 · top .firefox-wrappe #20 (pid 39398) 0.05% core · .wm-wrapped 1.0%, .firefox-wrappe 1.0%, wm-portal 0.0%
- 25.0+0.5 s video/game cadence · 0% · 2/s · 118/s · 2 | 498 · top .firefox-wrappe #20 (pid 39398) 0.05% core · .firefox-wrappe 8.0%, .wm-wrapped 1.0%, steamwebhelper 1.0%
- 25.5+0.5 s video/game cadence · 0% · 2/s · 122/s · 2 | 501 · top .firefox-wrappe #20 (pid 39398) 0.05% core · .firefox-wrappe 8.0%, .wm-wrapped 1.0%, steamwebhelper 1.0%

## Missing evidence
- process exe path → resource sample field `exe` (not recorded by this capture)
- trace event `window-grab`: move/resize episodes are inferred from pointer drags → needs wm to emit `window-grab` (span: arg0 window id, arg1 mode (0 move, 1 resize), arg2 surface; covers the drag)
- call stacks for the hot span → `stilra-profile record --perf DURATION`

## Idle budget
- .files-wrapped (40564) CPU sampler: not started
  - thread CPU since start: .files-wrapped 0.04 s, files-loader 0.02 s
  - 0 samples in 30.1 s: no thread burned CPU.
- .panel-wrapped (37689) CPU sampler: mode=perf: perf_event_open task-clock 199 Hz, per-thread rings, kernel frame-pointer walk (perf_event_open available)
  - thread CPU since start: .panel-wrapped 0.04 s, wm-appimage-ico 0.02 s
  - 4 samples = 0.02 s CPU (0.067% of one core), lost 0, uncovered threads 0
  - 0.01 s self · 3 total · <stilra_raster::canvas::Canvas>::composite · no line info
  - 0.005 s self · 1 total · stilra_raster::canvas::blend_run · no line info
  - 0.005 s self · 1 total · core::str::converts::from_utf8 · no line info
  - source thread .panel-wrapped (no dispatch): 0.02 s
    - 0.01 s · <stilra_raster::canvas::Canvas>::composite · no line info
    - 0.005 s · stilra_raster::canvas::blend_run · no line info
    - 0.005 s · core::str::converts::from_utf8 · no line info
- .stilra-notify-wrapped (37688) CPU sampler: mode=perf: perf_event_open task-clock 199 Hz, per-thread rings, kernel frame-pointer walk (perf_event_open available)
  - thread CPU since start: .stilra-notify- 0.01 s
  - 1 samples = 0.005 s CPU (0.017% of one core), lost 0, uncovered threads 0
  - 0.005 s self · 1 total · <stilra_notify::view::State>::update::{closure#0} · no line info
  - source thread .stilra-notify- (no dispatch): 0.005 s
    - 0.005 s · <stilra_notify::view::State>::update::{closure#0} · no line info
- wallpaper (37687) CPU sampler: mode=perf: perf_event_open task-clock 199 Hz, per-thread rings, kernel frame-pointer walk (perf_event_open available)
  - thread CPU since start: wallpaper-image 0.12 s, wallpaper 0.01 s
  - 0 samples in 30.1 s: no thread burned CPU.
- wm-portal (37703) CPU sampler: mode=perf: perf_event_open task-clock 199 Hz, per-thread rings, kernel frame-pointer walk (perf_event_open available)
  - 0 samples in 30.1 s: no thread burned CPU.
- wm (37647) CPU sampler: mode=perf: perf_event_open task-clock 199 Hz, per-thread rings, kernel frame-pointer walk (perf_event_open available)
  - thread CPU since start: .wm-wrapped 1.33 s, profile-dump 0.10 s, profile-resourc 0.06 s, wm-pixel-1 0.01 s, wm-pixel-2 0.01 s, wm-pixel-3 0.01 s
  - 118 samples = 0.593 s CPU (1.968% of one core), lost 0, uncovered threads 0
  - 0.06 s self · 12 total · __memcmp_avx2_movbe · no line info
  - 0.05 s self · 10 total · ? · no line info
  - 0.045 s self · 9 total · stilra_sys::color::sdr_avx · no line info
  - 0.03 s self · 8 total · <wm::backend::kms::buffer::Buffer>::paint · no line info
  - 0.03 s self · 6 total · __syscall_cancel_arch_end · no line info
  - 0.025 s self · 17 total · <wm::state::State>::apply_commit · no line info
  - 0.02 s self · 4 total · __memcpy_avx_unaligned_erms · no line info
  - 0.015 s self · 12 total · __clock_gettime_2 · no line info
  - 0.015 s self · 3 total · __GI___ioctl · no line info
  - 0.015 s self · 3 total · wm::output::scale::resample::resample · no line info
  - 0.01 s self · 2 total · <core::iter::adapters::flatten::FlattenCompat<_, _> as core::iter::traits::iterator::Iterator>::fold::flatten::<core::iter::adapters::chain::Chain<core::iter::adapters::filter::Filter<core::iter::adapters::take::Take<core::slice::iter::Iter<wm::state::surface::Surface>>, <wm::render::effects::scene::Scene>::paint_stage::{closure#0}>, core::iter::adapters::flatten::FlatMap<core::iter::adapters::take_while::TakeWhile<core::iter::adapters::flatten::FlatMap<core::iter::adapters::chain::Chain<core::iter::adapters::map::Map<core::iter::adapters::filter::Filter<core::iter::adapters::enumerate::Enumerate<core::slice::iter::Iter<wm_core::focus::Monitor>>, <wm_core::focus::Desktop>::stack::{closure#0}>, <wm_core::focus::Desktop>::stack::{closure#1}>, core::iter::sources::once::Once<&wm_core::focus::Monitor>>, core::iter::adapters::map::Map<core::slice::iter::Iter<wm_core::focus::Window>, <wm_core::focus::Desktop>::stack::{closure#2}::{closure#0}>, <wm_core::focus::Desktop>::stack::{closure#2}>, <wm::render::effects::scene::Scene>::paint_stage::{closure#1}>, core::iter::adapters::filter::Filter<core::slice::iter::Iter<wm::state::surface::Surface>, <wm::render::effects::scene::Scene>::paint_stage::{closure#2}::{closure#0}>, <wm::render::effects::scene::Scene>::paint_stage::{closure#2}>>, core::option::Option<&wm::state::surface::Surface>, core::iter::adapters::filter::filter_fold<&wm::state::surface::Surface, core::option::Option<&wm::state::surface::Surface>, wm::render::visibility::top_cover<core::iter::adapters::flatten::FlatMap<core::ops::range::RangeInclusive<i8>, core::iter::adapters::chain::Chain<core::iter::adapters::filter::Filter<core::iter::adapters::take::Take<core::slice::iter::Iter<wm::state::surface::Surface>>, <wm::render::effects::scene::Scene>::paint_stage::{closure#0}>, core::iter::adapters::flatten::FlatMap<core::iter::adapters::take_while::TakeWhile<core::iter::adapters::flatten::FlatMap<core::iter::adapters::chain::Chain<core::iter::adapters::map::Map<core::iter::adapters::filter::Filter<core::iter::adapters::enumerate::Enumerate<core::slice::iter::Iter<wm_core::focus::Monitor>>, <wm_core::focus::Desktop>::stack::{closure#0}>, <wm_core::focus::Desktop>::stack::{closure#1}>, core::iter::sources::once::Once<&wm_core::focus::Monitor>>, core::iter::adapters::map::Map<core::slice::iter::Iter<wm_core::focus::Window>, <wm_core::focus::Desktop>::stack::{closure#2}::{closure#0}>, <wm_core::focus::Desktop>::stack::{closure#2}>, <wm::render::effects::scene::Scene>::paint_stage::{closure#1}>, core::iter::adapters::filter::Filter<core::slice::iter::Iter<wm::state::surface::Surface>, <wm::render::effects::scene::Scene>::paint_stage::{closure#2}::{closure#0}>, <wm::render::effects::scene::Scene>::paint_stage::{closure#2}>>, <wm::render::effects::scene::Scene>::ordered::{closure#0}>>::{closure#0}, core::iter::traits::iterator::Iterator::last::some<&wm::state::surface::Surface>>::{closure#0}>::{closure#0} · no line info
  - 0.01 s self · 2 total · wm::profile::retention::priority · no line info
  - 0.01 s self · 2 total · <wm::state::State>::before_draw · no line info
  - 0.01 s self · 5 total · radv_emit_all_graphics_states · no line info
  - 0.01 s self · 106 total · wm::run · no line info
  - 0.005 s self · 1 total · <wm::render::effects::blur::Grid>::tile::<<wm::render::effects::backdrop::Image>::tile::{closure#1}>::{closure#3} · no line info
  - 0.005 s self · 1 total · <wayland_backend::rs::socket::BufferedSocket>::flush · no line info
  - 0.005 s self · 3 total · <wm::state::State>::flush_wayland · no line info
  - 0.005 s self · 1 total · __powidf2 · no line info
  - 0.005 s self · 1 total · <wm::render::gpu::dmabuf::Imports>::purge · no line info
  - source thread .wm-wrapped (no dispatch): 0.457 s
    - 0.05 s · ? · no line info
    - 0.03 s · <wm::backend::kms::buffer::Buffer>::paint · no line info
    - 0.025 s · <wm::state::State>::apply_commit · no line info
    - 0.025 s · __syscall_cancel_arch_end · no line info
    - 0.015 s · __GI___ioctl · no line info
  - source wayland clients: 0.065 s
    - 0.055 s · __memcmp_avx2_movbe · no line info
    - 0.005 s · __clock_gettime_2 · no line info
    - 0.005 s · __GI___getpid · no line info
  - source thread wm-pixel-2 (no dispatch): 0.01 s
    - 0.005 s · stilra_sys::color::sdr_avx · no line info
    - 0.005 s · __memcmp_avx2_movbe · no line info
  - source thread profile-resourc (no dispatch): 0.01 s
    - 0.005 s · core::str::converts::from_utf8 · no line info
    - 0.005 s · __syscall_cancel_arch_end · no line info
  - source thread profile-dump (no dispatch): 0.01 s
    - 0.005 s · <<wm::profile::offload::Writer>::file<wm::profile::dump::dump::{closure#4}>::{closure#0} as core::ops::function::FnOnce<()>>::call_once::{shim:vtable#0} · no line info
    - 0.005 s · wm::profile::memory::kernel::write_kernel::<alloc::io::buffered::bufwriter::BufWriter<&mut std::fs::File>> · no line info
  - source thread wm-pixel-1 (no dispatch): 0.005 s
    - 0.005 s · stilra_sys::color::sdr_avx · no line info
  - source token 36028797018963968: 0.005 s
    - 0.005 s · statx · no line info
  - source dma-buf fence: 0.005 s
    - 0.005 s · __memcpy_avx_unaligned_erms · no line info
  - source thread wm-pixel-3 (no dispatch): 0.005 s
    - 0.005 s · stilra_sys::color::sdr_avx · no line info
  - source thread wm-pixel-4 (no dispatch): 0.005 s
    - 0.005 s · stilra_sys::color::sdr_avx · no line info
  - source thread wm-pixel-5 (no dispatch): 0.005 s
    - 0.005 s · stilra_sys::color::sdr_avx · no line info
  - source thread wm-pixel-6 (no dispatch): 0.005 s
    - 0.005 s · stilra_sys::color::sdr_avx · no line info
- .files-wrapped (40564) wakeups by source
- .panel-wrapped (37689) wakeups by source
  - wayland connection · 18.42/s · handlers 0.0 ms
  - token 30064771075 · 0.3/s · handlers 0.0 ms
  - token 30064771077 · 0.2/s · handlers 0.0 ms
  - token 1 · 0.17/s · handlers 0.0 ms
  - token 31138512901 · 0.13/s · handlers 0.0 ms
  - stilra_trace::profile::control::Endpoint · 0.1/s · handlers 0.0 ms · armed at libs/facade/app/src/runtime.rs:51 ×2 (min 500.0 ms), libs/facade/app/src/runtime.rs:55 ×2 (min 0.0 ms), libs/facade/app/src/minute_clock.rs:97 ×1 (min 59999.973 ms)
  - &stilra_icons::window::ProcessIcons · 0.07/s · handlers 0.0 ms
  - token 31138512900 · 0.03/s · handlers 0.0 ms
  - alloc::rc::Rc<stilra_sys::event::timer::Timer> · 0.03/s · handlers 0.0 ms
  - stilra_app::minute_clock::MinuteClock · 0.03/s · handlers 0.0 ms
- .stilra-notify-wrapped (37688) wakeups by source
  - deadline timer · 28.24/s · handlers 0.0 ms · armed at libs/protocol/wlclient/src/deadline.rs:70 ×875 (min 0.0 ms)
  - wayland connection · 2.52/s · handlers 0.0 ms
  - token 12884901888 · 0.17/s · handlers 0.0 ms
  - stilra_trace::profile::control::Endpoint · 0.1/s · handlers 0.0 ms
- wallpaper (37687) wakeups by source
  - stilra_trace::profile::control::Endpoint · 0.1/s · handlers 0.0 ms
- wm-portal (37703) wakeups by source
  - token 5 · 0.1/s · handlers 0.0 ms
  - token 1 · 0.07/s · handlers 0.0 ms
  - token 2 · 0.03/s · handlers 0.0 ms
- wm (37647) wakeups by source
  - evdev: Logitech PRO X 2 · 186.02/s · handlers 40.66 ms
    - CPU per dispatch: 38.721 ms over 5606 (mean 6.91 µs, p50 6.14, p90 10.24, p99 15.36, p99.9 65.53, max 1251.43 µs); 5602 with no work
  - wayland clients · 129.65/s · handlers 415.47 ms
    - CPU per dispatch: 410.468 ms over 3907 (mean 105.06 µs, p50 20.48, p90 45.05, p99 5242.88, p99.9 7340.03, max 9901.27 µs); 2674 with no work
  - drm flip events · 100.01/s · handlers 19.04 ms
    - CPU per dispatch: 15.088 ms over 3014 (mean 5.01 µs, p50 5.12, p90 9.21, p99 14.34, p99.9 26.62, max 31.88 µs); 3014 with no work
  - gpu complete · 62.65/s · handlers 26.62 ms
    - CPU per dispatch: 26.121 ms over 1888 (mean 13.84 µs, p50 13.31, p90 18.43, p99 24.57, p99.9 196.61, max 213.12 µs); 1888 with no work
  - repaint timer · 58.27/s · handlers 8.71 ms · armed at packages/wm/wm/src/backend/kms/pacing.rs:55 ×1809 (min 0.05 ms), packages/wm/wm/src/backend/kms/pacing.rs:39 ×52 (min 0.0 ms)
    - CPU per dispatch: 8.36 ms over 1756 (mean 4.76 µs, p50 4.61, p90 6.14, p99 9.21, p99.9 12.29, max 14.44 µs); 1756 with no work
  - xwayland wire · 3.29/s · handlers 0.11 ms
    - CPU per dispatch: 0.1 ms over 99 (mean 1.01 µs, p50 0.9, p90 1.28, p99 4.89, p99.9 4.89, max 4.89 µs); 99 with no work
  - token 288230376151711744 · 0.8/s · handlers 0.31 ms
    - CPU per dispatch: 0.299 ms over 24 (mean 12.45 µs, p50 11.26, p90 18.43, p99 21.48, p99.9 21.48, max 21.48 µs); 24 with no work
  - client accept · 0.76/s · handlers 1.28 ms
    - CPU per dispatch: 1.239 ms over 23 (mean 53.87 µs, p50 57.34, p90 65.05, p99 65.05, p99.9 65.05, max 65.05 µs); 23 with no work
  - token 36028797018963968 · 0.5/s · handlers 17.48 ms
    - CPU per dispatch: 17.402 ms over 15 (mean 1160.15 µs, p50 1179.65, p90 1441.79, p99 1554.84, p99.9 1554.84, max 1554.84 µs); 15 with no work
  - idle timer · 0.13/s · handlers 0.02 ms · armed at packages/wm/wm/src/session/idle/evaluate.rs:227 ×5 (min 641.496 ms)
    - CPU per dispatch: 0.018 ms over 4 (mean 4.54 µs, p50 4.61, p90 5.54, p99 5.54, p99.9 5.54, max 5.54 µs); 4 with no work
  - signals · 0.07/s · handlers 0.06 ms
    - CPU per dispatch: 0.063 ms over 2 (mean 31.7 µs, p50 30.72, p90 33.56, p99 33.56, p99.9 33.56, max 33.56 µs); 2 with no work
  - token 144115188075855888 · 0.07/s · handlers 0.02 ms · armed at packages/wm/wm/src/render/animation/indicator.rs:154 ×6 (min 0.0 ms)
    - CPU per dispatch: 0.018 ms over 2 (mean 8.99 µs, p50 3.07, p90 14.91, p99 14.91, p99.9 14.91, max 14.91 µs); 2 with no work
  - profile control · 0.07/s · handlers 6.29 ms
    - CPU per dispatch: 5.403 ms over 2 (mean 2701.42 µs, p50 786.43, p90 4678.1, p99 4678.1, p99.9 4678.1, max 4678.1 µs); 2 with no work
  - dma-buf fence · 0.07/s · handlers 2.41 ms
    - CPU per dispatch: 2.406 ms over 2 (mean 1202.83 µs, p50 36.86, p90 2370.9, p99 2370.9, p99.9 2370.9, max 2370.9 µs); 0 with no work
  - map timeout · 0.03/s · handlers 0.01 ms · armed at packages/wm/wm/src/diagnostics/mapping.rs:117 ×6 (min 0.0 ms)
    - CPU per dispatch: 0.01 ms over 1 (mean 10.0 µs, p50 10.0, p90 10.0, p99 10.0, p99.9 10.0, max 10.0 µs); 1 with no work
  - overlay timer · 0.03/s · handlers 0.01 ms · armed at packages/wm/wm/src/config/notice.rs:117 ×2 (min 3000.0 ms)
    - CPU per dispatch: 0.009 ms over 1 (mean 8.52 µs, p50 8.52, p90 8.52, p99 8.52, p99.9 8.52, max 8.52 µs); 0 with no work
  - profile bisect timer · 0.03/s · handlers 0.02 ms · armed at packages/wm/wm/src/profile.rs:252 ×1 (min 30000.0 ms)
    - CPU per dispatch: 0.019 ms over 1 (mean 19.13 µs, p50 19.13, p90 19.13, p99 19.13, p99.9 19.13, max 19.13 µs); 0 with no work
- timer armed at libs/facade/app/src/runtime.rs:51 ×2 (not tied to a polled token, min 500.000 ms)
- timer armed at libs/facade/app/src/runtime.rs:55 ×2 (not tied to a polled token, min 0.000 ms)
- timer armed at libs/facade/app/src/minute_clock.rs:97 ×1 (not tied to a polled token, min 59999.973 ms)
- profiler cost .files-wrapped (40564): resource sampler 0.0% + CPU drain 0.0% of one core; trace rings 0.0 MiB resident of 0.0 MiB reserved
- profiler cost .panel-wrapped (37689): resource sampler 0.0% + CPU drain 0.0% of one core; trace rings 0.0 MiB resident of 15.0 MiB reserved
- profiler cost .stilra-notify-wrapped (37688): resource sampler 0.0% + CPU drain 0.0% of one core; trace rings 0.0 MiB resident of 15.0 MiB reserved
- profiler cost wallpaper (37687): resource sampler 0.0% + CPU drain 0.0% of one core; trace rings 0.0 MiB resident of 15.0 MiB reserved
- profiler cost wm-portal (37703): resource sampler 0.0% + CPU drain 0.0% of one core; trace rings 0.0 MiB resident of 15.0 MiB reserved
- profiler cost wm (37647): resource sampler 0.2428% + CPU drain 0.0039% of one core; trace rings 22.0 MiB resident of 120.0 MiB reserved
- note: /nix/store/4c7srqrd65hyc6abixnp3f18avmz0bwp-mesa-x86_64-v3-26.3.1/lib/libvulkan_radeon.so: no split debug info for build-id 57ad9b18d281d7655d15b0e947e261cd7a25ed5d; names only
- note: /nix/store/4hd0wilnwdr22hnv5zix2fd8rg7s8ys8-panel-0.1.0/bin/.panel-wrapped: no split debug info for build-id 84aa4de2ae91616fc00eeeb25b4c4751d2408321; names only
- note: /nix/store/6i32wd9g35ysc91xgni628cglw1pwfd7-wm-0.1.0/bin/.wm-wrapped: no split debug info for build-id e5acd8b8b7f71ac0f62a6b5de4998752ad65e142; names only
- note: /nix/store/754mnxiiif3q5jm5qvczm0a0d50bp9zf-glibc-2.44-57/lib/libc.so.6: no split debug info for build-id 9f6118b502d2df0e868fc574f138b3bb5b15f89c; names only
- note: /nix/store/a3ll6ys0alf50cznrfcjz7iymh0kqwxa-libdrm-2.4.134/lib/libdrm.so.2.134.0: no split debug info for build-id None; names only
- note: /nix/store/gbjmnqxrw0dhvg8qn3ai1s4dipywyy9q-notifications-0.1.0/bin/.stilra-notify-wrapped: no split debug info for build-id 84e6b2583599791831ebc4a929fa8c4d528dc349; names only

## Idle budget: motion
- 5670 motion events, 1743 composes (18 full, 1725 damaged-rect, 0 without damage), 2.0 µs wm thread CPU per event
- cursor path: cpu-blend 43, gpu-pass 1743
- cursor-only refused: not-gpu-frame 39, plane-hidden 582, scene-dirty 506

| window | ev/s | frames/ev | µs CPU/ev | no damage | full | damaged | path | refused |
|---|---|---|---|---|---|---|---|---|
| 2 | 312 | 0.0 | 1.3 | 0 | 1 | 0 | cpu-blend:43 gpu-pass:1 | not-gpu-frame:39 scene-dirty:2 |
| 3 | 270 | 0.2 | 1.3 | 0 | 2 | 58 | gpu-pass:60 | plane-hidden:56 scene-dirty:2 |
| 4 | 345 | 0.2 | 1.2 | 0 | 0 | 55 | gpu-pass:55 | plane-hidden:50 scene-dirty:2 |
| 5 | 313 | 0.2 | 1.6 | 0 | 0 | 62 | gpu-pass:62 | plane-hidden:43 scene-dirty:17 |
| 6 | 296 | 0.3 | 1.4 | 0 | 0 | 96 | gpu-pass:96 | plane-hidden:24 scene-dirty:48 |
| 7 | 196 | 0.5 | 1.3 | 0 | 0 | 101 | gpu-pass:101 | plane-hidden:35 scene-dirty:41 |
| 8 | 617 | 0.2 | 2.1 | 0 | 0 | 111 | gpu-pass:111 | plane-hidden:98 scene-dirty:13 |
| 9 | 33 | 0.6 | 3.0 | 0 | 0 | 21 | gpu-pass:21 | plane-hidden:12 scene-dirty:1 |
| 10 | 0 | n/a | n/a | 0 | 0 | 30 | gpu-pass:30 | - |
| 11 | 0 | n/a | n/a | 0 | 0 | 28 | gpu-pass:28 | - |
| 12 | 327 | 0.2 | 2.6 | 0 | 0 | 69 | gpu-pass:69 | plane-hidden:31 scene-dirty:21 |
| 13 | 13 | 2.4 | 1.3 | 0 | 0 | 31 | gpu-pass:31 | plane-hidden:3 |
| 14 | 45 | 1.6 | 1.2 | 0 | 4 | 66 | gpu-pass:70 | plane-hidden:8 scene-dirty:5 |
| 15 | 0 | n/a | n/a | 0 | 3 | 71 | gpu-pass:74 | - |
| 16 | 0 | n/a | n/a | 0 | 0 | 78 | gpu-pass:78 | - |
| 17 | 335 | 0.3 | 2.3 | 0 | 0 | 104 | gpu-pass:104 | plane-hidden:38 scene-dirty:5 |
| 18 | 160 | 0.4 | 3.6 | 0 | 0 | 60 | gpu-pass:60 | plane-hidden:37 scene-dirty:2 |
| 19 | 422 | 0.2 | 3.7 | 0 | 0 | 89 | gpu-pass:89 | plane-hidden:21 scene-dirty:61 |
| 20 | 57 | 1.2 | 4.1 | 0 | 0 | 70 | gpu-pass:70 | plane-hidden:9 scene-dirty:24 |
| 21 | 29 | 3.5 | 3.6 | 0 | 0 | 102 | gpu-pass:102 | scene-dirty:21 |
| 22 | 701 | 0.2 | 1.6 | 0 | 0 | 120 | gpu-pass:120 | plane-hidden:1 scene-dirty:112 |
| 23 | 109 | 0.8 | 1.3 | 0 | 0 | 82 | gpu-pass:82 | plane-hidden:31 scene-dirty:27 |
| 24 | 67 | 0.5 | 1.3 | 0 | 0 | 32 | gpu-pass:32 | plane-hidden:29 scene-dirty:2 |
| 25 | 0 | n/a | n/a | 0 | 0 | 2 | gpu-pass:2 | - |
| 26 | 0 | n/a | n/a | 0 | 0 | 3 | gpu-pass:3 | - |
| 27 | 276 | 0.2 | 1.5 | 0 | 7 | 58 | gpu-pass:65 | plane-hidden:12 scene-dirty:21 |
| 28 | 606 | 0.1 | 2.1 | 0 | 1 | 82 | gpu-pass:83 | plane-hidden:5 scene-dirty:77 |
| 29 | 141 | 0.3 | 2.6 | 0 | 0 | 44 | gpu-pass:44 | plane-hidden:39 scene-dirty:2 |

## Findings
- WM-1: 13/1826 frames missed with scanout; worst was frame 347 at 49.46 ms flip
- WM-1: 3/1826 frames missed with compose_over_budget; worst was frame 2090 at 21.17 ms compose
- upload is 83% of compose time on WM-1 (median share across 8 frames at or above compose p99)

Capture trigger: Profile dump shortcut

## Session
- renderer · vulkan
- gpu · AMD Radeon RX 7900 XTX (RADV NAVI31)
- config · /home/henrik/.config/stilra/config.managed
- version · 1
- git_rev · 5c5d392ec9b853600c21664d2f6910a6da794665
- wayland_display · wayland-stilra-37614
- os_release · 7.3.8-cachyos-lto
- Ring · 0 overwritten events
- WM-1 · 5120×1440 · 119.97 Hz · scale 1.15

## Presentation cadence
- WM-1 · 1825 observed presents · 60.56 frames/s over capture · 119.97 Hz refresh
- No repaint request 5.302 s · blocked on pending flip/vblank 15.041 s · waiting for repaint timer 8.704 s
- 2.33 ms readback for surface 20 · format AR24 · modifier 0x0200000028a6bf04 · no CPU mapping

## Pacing
- Demand · wake p50 0.01 ms · p99 0.02 ms · compose p50 0.15 ms · p99 1.08 ms · gpu p50 0.15 ms · p99 0.40 ms · vblank margin p50 2.10 ms · p99 5.97 ms
- Lead chosen p50 2.00 ms · p99 5.83 ms · demand p50 0.34 ms · p99 1.11 ms · headroom p50 1.71 ms · p99 5.57 ms · demand over lead in 6/1743 frames
- GPU slack (fence signal to flip) p50 2.10 ms · p99 6.67 ms · commit return to page flip p50 2.24 ms · p99 8.15 ms
- GPU frames/s · full 60.6 (1825) · cursor-only 0.0 (0) · during pointer motion 101.6 (full 101.6, cursor-only 0.0) over 11.35 s of motion

## Frames (p50/p95/p99/max in ms)
- WM-1 · 1826 frames · 16 misses (scanout 13, compose_over_budget 3)
  · frame 0.13/0.21/0.74/21.17 · input→photon 9.52/29.29/872.24/872.24 · commit→photon 8.29/9.12/19.02/9687.81
  · blur 0.00/0.00/0.01/0.71 · commit_ready 0.00/0.01/0.02/0.29 · compose 0.13/0.21/0.74/21.17 · damage 0.00/0.00/0.00/0.01 · feedback 0.00/0.00/0.00/0.02 · fence 0.16/0.34/0.71/6.83 · flip 2.23/6.05/8.15/49.46 · flip_event 0.56/0.79/0.79/0.79 · gpu 0.04/0.21/0.43/4.06 · icc 0.00/0.00/0.00/0.01 · record 0.02/0.03/0.04/0.09 · scale 0.00/0.00/14.10/14.10 · submit 0.09/0.12/0.15/1.01 · timer_late 0.01/0.02/0.03/7.16 · upload 0.02/0.04/0.12/13.53

## Why frames missed

### WM-1

82 missed vblanks across 1826 frames.
WM CPU IDs [0, 1, 2, 3, 4, 5, 6, 7, 10, 13, 14]. Linux scheduler policies [2] (2 = SCHED_RR).
WM latency grants rtkit-round-robin.

| Primary cause | Count | Vblank misses | Share | Oldest surfaces (frames) | Longest spans (frame) |
|---|---:|---:|---:|---|---|
| stale-content | 662 | 0 | 88.9% | 20 (424), 2 (128), 28 (63) | stale-content 54.66 ms (275), stale-content 54.63 ms (348), stale-content 49.16 ms (305) |
| kms-submit-late | 40 | 40 | 5.4% | 2 (39), 59 (1) | kms-submit-late 6.26 ms (521), kms-submit-late 6.23 ms (520), kms-submit-late 6.23 ms (544) |
| client-late | 25 | 25 | 3.4% | 59 (12), 23 (10), 2 (3) | client deadline overrun 848.44 ms (1122), client deadline overrun 468.71 ms (1898), client deadline overrun 393.14 ms (1558) |
| presentation-slip | 7 | 7 | 0.9% | 20 (4), 23 (2) | presentation-slip 49.46 ms (347), presentation-slip 9.18 ms (1905), presentation-slip 9.17 ms (1899) |
| deadline-plan | 5 | 5 | 0.7% | 10 (1), 27 (1), 2 (1) | repaint wake delay 6.82 ms (1037), repaint wake delay 3.98 ms (464), repaint wake delay 3.98 ms (1042) |
| gpu | 2 | 1 | 0.3% | 2 (1), 9 (1) | GPU submit to done 6.83 ms (661), GPU submit to done 2.88 ms (1038), GPU vblank overrun 2.47 ms (1038) |
| wm-cpu | 2 | 2 | 0.3% | 20 (1) | compose CPU 28.00 ms (2090), compose CPU 9.60 ms (274) |
| commit-schedule | 1 | 1 | 0.1% | 2 (1) | commit-schedule 5.41 ms (658) |
| idle | 1 | 1 | 0.1% |  |  |

| Stage | Count | p50 ms | p99 ms | Max ms |
|---|---:|---:|---:|---:|
| GPU submit to done | 1743 | 0.164 | 0.712 | 6.831 |
| GPU vblank overrun | 1743 | 0.000 | 0.000 | 19.159 |
| KMS commit | 1826 | 0.022 | 0.039 | 0.117 |
| KMS test | 3 | 0.029 | 0.121 | 0.121 |
| client deadline overrun | 1553 | 0.000 | 5.592 | 848.437 |
| commit apply span | 1553 | 0.000 | 6.817 | 9655.320 |
| commit-schedule | 1 | 5.413 | 5.413 | 5.413 |
| compose CPU | 1826 | 0.142 | 1.061 | 27.999 |
| flip event delivery | 1825 | 0.000 | 0.000 | 0.794 |
| input to flip | 82 | 9.516 | 872.235 | 872.235 |
| kms-submit-late | 40 | 6.125 | 6.261 | 6.261 |
| presentation-slip | 7 | 9.172 | 49.462 | 49.462 |
| repaint wake delay | 1826 | 0.013 | 2.721 | 7.161 |
| runnable off CPU | 1826 | 0.000 | 0.010 | 0.017 |
| stale-content | 662 | 8.670 | 17.021 | 54.656 |
| vblank overrun | 1825 | 0.002 | 8.336 | 60.373 |

## Worst frames
- WM-1 #347 · 2.13 ms · scanout · stages ms [compose 2.13, damage 0.00, blur 0.71, icc 0.00, upload 0.36, record 0.02, submit 0.75, fence 0.73, flip 49.46, feedback 0.00, timer_late 0.01, gpu 0.44] · surfaces wallpaper #1, panel #2, notifications #17
- WM-1 #274 · 5.61 ms · scanout · stages ms [compose 5.61, scale 0.00, flip 46.49, feedback 0.00, timer_late 0.01] · surfaces wallpaper #1, panel #2
- WM-1 #2090 · 21.17 ms · compose_over_budget · stages ms [compose 21.17, scale 14.10, flip 34.25, feedback 0.00, commit_ready 0.00, timer_late 0.40] · surfaces wallpaper #1, panel #2, firefox #23, ? #20, files #59
- WM-1 #658 · 13.65 ms · compose_over_budget · stages ms [compose 13.65, damage 0.00, blur 0.00, icc 0.00, upload 13.53, record 0.02, submit 0.09, fence 2.44, flip 9.27, feedback 0.00, commit_ready 0.02, timer_late 5.47, gpu 2.29] · surfaces wallpaper #1, panel #2, firefox #23, ? #20
- WM-1 #1038 · 0.18 ms · scanout · stages ms [compose 0.18, damage 0.00, blur 0.00, icc 0.00, upload 0.03, record 0.04, submit 0.11, fence 2.87, flip 10.73, feedback 0.02, commit_ready 0.29, gpu 0.46] · surfaces wallpaper #1, panel #2, discord #9, thunderbird #14, ? #10, steam #27, steam #28
- WM-1 #1042 · 0.23 ms · scanout · stages ms [compose 0.23, damage 0.00, blur 0.00, icc 0.00, upload 0.11, record 0.03, submit 0.08, fence 0.37, flip 10.11, feedback 0.00, commit_ready 0.00, gpu 0.18] · surfaces wallpaper #1, panel #2, discord #9, thunderbird #14, ? #10, steam #27, steam #28
- WM-1 #1957 · 0.85 ms · scanout · stages ms [compose 0.85, damage 0.00, blur 0.01, icc 0.00, upload 0.70, record 0.03, submit 0.11, fence 0.83, flip 9.23, feedback 0.00, commit_ready 0.00, gpu 0.71] · surfaces wallpaper #1, panel #2, firefox #23, ? #20, files #59
- WM-1 #1905 · 0.46 ms · scanout · stages ms [compose 0.46, damage 0.00, blur 0.00, icc 0.00, upload 0.33, record 0.02, submit 0.10, fence 0.77, flip 9.18, feedback 0.00, commit_ready 0.00, gpu 0.65] · surfaces wallpaper #1, panel #2, firefox #23, ? #20, files #59
- WM-1 #1899 · 1.10 ms · scanout · stages ms [compose 1.10, damage 0.00, blur 0.01, icc 0.00, upload 0.05, record 0.02, submit 1.01, fence 0.82, flip 9.17, feedback 0.00, commit_ready 0.01, timer_late 0.01, gpu 0.05] · surfaces wallpaper #1, panel #2, firefox #23, ? #20
- WM-1 #1123 · 0.15 ms · scanout · stages ms [compose 0.15, damage 0.00, blur 0.00, icc 0.00, upload 0.02, record 0.02, submit 0.09, fence 0.43, flip 9.17, feedback 0.00, commit_ready 0.00, gpu 0.29] · surfaces wallpaper #1, panel #2, firefox #23, ? #20
- WM-1 #1037 · 9.15 ms · compose_over_budget · stages ms [compose 9.15, damage 0.00, blur 0.00, icc 0.00, upload 8.99, record 0.04, submit 0.11, fence 4.43, flip 13.00, feedback 0.01, commit_ready 0.01, timer_late 6.82, gpu 4.06] · surfaces wallpaper #1, panel #2, discord #9, thunderbird #14, ? #10, steam #27, steam #28
- WM-1 #1148 · 0.14 ms · scanout · stages ms [compose 0.14, damage 0.00, blur 0.00, icc 0.00, upload 0.02, record 0.02, submit 0.10, fence 0.40, flip 9.08, feedback 0.00, commit_ready 0.00, gpu 0.16] · surfaces wallpaper #1, panel #2, firefox #23, ? #20
- WM-1 #1398 · 0.22 ms · scanout · stages ms [compose 0.22, damage 0.00, blur 0.00, icc 0.00, upload 0.04, record 0.03, submit 0.14, fence 0.20, flip 8.87, feedback 0.00, commit_ready 0.02, gpu 0.16] · surfaces wallpaper #1, panel #2, firefox #23, ? #20
- WM-1 #1221 · 0.21 ms · scanout · stages ms [compose 0.21, damage 0.00, blur 0.00, icc 0.00, upload 0.04, record 0.03, submit 0.13, fence 0.21, flip 8.81, feedback 0.00, commit_ready 0.01, gpu 0.16] · surfaces wallpaper #1, panel #2, firefox #23, ? #20
- WM-1 #533 · 0.09 ms · scanout · stages ms [compose 0.09, damage 0.00, blur 0.00, icc 0.00, upload 0.01, record 0.01, submit 0.06, fence 0.14, flip 8.79, feedback 0.00, gpu 0.02] · surfaces wallpaper #1, panel #2
- WM-1 #708 · 0.20 ms · scanout · stages ms [compose 0.20, damage 0.00, blur 0.00, icc 0.00, upload 0.04, record 0.02, submit 0.11, fence 0.15, flip 8.46, feedback 0.00, commit_ready 0.00, gpu 0.02] · surfaces wallpaper #1, panel #2, firefox #23, ? #20
- WM-1 #2091 · 2.60 ms · no classified miss · stages ms [compose 2.60, scale 0.00, flip 1.78, feedback 0.00, commit_ready 0.00, timer_late 0.01] · surfaces wallpaper #1, panel #2, firefox #23, ? #20, files #59
- WM-1 #1904 · 1.58 ms · no classified miss · stages ms [compose 1.58, damage 0.00, blur 0.01, icc 0.00, upload 1.46, record 0.03, submit 0.09, fence 0.67, flip 2.62, feedback 0.00, commit_ready 0.00, timer_late 0.01, gpu 0.52] · surfaces wallpaper #1, panel #2, firefox #23, ? #20, files #59
- WM-1 #1039 · 1.08 ms · no classified miss · stages ms [compose 1.08, damage 0.00, blur 0.00, icc 0.00, upload 0.93, record 0.03, submit 0.11, fence 1.36, flip 6.05, feedback 0.01, commit_ready 0.24, timer_late 0.02, gpu 0.90] · surfaces wallpaper #1, panel #2, discord #9, thunderbird #14, ? #10, steam #27, steam #28
- WM-1 #281 · 0.91 ms · no classified miss · stages ms [compose 0.91, scale 0.00, flip 4.66, feedback 0.00, commit_ready 0.01, timer_late 0.02] · surfaces wallpaper #1, panel #2, notifications #17

## Processes
- rundll32.exe (40137) · CPU 42.67% · wake proxy 90004.28/s · run queue — · peak PSS/USS/RSS 0.00/—/58.49 MiB · GPU — / —
- .firefox-wrappe (39398) · CPU 41.89% · wake proxy 7465.44/s · run queue — · peak PSS/USS/RSS 0.00/—/823.68 MiB · GPU — / —
- rundll32.exe (40042) · CPU 36.00% · wake proxy 65442.22/s · run queue — · peak PSS/USS/RSS 0.00/—/44.75 MiB · GPU — / —
- steamwebhelper (38862) · CPU 5.17% · wake proxy 1913.45/s · run queue — · peak PSS/USS/RSS 0.00/—/595.90 MiB · GPU — / —
- .wm-wrapped (37647) · CPU 4.76% · wake proxy 541.88/s · run queue — · peak PSS/USS/RSS 207.57/—/402.76 MiB · GPU 354.86 ms / 109.51 MiB
- .Discord-wrappe (37756) · CPU 1.90% · wake proxy 584.34/s · run queue — · peak PSS/USS/RSS 0.00/—/279.88 MiB · GPU — / 2.00 MiB
- .files-wrapped (40564) · CPU 1.71% · wake proxy 159.45/s · run queue — · peak PSS/USS/RSS 15.50/—/22.52 MiB · GPU — / —
- .thunderbird-wr (37737) · CPU 0.99% · wake proxy 104.08/s · run queue — · peak PSS/USS/RSS 0.00/—/548.07 MiB · GPU 0.58 ms / 12.02 MiB
- .panel-wrapped (37689) · CPU 0.10% · wake proxy 20.86/s · run queue — · peak PSS/USS/RSS 9.08/—/12.36 MiB · GPU — / —
- .stilra-notify- (37688) · CPU 0.03% · wake proxy 4.63/s · run queue — · peak PSS/USS/RSS 4.34/—/7.28 MiB · GPU — / —
- wallpaper (37687) · CPU 0.03% · wake proxy 1.36/s · run queue — · peak PSS/USS/RSS 23.13/—/25.62 MiB · GPU — / —
- wm-portal (37703) · CPU 0.00% · wake proxy 1.45/s · run queue — · peak PSS/USS/RSS 2.93/—/5.41 MiB · GPU — / —

## Idle budget: memory

wm PSS 318.1 MiB · anon 254.3 MiB. Tree: kernel mapping class → allocator → gauges → heap subsystem → call site.
- Named mappings · 198.8 MiB PSS (63%)
  - named:pixels · 185.0 MiB · 11 maps
  - named:vk-host-import · 13.8 MiB · 1 maps
- memfd / shm · 50.4 MiB PSS (16%)
  - shm:client pid 37737 .thunderbird-wr · 20.8 MiB · 2 maps
  - shm:client pid 39398 .firefox-wrappe · 20.8 MiB · 2 maps
  - memfd:xwayland-shared · 4.9 MiB · 5 maps
  - shm:client pid 40564 .files-wrapped · 3.4 MiB · 1 maps
  - shm:client pid 37689 .panel-wrapped · 0.5 MiB · 2 maps
- Anonymous, unattributed · 43.0 MiB PSS (14%)
  - anon:plain · 43.0 MiB · 40 maps
- Binary and libraries · 17.4 MiB PSS (5%)
  - file:.wm-wrapped text · 5.5 MiB · 1 maps
  - file:libLLVM.so.21.1 rodata · 3.2 MiB · 3 maps
  - file:libvulkan_radeon.so text · 2.2 MiB · 1 maps
  - file:libvulkan_radeon.so rodata · 1.5 MiB · 3 maps
  - file:.wm-wrapped rodata · 1.0 MiB · 2 maps
  - file:libLLVM.so.21.1 text · 0.9 MiB · 1 maps
- Heap (brk + glibc arenas) · 8.1 MiB PSS (3%)
  - heap:brk · 7.9 MiB · 1 maps
- Thread stacks · 0.3 MiB PSS (0%)
  - stack:main · 0.3 MiB · 1 maps
- GPU / driver mappings · 0.0 MiB PSS (0%)
- Kernel pages · 0.0 MiB PSS (0%)

Unclassified: 0.0 MiB (0.0% of wm PSS, limit 15%) · ok
- Large malloc chunks (mmap): 43.0 MiB
- Unattributed anonymous mapping at 0x74426e9b7000 · 20.3 MiB PSS (20768 KiB mapped)
- Unattributed anonymous mapping at 0x744276cff000 · 11.0 MiB PSS (11268 KiB mapped)
- Unattributed anonymous mapping at 0x7442761fe000 · 10.0 MiB PSS (11268 KiB mapped)

Retained vs live (glibc, all arenas)
- Live (malloc in use + mmapped chunks): 47.1 MiB
- Held, not live (free lists, arena slack): 4.2 MiB · releasable by malloc_trim at top of heap 0.1 MiB

Gauges (may overlap the classes above)
- Vulkan heap budget · 23679.7 MiB
- Vulkan heap budget · 11928.8 MiB · surface #1
- Vulkan heap usage · 407.3 MiB
- Vulkan heap budget · 139.0 MiB · surface #2
- Profiler rings reserved · 120.0 MiB
- Vulkan swapchain · 90.8 MiB
- Vulkan color targets · 56.2 MiB
- Vulkan heap usage · 52.7 MiB · surface #1
- Surface Vulkan texture · 43.8 MiB · surface #14
- Surface Vulkan texture · 43.8 MiB · surface #23
- Vulkan canvas · 30.2 MiB
- Surface Vulkan texture · 30.0 MiB · surface #1

Heap by subsystem and call site (sampled)
- Sampler ran 30 s at mean 512 KiB · 9 live samples · sees 98% of live heap (allocations before it started are invisible) · 0 dropped
- untagged · 46.2 MiB

Top call sites by live bytes
- 22.0 MiB live · 22.0 MiB in last 60 s · <stilra_trace::profile::recorder::lane::Lane>::push · ??:? · untagged
  - via <stilra_trace::profile::recorder::lane::Lane>::push (??:?) ← stilra_trace::profile::recorder::push (??:?) ← <wm::state::State>::motion_with_delta (??:?) ← <wm::state::State>::device_records (??:?)
- 20.3 MiB live · 20.3 MiB in last 60 s · <stilra_trace::profile::recorder::pending::Pending>::finish · ??:? · untagged
  - via <stilra_trace::profile::recorder::pending::Pending>::finish (??:?) ← <std::sync::once::Once>::call_once_force::<<std::sync::once_lock::OnceLock<stilra_trace::profile::recorder::Snapshot>>::initialize<<std::sync::once_lock::OnceLock<stilra_trace::profile::recorder::Snapshot>>::get_or_init<<wm::profile::dump::Deferred>::get::{closure#0}>::{closure#0}, !>::{closure#0}>::{closure#0} (??:?) ← <std::sys::sync::once::futex::Once>::call (??:?) ← <std::sync::once_lock::OnceLock<stilra_trace::profile::recorder::Snapshot>>::initialize::<<std::sync::once_lock::OnceLock<stilra_trace::profile::recorder::Snapshot>>::get_or_init<<wm::profile::dump::Deferred>::get::{closure#0}>::{closure#0}, !> (??:?)
- 1.1 MiB live · 1.1 MiB in last 60 s · <wm::render::effects::backdrop::Image>::tile · ??:? · untagged
  - via <wm::render::effects::backdrop::Image>::tile (??:?) ← <wm::render::effects::cache::Cache>::tile (??:?) ← <wm::render::effects::cache::Cache>::paint (??:?) ← <wm::state::State>::compose_scene::<true> (??:?)
- 1.0 MiB live · 1.0 MiB in last 60 s · stilra_trace::profile::resources::start · ??:? · untagged
  - via stilra_trace::profile::resources::start (??:?) ← <wm::profile::Control>::apply_toggle (??:?) ← wm::run (??:?) ← wm::main (??:?)
- 0.7 MiB live · 0.7 MiB in last 60 s · <wayland_server::dispatch::ResourceData<wayland_server::protocol::wl_compositor::WlCompositor, ()> as wayland_backend::rs::server::ObjectData<wm::state::State>>::request · ??:? · untagged
  - via <wayland_server::dispatch::ResourceData<wayland_server::protocol::wl_compositor::WlCompositor, ()> as wayland_backend::rs::server::ObjectData<wm::state::State>>::request (??:?) ← <wayland_backend::rs::server_impl::common_poll::InnerBackend<wm::state::State>>::dispatch_events_for (??:?) ← <wayland_backend::rs::server_impl::common_poll::InnerBackend<wm::state::State>>::dispatch_all_clients (??:?) ← wm::run (??:?)
- 0.6 MiB live · 0.6 MiB in last 60 s · wm::profile::memory::kernel::write_process::<alloc::io::buffered::bufwriter::BufWriter<&mut std::fs::File>> · ??:? · untagged
  - via wm::profile::memory::kernel::write_process::<alloc::io::buffered::bufwriter::BufWriter<&mut std::fs::File>> (??:?) ← <<wm::profile::offload::Writer>::file<wm::profile::dump::dump::{closure#4}>::{closure#0} as core::ops::function::FnOnce<()>>::call_once::{shim:vtable#0} (??:?) ← std::sys::backtrace::__rust_begin_short_backtrace::<<wm::profile::offload::Writer>::start::{closure#0}, core::result::Result<(), core::io::error::Error>> (??:?) ← <std::thread::lifecycle::spawn_unchecked<<wm::profile::offload::Writer>::start::{closure#0}, core::result::Result<(), core::io::error::Error>>::{closure#1} as core::ops::function::FnOnce<()>>::call_once::{shim:vtable#0} (??:?)
- 0.5 MiB live · 0.5 MiB in last 60 s · <wayland_backend::rs::server_impl::handle::State<wm::state::State> as wayland_backend::rs::server_impl::handle::ErasedState>::insert_client · ??:? · untagged
  - via <wayland_backend::rs::server_impl::handle::State<wm::state::State> as wayland_backend::rs::server_impl::handle::ErasedState>::insert_client (??:?) ← <wayland_server::display::DisplayHandle>::insert_client (??:?) ← wm::session::socket::accept_clients (??:?) ← wm::run (??:?)

## Component heap by call site (sampled)
- .files-wrapped (40564) · sampler off
- .panel-wrapped (37689) · 0.4 MiB sampled live · 9 samples · mean 16 KiB · 30 s
  - 0.2 MiB · <stilra_os::atomic::AtomicWrite>::publish::<(), stilra_trace::profile::control::dump_component::{closure#7}, <stilra_os::atomic::AtomicWrite>::write_with<stilra_trace::profile::control::dump_component::{closure#7}>::{closure#0}> · ??:?
  - 0.0 MiB · stilra_desktop::ini::semicolon_list · ??:?
  - 0.0 MiB · <stilra_trace::profile::recorder::lane::Lane>::push · ??:?
  - 0.0 MiB · <stilra_desktop::applications::Applications>::find · ??:?
  - 0.0 MiB · <stilra_icons::root::Root>::has_directory · ??:?
  - 0.0 MiB · <panel::protocol::State>::sync_desktop · ??:?
  - 0.0 MiB · <stilra_desktop::entry::DesktopEntry>::parse · ??:?
- .stilra-notify-wrapped (37688) · 1.2 MiB sampled live · 8 samples · mean 16 KiB · 30 s
  - 0.8 MiB · <stilra_font::discovery::FontIndex>::panel_fonts · ??:?
  - 0.2 MiB · <stilra_os::atomic::AtomicWrite>::publish::<(), stilra_trace::profile::control::dump_component::{closure#7}, <stilra_os::atomic::AtomicWrite>::write_with<stilra_trace::profile::control::dump_component::{closure#7}>::{closure#0}> · ??:?
  - 0.0 MiB · <stilra_ui::text::shaper::Shaper>::shape · ??:?
  - 0.0 MiB · <stilra_font::discovery::FontIndex>::scan · ??:?
  - 0.0 MiB · <stilra_ui::text::Text>::label::<stilra_ui::text::Style, stilra_scale::Scale> · ??:?
  - 0.0 MiB · <std::path::Path>::_join · ??:?
- wallpaper (37687) · 0.3 MiB sampled live · 3 samples · mean 16 KiB · 30 s
  - 0.2 MiB · <stilra_os::atomic::AtomicWrite>::publish::<(), stilra_trace::profile::control::dump_component::{closure#7}, <stilra_os::atomic::AtomicWrite>::write_with<stilra_trace::profile::control::dump_component::{closure#7}>::{closure#0}> · ??:?
  - 0.0 MiB · <stilra_trace::profile::recorder::lane::Lane>::push · ??:?
- wm-portal (37703) · 0.3 MiB sampled live · 3 samples · mean 16 KiB · 30 s
  - 0.2 MiB · <stilra_os::atomic::AtomicWrite>::publish::<(), stilra_trace::profile::control::dump_component::{closure#7}, <stilra_os::atomic::AtomicWrite>::write_with<stilra_trace::profile::control::dump_component::{closure#7}>::{closure#0}> · ??:?
  - 0.0 MiB · <stilra_trace::profile::recorder::lane::Lane>::push · ??:?

## Memory

Peak PSS and change from first to last observation.
- Mapping attribution unavailable for this capture.

Largest resident sources by process

Tracked allocations (may overlap PSS and DRM totals)
- .wm-wrapped (37647) · Vulkan swapchain · 5120×1440 · 90.84 MiB peak · +0.00 MiB
- .wm-wrapped (37647) · Vulkan color targets · 5120×1440 · 56.25 MiB peak · +0.00 MiB
- .wm-wrapped (37647) · Surface Vulkan texture · firefox #23 · 43.75 MiB peak · +0.00 MiB
- .wm-wrapped (37647) · Surface Vulkan texture · thunderbird #14 · 43.75 MiB peak · +0.00 MiB
- .wm-wrapped (37647) · Vulkan canvas · 5120×1440 · 30.16 MiB peak · +0.00 MiB
- .wm-wrapped (37647) · Surface Vulkan texture · wallpaper #1 · 30.00 MiB peak · +0.00 MiB
- .wm-wrapped (37647) · Software canvas · 5120×1440 · 28.13 MiB peak · +0.00 MiB
- .wm-wrapped (37647) · Surface pixel copy · wallpaper #1 · 28.12 MiB peak · +0.00 MiB
- .wm-wrapped (37647) · Profiler rings resident · 22.00 MiB peak · +21.87 MiB
- wallpaper (37687) · Wallpaper packed pixels · #62 · 21.09 MiB peak · +0.00 MiB
- .wm-wrapped (37647) · Surface pixel copy · ? #10 · 13.77 MiB peak · +0.00 MiB
- .wm-wrapped (37647) · Surface pixel copy · firefox #23 · 13.77 MiB peak · +0.00 MiB

DRM client memory by region (resident when available)
- .wm-wrapped (37647) · DRM gtt · 109.51 MiB peak · +23.64 MiB
- .thunderbird-wr (37737) · DRM gtt · 12.02 MiB peak · +0.00 MiB
- .Discord-wrappe (37756) · DRM gtt · 2.00 MiB peak · +0.00 MiB
- .wm-wrapped (37647) · DRM cpu · 0.00 MiB peak · +0.00 MiB
- .thunderbird-wr (37737) · DRM cpu · 0.00 MiB peak · +0.00 MiB
- .Discord-wrappe (37756) · DRM cpu · 0.00 MiB peak · +0.00 MiB

Profiler ring storage
- .wm-wrapped (37647) · Profiler rings reserved · 120.00 MiB peak · +0.00 MiB
- .wm-wrapped (37647) · Profiler ring entries · 20.27 MiB peak · +20.19 MiB
- .panel-wrapped (37689) · Profiler rings reserved · 15.00 MiB peak · +0.00 MiB
- .stilra-notify- (37688) · Profiler rings reserved · 15.00 MiB peak · +0.00 MiB
- wallpaper (37687) · Profiler rings reserved · 15.00 MiB peak · +0.00 MiB
- wm-portal (37703) · Profiler rings reserved · 15.00 MiB peak · +0.00 MiB
- .panel-wrapped (37689) · Profiler ring entries · 0.00 MiB peak · +0.00 MiB
- wallpaper (37687) · Profiler ring entries · 0.00 MiB peak · +0.00 MiB
- .stilra-notify- (37688) · Profiler ring entries · 0.00 MiB peak · +0.00 MiB
- wm-portal (37703) · Profiler ring entries · 0.00 MiB peak · +0.00 MiB

Vulkan heap estimates
- .wm-wrapped (37647) · Vulkan heap budget · heap 0 · 23976.54 MiB peak · -296.86 MiB
- .wm-wrapped (37647) · Vulkan heap budget · heap 1 · 11944.84 MiB peak · -16.02 MiB
- .wm-wrapped (37647) · Vulkan heap usage · heap 0 · 407.28 MiB peak · +144.11 MiB
- .wm-wrapped (37647) · Vulkan heap budget · heap 2 · 156.97 MiB peak · -18.00 MiB
- .wm-wrapped (37647) · Vulkan heap usage · heap 1 · 52.72 MiB peak · +23.64 MiB
- .wm-wrapped (37647) · Vulkan heap usage · heap 2 · 0.83 MiB peak · +0.13 MiB

## Wakeup sources
- wm (37647) · evdev: Logitech PRO X 2 · 175.2/s · 5606 total · handler 40.7 ms total, p50 <8 µs, p99 <16 µs
- wm (37647) · wayland clients · 122.1/s · 3907 total · handler 415.5 ms total, p50 <32 µs, p99 <8192 µs
- wm (37647) · drm flip events · 94.2/s · 3014 total · handler 19.0 ms total, p50 <8 µs, p99 <32 µs
- wm (37647) · gpu complete · 59.0/s · 1888 total · handler 26.6 ms total, p50 <16 µs, p99 <32 µs
- wm (37647) · repaint timer · 54.9/s · 1756 total · handler 8.7 ms total, p50 <8 µs, p99 <16 µs
- .stilra-notify-wrapped (37688) · deadline timer · 26.6/s · 851 total
- .panel-wrapped (37689) · wayland connection · 17.3/s · 555 total
- wm (37647) · xwayland wire · 3.1/s · 99 total · handler 0.1 ms total, p50 <0 µs, p99 <8 µs
- .stilra-notify-wrapped (37688) · wayland connection · 2.4/s · 76 total
- wm (37647) · token 288230376151711744 · 0.8/s · 24 total · handler 0.3 ms total, p50 <16 µs, p99 <32 µs
- wm (37647) · client accept · 0.7/s · 23 total · handler 1.3 ms total, p50 <64 µs, p99 <128 µs
- wm (37647) · token 36028797018963968 · 0.5/s · 15 total · handler 17.5 ms total, p50 <2048 µs, p99 <2048 µs

## Surface identities
- #1 · — · layer:wallpaper · wallpaper pid 37687
- #2 · — · layer:panel · .panel-wrapped pid 37689
- #3 · — · other · thunderbird pid 37737
- #4 · — · other · thunderbird pid 37737
- #5 · — · other · .Discord-wrapped pid 37756
- #6 · — · other · .Discord-wrapped pid 37756
- #7 · — · other · .Discord-wrapped pid 37756
- #8 · — · other · — pid —
- #9 · discord · toplevel · .Discord-wrapped pid 37756
- #14 · thunderbird · toplevel · thunderbird pid 37737
- #10 · — · subsurface · thunderbird pid 37737
- #15 · — · subsurface · thunderbird pid 37737
- #18 · — · other · firefox pid 39398
- #19 · — · other · firefox pid 39398
- #23 · firefox · toplevel · firefox pid 39398
- #20 · — · subsurface · firefox pid 39398
- #24 · — · subsurface · firefox pid 39398
- #25 · — · other · firefox pid 39398
- #26 · — · other · firefox pid 39398
- #27 · steam · other · — pid 38862
- #28 · steam · other · — pid 38862
- #59 · files · toplevel · .files-wrapped pid 40564
- #60 · — · subsurface · .files-wrapped pid 40564
- #61 · — · subsurface · .files-wrapped pid 40564

## Memory snapshot
- wm heap · RSS 412292 KiB · anon PSS 260404 KiB
- Surface #1 held 2× (memory:Surface Vulkan texture, memory:Surface pixel copy): 60948480 B counted in several categories
- Surface #2 held 2× (memory:Surface Vulkan texture, memory:Surface pixel copy): 1264512 B counted in several categories
- Surface #14 held 2× (memory:Surface Vulkan texture, memory:Surface pixel copy): 45875200 B counted in several categories
- Surface #23 held 2× (memory:Surface Vulkan texture, memory:Surface pixel copy): 60315616 B counted in several categories
- Surface #27 held 2× (memory:Surface Vulkan texture, memory:Surface pixel copy): 7529344 B counted in several categories
- Surface #28 held 2× (memory:Surface Vulkan texture, memory:Surface pixel copy): 15073040 B counted in several categories
- Surface #59 held 2× (memory:Surface Vulkan texture, memory:Surface pixel copy): 15078784 B counted in several categories

## Profiler overhead
- Resource sampler · 4 Hz · 0.2428% of one core · 183144 B resident
- Trace rings · 125827944 B reserved · 23068672 B resident · 21264408 B used (17% of reserved) · 0 overwritten
- Dump blocked the compositor loop 5.043 ms
Per process:
- .files-wrapped (40564) · rings 0 B reserved / 0 B resident / 0 B occupied · sampler 4 Hz 0.000% of one core
- .panel-wrapped (37689) · rings 15727360 B reserved / 22528 B resident / 2112 B occupied · sampler 4 Hz 0.000% of one core
- .stilra-notify-wrapped (37688) · rings 15727360 B reserved / 22528 B resident / 880 B occupied · sampler 4 Hz 0.000% of one core
- wallpaper (37687) · rings 15727360 B reserved / 22528 B resident / 1232 B occupied · sampler 4 Hz 0.000% of one core
- wm-portal (37703) · rings 15727360 B reserved / 22528 B resident / 880 B occupied · sampler 4 Hz 0.000% of one core
- wm (37647) · rings 125827944 B reserved / 23068672 B resident / 21264408 B occupied · sampler 4 Hz 0.243% of one core (heavy 4587 µs/tick, light 256 µs/tick)

## Commit rate and wakes

- 134 commits/s vs 541 loop wakes/s · 12572 of 16305 wakes carried no client commit (frame, GPU, timer or input wakes)
- Wakes by token: evdev input device (slot 0) (18014398509481984) 185/s, wayland clients (2) 129/s, drm flip events (6) 100/s, repaint timer (7) 58/s, wayland client or backend fd (1152921504606846978) 58/s

| Surface | pid | Commits/s | Wakes | Commits/wake | Applied | Coalesced | Buffer | Fenced | Subsurface (sync) | Held |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- | ---: | ---: | ---: |
| ? #20 | 39398 | 112.0 | 3287 | 1.03 | 3374 | 0 | dmabuf 872/none 2502 | 0 | 3370 (0) | 0 |
| panel #2 | 37689 | 6.4 | 193 | 1.00 | 193 | 0 | shm 193 | 0 | 0 (0) | 0 |
| steam #27 | — | 2.9 | 86 | 1.00 | 86 | 0 | none 1/shm 85 | 0 | 0 (0) | 0 |
| steam #28 | — | 2.3 | 69 | 1.00 | 69 | 0 | none 1/shm 68 | 0 | 0 (0) | 0 |
| firefox #23 | 39398 | 2.2 | 67 | 1.00 | 67 | 0 | none 14/shm 53 | 0 | 0 (0) | 0 |
| notifications #17 | 37688 | 1.4 | 43 | 1.00 | 43 | 0 | none 1/shm 42 | 0 | 0 (0) | 0 |
| files #59 | 40564 | 1.1 | 32 | 1.00 | 32 | 0 | none 1/shm 31 | 0 | 0 (0) | 0 |
| ? #10 | 37737 | 0.7 | 18 | 1.17 | 21 | 0 | dmabuf 2/none 19 | 0 | 21 (0) | 0 |
| discord #9 | 37756 | 0.3 | 10 | 1.00 | 10 | 0 | dmabuf 10 | 10 | 0 (0) | 0 |
| ? #31 | 39998 | 0.1 | 3 | 1.33 | 4 | 0 | none 4 | 0 | 0 (0) | 0 |
| ? #32 | 39998 | 0.1 | 3 | 1.33 | 4 | 0 | none 4 | 0 | 0 (0) | 0 |
| ? #33 | 39998 | 0.1 | 3 | 1.33 | 4 | 0 | none 4 | 0 | 0 (0) | 0 |

Per client: commits/s · loop wakes carrying a commit/s · commits/wake
- pid 39398 · 114.2 commits/s · 109.1 wakes/s · 1.05 commits/wake · 3 surfaces
- pid 37689 · 6.4 commits/s · 6.4 wakes/s · 1.00 commits/wake · 1 surfaces
- pid ? · 5.1 commits/s · 3.4 wakes/s · 1.50 commits/wake · 2 surfaces
- pid 37688 · 1.4 commits/s · 1.4 wakes/s · 1.00 commits/wake · 1 surfaces
- pid 40564 · 1.1 commits/s · 1.1 wakes/s · 1.00 commits/wake · 1 surfaces
- pid 37737 · 0.7 commits/s · 0.6 wakes/s · 1.22 commits/wake · 2 surfaces
- pid 39998 · 0.7 commits/s · 0.5 wakes/s · 1.38 commits/wake · 6 surfaces
- pid 40163 · 0.7 commits/s · 0.5 wakes/s · 1.38 commits/wake · 6 surfaces

## Keyboard (5 inferred frame matches)
- Delivery→commit 8.58/102.35/102.35/102.35 ms · dispatch→present 104.83/872.22/872.22/872.22 ms

## Apps and surfaces (applied commits/s and latency in ms)
- panel · 6.40 · 8.67/9.70/49.16/54.66
- steam · 5.14 · 8.67/12.33/3911.87/4604.25
- firefox · 2.22 · 7.99/33.55/769.87/769.87
- notifications · 1.43 · 8.54/13.28/54.63/54.63
- files · 1.06 · 8.21/16.53/19.14/19.14
- discord · 0.33 · 9.58/18.98/18.98/18.98
- thunderbird · 0.03 · 18.60/18.60/18.60/18.60
- wallpaper · 0.00 · —
- .firefox-wrappe #20 (pid 39398) · 111.96 · 8.21/8.69/15.95/752.53
- panel #2 (pid 37689) · 6.40 · 8.67/9.70/49.16/54.66
- steam #27 (pid 38862) · 2.85 · 8.65/8.70/4604.25/4604.25
- steam #28 (pid 38862) · 2.29 · 8.68/13.38/3911.87/3911.87
- firefox #23 (pid 39398) · 2.22 · 7.99/33.55/769.87/769.87
- notifications #17 (pid 37688) · 1.43 · 8.54/13.28/54.63/54.63
- files #59 (pid 40564) · 1.06 · 8.21/16.53/19.14/19.14
- .thunderbird-wr #10 (pid 37737) · 0.70 · 8.67/9687.81/9687.81/9687.81
- discord #9 (pid 37756) · 0.33 · 9.58/18.98/18.98/18.98
- ? #31 (pid 39998) · 0.13 · —
- ? #32 (pid 39998) · 0.13 · —
- ? #33 (pid 39998) · 0.13 · —
- ? #34 (pid 39998) · 0.13 · —
- ? #45 (pid 40163) · 0.13 · —
- ? #46 (pid 40163) · 0.13 · —
- ? #47 (pid 40163) · 0.13 · —
- ? #48 (pid 40163) · 0.13 · —
- ? #53 (pid 40405) · 0.13 · —
- ? #54 (pid 40405) · 0.13 · —
- ? #55 (pid 40405) · 0.13 · —
- ? #56 (pid 40405) · 0.13 · —
- ? #29 (pid 39998) · 0.10 · —
- ? #30 (pid 39998) · 0.10 · —
- ? #35 (pid 39996) · 0.10 · —

## Vulkan passes

| Pass | p50 ms | p99 ms | GPU share |
| --- | ---: | ---: | ---: |
| gpu-scene | 0.012 | 0.187 | 38.5% |
| gpu-hdr-light | 0.007 | 0.077 | 22.6% |
| gpu-hdr-code | 0.007 | 0.084 | 22.5% |
| gpu-upload | 0.002 | 0.019 | 9.5% |
| gpu-output | 0.004 | 0.010 | 6.6% |
| gpu-effects | 0.000 | 0.000 | 0.1% |
| gpu-hdr-scene | 0.000 | 0.000 | 0.1% |
| gpu-blur-vertical | 0.018 | 0.018 | 0.0% |
| gpu-backdrop | 0.013 | 0.013 | 0.0% |
| gpu-blur-horizontal | 0.013 | 0.013 | 0.0% |
| gpu-blur-downsample | 0.013 | 0.013 | 0.0% |

## Costly clients

Ranked by compositor span time plus attributed GPU time.

| Surface | wm CPU ms | GPU ms | Commits/s | Steady-state warnings |
| --- | ---: | ---: | ---: | --- |
| firefox #23 | 16.595 | 18.645 | 2.2 | — |
| wallpaper #1 | 12.240 | 21.884 | 0.0 | — |
| ? #20 | 4.776 | 11.312 | 112.0 | — |
| thunderbird #14 | 8.304 | 2.891 | 0.0 | — |
| files #59 | 4.681 | 3.463 | 1.1 | full-upload |
| panel #2 | 3.411 | 1.703 | 6.4 | — |
| steam #27 | 1.340 | 1.376 | 2.9 | — |
| steam #28 | 0.956 | 1.519 | 2.3 | — |
| discord #9 | 1.042 | 0.145 | 0.3 | — |
| notifications #17 | 0.463 | 0.289 | 1.4 | — |
| ? #10 | 0.007 | 0.169 | 0.7 | — |
| ? #19 | 0.000 | 0.000 | 0.0 | — |
| ? #29 | 0.000 | 0.000 | 0.1 | — |
| ? #30 | 0.000 | 0.000 | 0.1 | — |
| ? #31 | 0.000 | 0.000 | 0.1 | — |
| ? #32 | 0.000 | 0.000 | 0.1 | — |
| ? #33 | 0.000 | 0.000 | 0.1 | — |
| ? #34 | 0.000 | 0.000 | 0.1 | — |
| ? #35 | 0.000 | 0.000 | 0.1 | — |
| ? #36 | 0.000 | 0.000 | 0.1 | — |
| ? #37 | 0.000 | 0.000 | 0.1 | — |
| ? #38 | 0.000 | 0.000 | 0.1 | — |
| ? #39 | 0.000 | 0.000 | 0.1 | — |
| ? #40 | 0.000 | 0.000 | 0.1 | — |
| ? #41 | 0.000 | 0.000 | 0.1 | — |

## Surface uploads

| Surface | Uploads | Full | Bytes | Rects | Staging pool hit/miss | Staged / pinned bytes | GPU copy ms |
| --- | ---: | ---: | ---: | ---: | --- | --- | ---: |
| files #59 | 29 | 4 | 56,685,744 | 29 | 7/1 | 55,579,488 / 1,106,256 | 2.737 |
| firefox #23 | 1 | 1 | 43,685,024 | 1 | 0/1 | 43,685,024 / 0 | 1.971 |
| thunderbird #14 | 1 | 1 | 43,685,024 | 1 | 0/1 | 43,685,024 / 0 | 2.258 |
| steam #28 | 76 | 2 | 22,056,800 | 106 | 29/2 | 0 / 11,748,200 | 0.990 |
| steam #27 | 85 | 3 | 20,019,940 | 86 | 0/0 | 0 / 20,019,940 | 1.220 |
| panel #2 | 1585 | 0 | 4,027,940 | 190 | 169/16 | 0 / 58,896 | 1.301 |
| notifications #17 | 115 | 1 | 1,920,960 | 9 | 5/4 | 213,440 / 0 | 0.137 |

## Why not lazy

- steam · 0/2 surfaces textured-only now · size ×2, hidden ×2, texture ×2, alpha ×1, bit20 ×1, bit19 ×1 · dwell hidden 53%, bit20 22%, size 12%, texture 12%
- firefox · 0/1 surfaces textured-only now · size ×1, alpha ×1, hidden ×1, resample ×1, texture ×1, bit20 ×1, bit19 ×1 · dwell resample 27%, texture 27%, bit20 27%, bit19 18%
- thunderbird · 0/1 surfaces textured-only now · resample ×1, texture ×1, bit20 ×1 · dwell resample 33%, texture 33%, bit20 33%
- files · 0/1 surfaces textured-only now · size ×1, alpha ×1, hidden ×1, texture ×1, bit20 ×1, bit19 ×1 · dwell bit20 60%, bit19 39%, size 0%, alpha 0%
- panel · 1/1 surfaces textured-only now · banner ×1, bit19 ×1, texture ×1 · dwell lazy 64%, bit19 15%, banner 13%, texture 7%
- notifications · 1/1 surfaces textured-only now · size ×1, alpha ×1, hidden ×1, banner ×1, texture ×1, bit19 ×1 · dwell lazy 82%, banner 9%, texture 9%, bit19 0%

## Viewport damage

- panel #2 · surface damage 6200 px → buffer 72×116+0+175 (7.0% of buffer)
- discord #9 · surface damage 683750 px → buffer 1257×718+0+0 (49.9% of buffer)
- notifications #17 · surface damage 40320 px → buffer 368×145+0+0 (100.0% of buffer)

## Viewport damage fallbacks (whole buffer uploaded)

- discord #9 · geometry changed this commit ×2
- notifications #17 · geometry changed this commit ×1

## Idle (0 gaps of at least 2 s, presentation)
No full sampling intervals inside measured idle gaps.
