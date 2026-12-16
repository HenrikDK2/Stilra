//! End an accepted Stilra greeter session on an anonymous black frame.
//! The caller immediately drops the session. All other exits restore normally.
use super::{Buffer, Phase, Session, buffer::OwnedFramebuffer, plan::Result, prepared};
use std::io;

fn eligible(phase: Phase, presented: bool, modeset: bool) -> bool {
    phase == Phase::Active && presented && !modeset
}

/// A failed commit leaves ordinary framebuffer cleanup armed. CLOSEFB is
/// attempted only on the fresh neutral frame after the blocking switch.
fn transfer<Owner, Frame>(
    prepare: impl FnOnce() -> io::Result<Owner>,
    replace: impl FnOnce() -> Result<Frame>,
    close: impl FnOnce(Frame) -> io::Result<u32>,
    confirm: impl FnOnce(Owner, u32) -> io::Result<()>,
) -> Result<()> {
    let owner = prepare()?;
    let frame = replace()?;
    let id = close(frame)?;
    confirm(owner, id)?;
    Ok(())
}

impl Session<'_> {
    pub(crate) fn handoff(&mut self) {
        if !eligible(self.phase, self.first_presented, self.modeset) {
            return;
        }
        let result = transfer(
            || crate::keeper::prepare(&self.plan),
            || self.replace_with_black(),
            OwnedFramebuffer::close,
            |held, id| held.confirm(id),
        );
        match result {
            Ok(()) => {
                // VRR was disabled in the same commit. The keeper has
                // published the saved connector values for this scanout.
                self.enabled = false;
                self.restore_color = Default::default();
                stilra_log::info!("kms", "greeter neutral scanout handed off");
            }
            Err(error) => {
                stilra_log::warn!("kms", "restoring greeter display after handoff: {error}");
            }
        }
    }

    fn replace_with_black(&self) -> Result<OwnedFramebuffer> {
        let frame = Buffer::black(&self.plan)?;
        let mut request = self.plan.card.atomic_request();
        prepared::detach_others(&self.plan, &mut request, None)?;
        request.set(self.plan.plane, &self.fb, frame.id.into())?;
        if let Some(vrr) = &self.vrr {
            request.set(self.plan.crtc, vrr, 0)?;
        }
        // Never allow a modeset, change connector signalling, or leave a
        // pending nonblocking replacement when releasing this framebuffer.
        request.commit(0, 0)?;
        Ok(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn only_a_presented_active_plan_can_transfer() {
        assert!(eligible(Phase::Active, true, false));
        assert!(!eligible(Phase::Active, false, false));
        assert!(!eligible(Phase::Active, true, true));
        assert!(!eligible(Phase::Paused, true, false));
        assert!(!eligible(Phase::Draining, true, false));
    }

    #[test]
    fn failed_steps_stop_before_transferring_the_restore_obligation() {
        let order = ["prepare", "commit", "close", "confirm"];
        for fail in 0..=order.len() {
            let calls = RefCell::new(Vec::new());
            let step = |at: usize| {
                calls.borrow_mut().push(order[at]);
                if at == fail {
                    Err(io::Error::other(order[at]))
                } else {
                    Ok(())
                }
            };
            let result = transfer(
                || step(0).map(|()| "owner"),
                || {
                    step(1)?;
                    Ok("neutral")
                },
                |frame| {
                    assert_eq!(frame, "neutral");
                    step(2).map(|()| 42)
                },
                |owner, id| {
                    assert_eq!(id, 42);
                    assert_eq!(owner, "owner");
                    step(3)
                },
            );
            assert_eq!(result.is_ok(), fail == order.len());
            assert_eq!(calls.into_inner(), order[..(fail + 1).min(order.len())]);
        }
    }
}
