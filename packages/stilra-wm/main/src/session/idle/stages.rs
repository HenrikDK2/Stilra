//! The built-in idle policy stages and what each one does.

use std::time::Duration;

use wayland_protocols_wlr::output_power_management::v1::server::zwlr_output_power_v1::Mode;
use wayland_server::Resource;
use wm_core::config::Idle as IdleConfig;

use super::veil::{DIM_FADE_NS, dim_alpha};
use crate::{state::State, trace::Event};

pub(super) const COUNT: usize = 4;

/// Smallest resident clean file mapping (radv, the wm text, large shared libs) released on idle.
const IDLE_ZAP_MIN_KIB: u64 = 256;

/// The `idle { }` stages in the order they run.
#[derive(Clone, Copy)]
pub(super) enum Stage {
    Dim,
    Lock,
    ScreenOff,
    Suspend,
}

impl Stage {
    pub(super) const ALL: [Stage; COUNT] = [Self::Dim, Self::Lock, Self::ScreenOff, Self::Suspend];

    pub(super) fn index(self) -> usize {
        self as usize
    }

    pub(super) fn timeout(self, config: &IdleConfig) -> Option<Duration> {
        match self {
            Self::Dim => config.dim,
            Self::Lock => config.lock,
            Self::ScreenOff => config.screen_off,
            Self::Suspend => config.suspend,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Dim => "dim",
            Self::Lock => "lock",
            Self::ScreenOff => "screen-off",
            Self::Suspend => "suspend",
        }
    }
}

/// Apps left running write without limit, and nothing else wakes up to notice.
fn trim_app_output() {
    let trim = || {
        if let Err(error) = stilra_log::trim_app_output() {
            stilra_log::warn!("log", "trim app output: {error}");
        }
    };

    if let Err(error) = std::thread::Builder::new()
        .name("log-trim".into())
        .spawn(trim)
    {
        stilra_log::warn!("log", "trim app output: {error}");
    }
}

impl State {
    pub(super) fn run_idle_stage(&mut self, stage: Stage, now: u64) {
        // opt-switch: owner=lead since=2026-12-16
        if stilra_sys::opt!("idle-lib-zap") {
            stilra_sys::opt_active!("idle-lib-zap");
            // Idle stage timer, never the frame path: refaults on the first frame after wake.
            stilra_sys_proc::clean_maps::release(IDLE_ZAP_MIN_KIB, |_| true);
        }

        if matches!(stage, Stage::Dim | Stage::Lock) {
            stilra_sys::memory::release_unused_heap();
            trim_app_output();
        }

        self.trace
            .push(Event::Text(format!("idle {}", stage.name()).into()));

        match stage {
            Stage::Dim => self.dim_screen(now),
            // A held lock stays: a second lock client would only fail to take it.
            Stage::Lock if self.session.lock.locked() => {}
            Stage::Lock => self.run_idle_lock(),
            Stage::ScreenOff => self.set_all_output_power(false),
            Stage::Suspend => self.request_suspend(),
        }
    }

    fn dim_screen(&mut self, now: u64) {
        let duration_ns = DIM_FADE_NS / u64::from(self.session.idle.scale);

        self.session
            .idle
            .veil
            .fade_to(dim_alpha(), now, duration_ns);
        self.dirty.add(self.bounds());
    }

    /// Starts the lock screen, preferring the binary beside the compositor. A failure is
    /// reported: the user must not believe an idle session is protected.
    fn run_idle_lock(&mut self) {
        match self.start_lock_program() {
            Ok(pid) => self.trace.push(Event::Number("idle-spawn", pid.into())),
            Err(error) => {
                stilra_log::warn!("app", "idle lock: {error}");
                self.companion_error("Lock", error);
            }
        }
    }

    /// Unit tests count lock programs instead of spawning them.
    fn start_lock_program(&mut self) -> std::io::Result<u32> {
        #[cfg(feature = "unit-tests")]
        if stilra_unit::active() {
            self.session.idle.lock_starts += 1;
            return Ok(0);
        }
        self.session.programs.run_sibling("stilra-lock")
    }

    pub(crate) fn set_all_output_power(&mut self, on: bool) {
        for index in 0..self.outputs.len() {
            self.set_output_power(self.outputs[index].id, on);
        }
    }

    /// An output plugged while the screen-off stage holds stays dark like the others.
    pub(crate) fn follow_screen_off(&mut self, id: u32) {
        if self.session.idle.fired[Stage::ScreenOff.index()] {
            self.set_output_power(id, false);
        }
    }

    /// Updates the selected output and its protocol objects.
    pub(crate) fn set_output_power(&mut self, id: u32, on: bool) {
        let Some(output) = self.output_by_id(id) else {
            return;
        };

        let canvas = output.canvas;
        let off = self
            .session
            .idle
            .outputs_off
            .iter()
            .position(|held| *held == id);

        match (on, off) {
            (true, Some(index)) => {
                self.session.idle.outputs_off.swap_remove(index);
            }
            (false, None) => self.session.idle.outputs_off.push(id),
            _ => return,
        }

        self.blank_unshown(id);
        self.dirty.add(canvas);
        self.session
            .idle
            .power_objects
            .retain(|object| object.is_alive());

        for object in &self.session.idle.power_objects {
            if object.data::<u32>() == Some(&id) {
                object.mode(if on { Mode::On } else { Mode::Off });
            }
        }

        self.trace.push(Event::Text(
            if on {
                "output-power on"
            } else {
                "output-power off"
            }
            .into(),
        ));
    }

    /// Moves a running dim fade to the frame time `now`.
    pub(crate) fn advance_idle(&mut self, now: u64) {
        if self.session.idle.veil.advance(now) {
            self.dirty.add(self.bounds());
        }
    }
}
