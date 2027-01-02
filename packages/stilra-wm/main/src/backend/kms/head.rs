//! One monitor of the display: its plan, buffers, timing and what its planes show.
use super::cursor::Pointer;
use super::{crtc_color, flip, pacing, power, prepared, scanout, vblank};
use std::io;
use stilra_sys::event::{Poll, StallWatchdog, Timer};
use stilra_sys_display::drm;
use wm_compose::mirror_paint::Buffer;
use wm_kms::plan::Plan;
use wm_kms::plan::Result;
use wm_kms_api::phase::Phase;
use wm_kms_scanout::blobs;
use wm_scanout_model::{color_restore as restore, damage_clips, flip_mode::FlipMode};

/// Wakeup of the repaint timer of the monitor a session starts with.
pub(super) const REPAINT: u64 = 7;

/// Whether a monitor runs beside others, which must not wait while it is turned on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Company {
    Alone,
    Beside,
}

impl Company {
    /// The commit flag that keeps the loop from waiting for the driver.
    pub fn queue(self) -> u32 {
        match self {
            Self::Alone => 0,
            Self::Beside => drm::NONBLOCK,
        }
    }
}

/// Variable refresh of the CRTC.
pub(super) struct Vrr {
    pub property: Option<drm::ScalarProperty>,
    pub enabled: bool,
}

pub(super) struct Head<'a> {
    /// Id of the output its monitor is.
    pub output: u32,
    /// Wakeup of its repaint timer.
    pub repaint: u64,
    pub company: Company,
    /// The driver works on another monitor: no modeset before this time.
    pub busy_until: u64,
    /// When the monitor last came on; `None` while it is off.
    pub lit_since: Option<u64>,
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
    pub vrr: Vrr,
    pub modeset: bool,
    pub restore_color: restore::ColorRestore,
    pub pending: Option<u64>,
    pub displayed: Option<crate::render::direct::DirectPresent>,
    pub flip_mode: FlipMode,
    pub retry_flip: flip::Retry,
    pub pace: pacing::Pace,
    pub vblank: vblank::Vblank,
    pub pointer: Pointer,
    pub scanout_device: Option<crate::scanout::CardDevice>,
    /// `FB_DAMAGE_CLIPS` of the primary plane.
    pub clips: damage_clips::Clips,
    pub shown: scanout::session::Shown,
    pub power: power::Power,
    /// How often its link was trained lately.
    pub training: wm_kms_heads::rest::Pauses,
    /// The level of what goes wrong with a frame; the first refusal is the one to tell.
    pub warn_level: stilra_log::Level,
    /// CRTC color tables carrying the SDR stage (`kms-hw-gamma`).
    pub crtc_color: Option<crtc_color::CrtcColor>,
}

impl<'a> Head<'a> {
    pub(super) fn new(
        (plan, output): (Plan, u32),
        poll: &'a Poll,
        watchdog: &'a StallWatchdog,
    ) -> Result<Self> {
        Self::of(
            prepared::Prepared::new(plan)?,
            (output, REPAINT),
            poll,
            watchdog,
        )
    }

    /// `repaint` is the wakeup of its timer.
    pub(super) fn of(
        prepared: prepared::Prepared,
        (output, repaint): (u32, u64),
        poll: &'a Poll,
        watchdog: &'a StallWatchdog,
    ) -> Result<Self> {
        let prepared::Prepared {
            plan,
            buffers,
            blobs,
            initial,
            flip,
            fb,
            vrr,
            cursor_plane,
        } = prepared;
        let crtc_color = crtc_color::CrtcColor::new(&plan);
        let timer = Timer::registered(poll, repaint)?;
        Ok(Self {
            output,
            repaint,
            company: Company::Alone,
            busy_until: 0,
            lit_since: None,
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
            vrr: Vrr {
                property: vrr,
                enabled: false,
            },
            modeset: true,
            restore_color: restore::ColorRestore::default(),
            pending: None,
            displayed: None,
            flip_mode: FlipMode::Vsync,
            retry_flip: flip::Retry::default(),
            pace: pacing::Pace::new(plan.timing(), timer),
            vblank: vblank::Vblank::default(),
            pointer: Pointer::new(cursor_plane),
            scanout_device: None,
            clips: damage_clips::Clips::default(),
            shown: Default::default(),
            power: power::Power::default(),
            training: Default::default(),
            warn_level: stilra_log::Level::Warn,
            crtc_color,
            plan,
        })
    }

    /// A matched greeter handoff passes on the console's saved connector values:
    /// restore them even if the desktop fails before presenting. `true` when the
    /// greeter's own last frame is still on this output.
    pub(super) fn inherit_link(&mut self) -> bool {
        let content = wm_kms::keeper::inherit(&mut self.plan);
        if content.is_some() {
            self.restore_color = restore::ColorRestore::inherited();
        }
        content == Some(true)
    }

    pub(super) fn restore_output(&mut self) -> io::Result<()> {
        if let Some(Err(error)) = self.crtc_color.as_ref().map(crtc_color::CrtcColor::release) {
            stilra_log::warn!("kms", "failed to reset the CRTC color tables: {error}");
        }

        let (vrr, color) = restore::output(
            &mut self.vrr.enabled,
            || {
                let Some(vrr) = &self.vrr.property else {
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
