//! Optional host intervals. Use the slot's own queue timestamps so no
//! clock or trace callback runs between returning from submit and waiting.
use super::super::super::submission::Submission;
use std::{io::Result, ops::Range, os::fd::OwnedFd};
use stilra_sys::time::monotonic_ns;

type Interval = Option<Range<u64>>;
type Field = fn(&mut TextureReadTiming) -> &mut Interval;

/// Host wall-clock intervals in monotonic nanoseconds, never device execution time.
/// Absent stages were not reached or their clock bounds were unavailable.
/// ```
/// # fn report(t: &stilra_sys_vulkan_commit::commit_copy::download::timing::TextureReadTiming) {
/// if let Some(wait) = &t.fence {
///     println!("fence wait {} ns", wait.end - wait.start);
/// }
/// # }
/// ```
#[derive(Default)]
pub struct TextureReadTiming {
    pub previous: Interval,
    pub allocation: Interval,
    pub import: Interval,
    pub staging: Interval,
    pub record: Interval,
    pub queue: Interval,
    pub export: Interval,
    pub fence: Interval,
    pub copy: Interval,
    pub overlay: Interval,
}

pub trait Observe {
    #[inline]
    fn measure<T>(&mut self, _field: Field, run: impl FnOnce() -> T) -> T {
        run()
    }

    #[inline]
    fn submit(&mut self, slot: &mut Submission) -> Result<OwnedFd> {
        slot.submit()
    }

    #[inline]
    fn waited(&mut self) {}
}

// The ordinary API monomorphizes to the underlying work, with no clock reads.
impl Observe for () {}

impl Observe for TextureReadTiming {
    fn measure<T>(&mut self, field: Field, run: impl FnOnce() -> T) -> T {
        let start = monotonic_ns();
        let result = run();
        *field(self) = Some(start..monotonic_ns());
        result
    }

    #[inline]
    fn submit(&mut self, slot: &mut Submission) -> Result<OwnedFd> {
        let (result, timing) = slot.timed_download();
        if let Some(timing) = timing {
            self.queue = Some(timing.submit_ns..timing.queued_ns);
            self.export = Some(timing.export_ns..timing.exported_ns);
        }
        result
    }

    #[inline]
    fn waited(&mut self) {
        if let Some(export) = &self.export {
            self.fence = Some(export.end..monotonic_ns());
        }
    }
}
