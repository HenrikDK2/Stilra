//! What a commit's acquire point still waits for.
use super::Acquire;
use crate::fence::wait_or;
use stilra_sys_display::drm::syncobj::PointState;
use wayland_server::Resource;
use wm_commit_model::readback::TOKEN;
use wm_state::State;

/// The kernel refused the wait on an acquire point; the client got the protocol error.
#[derive(Debug)]
pub struct AcquireRefused;

/// `State` operations of this module.
pub trait SyncobjAcquireStateOps {
    /// Takes the acquire point of the commit being applied to `index` and reports how
    /// far it got. An unsubmitted point gets an eventfd watched by `dma_poll`; a
    /// pending fence is not watched here. Posts an error and returns `Err` when the
    /// kernel refuses.
    fn take_acquire(&mut self, index: usize) -> Result<Acquire, AcquireRefused>;
}

impl SyncobjAcquireStateOps for State {
    fn take_acquire(&mut self, index: usize) -> Result<Acquire, AcquireRefused> {
        let surface = &mut self.surfaces[index];
        let is_sub = surface.sub.is_some();
        let has_buffer = surface.staged.buffer.as_set().is_some();

        let Some(sync) = surface.sync.as_mut() else {
            return Ok(Acquire::Implicit);
        };

        let points = if is_sub {
            &mut sync.cached
        } else {
            &mut sync.pending
        };

        if !has_buffer {
            let cleared = std::mem::take(points);
            self.sync.release.syncobj.signal_now(cleared.release);
            return Ok(Acquire::Implicit);
        }

        let Some(point) = points.acquire.take() else {
            return Ok(Acquire::Implicit);
        };

        points.release = None;

        let open = || {
            Ok(match point.timeline.state(point.value)? {
                PointState::Signaled => Acquire::Signaled,
                PointState::Pending(fence) => Acquire::Fence(fence),
                PointState::Unsubmitted => Acquire::Unsubmitted(point.timeline.watch_point(
                    point.value,
                    &self.sync.poll,
                    TOKEN,
                )?),
            })
        };

        wait_or(open, || Acquire::Signaled).map_err(|_| {
            self.surfaces[index]
                .obj
                .post_error(0u32, "cannot wait on the acquire point");
            AcquireRefused
        })
    }
}
