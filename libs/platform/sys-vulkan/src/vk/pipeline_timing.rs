use std::cell::Cell;
use stilra_sys::time::monotonic_ns;

/// CPU duration in a Vulkan graphics pipeline build or a renderer cache lookup.
/// ```
/// # fn report(timing: stilra_sys_vulkan::vk::PipelineTiming) {
/// println!("pipeline activity at {} ns", timing.start_ns);
/// # }
/// ```
pub struct PipelineTiming {
    pub context: u64,
    pub start_ns: u64,
    pub duration_ns: u64,
    pub cache: Option<(bool, u32, u64)>,
}

#[derive(Clone, Copy)]
struct Observer {
    context: u64,
    report: fn(PipelineTiming),
}

thread_local! {
    static OBSERVER: Cell<Option<Observer>> = const { Cell::new(None) };
}

/// Observe pipeline work on this thread while `run` executes.
pub fn profile_pipelines<T>(
    context: u64,
    report: fn(PipelineTiming),
    run: impl FnOnce() -> T,
) -> T {
    struct Restore(Option<Observer>);

    impl Drop for Restore {
        fn drop(&mut self) {
            OBSERVER.set(self.0);
        }
    }

    let _restore = Restore(OBSERVER.replace(Some(Observer { context, report })));

    run()
}

impl super::Canvas {
    /// Create and discard independent graphics pipelines for a cold setup measurement.
    pub fn measure_pipeline_setup(&self) -> std::io::Result<()> {
        super::QuadPipelines::new(self.target.graphics.device.clone()).map(drop)
    }
}

pub(super) struct Measure {
    observer: Observer,
    start_ns: u64,
}

impl Measure {
    pub fn start() -> Option<Self> {
        Some(Self {
            observer: OBSERVER.get()?,
            start_ns: monotonic_ns(),
        })
    }

    pub fn finish(self, cache: Option<(bool, u32, u64)>) {
        (self.observer.report)(PipelineTiming {
            context: self.observer.context,
            start_ns: self.start_ns,
            duration_ns: monotonic_ns() - self.start_ns,
            cache,
        });
    }
}
