# Performance guidance: rationale and sources

Lookup only; read the relevant section when an optimization needs explanation. [Performance](../performance/performance.md) remains the compact policy. Sources checked 2026-12-08. These are engineering recommendations, not measured findings about Stilra or proof of model reliability. Framework examples explain risks; they do not prescribe new dependencies.

## Work selection

Find the expensive path and predict the effect of one change. Removing redundant work, choosing a suitable algorithm and improving data locality are useful candidates; none is an automatic improvement. Avoid blanket clone removal, new allocators, unsafe shortcuts or parallelism without evidence. The Rust Performance Book emphasizes measured hot paths and algorithm/data-structure choices; Gregg's methodology connects hypotheses to workload and bottleneck evidence. [Rust principles](https://nnethercote.github.io/perf-book/general-tips.html), [methodology](https://www.brendangregg.com/methodology.html).

## Idle and scheduling

Wait for events or a real deadline when no work is pending. Winit distinguishes unconditional polling, event waits and deadline waits, while explicitly allowing VSync-driven polling for continuous rendering. The generic rule therefore preserves the existing presentation scheduler. Adding sleeps, throttling input or disabling necessary timers is not a substitute for removing unnecessary work. [Winit control flow](https://docs.rs/winit/latest/winit/event_loop/enum.ControlFlow.html).

## Workers and cancellation

Bound admitted work as well as running workers: a semaphore can otherwise leave unlimited tasks waiting. Bound payload memory as well as item count; decide overload behavior without blocking input or dropping required operations. Tokio documents memory exhaustion from unbounded channels and unlimited queue growth behind its blocking-thread limit. [Unbounded channels](https://docs.rs/tokio/latest/tokio/sync/mpsc/fn.unbounded_channel.html), [blocking pool](https://docs.rs/tokio/latest/tokio/runtime/struct.Builder.html#method.max_blocking_threads).

Cancellation must preserve partial I/O, mutations and cleanup. Dropping a Tokio task handle detaches it; started blocking work cannot simply be aborted. Our derived rule is to check the request/input generation when publishing results, even after cancellation was requested. Use existing ownership and shutdown mechanisms. [Task handles](https://docs.rs/tokio/latest/tokio/task/struct.JoinHandle.html), [blocking tasks](https://docs.rs/tokio/latest/tokio/task/fn.spawn_blocking.html), [cancellation safety](https://docs.rs/tokio/latest/tokio/macro.select.html#cancellation-safety).

## Memory and reuse

Before caching, identify every input that changes the result, its owner, invalidation and an eviction budget. For rendered data, relevant inputs may include content generation, geometry, scale, effects and theme. This is a conservative design recommendation; actual dependencies come from the implementation.

Retained capacity is not automatically a leak. Rust documents that clearing a vector preserves its allocation and shrinking can reallocate. Investigate ownership and exceptional growth; retain useful bounded storage, reclaim obsolete resources, and avoid shrinking and regrowing every frame. [Vec capacity](https://doc.rust-lang.org/stable/std/vec/struct.Vec.html#capacity-and-reallocation), [clear](https://doc.rust-lang.org/stable/std/vec/struct.Vec.html#method.clear), [shrink](https://doc.rust-lang.org/stable/std/vec/struct.Vec.html#method.shrink_to_fit).

## Rendering and synchronization

Skipping painting must not skip applicable commit processing, capture, callbacks or release handling. Wayland distinguishes frame pacing from buffer release and defines committed damage coordinates. Preserve visibility-sensitive scheduling; do not emit every callback unconditionally. [Wayland protocol](https://wayland.freedesktop.org/docs/html/apa.html).

An output buffer may contain an older frame. EGL buffer age illustrates why repair needs that buffer's history; unknown contents require reconstruction. Applying this invariant to other backends is an engineering inference, not a requirement to use EGL. [Buffer age](https://registry.khronos.org/EGL/extensions/EXT/EGL_EXT_buffer_age.txt).

Khronos shows that device/queue-wide idle waits can serialize rendering. Replace them only when narrower completion tracking still protects resource reuse and dependencies. Keep necessary recovery/teardown waits. CPU submission duration cannot stand in for GPU execution or presentation time. [Waits and fences](https://docs.vulkan.org/samples/latest/samples/performance/wait_idle/README.html), [timestamp queries](https://docs.vulkan.org/samples/latest/samples/api/timestamp_queries/README.html).

## Measurement

Compare production-equivalent optimized builds under matching conditions and repeat the affected workloads. Report spread and treat differences indistinguishable from noise as inconclusive. Measure actual event/frame latencies: percentiles of per-run averages are not input-latency percentiles. Google Benchmark describes repeated-run aggregates and interleaving; these inform the policy without prescribing that library. [Benchmark guide](https://google.github.io/benchmark/user_guide.html#reporting-statistics), [representative workloads](https://nnethercote.github.io/perf-book/benchmarking.html).

PSS apportions resident mappings; it is not an allocation count or complete GPU-memory total. Keep metrics separate. Context-switch counts are not actual wakeup counts; identify proxies, or use appropriate scheduler events. [Linux procfs](https://docs.kernel.org/filesystems/proc.html), [process status](https://man7.org/linux/man-pages/man5/proc_pid_status.5.html), [scheduler event tracing](https://docs.kernel.org/trace/events.html).

Profiling changes the workload; match instrumentation and assess overhead, confirming without tracing when practical. Lavapipe is software Vulkan using LLVMpipe. Record the actual renderer; software tests establish results for that environment, not physical-GPU speed or driver behavior. [Profiler overhead](https://www.brendangregg.com/offcpuanalysis.html#Overhead), [Mesa implementation](https://docs.mesa3d.org/sourcetree.html).

## Apply only the relevant checks

Use the existing verification workflow. Choose tests for the changed invariant: warm/cold cache plus invalidation, overload plus stale-result rejection, or resize/scale/uncover plus buffer reuse. Check idle-to-active responsiveness and eventual cleanup when affected. These are proposed acceptance cases, not a mandatory suite for every edit. Reuse scoped evidence; do not invent fixed percentages or claim gains without a reproducible result.

Keep this rationale outside startup instructions and required context dependencies. Add a new compact rule only for a distinct, evidenced failure mode; keep mechanisms and source detail here.
