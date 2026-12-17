//! End an accepted Stilra greeter session on an anonymous neutral frame: a fresh
//! copy of the greeter's own last presented picture when that is proven, else black.
//! The caller immediately drops the session. All other exits restore normally.
mod neutral;
#[cfg(feature = "unit-tests")]
mod tests;

pub(super) use neutral::Image;

use super::{Buffer, Phase, Session, buffer::OwnedFramebuffer, plan::Result, prepared};
use neutral::Device;
use std::io;
use stilra_login::greeter::Ending;

/// Whether the neutral frame may carry the greeter's picture, here and in the session.
pub(super) fn copy_enabled() -> bool {
    // opt-switch: owner=lead since=2026-12-17
    stilra_sys::opt!("login-handoff-copy")
}

/// The timeout exit's last frame is unknown: it may still show the login form.
fn copies(ending: Ending, enabled: bool) -> bool {
    ending == Ending::Shown && enabled
}

fn eligible(phase: Phase, presented: bool, modeset: bool) -> bool {
    phase == Phase::Active && presented && !modeset
}

/// A failed commit leaves ordinary framebuffer cleanup armed. CLOSEFB is
/// attempted only on the fresh neutral frame after the blocking switch.
fn transfer<Owner, Frame>(
    prepare: impl FnOnce() -> io::Result<Owner>,
    replace: impl FnOnce() -> Result<(Frame, bool)>,
    close: impl FnOnce(Frame) -> io::Result<u32>,
    confirm: impl FnOnce(Owner, u32, bool) -> io::Result<()>,
) -> Result<bool> {
    let owner = prepare()?;
    let (frame, content) = replace()?;
    let id = close(frame)?;
    confirm(owner, id, content)?;
    Ok(content)
}

/// Fresh scanout allocations for the plan's mode.
struct Plane<'a>(&'a wm_kms::Plan);

impl Device for Plane<'_> {
    type Frame = OwnedFramebuffer;

    fn size(&self) -> (usize, usize) {
        let mode = &self.0.mode;
        (usize::from(mode.hdisplay), usize::from(mode.vdisplay))
    }

    fn create(&mut self, format: u32, fill: neutral::Fill<'_>) -> Result<OwnedFramebuffer> {
        Buffer::fresh(self.0, format, fill)
    }

    fn black(&mut self) -> Result<OwnedFramebuffer> {
        Buffer::black(self.0)
    }
}

impl Session<'_> {
    pub(crate) fn handoff(&mut self, ending: Ending) {
        if !eligible(self.phase, self.first_presented, self.modeset) {
            return;
        }
        // Only the greeter's presented final frame may carry over; its timeout
        // exit, a GPU or client scanout, or a released buffer hand off black.
        let copy = copies(ending, copy_enabled());
        if copy {
            stilra_sys::opt_active!("login-handoff-copy");
        }
        let Self {
            plan,
            buffers,
            fb,
            vrr,
            ..
        } = self;
        let source = buffers.iter_mut().filter(|_| copy).find_map(Buffer::shown);
        let result = transfer(
            || crate::keeper::prepare(plan),
            || {
                let (frame, content) = neutral::frame(&mut Plane(plan), source, monotonic)?;
                commit(plan, fb, vrr.as_ref(), &frame)?;
                Ok((frame, content))
            },
            OwnedFramebuffer::close,
            |held, id, content| held.confirm(id, content),
        );
        match result {
            Ok(content) => {
                // VRR was disabled in the same commit. The keeper has
                // published the saved connector values for this scanout.
                self.enabled = false;
                self.restore_color = Default::default();
                stilra_log::info!(
                    "kms",
                    content = content,
                    "greeter neutral scanout handed off"
                );
            }
            Err(error) => {
                stilra_log::warn!("kms", "restoring greeter display after handoff: {error}");
            }
        }
    }
}

fn monotonic() -> u64 {
    stilra_sys::time::monotonic_ns()
}

fn commit(
    plan: &wm_kms::Plan,
    fb: &stilra_sys_display::drm::ScalarProperty,
    vrr: Option<&stilra_sys_display::drm::ScalarProperty>,
    frame: &OwnedFramebuffer,
) -> Result<()> {
    let mut request = plan.card.atomic_request();
    prepared::detach_others(plan, &mut request, None)?;
    request.set(plan.plane, fb, frame.id.into())?;
    if let Some(vrr) = vrr {
        request.set(plan.crtc, vrr, 0)?;
    }
    // Never allow a modeset, change connector signalling, or leave a
    // pending nonblocking replacement when releasing this framebuffer.
    request.commit(0, 0)?;
    Ok(())
}
