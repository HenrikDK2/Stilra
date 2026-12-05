//! The built-in idle policy stages and what each one does.

use std::time::Duration;

use wayland_protocols_wlr::output_power_management::v1::server::zwlr_output_power_v1::Mode;
use wayland_server::Resource;
use wm_core::config::Idle as IdleConfig;

use super::veil::{BLANK_ALPHA, DIM_ALPHA, DIM_FADE_NS};
use crate::{state::State, trace::Event};

pub(super) const COUNT: usize = 4;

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

impl State {
    pub(super) fn run_idle_stage(&mut self, stage: Stage, now: u64) {
        self.trace
            .push(Event::Text(format!("idle {}", stage.name()).into()));

        match stage {
            Stage::Dim => self.dim_screen(now),
            Stage::Lock => self.run_idle_program(&["lock"]),
            Stage::ScreenOff => self.set_output_power(false),
            Stage::Suspend => self.run_idle_program(&["systemctl", "suspend"]),
        }
    }

    fn dim_screen(&mut self, now: u64) {
        let duration_ns = DIM_FADE_NS / u64::from(self.idle.scale);

        if self.idle.powered {
            self.idle.veil.fade_to(DIM_ALPHA, now, duration_ns);
            self.dirty.add(self.bounds());
        }
    }

    /// Starts a helper program; a missing one switches its stage off without a message.
    fn run_idle_program(&mut self, words: &[&str]) {
        match self.programs.run_session(words) {
            Ok(pid) => self.trace.push(Event::Number("idle-spawn", pid.into())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => eprintln!("idle {}: {error}", words[0]),
        }
    }

    /// Turns the output on or off: a blank veil stands in for display power. Real KMS power
    /// (`DPMS`) is not driven yet.
    pub(crate) fn set_output_power(&mut self, on: bool) {
        if self.idle.powered == on {
            return;
        }

        self.idle.powered = on;
        self.idle.veil.set(if on { 0 } else { BLANK_ALPHA });
        self.dirty.add(self.bounds());
        self.idle.power_objects.retain(|object| object.is_alive());

        for object in &self.idle.power_objects {
            object.mode(if on { Mode::On } else { Mode::Off });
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
        if self.idle.veil.advance(now) {
            self.dirty.add(self.bounds());
        }
    }
}
