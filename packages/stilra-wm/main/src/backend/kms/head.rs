//! One monitor of the display: its plan, buffers, timing and what its planes show.
use super::{
    Buffer, FlipMode, Phase, Plan, blobs, crtc_color, cursor::CursorPlane, damage_clips, flip,
    handoff, plan::Result, power, prepared, restore, resume, scanout, timing, vblank,
};
use std::io;
use stilra_sys::event::{Poll, StallWatchdog, Timer};
use stilra_sys_display::drm;
use wm_core::layout::Rect;

#[expect(
    clippy::struct_excessive_bools,
    reason = "quality backlog: group state flags"
)]
pub(super) struct Head<'a> {
    pub plan: Plan,
    pub poll: &'a Poll,
    pub watchdog: &'a StallWatchdog,
    pub phase: Phase,
    pub buffers: [Buffer; 2],
    pub next: usize,
    /// The last frame waits for a buffer the driver has no memory for.
    pub no_buffer: bool,
    pub first_presented: bool,
    pub blobs: blobs::Blobs,
    pub initial: drm::AtomicRequest,
    pub flip: drm::AtomicRequest,
    pub fb: drm::ScalarProperty,
    pub vrr: Option<drm::ScalarProperty>,
    pub modeset: bool,
    pub restore_color: restore::ColorRestore,
    pub pending: Option<u64>,
    pub displayed: Option<crate::render::direct::DirectPresent>,
    pub flip_mode: FlipMode,
    pub retry_flip: flip::Retry,
    pub enabled: bool,
    pub timing: timing::Timing,
    pub deadline: Option<u64>,
    pub timer: Timer,
    pub due: bool,
    pub vblank: vblank::Vblank,
    pub cursor: Rect,
    pub cursor_plane: Option<CursorPlane>,
    pub cursor_moved: bool,
    pub scanout_device: Option<scanout::CardDevice>,
    /// `FB_DAMAGE_CLIPS` of the primary plane.
    pub clips: damage_clips::Clips,
    /// A client buffer was on the primary plane last frame.
    pub scanned_out: bool,
    /// The last committed frame was a GPU frame (not software, not a client buffer).
    pub shown_gpu: bool,
    /// Consecutive GPU page flips that landed; two free the dumb buffers.
    pub gpu_flips: scanout::dumb_idle::GpuStreak,
    /// The flip in flight moves only the cursor plane; its scanout queue is untouched.
    pub cursor_flip: Option<u64>,
    pub cursor_generation: u64,
    pub power: power::Power,
    pub returning: resume::Returning,
    /// CRTC color tables carrying the SDR stage (`kms-hw-gamma`).
    pub crtc_color: Option<crtc_color::CrtcColor>,
}

impl<'a> Head<'a> {
    pub(super) fn new(plan: Plan, poll: &'a Poll, watchdog: &'a StallWatchdog) -> Result<Self> {
        let prepared::Prepared {
            plan,
            buffers,
            blobs,
            initial,
            flip,
            fb,
            vrr,
            cursor_plane,
        } = prepared::Prepared::new(plan)?;
        let crtc_color = crtc_color::CrtcColor::new(&plan);
        let timer = Timer::registered(poll, 7)?;
        Ok(Self {
            poll,
            watchdog,
            phase: Phase::Active,
            buffers,
            next: 0,
            no_buffer: false,
            first_presented: false,
            blobs,
            initial,
            flip,
            fb,
            vrr,
            modeset: true,
            restore_color: restore::ColorRestore::default(),
            pending: None,
            displayed: None,
            flip_mode: FlipMode::Vsync,
            retry_flip: flip::Retry::default(),
            enabled: false,
            timing: plan.timing(),
            deadline: None,
            timer,
            due: false,
            vblank: vblank::Vblank::default(),
            cursor_plane,
            cursor_moved: false,
            scanout_device: None,
            clips: damage_clips::Clips::default(),
            scanned_out: false,
            shown_gpu: false,
            gpu_flips: Default::default(),
            cursor_flip: None,
            cursor_generation: 0,
            power: power::Power::default(),
            returning: resume::Returning::default(),
            crtc_color,
            plan,
            cursor: Rect::new(0, 0, 12, 20),
        })
    }

    /// A matched greeter handoff passes on the console's saved connector values:
    /// restore them even if the desktop fails before presenting. `true` when the
    /// greeter's own last frame is still on this output.
    pub(super) fn inherit_link(&mut self) -> bool {
        let content = crate::keeper::inherit(&mut self.plan);
        if content.is_some() {
            self.restore_color = restore::ColorRestore::inherited();
        }
        content == Some(true) && handoff::copy_enabled()
    }

    pub(super) fn restore_output(&mut self) -> io::Result<()> {
        if let Some(Err(error)) = self.crtc_color.as_ref().map(crtc_color::CrtcColor::release) {
            stilra_log::warn!("kms", "failed to reset the CRTC color tables: {error}");
        }

        let (vrr, color) = restore::output(
            &mut self.enabled,
            || {
                let Some(vrr) = &self.vrr else {
                    return Ok(());
                };
                let mut request = self.plan.card.atomic_request();
                request.set(self.plan.crtc, vrr, 0)?;
                request.commit(0, 0)
            },
            || self.restore_color.restore(|| self.plan.restore_color()),
        );
        if let Err(error) = vrr {
            stilra_log::warn!("kms", "failed to disable VRR: {error}");
        }
        color
    }
}

impl Drop for Head<'_> {
    fn drop(&mut self) {
        if self.phase != Phase::Paused {
            let _ = self.restore_output();
        }
    }
}
