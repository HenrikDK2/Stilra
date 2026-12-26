//! Night light settings and the daily schedule they follow.

use std::time::Duration;

const SECONDS_PER_DAY: i64 = 86_400;

/// Days before each month in a non-leap year.
const DAYS_BEFORE_MONTH: [u16; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];

/// Sun center 0.833 degrees below the horizon at rise and set.
const SUNRISE_ZENITH_DEGREES: f64 = 90.833;

/// A point in the daily schedule.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Moment {
    /// Local clock time in seconds after midnight.
    Clock(u32),
    Sunrise,
    Sunset,
}

/// Where and when the schedule is evaluated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeOfYear {
    pub month: u8,
    pub day: u8,
    /// Local seconds after midnight.
    pub local_seconds: u32,
    /// Local time minus UTC, in seconds.
    pub utc_offset: i32,
}

/// Warm color temperature, always on or between two moments of the day.
#[derive(Clone, Debug, PartialEq)]
pub struct NightLight {
    /// Target temperature in kelvin while night light is on.
    pub kelvin: u16,
    /// Start and end of the night; `None` keeps night light on.
    pub schedule: Option<(Moment, Moment)>,
    /// Latitude and longitude in degrees, east and north positive.
    pub location: Option<(f64, f64)>,
    /// Time the temperature takes to change when night light switches.
    pub fade: Duration,
}

/// Night light state now, and seconds until the next switch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Phase {
    pub on: bool,
    pub next_change: Option<u64>,
}

impl NightLight {
    /// Whether night light is on at `time`, and when that changes.
    pub fn phase(&self, time: TimeOfYear) -> Phase {
        let Some((from, to)) = self.schedule else {
            return Phase {
                on: true,
                next_change: None,
            };
        };

        let now = i64::from(time.local_seconds);
        let until_midnight = (SECONDS_PER_DAY - now).max(1) as u64;

        if matches!(
            (from, to),
            (Moment::Sunset, Moment::Sunrise) | (Moment::Sunrise, Moment::Sunset)
        ) {
            let (latitude, longitude) = self.location.unwrap_or_default();
            match solar_day(latitude, longitude, time) {
                SolarDay::PolarNight => {
                    return Phase {
                        on: from == Moment::Sunset,
                        next_change: Some(until_midnight),
                    };
                }
                SolarDay::PolarDay => {
                    return Phase {
                        on: from == Moment::Sunrise,
                        next_change: Some(until_midnight),
                    };
                }
                SolarDay::Normal { .. } => {}
            }
        }

        let start = self.second_of_day(from, time);
        let end = self.second_of_day(to, time);

        let on = if start <= end {
            (start..end).contains(&now)
        } else {
            now >= start || now < end
        };

        let until = |moment: i64| (moment - now - 1).rem_euclid(SECONDS_PER_DAY) as u64 + 1;
        let next = until(start).min(until(end));

        Phase {
            on,
            next_change: Some(next),
        }
    }

    /// Local seconds after midnight of `moment`.
    fn second_of_day(&self, moment: Moment, time: TimeOfYear) -> i64 {
        match moment {
            Moment::Clock(seconds) => i64::from(seconds),
            Moment::Sunrise | Moment::Sunset => {
                let (latitude, longitude) = self.location.unwrap_or_default();
                let (rise, set) = match solar_day(latitude, longitude, time) {
                    SolarDay::Normal { rise, set } => (rise, set),
                    SolarDay::PolarNight | SolarDay::PolarDay => {
                        let noon = solar_noon_utc(longitude, time);
                        (noon, noon)
                    }
                };
                let utc_minutes = if moment == Moment::Sunrise { rise } else { set };
                let local = utc_minutes * 60. + f64::from(time.utc_offset);

                (local.round() as i64).rem_euclid(SECONDS_PER_DAY)
            }
        }
    }
}

enum SolarDay {
    Normal { rise: f64, set: f64 },
    PolarDay,
    PolarNight,
}

fn solar_params(time: TimeOfYear) -> (f64, f64) {
    let month = usize::from(time.month.clamp(1, 12)) - 1;
    let day_of_year = f64::from(DAYS_BEFORE_MONTH[month] + u16::from(time.day));
    let gamma = std::f64::consts::TAU / 365. * (day_of_year - 1.);

    let equation_of_time = 229.18
        * (0.000075 + 0.001868 * gamma.cos()
            - 0.032077 * gamma.sin()
            - 0.014615 * (2. * gamma).cos()
            - 0.040849 * (2. * gamma).sin());

    let declination = 0.006918 - 0.399912 * gamma.cos() + 0.070257 * gamma.sin()
        - 0.006758 * (2. * gamma).cos()
        + 0.000907 * (2. * gamma).sin()
        - 0.002697 * (3. * gamma).cos()
        + 0.00148 * (3. * gamma).sin();

    (equation_of_time, declination)
}

fn solar_noon_utc(longitude: f64, time: TimeOfYear) -> f64 {
    let (equation_of_time, _) = solar_params(time);
    720. - 4. * longitude - equation_of_time
}

/// Sunrise and sunset in minutes after UTC midnight, NOAA solar position
/// approximation. Distinguishes 24h polar day from 24h polar night.
fn solar_day(latitude: f64, longitude: f64, time: TimeOfYear) -> SolarDay {
    let (equation_of_time, declination) = solar_params(time);
    let latitude = latitude.to_radians();
    let cosine = SUNRISE_ZENITH_DEGREES.to_radians().cos() / (latitude.cos() * declination.cos())
        - latitude.tan() * declination.tan();

    if cosine > 1.0 {
        return SolarDay::PolarNight;
    }
    if cosine < -1.0 {
        return SolarDay::PolarDay;
    }

    let hour_angle = cosine.acos().to_degrees();
    let noon = 720. - 4. * longitude - equation_of_time;
    SolarDay::Normal {
        rise: noon - 4. * hour_angle,
        set: noon + 4. * hour_angle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polar_winter_night_keeps_night_light_on_and_polar_summer_day_keeps_it_off() {
        let night = NightLight {
            kelvin: 4000,
            schedule: Some((Moment::Sunset, Moment::Sunrise)),
            location: Some((78.2, 15.6)), // Longyearbyen, Svalbard
            fade: Duration::from_secs(60),
        };

        let winter = TimeOfYear {
            month: 12,
            day: 21,
            local_seconds: 12 * 3600,
            utc_offset: 3600,
        };
        assert!(night.phase(winter).on);

        let summer = TimeOfYear {
            month: 6,
            day: 21,
            local_seconds: 0,
            utc_offset: 7200,
        };
        assert!(!night.phase(summer).on);
    }
}
