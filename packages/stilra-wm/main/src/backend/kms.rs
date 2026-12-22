mod blobs;
mod buffer;
mod connectors;
mod crtc_color;
mod cursor;
mod damage_clips;
pub(crate) mod devices;
mod diagnostics;
mod dispatch;
mod draw;
mod dumb_gauge;
pub(crate) mod fake_clock;
mod flip;
pub(crate) mod frame_trace;
pub(crate) use wm_kms::gpu_target;
mod handoff;
pub(crate) mod hdr_auto;
mod hdr_metadata;
pub(crate) mod hdr_switch;
mod hotplug;
mod key_state;
mod pacing;
mod pause;
mod power;
mod prepared;
mod restore;
pub(crate) mod resume;
use wm_kms::phase;
pub(crate) use wm_kms::plan;
mod routed;
pub(crate) mod scanout;
mod start;
pub(crate) mod startup;
mod target;
mod timing;
mod vblank;
use buffer::Buffer;
use phase::Phase;
use plan::Result;
pub use plan::{Options, Plan};
use routed::Routed;
pub(crate) use start::{Start, dry_run};
use std::{cell::RefCell, io, os::fd::AsFd};
use stilra_sys::event::{Poll, StallWatchdog, Timer};
use stilra_sys_display::{drm, evdev};
#[cfg(feature = "unit-tests")]
pub(crate) use timing::tests::{cursor_state, present};

pub(crate) use dumb_gauge::{DUMB_BYTES, DUMB_PAINTED_BYTES};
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
    /// Reused across cursor-only flips so updating properties is allocation-free.
    request: drm::AtomicRequest,
    /// The plane shows the cursor; false while the software cursor draws an image too large for it.
    visible: bool,
    /// Visibility staged for the in-flight atomic commit, applied only on commit success.
    pending_visible: Option<bool>,
    /// Set when a commit bypassed `self.flip` or failed, so `self.flip` must rewrite cursor props.
    flip_stale: bool,
}

struct KeyboardPointer {
    is_keyboard: bool,
    typing_keyboard: bool,
    path: std::path::PathBuf,
    node: hotplug::Node,
    device: evdev::Device,
    keys: key_state::KeyState,
    incomplete_frame: bool,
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
    /// The last frame waits for a buffer the driver has no memory for.
    no_buffer: bool,
    first_presented: bool,
    blobs: blobs::Blobs,
    initial: drm::AtomicRequest,
    flip: drm::AtomicRequest,
    fb: drm::ScalarProperty,
    vrr: Option<drm::ScalarProperty>,
    modeset: bool,
    restore_color: restore::ColorRestore,
    pending: Option<u64>,
    displayed: Option<crate::render::direct::DirectPresent>,
    flip_mode: FlipMode,
    retry_flip: flip::Retry,
    enabled: bool,
    timing: timing::Timing,
    deadline: Option<u64>,
    timer: Timer,
    due: bool,
    vblank: vblank::Vblank,
    cursor: Rect,
    cursor_plane: Option<CursorPlane>,
    cursor_moved: bool,
    scanout_device: Option<scanout::CardDevice>,
    /// `FB_DAMAGE_CLIPS` of the primary plane.
    clips: damage_clips::Clips,
    /// A client buffer was on the primary plane last frame.
    scanned_out: bool,
    /// The last committed frame was a GPU frame (not software, not a client buffer).
    shown_gpu: bool,
    /// Consecutive GPU page flips that landed; two free the dumb buffers.
    gpu_flips: scanout::dumb_idle::GpuStreak,
    /// The flip in flight moves only the cursor plane; its scanout queue is untouched.
    cursor_flip: Option<u64>,
    cursor_generation: u64,
    power: power::Power,
    wait: resume::Wait,
    returning: resume::Returning,
    /// Wakes the loop for `wait`. The repaint timer belongs to frames, which move it.
    retry: Timer,
    connectors: connectors::Connectors,
    /// CRTC color tables carrying the SDR stage (`kms-hw-gamma`).
    crtc_color: Option<crtc_color::CrtcColor>,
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
        let card = &plan.card;
        let hotplug = hotplug::watch(poll)?;
        let timer = Timer::registered(poll, 7)?;
        // Made in advance: it is needed when descriptors run out.
        let retry = Timer::registered(poll, resume::TOKEN)?;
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
            wait: resume::Wait::default(),
            returning: resume::Returning::default(),
            retry,
            connectors: connectors::Connectors::watch(poll),
            crtc_color,
            plan,
            cursor: Rect::new(0, 0, 12, 20),
        })
    }

    /// A matched greeter handoff passes on the console's saved connector values:
    /// restore them even if the desktop fails before presenting. `true` when the
    /// greeter's own last frame is still on this output.
    pub(crate) fn inherit_link(&mut self) -> bool {
        let content = crate::keeper::inherit(&mut self.plan);
        if content.is_some() {
            self.restore_color = restore::ColorRestore::inherited();
        }
        content == Some(true) && handoff::copy_enabled()
    }

    fn restore_output(&mut self) -> io::Result<()> {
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

    pub fn presented(&self) -> bool {
        self.first_presented
    }
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        if self.phase != Phase::Paused {
            let _ = self.restore_output();
        }
    }
}
