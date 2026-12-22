//! Idle tracking: one timerfd, re-armed lazily, drives `ext-idle-notify`, the built-in idle
//! policy (dim, lock, screen off, suspend) and output power.
//!
//! Input only sets a flag. The main loop reads the clock once per pass that saw input, so an
//! input event costs no syscall. The timer is never pulled forward or pushed back on input: it
//! fires at its old deadline, re-checks the last input time and re-arms.

mod blank;
mod evaluate;
mod logind;
pub(crate) mod screensaver;
mod stages;
mod supply;
mod veil;

#[cfg(feature = "unit-tests")]
mod inhibit_tests;
#[cfg(feature = "unit-tests")]
mod lifecycle_tests;
#[cfg(feature = "unit-tests")]
mod lock_stage_tests;
#[cfg(feature = "unit-tests")]
mod notification_tests;
#[cfg(feature = "unit-tests")]
mod test_client;

use std::io;

use stilra_sys::event::{Poll, Timer};
use wayland_protocols::{
    ext::idle_notify::v1::server::ext_idle_notification_v1::ExtIdleNotificationV1,
    wp::idle_inhibit::zv1::server::zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1,
};

use wayland_protocols_wlr::output_power_management::v1::server::zwlr_output_power_v1 as power;
use wayland_server::{Resource, protocol::wl_surface::WlSurface};
use wm_core::config::Idle as IdleConfig;

pub(crate) use veil::{shade_rgb, shade_xr30};
use wm_session::idle::{stage, veil::Veil};

pub(crate) const TOKEN: u64 = 1 << 59;
pub(crate) const SUPPLY_TOKEN: u64 = TOKEN + 1;
pub(crate) use logind::SUSPEND_TOKEN;

const NANOS_PER_MILLISECOND: u64 = 1_000_000;

/// One `ext_idle_notification_v1`.
pub(crate) struct Watch {
    pub(crate) object: ExtIdleNotificationV1,
    pub(crate) timeout_ms: u32,
    pub(crate) timeout_ns: u64,
    /// The minimum timeout starts when the notification is created.
    pub(crate) created_ns: u64,
    /// `get_idle_notification`: idle is held back while an inhibitor is active.
    pub(crate) respects_inhibitors: bool,
    pub(crate) idled: bool,
}

/// One `zwp_idle_inhibitor_v1` and the surface it belongs to.
pub(crate) struct Inhibitor {
    pub(crate) object: ZwpIdleInhibitorV1,
    pub(crate) surface: WlSurface,
    /// Created during an idle-policy phase, so it takes effect only after a wake.
    waiting_for_wake: bool,
}

/// Whether idle may suspend the machine, and the logind request in flight.
#[derive(Default)]
pub(crate) struct Suspend {
    pub(crate) enabled: bool,
    request: Option<stilra_login::PendingRequest>,
}

pub(crate) struct Idle {
    pub(crate) config: IdleConfig,
    timer: Timer,
    supply: Option<stilra_sys_display::device::PowerSupplyMonitor>,
    /// `WM_TEST_TIME_SCALE`: divides every timeout.
    scale: u32,
    /// Monotonic time of the last input seen by the loop.
    last_input_ns: u64,
    /// Earliest monotonic time a zero-timeout watch may re-idle after input.
    reidle_after_ns: u64,
    /// Input arrived since the loop last read the clock.
    pub(crate) input_seen: bool,
    /// Monotonic time the session last stopped being inhibited; idle counts from here.
    released_ns: u64,
    was_inhibited: bool,
    /// The deadline the timer holds, if any.
    deadline: Option<u64>,
    /// Stages that already ran since the last input.
    fired: [bool; stage::COUNT],
    pub(crate) inhibitors: Vec<Inhibitor>,
    /// Active (`!waiting_for_wake`) inhibitor surface IDs, avoiding `O(I * S)` scans.
    pub(super) active_inhibitor_surfaces:
        std::collections::HashSet<wayland_server::backend::ObjectId>,
    /// Portal handles are owned by the private Wayland bind.
    pub(crate) portal_inhibits:
        std::collections::HashSet<(wayland_server::backend::ObjectId, String)>,
    pub(crate) screensaver_inhibited: bool,
    pub(crate) suspend: Suspend,
    pub(crate) watches: Vec<Watch>,
    pub(crate) veil: Veil,
    /// Output IDs blanked by screen-off or a client request.
    pub(crate) outputs_off: Vec<u32>,
    /// Blanked outputs whose black frame was composed; their damage is dropped.
    pub(crate) blank_shown: Vec<u32>,
    /// Blanked outputs and the sequence of the frame that painted them black.
    pub(crate) blank_frame: Vec<(u32, u64)>,
    /// Blanked outputs whose black frame was presented: nothing else is visible on them.
    pub(crate) blank_presented: Vec<u32>,
    /// Blanked outputs a capture composes: once it ends they show black again and may sleep.
    blank_interrupted: Vec<u32>,
    pub(crate) power_objects: Vec<power::ZwlrOutputPowerV1>,
    /// Lock programs the idle Lock stage started; tests count instead of spawning.
    #[cfg(feature = "unit-tests")]
    pub(super) lock_starts: u32,
}

