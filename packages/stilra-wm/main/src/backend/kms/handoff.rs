//! End an accepted Stilra greeter session on an anonymous neutral frame: a fresh
//! copy of the greeter's own last presented picture when that is proven, else black.
//! The caller immediately drops the session. All other exits restore normally.
mod neutral;
#[cfg(feature = "unit-tests")]
mod tests;

pub(super) use neutral::Image;

use super::{
    Buffer, Head, Phase, Session,
    buffer::OwnedFramebuffer,
    plan::{FORMAT, Result},
    prepared,
};
use crate::state::State;
use neutral::Device;
use std::io;
use stilra_login::greeter::Ending;
use stilra_sys_display::drm::XR30;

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

fn gpu_eligible(shown_gpu: bool, scanned_out: bool, veil_active: bool, indicator: bool) -> bool {
    shown_gpu && !scanned_out && !veil_active && !indicator
}

/// Tightly packed pixels read back from the last presented Vulkan scanout target.
struct GpuFrame {
    format: u32,
    width: usize,
    height: usize,
    bytes: Vec<u8>,
}

impl GpuFrame {
    fn image(&self) -> Image<'_> {
        Image {
            format: self.format,
            width: self.width,
            height: self.height,
            pitch: self.width.saturating_mul(4),
            bytes: &self.bytes,
        }
    }

    fn from_dump(
        (width, height): (usize, usize),
        hdr_format: Option<u32>,
        sdr_format: u32,
        dump: impl FnOnce(bool) -> io::Result<Option<Vec<u8>>>,
    ) -> Option<Self> {
        let is_hdr = hdr_format.is_some();
        let mut bytes = match dump(is_hdr) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => {
                stilra_log::warn!("kms", "greeter GPU frame unavailable; handing off black");
                return None;
            }
            Err(error) => {
                stilra_log::warn!(
                    "kms",
                    "greeter GPU frame not read back ({error}); handing off black"
                );
                return None;
            }
        };
        let format = match hdr_format {
            Some(format) => format,
            None if sdr_format == XR30 => {
                expand_bgra_to_xr30(&mut bytes);
                XR30
            }
            None => FORMAT,
        };
        Some(Self {
            format,
            width,
            height,
            bytes,
        })
    }
}

/// BGRA8 pixels to XRGB2101010 words in place (an XR30-only plane showing SDR).
fn expand_bgra_to_xr30(bytes: &mut [u8]) {
    let expand = |channel: u8| (u32::from(channel) << 2) | (u32::from(channel) >> 6);
    for pixel in bytes.as_chunks_mut::<4>().0 {
        let [blue, green, red, _] = *pixel;
        *pixel = (expand(red) << 20 | expand(green) << 10 | expand(blue)).to_le_bytes();
    }
}

fn read_gpu_frame(plan: &wm_kms::Plan, gpu: &mut crate::gpu::Renderer) -> Option<GpuFrame> {
    let size = (
        usize::from(plan.mode.hdisplay),
        usize::from(plan.mode.vdisplay),
    );
    let hdr_format = plan.color.hdr.as_ref().map(|hdr| hdr.format);
    let canvas = &mut gpu.core.canvas;
    GpuFrame::from_dump(size, hdr_format, plan.color.sdr_format, |is_hdr| {
        if is_hdr {
            canvas.dump_codes()
        } else {
            canvas.dump().map(Some)
        }
    })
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
    /// The desktop takes over every monitor. The keeper holds the card open, so frames of the
    /// others stay as well; one in HDR goes back to the console's signalling.
    pub(crate) fn handoff(&mut self, ending: Ending, state: &mut State) {
        state.login_session_ends(stilra_sys::time::monotonic_ns());

        if !self.head.handoff(ending, true, state) {
            return;
        }

        for head in &mut self.others {
            if head.plan.color.hdr.is_none() {
                state.in_view(head.output, |state| head.handoff(ending, false, state));
            }
        }
    }
}

impl Head<'_> {
    /// Leaves a neutral frame that outlives this session; `false` when the display is
    /// restored instead. One monitor's is announced to the `keeper`.
    fn handoff(&mut self, ending: Ending, keeper: bool, state: &mut State) -> bool {
        if !eligible(self.phase, self.first_presented, self.modeset) {
            return false;
        }
        // Only the greeter's presented final frame may carry over; its timeout
        // exit, a client direct scanout, or a released/unreadable frame hand off black.
        let copy = copies(ending, copy_enabled());
        if copy {
            stilra_sys::opt_active!("login-handoff-copy");
        }
        let Self {
            plan,
            buffers,
            fb,
            vrr,
            shown,
            ..
        } = self;
        let gpu_source;
        let source = if copy {
            let dumb = buffers.iter_mut().find_map(Buffer::shown);
            if dumb.is_some() {
                dumb
            } else if gpu_eligible(
                shown.gpu,
                shown.client,
                state.veil_active(),
                !state.capture.indicator.strips.is_empty(),
            ) {
                gpu_source = state
                    .render
                    .gpu
                    .as_mut()
                    .and_then(|gpu| read_gpu_frame(plan, gpu));
                gpu_source.as_ref().map(GpuFrame::image)
            } else {
                None
            }
        } else {
            None
        };
        let result = transfer(
            || keeper.then(|| wm_kms::keeper::prepare(plan)).transpose(),
            || {
                let (frame, content) = neutral::frame(&mut Plane(plan), source, monotonic)?;
                commit(plan, fb, vrr.property.as_ref(), &frame)?;
                Ok((frame, content))
            },
            OwnedFramebuffer::close,
            |held, id, content| held.map_or(Ok(()), |held| held.confirm(id, content)),
        );
        match result {
            Ok(content) => {
                // VRR was disabled in the same commit. The keeper has
                // published the saved connector values for this scanout.
                self.vrr.enabled = false;
                self.restore_color = Default::default();
                stilra_log::info!(
                    "kms",
                    content = content,
                    "greeter neutral scanout handed off"
                );
                if content {
                    state.login_handoff(self.output, wm_session_api::greeter::disconnected_at());
                }
                true
            }
            Err(error) => {
                stilra_log::warn!("kms", "restoring greeter display after handoff: {error}");
                false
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
