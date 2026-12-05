//! Night light: schedule, smooth fade and application of the color temperature.

use crate::{state::State, trace::Event};
use std::{
    io,
    os::fd::AsFd,
    time::{SystemTime, UNIX_EPOCH},
};

use stilra_color::NEUTRAL_KELVIN;
use stilra_sys::event::{Poll, Timer};
use stilra_time::TimeZone;
use wm_core::config::{NightLight, TimeOfYear};

pub(crate) const TOKEN: u64 = 14;

/// Temperature granularity of a fade; each step rebuilds the output tables.
const STEP_KELVIN: f32 = 25.;

const SECONDS_PER_DAY: i64 = 86_400;
const NANOS_PER_SECOND: u64 = 1_000_000_000;

/// A running temperature change on the monotonic clock.
#[derive(Clone, Copy)]
struct Fade {
    from: f32,
    start_ns: u64,
    duration_ns: u64,
}

pub(crate) struct Night {
    config: Option<NightLight>,
    configured: bool,
    /// Temperature currently shown, in kelvin.
    kelvin: f32,
    target: f32,
    fade: Option<Fade>,
    /// Fires when the schedule next switches.
    timer: Timer,
    /// `WM_TEST_TIME_SCALE`: speeds up the schedule and the fade.
    scale: u32,
    /// `WM_TEST_CLOCK` start time (unix seconds) and the monotonic time it was read.
    test_clock: Option<(i64, u64)>,
}

impl Night {
    pub(crate) fn new() -> io::Result<Self> {
        Ok(Self {
            config: None,
            configured: false,
            kelvin: NEUTRAL_KELVIN,
            target: NEUTRAL_KELVIN,
            fade: None,
            timer: Timer::new()?,
            scale: 1,
            test_clock: None,
        })
    }

    pub(crate) fn watch(&self, poll: &Poll) -> io::Result<()> {
        poll.watch(self.timer.as_fd(), TOKEN)
    }

    /// Divides schedule and fade times by `scale`; `WM_TEST_CLOCK` starts the clock at a unix time.
    pub(crate) fn set_time_scale(&mut self, scale: u32) {
        self.scale = scale.max(1);
        self.test_clock = std::env::var("WM_TEST_CLOCK")
            .ok()
            .and_then(|text| text.parse().ok())
            .map(|unix| (unix, stilra_sys::time::monotonic_ns()));
    }

    /// A fade is running and needs the frame clock.
    pub(crate) fn fading(&self) -> bool {
        self.fade.is_some()
    }

    fn unix_now(&self, now_ns: u64) -> i64 {
        match self.test_clock {
            Some((start, started_ns)) => {
                let elapsed = now_ns.saturating_sub(started_ns) * u64::from(self.scale);

                start + (elapsed / NANOS_PER_SECOND) as i64
            }
            None => SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_secs() as i64),
        }
    }

    fn time_of_year(&self, now_ns: u64) -> TimeOfYear {
        let unix = self.unix_now(now_ns);
        let zone = TimeZone::load().unwrap_or_else(|_| TimeZone::utc());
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
}

impl State {
    /// Night light temperature shown now; `None` while neutral.
    pub(crate) fn night_temperature(&self) -> Option<f32> {
        (self.night.kelvin < NEUTRAL_KELVIN).then_some(self.night.kelvin)
    }

    /// Applies the night light settings at startup and on reload. The change
    /// is immediate; only the schedule switching fades.
    pub(crate) fn night_configure(&mut self, config: Option<NightLight>) {
        if self.night.configured && self.night.config == config {
            return;
        }

        self.night.configured = true;
        self.night.config = config;
        self.night_update(true);
    }

    /// The schedule switched: recompute the target and fade toward it.
    pub(crate) fn night_fired(&mut self) -> io::Result<()> {
        self.night.timer.consume()?;
        self.night_update(false);

        Ok(())
    }

    fn night_update(&mut self, instant: bool) {
        let now = stilra_sys::time::monotonic_ns();
        let scale = u64::from(self.night.scale);

        let (target, next_change, fade) = match &self.night.config {
            Some(night) => {
                let phase = night.phase(self.night.time_of_year(now));

                let kelvin = if phase.on {
                    f32::from(night.kelvin)
                } else {
                    NEUTRAL_KELVIN
                };

                (kelvin, phase.next_change, night.fade)
            }
            None => (NEUTRAL_KELVIN, None, std::time::Duration::ZERO),
        };

        let delay = next_change.map_or(0, |seconds| (seconds * NANOS_PER_SECOND / scale).max(1));

        if let Err(error) = self.night.timer.set(delay) {
            eprintln!("night light timer: {error}");
        }

        let duration_ns = fade.as_nanos() as u64 / scale;

        if target == self.night.target {
            return;
        }

        self.night.target = target;

        if instant || duration_ns == 0 {
            self.night.fade = None;
            self.set_night_kelvin(target);
        } else {
            let from = self.night.kelvin;

            self.night.fade = Some(Fade {
                from,
                start_ns: now,
                duration_ns,
            });
        }
    }

    /// Moves a running fade to the frame time `now`.
    pub(crate) fn advance_night(&mut self, now: u64) {
        let Some(fade) = self.night.fade else {
            return;
        };

        let progress = now.saturating_sub(fade.start_ns) as f32 / fade.duration_ns as f32;
        let done = progress >= 1.;
        let target = self.night.target;

        let mixed = fade.from + (target - fade.from) * progress.min(1.);

        let shown = if done {
            target
        } else {
            (mixed / STEP_KELVIN).round() * STEP_KELVIN
        };

        if done {
            self.night.fade = None;
        }

        if shown != self.night.kelvin {
            self.set_night_kelvin(shown);
        } else if done {
            // The last 25 K step already showed the target: the fade still ends here.
            self.trace
                .push(Event::Number("night-kelvin", shown as u64));
        }
    }

    fn set_night_kelvin(&mut self, kelvin: f32) {
        if kelvin == self.night.kelvin {
            return;
        }

        self.night.kelvin = kelvin;
        super::output_color::set_temperature(self, (kelvin < NEUTRAL_KELVIN).then_some(kelvin));

        if self.night.fade.is_none() {
            self.trace
                .push(Event::Number("night-kelvin", kelvin as u64));
        }
    }
}
