use super::frame_trace;
use crate::render::views::frame::ViewsFrameState as _;
use std::io;
use stilra_sys_display::drm;
use wm_scanout_model::flip_mode::FlipMode;

const FLAGS: u32 = drm::PAGE_FLIP_EVENT | drm::NONBLOCK;

/// A page flip event can arrive before DRM finishes the previous commit.
/// Only remember that a redraw is due. A session lock or client update can
/// invalidate every plane of the rejected request before the timer fires.
/// The count of consecutive rejected flips the compositor recovers from by a modeset.
#[derive(Default)]
pub(super) struct Retry(bool, u8);

/// Rejected flips in a row recovered by a modeset before the rejection ends the session.
const RECOVERIES: u8 = 3;

impl Retry {
    pub(super) fn ready(&self, phase: wm_kms_api::phase::Phase, due: bool) -> bool {
        phase == wm_kms_api::phase::Phase::Active && (!self.pending() || due)
    }

    pub(super) fn cancel(&mut self) {
        self.0 = false;
    }

    pub(super) fn pending(&self) -> bool {
        self.0
    }

    /// Whether the frame repaints: a busy flip, or a rejection of a plain flip.
    pub(super) fn defers(&mut self, modeset: bool, rejected: bool) -> bool {
        self.pending() || (!modeset && rejected && self.recover())
    }

    /// A rejected plain flip (a driver hiccup after a GPU stall, not a lost output) is
    /// recovered by committing the next frame as a full modeset. Fatal after
    /// [`RECOVERIES`] rejections without a flip landing in between.
    pub(super) fn recover(&mut self) -> bool {
        if self.1 >= RECOVERIES {
            return false;
        }

        self.1 += 1;
        true
    }

    pub(super) fn submit(
        &mut self,
        mode: &mut FlipMode,
        seq: u64,
        asynchronous: bool,
        mut commit: impl FnMut(u32, u64) -> io::Result<()>,
    ) -> io::Result<()> {
        let retrying = std::mem::take(&mut self.0);
        let vsync = if *mode == FlipMode::AsyncRejected {
            FlipMode::AsyncRejected
        } else if asynchronous {
            match frame_trace::atomic(seq, false, || commit(FLAGS | drm::PAGE_FLIP_ASYNC, seq)) {
                Ok(()) => {
                    *mode = FlipMode::Async;
                    self.1 = 0;
                    return Ok(());
                }
                // Busy says nothing about support for async flips.
                Err(e) if e.raw_os_error() == Some(frame_trace::EBUSY) => FlipMode::Vsync,
                Err(_) => FlipMode::AsyncRejected,
            }
        } else {
            FlipMode::Vsync
        };

        match frame_trace::atomic(seq, false, || commit(FLAGS, seq)) {
            Ok(()) => self.1 = 0,
            Err(e) if !retrying && e.raw_os_error() == Some(frame_trace::EBUSY) => self.0 = true,
            Err(e) => return Err(e),
        }

        *mode = vsync;
        Ok(())
    }
}

pub(super) fn rejected(state: &crate::State, error: io::Error) -> Box<dyn std::error::Error> {
    let seq = state.clock.seq;
    stilra_trace::profile::instant!(
        "frame-rejected",
        [
            seq,
            u64::from(state.drawn_output().id),
            state.drawn_output().refresh_period_ns(),
            1
        ]
    );
    format!("KMS page flip {seq} rejected ({error})").into()
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    fn busy() -> io::Error {
        io::Error::from_raw_os_error(frame_trace::EBUSY)
    }

    #[stilra_unit::test]
    fn busy_flip_keeps_the_same_event_and_retries_only_once() {
        let mut retry = Retry::default();
        let mut mode = FlipMode::Vsync;
        let mut attempts = Vec::new();
        let mut commit = |flags, seq| {
            attempts.push((flags, seq));
            if attempts.len() == 1 {
                Err(busy())
            } else {
                Ok(())
            }
        };

        assert!(retry.submit(&mut mode, 37, false, &mut commit).is_ok());
        assert!(retry.pending());
        assert!(!retry.ready(wm_kms_api::phase::Phase::Active, false));
        assert!(retry.ready(wm_kms_api::phase::Phase::Active, true));
        retry.submit(&mut mode, 37, false, &mut commit).unwrap();
        assert!(!retry.pending());
        assert_eq!(attempts, [(drm::PAGE_FLIP_EVENT | drm::NONBLOCK, 37); 2]);
    }

    #[stilra_unit::test]
    fn persistent_busy_and_non_busy_failures_stay_fatal() {
        let mut retry = Retry::default();
        let mut mode = FlipMode::Vsync;
        assert!(
            retry
                .submit(&mut mode, 1, false, |_, _| Err(busy()))
                .is_ok()
        );
        let error = retry
            .submit(&mut mode, 1, false, |_, _| Err(busy()))
            .unwrap_err();
        assert_eq!(error.raw_os_error(), Some(frame_trace::EBUSY));
        assert!(!retry.pending());

        let result = retry.submit(&mut mode, 2, false, |_, _| {
            Err(io::ErrorKind::PermissionDenied.into())
        });
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert!(!retry.pending());
    }

    #[stilra_unit::test]
    fn rejected_flips_recover_by_modeset_a_few_times_then_stay_fatal() {
        let mut retry = Retry::default();
        let mut mode = FlipMode::Vsync;
        let reject = |_, _| Err(io::ErrorKind::InvalidInput.into());

        for _ in 0..RECOVERIES {
            assert!(retry.submit(&mut mode, 1, false, reject).is_err());
            assert!(retry.recover());
        }
        assert!(!retry.recover());
        retry.submit(&mut mode, 2, false, |_, _| Ok(())).unwrap();
        assert!(retry.recover());
    }

    #[stilra_unit::test]
    fn paused_display_cancels_busy_draw_even_if_timer_is_due() {
        let mut retry = Retry::default();
        let mut mode = FlipMode::Vsync;
        retry
            .submit(&mut mode, 1, false, |_, _| Err(busy()))
            .unwrap();
        retry.cancel();
        assert!(!retry.pending());
        assert!(!retry.ready(wm_kms_api::phase::Phase::Paused, true));
        assert!(retry.ready(wm_kms_api::phase::Phase::Active, false));
    }

    #[stilra_unit::test]
    fn redraw_uses_current_frame_after_a_lock_transition() {
        let mut retry = Retry::default();
        let mut mode = FlipMode::Vsync;
        let mut scene = Vec::new();
        retry
            .submit(&mut mode, 5, false, |_, _| {
                scene.push("desktop");
                Err(busy())
            })
            .unwrap();
        retry
            .submit(&mut mode, 5, false, |_, _| {
                scene.push("lock");
                Ok(())
            })
            .unwrap();
        assert_eq!(scene, ["desktop", "lock"]);
        assert!(!retry.pending());
    }

    #[stilra_unit::test]
    fn busy_async_flip_falls_back_without_disabling_tearing() {
        let mut retry = Retry::default();
        let mut mode = FlipMode::Async;
        for (error, expected) in [
            (busy(), FlipMode::Vsync),
            (io::ErrorKind::InvalidInput.into(), FlipMode::AsyncRejected),
        ] {
            let mut first = Some(error);
            retry
                .submit(&mut mode, 3, true, |flags, _| {
                    assert_eq!(flags & drm::PAGE_FLIP_ASYNC != 0, first.is_some());
                    first.take().map_or(Ok(()), Err)
                })
                .unwrap();
            assert!(mode == expected);
            assert!(!retry.pending());
        }
    }
}
