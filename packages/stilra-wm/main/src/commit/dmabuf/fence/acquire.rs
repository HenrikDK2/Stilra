//! Acquire fences of deferred dma-buf commits live in `wm_window::fence`; their tests need the
//! whole compositor.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_window::fence::set_export_supported;
pub(crate) use wm_window::fence::{DmabufFenceAcquireStateOps, gate_passed};

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use std::os::fd::{AsFd as _, AsRawFd};
    use stilra_sys_dmabuf::dmabuf::sync_file_ready;

    #[stilra_unit::test]
    fn persistent_fence_timer_reuses_fd_and_disarms_lazily_on_expiry() {
        let (harness, _client) = crate::testing::PassHarness::new(false);
        let (_display, mut state) = harness.into_parts();
        let first = fence_timeout(&state.sync.poll, &mut state.sync.fence_timer).unwrap();
        let first_fd = first.as_fd().as_raw_fd();
        drop(first);

        // Unexpired timer stays lazily armed to avoid per-commit timerfd_settime churn.
        state.settle_fence_timer();
        assert!(state.sync.fence_timer.is_some());

        // Next commit reuses the exact same registered timerfd without recreating or re-arming it.
        let second = fence_timeout(&state.sync.poll, &mut state.sync.fence_timer).unwrap();
        assert_eq!(second.as_fd().as_raw_fd(), first_fd);
        assert!(!sync_file_ready(second.as_fd()).unwrap());

        // Once the timer fires with no holders, settle_fence_timer drains and disarms it.
        second.set(1).unwrap();
        while !sync_file_ready(second.as_fd()).unwrap() {
            std::thread::yield_now();
        }
        drop(second);

        state.settle_fence_timer();
        assert!(state.sync.fence_timer.is_none());
    }
}
#[cfg(feature = "unit-tests")]
pub(crate) use wm_window::fence::fence_timeout;
