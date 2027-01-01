//! Night light state: the schedule and its timer. The compositor applies the temperature.

use std::{
    io,
    time::{SystemTime, UNIX_EPOCH},
};

use stilra_color::NEUTRAL_KELVIN;
use stilra_sys::event::{Poll, Timer};
use stilra_time::TimeZone;
use wm_settings::config::{Moment, NightLight, Phase, TimeOfYear};

mod fade;
pub use fade::Fade;

/// Event loop token of the night light timer.
pub const TOKEN: u64 = 14;

const SECONDS_PER_DAY: i64 = 86_400;

pub struct Night {
    pub config: Option<NightLight>,
    pub configured: bool,
    /// Temperature currently shown, in kelvin.
    pub kelvin: f32,
    pub target: f32,
    pub fade: Option<Fade>,
    /// Monotonic time the schedule next switches.
    pub schedule_ns: Option<u64>,
    /// Fires at the earlier of the schedule switch and the next fade step.
    pub timer: Timer,
    /// `WM_TEST_TIME_SCALE`: speeds up the schedule and the fade.
    pub scale: u32,
}

impl Night {
    /// Neutral and unscheduled.
    pub fn new() -> io::Result<Self> {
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

    pub fn watch(&self, poll: &Poll) -> io::Result<()> {
        self.timer.watch(poll, TOKEN)
    }

    /// Divides schedule and fade times by `scale`.
    pub fn set_time_scale(&mut self, scale: u32) {
        self.scale = scale.max(1);
    }

    /// A fade is running; its steps are timer driven, not frame driven.
    #[inline]
    #[must_use]
    pub fn fading(&self) -> bool {
        self.fade.is_some()
    }

    /// Wall clock for the schedule, in seconds since the Unix epoch.
    #[must_use]
    pub fn unix_now() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs() as i64)
    }
}

/// The schedule's phase at `unix`, with a delay a monotonic timer can follow.
#[must_use]
pub fn phase_at(night: &NightLight, unix: i64, zone: &TimeZone) -> Phase {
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

#[cfg(test)]
mod tests;