impl Idle {
    /// Include input awaiting dispatch. Before the first input or unlock
    /// reidle_after_ns is zero and last_input_ns is just the startup time.
    pub(crate) fn recent_input(&self, now: u64, interval_ns: u64) -> bool {
        self.input_seen
            || (self.reidle_after_ns != 0 && now.saturating_sub(self.last_input_ns) < interval_ns)
    }

    pub(crate) fn new() -> io::Result<Self> {
        Ok(Self {
            config: IdleConfig::default(),
            timer: Timer::new()?,
            supply: None,
            scale: 1,
            last_input_ns: stilra_sys::time::monotonic_ns(),
            reidle_after_ns: 0,
            input_seen: false,
            released_ns: 0,
            was_inhibited: false,
            deadline: None,
            fired: [false; stage::COUNT],
            inhibitors: Vec::new(),
            active_inhibitor_surfaces: Default::default(),
            portal_inhibits: Default::default(),
            screensaver_inhibited: false,
            suspend: Suspend::default(),
            watches: Vec::new(),
            veil: Veil::default(),
            outputs_off: Vec::new(),
            blank_shown: Vec::new(),
            blank_frame: Vec::new(),
            blank_presented: Vec::new(),
            blank_interrupted: Vec::new(),
            power_objects: Vec::new(),
            #[cfg(feature = "unit-tests")]
            lock_starts: 0,
        })
    }

    pub(crate) fn watch(&self, poll: &Poll) -> io::Result<()> {
        self.timer.watch(poll, TOKEN)
    }

    /// Stage entry defines the idle-policy phase, not measured hardware or lock success.
    pub(crate) fn inhibit(&mut self, object: ZwpIdleInhibitorV1, surface: WlSurface) {
        let waiting_for_wake = self.fired.contains(&true);
        if !waiting_for_wake {
            self.active_inhibitor_surfaces.insert(surface.id());
        }
        self.inhibitors.push(Inhibitor {
            object,
            surface,
            waiting_for_wake,
        });
    }

    pub(super) fn rebuild_active_inhibitor_surfaces(&mut self) {
        self.active_inhibitor_surfaces.clear();
        for inhibitor in &self.inhibitors {
            if !inhibitor.waiting_for_wake && inhibitor.object.is_alive() {
                self.active_inhibitor_surfaces
                    .insert(inhibitor.surface.id());
            }
        }
    }

    /// Releases dead protocol resources without changing activity or timer deadlines.
    pub(crate) fn cleanup(&mut self) {
        // opt-switch: owner=lead since=2026-12-16
        if stilra_sys::opt!("wm-cleanup-skip-empty")
            && self.watches.is_empty()
            && self.inhibitors.is_empty()
            && self.power_objects.is_empty()
        {
            stilra_sys::opt_active!("wm-cleanup-skip-empty");
            return;
        }
        self.watches.retain(|watch| watch.object.is_alive());
        let before = self.inhibitors.len();
        self.inhibitors
            .retain(|inhibitor| inhibitor.object.is_alive());
        if self.inhibitors.len() != before {
            self.rebuild_active_inhibitor_surfaces();
        }
        self.power_objects.retain(Resource::is_alive);
    }

    /// Divides every timeout by `scale`.
    pub(crate) fn set_time_scale(&mut self, scale: u32) {
        self.scale = scale.max(1);
    }

    /// A client notification timeout in milliseconds, as monotonic nanoseconds.
    pub(crate) fn watch_timeout_ns(&self, milliseconds: u32) -> u64 {
        u64::from(milliseconds) * NANOS_PER_MILLISECOND / u64::from(self.scale)
    }

    /// Whether any stage, notification or client power request left the awake state.
    fn away(&self, include_watches: bool) -> bool {
        self.fired.contains(&true)
            || !self.outputs_off.is_empty()
            || (include_watches && self.watches.iter().any(|w| w.idled))
    }
}
