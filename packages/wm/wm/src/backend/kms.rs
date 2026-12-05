mod buffer;
mod cursor;
mod dispatch;
mod draw;
pub(crate) mod fake_clock;
mod gpu_target;
mod hotplug;
mod phase;
pub(crate) mod plan;
mod routed;
pub(crate) mod scanout;
mod target;
mod timing;
use crate::{state::State, trace::Event};
use buffer::Buffer;
use phase::Phase;
use plan::Result;
pub use plan::{Options, Plan};
use routed::Routed;
use std::{io, os::fd::AsFd};
use stilra_sys::{
    device::vt::Console,
    drm, evdev,
    event::{Poll, StallWatchdog, Timer},
};

pub(crate) use target::Pixels;
use wm_core::layout::Rect;

struct CursorPlane<'a> {
    id: u32,
    fb: drm::ScalarProperty<'a>,
    crtc: drm::ScalarProperty<'a>,
    x: drm::ScalarProperty<'a>,
    y: drm::ScalarProperty<'a>,
    images: cursor::CursorImages,
    /// The plane shows the cursor; false while the software cursor draws an image too large for it.
    visible: bool,
}

struct KeyboardPointer {
    is_keyboard: bool,
    path: std::path::PathBuf,
    node: hotplug::Node,
    device: evdev::Device,
    pressed: [bool; 280],
    dropped: bool,
    /// Set for devices decoded by `input_devices` instead of inline.
    routed: Option<Routed>,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "quality backlog: group state flags"
)]
pub struct Session<'a> {
    plan: &'a Plan,
    tty: &'a Console,
    poll: &'a Poll,
    watchdog: &'a StallWatchdog,
    phase: Phase,
    inputs: Vec<Option<KeyboardPointer>>,
    hotplug: stilra_sys::inotify::DirectoryWatch,
    held: [u32; 280],
    vt_keys: u16,
    buffers: [Buffer; 2],
    next: usize,
    initial: drm::AtomicRequest,
    flip: drm::AtomicRequest,
    fb: drm::ScalarProperty<'a>,
    vrr: Option<drm::ScalarProperty<'a>>,
    modeset: bool,
    pending: Option<u64>,
    displayed: Option<crate::render::direct::DirectPresent>,
    flip_mode: FlipMode,
    enabled: bool,
    timing: timing::Timing,
    deadline: Option<u64>,
    timer: Timer,
    due: bool,
    vblank_cookie: u64,
    cursor: Rect,
    cursor_plane: Option<CursorPlane<'a>>,
    cursor_moved: bool,
    scanout_device: Option<scanout::CardDevice<'a>>,
    /// A client buffer was on the primary plane last frame.
    scanned_out: bool,
    cursor_generation: u64,
}

#[derive(PartialEq, Eq)]
enum FlipMode {
    Vsync,
    Async,
    AsyncRejected,
}

