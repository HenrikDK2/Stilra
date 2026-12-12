use super::Series;
use crate::paint::{memory, percent, rate};

#[derive(Clone, Copy)]
pub(super) enum Unit {
    Percent,
    Share,
    Bytes,
    Rate,
    Count,
    Load,
    Milliseconds,
    Temperature,
    Fan,
}

impl Unit {
    pub(super) fn scale(self, peak: f64) -> f64 {
        if matches!(self, Self::Percent) {
            return 100.;
        }
        // Preserve distinct whole KB/s ticks at the midpoint and origin on idle links.
        if matches!(self, Self::Rate) && peak <= 2000. {
            return 2000.;
        }
        if peak <= 0. {
            return 1.;
        }
        let base = 10_f64.powf(peak.log10().floor());
        let tick = [1., 1.5, 2., 2.5, 3., 4., 5., 6., 8., 10.]
            .into_iter()
            .map(|step| step * base)
            .find(|&n| n >= peak)
            .unwrap_or(peak);
        if matches!(self, Self::Share) {
            tick.min(100.)
        } else {
            tick
        }
    }
}

impl Series {
    pub(super) fn limit(mut self, capacity: Option<u64>) -> Self {
        if let Some(bytes) = capacity.filter(|&bytes| bytes > 0) {
            self.max = bytes as f64;
        }
        self
    }

    pub(super) fn ratio(mut self, capacity: Option<u64>) -> Self {
        self.total = capacity;
        self
    }

    pub fn format(&self, value: Option<f64>) -> String {
        let Some(n) = value else { return "—".into() };
        match self.unit {
            Unit::Percent | Unit::Share if n.fract() == 0. => format!("{n:.0}%"),
            Unit::Percent | Unit::Share => percent(value),
            Unit::Bytes => capacity(n as u64),
            Unit::Rate => rate(value).replace(".0 ", " "),
            Unit::Count => count(value),
            Unit::Load => format!("{n:.2}"),
            Unit::Milliseconds => format!("{n:.2} ms"),
            Unit::Temperature => format!("{n:.0} °C"),
            Unit::Fan => format!("{} RPM", count(value)),
        }
    }

    pub fn reading(&self, value: Option<f64>) -> String {
        let Some(n) = value else { return "—".into() };
        if matches!(self.unit, Unit::Rate) {
            return rate(value);
        }
        if !matches!(self.unit, Unit::Bytes) {
            return self.format(value);
        }
        let used = memory(n as u64);
        match self.total {
            Some(0) => "Disabled".into(),
            Some(total) => {
                let limit = capacity(total);
                let label = used
                    .strip_suffix(" GB")
                    .filter(|_| limit.ends_with(" GB"))
                    .unwrap_or(&used);
                format!("{label} / {limit}")
            }
            None => used,
        }
    }
}

pub(super) fn capacity(bytes: u64) -> String {
    memory(bytes).replace(".00 GB", " GB")
}

pub(super) fn size(bytes: Option<u64>) -> String {
    bytes.map_or_else(|| "—".into(), memory)
}

pub(super) fn number<T>(value: Option<T>, render: impl FnOnce(T) -> String) -> String {
    value.map_or_else(|| "—".into(), render)
}

pub(super) fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut result = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            result.push(',');
        }
        result.push(digit);
    }
    result
}

pub(super) fn count(value: Option<f64>) -> String {
    number(value, |n| grouped(n.round() as u64))
}
