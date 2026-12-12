mod buffer;
mod cursor;
pub(crate) mod devices;
mod diagnostics;
mod dispatch;
mod draw;
pub(crate) mod fake_clock;
mod flip;
pub(crate) mod frame_trace;
pub(crate) use wm_kms::gpu_target;
pub(crate) mod hdr_auto;
mod hdr_metadata;
pub(crate) mod hdr_switch;
mod hotplug;
mod key_state;
mod pacing;
use wm_kms::phase;
pub(crate) use wm_kms::plan;
mod routed;
pub(crate) mod scanout;
mod start;
pub(crate) mod startup;
mod target;
mod timing;
use crate::state::State;
use buffer::Buffer;
use phase::Phase;
use plan::Result;
pub use plan::{Options, Plan};
use routed::Routed;
pub(crate) use start::{Start, dry_run};
use std::{cell::RefCell, io, os::fd::AsFd};
use stilra_sys::event::{Poll, StallWatchdog, Timer};
use stilra_sys_display::{drm, evdev};
#[cfg(test)]
pub(crate) use timing::tests::cursor_state;

pub(crate) use buffer::{DUMB_BYTES, DUMB_PAINTED_BYTES};
pub(crate) use target::Pixels;
use wm_core::layout::Rect;

// Keep evdev slots below KMS control tokens and above fixed event-loop tokens.
const INPUT_TOKEN_BASE: u64 = 1 << 54;

struct CursorPlane {
    id: u32,
    fb: drm::ScalarProperty,
    crtc: drm::ScalarProperty,
    x: drm::ScalarProperty,
    y: drm::ScalarProperty,
    images: cursor::CursorImages,
    /// The plane shows the cursor; false while the software cursor draws an image too large for it.
    visible: bool,
}

struct KeyboardPointer {
    is_keyboard: bool,
    typing_keyboard: bool,
    path: std::path::PathBuf,
    node: hotplug::Node,
    device: evdev::Device,
    keys: key_state::KeyState,
    /// Set for devices decoded by `input_devices` instead of inline.
    routed: Option<Routed>,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "quality backlog: group state flags"
)]
pub struct Session<'a> {
    plan: Plan,
    devices: &'a RefCell<devices::Devices>,
    poll: &'a Poll,
    watchdog: &'a StallWatchdog,
    phase: Phase,
    inputs: Vec<Option<KeyboardPointer>>,
    hotplug: stilra_sys::inotify::DirectoryWatch,
    held: key_state::Held,
    vt_keys: u16,
    buffers: [Buffer; 2],
    next: usize,
    first_presented: bool,
    blobs: [Option<u32>; 2],
    initial: drm::AtomicRequest,
    flip: drm::AtomicRequest,
    fb: drm::ScalarProperty,
    vrr: Option<drm::ScalarProperty>,
    modeset: bool,
    pending: Option<u64>,
    callback_vblank: Option<u64>,
    displayed: Option<crate::render::direct::DirectPresent>,
    flip_mode: FlipMode,
    retry_flip: flip::Retry,
    enabled: bool,
    timing: timing::Timing,
    deadline: Option<u64>,
    timer: Timer,
    due: bool,
    vblank_cookie: Option<u64>,
    cursor: Rect,
    cursor_plane: Option<CursorPlane>,
    cursor_moved: bool,
    scanout_device: Option<scanout::CardDevice>,
    /// A client buffer was on the primary plane last frame.
    scanned_out: bool,
    /// The last committed frame was a GPU frame (not software, not a client buffer).
    shown_gpu: bool,
    /// The flip in flight moves only the cursor plane; its scanout queue is untouched.
    cursor_flip: Option<u64>,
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
        plan: Plan,
        devices: &'a RefCell<devices::Devices>,
        poll: &'a Poll,
        watchdog: &'a StallWatchdog,
    ) -> Result<Self> {
        let card = &plan.card;
        let format = plan.color.hdr.as_ref().map_or(plan::FORMAT, |h| h.format);
        let buffers = [Buffer::new(&plan, format)?, Buffer::new(&plan, format)?];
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
        let cursor_plane = cursor::plane(&plan)?;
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
                "FB_ID" => buffers[0].fb.id.into(),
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
        let timer = Timer::registered(poll, 7)?;
        poll.watch(card.as_fd(), 6)?;
        Ok(Self {
            poll,
            watchdog,
            devices,
            phase: Phase::Active,
            inputs: vec![],
            hotplug,
            held: [0; evdev::KEY_COUNT],
            vt_keys: 0,
            buffers,
            next: 0,
            first_presented: false,
            blobs: [Some(blob), hdr],
            initial,
            flip,
            fb: fb.ok_or("no FB_ID")?,
            vrr,
            modeset: true,
            pending: None,
            callback_vblank: None,
            displayed: None,
            flip_mode: FlipMode::Vsync,
            retry_flip: flip::Retry::default(),
            enabled: false,
            timing: timing::Timing::new(plan.refresh_mhz()),
            deadline: None,
            timer,
            due: false,
            vblank_cookie: Some(u64::MAX),
            cursor_plane,
            cursor_moved: false,
            scanout_device: None,
            scanned_out: false,
            shown_gpu: false,
            cursor_flip: None,
            cursor_generation: 0,
            plan,
            cursor: Rect::new(0, 0, 12, 20),
        })
    }

    fn restore_output(&mut self) -> io::Result<()> {
        if std::mem::take(&mut self.enabled)
            && let Some(vrr) = &self.vrr
        {
            let mut request = self.plan.card.atomic_request();
            let _ = request
                .set(self.plan.crtc, vrr, 0)
                .and_then(|()| request.commit(0, 0));
        }

        if self.modeset {
            Ok(())
        } else {
            self.plan.restore_color()
        }
    }

    pub fn presented(&self) -> bool {
        self.first_presented
    }

    pub fn pause(&mut self, state: &mut State, cooperative: bool) -> Result<()> {
        if cooperative {
            self.restore_output()?;
        }

        self.phase = Phase::Paused;
        self.retry_flip.cancel();

        if self.callback_vblank.take().is_some() {
            timing::cancel_callback_vblank(state);
        }

        self.poll.unwatch(self.plan.card.as_fd())?;

        for slot in 0..self.inputs.len() {
            if self.inputs[slot].is_some() {
                self.remove_input(slot, state);
            }
        }

        state.reset_input();
        state
            .trace
            .push(crate::trace::Event::Number("kms-pause", state.seq));
        self.cancel_repaint()?;

        Ok(())
    }
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        if self.phase != Phase::Paused {
            let _ = self.restore_output();
        }

        for blob in self.blobs.into_iter().flatten() {
            let _ = self.plan.card.destroy_blob(blob);
        }
    }
}