impl<'a> Session<'a> {
    pub fn new(
        plan: &'a Plan,
        tty: &'a Console,
        poll: &'a Poll,
        watchdog: &'a StallWatchdog,
    ) -> Result<Self> {
        let card = &plan.card;
        card.set_master()
            .map_err(|e| format!("DRM master: {e}; requires foreground seat and DRM access"))?;
        let format = plan.color.hdr.as_ref().map_or(plan::FORMAT, |h| h.format);
        let buffers = [Buffer::new(plan, format)?, Buffer::new(plan, format)?];
        let blob = card.mode_blob(&plan.mode)?;
        let hdr = plan
            .color
            .hdr
            .as_ref()
            .map(|hdr| card.create_blob(&hdr.metadata))
            .transpose()?;
        let mut initial = card.atomic_request();
        let mut flip = card.atomic_request();
        let mut fb = None;
        let mut vrr = None;
        let cursor_plane = cursor::plane(plan)?;
        let image = cursor_plane.as_ref().map(|plane| plane.images.fb());

        for (obj, key, id, value) in &plan.props {
            let prop = card.scalar_property(*id)?;

            if Some(*obj) == plan.cursor {
                let value = match key.as_str() {
                    "FB_ID" => image.unwrap_or(0).into(),
                    "CRTC_ID" if image.is_none() => 0,
                    _ => *value,
                };

                initial.set(*obj, &prop, value)?;

                if image.is_some() && matches!(key.as_str(), "CRTC_X" | "CRTC_Y") {
                    flip.set(*obj, &prop, value)?
                }

                continue;
            }

            let value = match key.as_str() {
                "MODE_ID" => blob.into(),
                "HDR_OUTPUT_METADATA" => hdr.unwrap_or(0).into(),
                "FB_ID" => buffers[0].fb.into(),
                _ => *value,
            };

            initial.set(*obj, &prop, value)?;

            match key.as_str() {
                "FB_ID" => {
                    flip.set(*obj, &prop, value)?;
                    fb = Some(prop)
                }
                "VRR_ENABLED" => {
                    flip.set(*obj, &prop, 0)?;
                    vrr = Some(prop)
                }
                _ => {}
            }
        }

        let hotplug = hotplug::watch(poll)?;
        let timer = Timer::new()?;
        poll.watch(timer.as_fd(), 7)?;
        poll.watch(card.as_fd(), 6)?;
        Ok(Self {
            poll,
            watchdog,
            plan,
            tty,
            phase: Phase::Active,
            inputs: vec![],
            hotplug,
            held: [0; 280],
            vt_keys: 0,
            buffers,
            next: 0,
            initial,
            flip,
            fb: fb.ok_or("no FB_ID")?,
            vrr,
            modeset: true,
            pending: None,
            displayed: None,
            flip_mode: FlipMode::Vsync,
            enabled: false,
            timing: timing::Timing::new(plan.refresh_mhz()),
            deadline: None,
            timer,
            due: false,
            vblank_cookie: u64::MAX,
            cursor_plane,
            cursor_moved: false,
            scanout_device: None,
            scanned_out: false,
            cursor_generation: 0,
            cursor: Rect::new(0, 0, 12, 20),
        })
    }

    fn drop_master(&mut self) -> io::Result<()> {
        if std::mem::take(&mut self.enabled)
            && let Some(vrr) = &self.vrr
        {
            let mut request = self.plan.card.atomic_request();
            let _ = request
                .set(self.plan.crtc, vrr, 0)
                .and_then(|()| request.commit(0, 0));
        }

        let restore = if self.modeset {
            Ok(())
        } else {
            self.plan.restore_color()
        };
        self.plan.card.drop_master()?;

        restore
    }

    fn finish_release(&mut self) -> Result<()> {
        self.drop_master()?;
        self.tty.release()?;
        self.phase = Phase::Paused;

        Ok(())
    }

    pub fn switch(&mut self, release: bool, s: &mut State) -> Result<()> {
        let required = if release {
            Phase::Active
        } else {
            Phase::Paused
        };

        if self.phase != required || !self.tty.active()? {
            return Ok(());
        }

        if release {
            for slot in 0..self.inputs.len() {
                if self.inputs[slot].is_some() {
                    self.release_pressed(slot, s);
                }
            }

            self.inputs.clear();
            self.held.fill(0);
            self.vt_keys = 0;
            s.reset_input();
            self.cancel_repaint()?;

            if self.pending.is_some() {
                self.phase.pause(true);
            } else {
                self.finish_release()?;
                s.trace.push(Event::Number("kms-pause", s.seq));
            }
        } else {
            self.tty.acquire()?;

            // A second switch can be pending by the time VT_RELDISP consumes the ack.
            if !self.tty.active()? {
                return Ok(());
            }

            self.plan.card.set_master()?;
            self.phase = Phase::Active;
            self.modeset = true;
            self.timing = timing::Timing::new(self.plan.refresh_mhz());
            s.dirty.add(s.bounds());
            s.trace.push(Event::Number("kms-resume", s.seq));
        }

        Ok(())
    }
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        if self.phase != Phase::Paused {
            let _ = self.drop_master();
        }
    }
}
