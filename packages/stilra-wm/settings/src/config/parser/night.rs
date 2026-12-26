//! Night light keys of the `output` block, validated together once the block closes.

use super::*;
use crate::config::color::{Moment, NightLight};
use std::collections::BTreeMap;
use std::time::Duration;

/// Keys that configure night light.
pub(super) const KEYS: [&str; 6] = [
    "night-temperature",
    "night-from",
    "night-to",
    "night-fade",
    "latitude",
    "longitude",
];

const KELVIN: std::ops::RangeInclusive<u16> = 1700..=6500;

/// Default time a switch between day and night takes.
const DEFAULT_FADE: Duration = Duration::from_secs(30 * 60);

/// A clock time as `HH:MM`, or a sun event.
fn moment(value: Word, errors: &mut Vec<Diagnostic>) -> Option<Moment> {
    match value.text {
        "sunrise" => return Some(Moment::Sunrise),
        "sunset" => return Some(Moment::Sunset),
        _ => {}
    }

    let clock = value.text.split_once(':').and_then(|(hours, minutes)| {
        let hours = hours.parse::<u32>().ok().filter(|hours| *hours < 24)?;
        let minutes = minutes
            .parse::<u32>()
            .ok()
            .filter(|minutes| *minutes < 60)?;

        Some(hours * 3600 + minutes * 60)
    });

    if clock.is_none() {
        errors.push(value.error("Invalid time of day.", "HH:MM, sunrise or sunset"));
    }

    clock.map(Moment::Clock)
}

fn degrees(value: Word, limit: f64, errors: &mut Vec<Diagnostic>) -> Option<f64> {
    let parsed = value
        .text
        .parse::<f64>()
        .ok()
        .filter(|degrees| degrees.abs() <= limit);

    if parsed.is_none() {
        errors.push(value.error(
            "Invalid angle.",
            format!("degrees from -{limit} to {limit}"),
        ));
    }

    parsed
}

/// Builds night light from the block's settings; `None` when not configured or invalid.
pub(super) fn parse(
    fields: &BTreeMap<&str, Word<'_>>,
    errors: &mut Vec<Diagnostic>,
) -> Option<NightLight> {
    let Some(temperature) = fields.get("night-temperature") else {
        if let Some((_, word)) = fields.iter().find(|(key, _)| key.starts_with("night-")) {
            errors.push(word.error(
                "Night light needs a temperature.",
                "night-temperature = 3400",
            ));
        }

        return None;
    };

    let number = temperature
        .text
        .strip_suffix(['K', 'k'])
        .unwrap_or(temperature.text);
    let kelvin = match number
        .parse::<u16>()
        .ok()
        .filter(|kelvin| KELVIN.contains(kelvin))
    {
        Some(kelvin) => kelvin,
        None => {
            errors.push(temperature.error(
                "Invalid color temperature.",
                format!("{} to {} kelvin", KELVIN.start(), KELVIN.end()),
            ));

            return None;
        }
    };

    let fade = fields
        .get("night-fade")
        .map_or(Some(DEFAULT_FADE), |value| {
            let rule = DurationRule::new(Units::LONG).label("night light fade");

            value
                .duration(&rule)
                .map_err(|problem| errors.push(problem))
                .ok()
        })?;

    let location = match (fields.get("latitude"), fields.get("longitude")) {
        (Some(latitude), Some(longitude)) => {
            let latitude = degrees(*latitude, 90., errors);
            let longitude = degrees(*longitude, 180., errors);

            latitude.zip(longitude)
        }
        _ => None,
    };

    let schedule = match (fields.get("night-from"), fields.get("night-to")) {
        (Some(from), Some(to)) => {
            let (from_moment, to_moment) = (moment(*from, errors)?, moment(*to, errors)?);
            let uses_sun = [from_moment, to_moment]
                .iter()
                .any(|moment| matches!(moment, Moment::Sunrise | Moment::Sunset));

            if uses_sun && location.is_none() {
                errors.push(from.error(
                    "Sunrise and sunset need a location.",
                    "latitude = 59.9 and longitude = 10.7",
                ));

                return None;
            }

            Some((from_moment, to_moment))
        }
        (Some(word), None) | (None, Some(word)) => {
            errors.push(word.error("A schedule needs night-from and night-to.", "both keys"));

            return None;
        }
        (None, None) => None,
    };

    Some(NightLight {
        kelvin,
        schedule,
        location,
        fade,
    })
}
