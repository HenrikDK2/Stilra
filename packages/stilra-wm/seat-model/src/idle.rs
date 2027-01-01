//! Idle values: client notifications, inhibitors, the suspend request and the policy's state.
//! The compositor drives them from `wm-idle`.

use std::io;

use stilra_sys::event::{Poll, Timer};
use wayland_protocols::{
    ext::idle_notify::v1::server::ext_idle_notification_v1::ExtIdleNotificationV1,
    wp::idle_inhibit::zv1::server::zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1,
};

use wayland_protocols_wlr::output_power_management::v1::server::zwlr_output_power_v1 as power;
use wayland_server::{Resource, protocol::wl_surface::WlSurface};
use wm_session_api::idle::{stage, veil::Veil};
use wm_settings::config::Idle as IdleConfig;

pub const TOKEN: u64 = 1 << 59;
pub const SUPPLY_TOKEN: u64 = TOKEN + 1;

pub const NANOS_PER_MILLISECOND: u64 = 1_000_000;

/// One `ext_idle_notification_v1`.
pub struct Watch {
    pub object: ExtIdleNotificationV1,
    pub timeout_ms: u32,
    pub timeout_ns: u64,
    /// The minimum timeout starts when the notification is created.
    pub created_ns: u64,
    /// `get_idle_notification`: idle is held back while an inhibitor is active.
    pub respects_inhibitors: bool,
    pub idled: bool,
}

/// One `zwp_idle_inhibitor_v1` and the surface it belongs to.
pub struct Inhibitor {
    pub object: ZwpIdleInhibitorV1,
    pub surface: WlSurface,
    /// Created during an idle-policy phase, so it takes effect only after a wake.
    pub waiting_for_wake: bool,
}

/// Whether idle may suspend the machine, and the logind request in flight.
#[derive(Default)]
pub struct Suspend {
    pub enabled: bool,
    pub request: Option<stilra_login::PendingRequest>,
}

pub struct Idle {
    pub config: IdleConfig,
    pub timer: Timer,
    pub supply: Option<stilra_sys_display::device::PowerSupplyMonitor>,
    /// `WM_TEST_TIME_SCALE`: divides every timeout.
    pub scale: u32,
    /// Monotonic time of the last input seen by the loop.
    pub last_input_ns: u64,
    /// Earliest monotonic time a zero-timeout watch may re-idle after input.
    pub reidle_after_ns: u64,
    /// Input arrived since the loop last read the clock.
    pub input_seen: bool,
    /// Monotonic time the session last stopped being inhibited; idle counts from here.
    pub released_ns: u64,
    pub was_inhibited: bool,
    /// The deadline the timer holds, if any.
    pub deadline: Option<u64>,
    /// Stages that already ran since the last input.
    pub fired: [bool; stage::COUNT],
    pub inhibitors: Vec<Inhibitor>,
    /// Active (`!waiting_for_wake`) inhibitor surface IDs, avoiding `O(I * S)` scans.
    pub active_inhibitor_surfaces: std::collections::HashSet<wayland_server::backend::ObjectId>,
    /// Portal handles are owned by the private Wayland bind.
    pub portal_inhibits: std::collections::HashSet<(wayland_server::backend::ObjectId, String)>,
    pub screensaver_inhibited: bool,
    pub suspend: Suspend,
    pub watches: Vec<Watch>,
    pub veil: Veil,
    /// Output IDs blanked by screen-off or a client request.
    pub outputs_off: Vec<u32>,
    /// Blanked outputs whose black frame was composed; their damage is dropped.
    pub blank_shown: Vec<u32>,
    /// Blanked outputs and the sequence of the frame that painted them black.
    pub blank_frame: Vec<(u32, u64)>,
    /// Blanked outputs whose black frame was presented: nothing else is visible on them.
    pub blank_presented: Vec<u32>,
    /// Blanked outputs a capture composes: once it ends they show black again and may sleep.
    pub blank_interrupted: Vec<u32>,
    /// Each power control object with the id of its output.
    pub power_objects: Vec<(power::ZwlrOutputPowerV1, u32)>,
    /// Lock programs the idle Lock stage started; tests count instead of spawning.
    #[cfg(feature = "unit-tests")]
    pub lock_starts: u32,
}

impl Idle {
    /// Include input awaiting dispatch. Before the first input or unlock
    /// reidle_after_ns is zero and last_input_ns is just the startup time.
    #[inline]
    pub fn recent_input(&self, now: u64, interval_ns: u64) -> bool {
        self.input_seen
            || (self.reidle_after_ns != 0 && now.saturating_sub(self.last_input_ns) < interval_ns)
    }

    pub fn new() -> io::Result<Self> {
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

    pub fn watch(&self, poll: &Poll) -> io::Result<()> {
        self.timer.watch(poll, TOKEN)
    }

    /// Stage entry defines the idle-policy phase, not measured hardware or lock success.
    pub fn inhibit(&mut self, object: ZwpIdleInhibitorV1, surface: WlSurface) {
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

    pub fn rebuild_active_inhibitor_surfaces(&mut self) {
        self.active_inhibitor_surfaces.clear();
        for inhibitor in &self.inhibitors {
            if !inhibitor.waiting_for_wake && inhibitor.object.is_alive() {
                self.active_inhibitor_surfaces
                    .insert(inhibitor.surface.id());
            }
        }
    }

    /// Releases dead protocol resources without changing activity or timer deadlines.
    pub fn cleanup(&mut self) {
        if self.watches.is_empty() && self.inhibitors.is_empty() && self.power_objects.is_empty() {
            return;
        }

        self.watches.retain(|watch| watch.object.is_alive());
        let before = self.inhibitors.len();
        self.inhibitors
            .retain(|inhibitor| inhibitor.object.is_alive());
        if self.inhibitors.len() != before {
            self.rebuild_active_inhibitor_surfaces();
        }

        self.power_objects.retain(|(object, _)| object.is_alive());
    }

    /// Divides every timeout by `scale`.
    pub fn set_time_scale(&mut self, scale: u32) {
        self.scale = scale.max(1);
    }

    /// A client notification timeout in milliseconds, as monotonic nanoseconds.
    #[inline]
    pub fn watch_timeout_ns(&self, milliseconds: u32) -> u64 {
        u64::from(milliseconds) * NANOS_PER_MILLISECOND / u64::from(self.scale)
    }

    /// Whether any stage, notification or client power request left the awake state.
    #[inline]
    pub fn away(&self, include_watches: bool) -> bool {
        self.fired.contains(&true)
            || !self.outputs_off.is_empty()
            || (include_watches && self.watches.iter().any(|w| w.idled))
    }
}
