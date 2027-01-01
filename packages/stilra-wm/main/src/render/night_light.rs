//! Night light: applies the schedule and the fade of [`Night`] to the outputs.

use crate::state::State;
use std::io;

use stilra_color::NEUTRAL_KELVIN;
use stilra_time::TimeZone;
use wm_core::config::NightLight;
use wm_view_model::night_light::{Fade, phase_at};
pub(crate) use wm_view_model::night_light::{Night, TOKEN};

mod fade;

const NANOS_PER_SECOND: u64 = 1_000_000_000;

impl State {
    /// Night light temperature shown now; `None` while neutral.
    pub(crate) fn night_temperature(&self) -> Option<f32> {
        (self.render.night.kelvin < NEUTRAL_KELVIN).then_some(self.render.night.kelvin)
    }

    /// Applies the night light settings at startup and on reload. The change
    /// is immediate; only the schedule switching fades.
    pub(crate) fn night_configure(&mut self, config: Option<NightLight>) {
        if self.render.night.configured && self.render.night.config == config {
            return;
        }

        self.render.night.configured = true;
        self.render.night.config = config;
        self.night_update(true);
    }

    /// The schedule switched: recompute the target and fade toward it.
    pub(crate) fn night_fired(&mut self) -> io::Result<()> {
        if !self.render.night.timer.expired()? {
            return Ok(());
        }

        let now = stilra_sys::time::monotonic_ns();

        if self.render.night.schedule_ns.is_some_and(|at| at <= now) {
            self.night_update(false);
        }

        self.advance_night(now);
        self.night_arm(now);

        Ok(())
    }

    fn night_update(&mut self, instant: bool) {
        let now = stilra_sys::time::monotonic_ns();
        let scale = u64::from(self.render.night.scale);

        let (target, next_change, fade) = match &self.render.night.config {
            Some(night) => {
                let zone = TimeZone::load().unwrap_or_else(|_| TimeZone::utc());
                let phase = phase_at(night, Night::unix_now(), &zone);

                let kelvin = if phase.on {
                    f32::from(night.kelvin)
                } else {
                    NEUTRAL_KELVIN
                };

                (kelvin, phase.next_change, night.fade)
            }
            None => (NEUTRAL_KELVIN, None, std::time::Duration::ZERO),
        };

        self.render.night.schedule_ns =
            next_change.map(|seconds| now + (seconds * NANOS_PER_SECOND / scale).max(1));

        let duration_ns = fade.as_nanos() as u64 / scale;

        if target == self.render.night.target {
            self.night_arm(now);
            return;
        }

        self.render.night.target = target;

        if instant || duration_ns == 0 {
            self.render.night.fade = None;
            self.set_night_kelvin(target);
        } else {
            let from = self.render.night.kelvin;

            self.render.night.fade = Some(Fade {
                from,
                start_ns: now,
                duration_ns,
            });
        }

        self.night_arm(now);
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
