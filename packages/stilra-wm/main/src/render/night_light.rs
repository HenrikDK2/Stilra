//! Night light: schedule, smooth fade and application of the color temperature.

use crate::state::State;
use std::{
    io,
    time::{SystemTime, UNIX_EPOCH},
};

use stilra_color::NEUTRAL_KELVIN;
use stilra_sys::event::{Poll, Timer};
use stilra_time::TimeZone;
use wm_core::config::{Moment, NightLight, Phase, TimeOfYear};

pub(crate) const TOKEN: u64 = 14;

const SECONDS_PER_DAY: i64 = 86_400;
mod fade;
use fade::Fade;

const NANOS_PER_SECOND: u64 = 1_000_000_000;

pub(crate) struct Night {
    config: Option<NightLight>,
    configured: bool,
    /// Temperature currently shown, in kelvin.
    kelvin: f32,
    target: f32,
    fade: Option<Fade>,
    /// Monotonic time the schedule next switches.
    schedule_ns: Option<u64>,
    /// Fires at the earlier of the schedule switch and the next fade step.
    timer: Timer,
    /// `WM_TEST_TIME_SCALE`: speeds up the schedule and the fade.
    scale: u32,
}

impl Night {
    pub(crate) fn new() -> io::Result<Self> {
        Ok(Self {
            config: None,
            configured: false,
            kelvin: NEUTRAL_KELVIN,
            target: NEUTRAL_KELVIN,
            fade: None,
            schedule_ns: None,
            timer: Timer::new()?,
            scale: 1,
        })
    }

    pub(crate) fn watch(&self, poll: &Poll) -> io::Result<()> {
        self.timer.watch(poll, TOKEN)
    }

    /// Divides schedule and fade times by `scale`.
    pub(crate) fn set_time_scale(&mut self, scale: u32) {
        self.scale = scale.max(1);
    }

    /// A fade is running; its steps are timer driven, not frame driven.
    pub(crate) fn fading(&self) -> bool {
        self.fade.is_some()
    }

    fn unix_now() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs() as i64)
    }
}

fn phase_at(night: &NightLight, unix: i64, zone: &TimeZone) -> Phase {
    let now = time_of_year(unix, zone);
    let mut phase = night.phase(now);
    let Some(delay) = phase.next_change.as_mut() else {
        return phase;
    };

    // Tomorrow's sunrise and sunset can be earlier than today's.
    if !matches!(night.schedule, Some((Moment::Clock(_), Moment::Clock(_)))) {
        *delay = (*delay).min(SECONDS_PER_DAY as u64 - u64::from(now.local_seconds));
    }

    // A one-shot monotonic timer cannot follow a local clock jump. If the
    // offset changes before the deadline, re-evaluate at the transition.
    let shifted =
        |seconds: u64| time_of_year(unix + seconds as i64, zone).utc_offset != now.utc_offset;
    if shifted(*delay) {
        let mut before = 0;
        while *delay - before > 1 {
            let at = before + (*delay - before) / 2;
            if shifted(at) {
                *delay = at;
            } else {
                before = at;
            }
        }
    }

    phase
}

fn time_of_year(unix: i64, zone: &TimeZone) -> TimeOfYear {
    let local = zone.local_time(unix);
    let local_seconds =
        u32::from(local.hour) * 3600 + u32::from(local.minute) * 60 + u32::from(local.second);

    // Local and UTC time of day differ by the zone offset, within half a day.
    let difference = i64::from(local_seconds) - unix.rem_euclid(SECONDS_PER_DAY);
    let utc_offset =
        (difference + SECONDS_PER_DAY / 2).rem_euclid(SECONDS_PER_DAY) - SECONDS_PER_DAY / 2;

    TimeOfYear {
        month: local.date.month,
        day: local.date.day,
        local_seconds,
        utc_offset: utc_offset as i32,
    }
}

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
#[path = "night_light_tests.rs"]
mod tests;
