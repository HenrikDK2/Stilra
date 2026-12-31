use super::Series;
use crate::format::memory;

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

    pub fn write_format(&self, value: Option<f64>, out: &mut crate::format::StackBuf<64>) {
        let Some(n) = value else {
            out.push_str(crate::format::UNAVAILABLE);
            return;
        };
        match self.unit {
            Unit::Percent | Unit::Share if n.fract() == 0. => out.fmt(format_args!("{n:.0}%")),
            Unit::Percent | Unit::Share => crate::format::write_percent(out, value),
            Unit::Bytes => write_capacity(n as u64, out),
            Unit::Rate => {
                let mut tmp = crate::format::StackBuf::<64>::new();
                crate::format::write_rate(&mut tmp, value);
                if let Some((head, tail)) = tmp.as_str().split_once(".0 ") {
                    out.push_str(head);
                    out.push_str(" ");
                    out.push_str(tail);
                } else {
                    out.push_str(&tmp);
                }
            }
            Unit::Count => write_count(value, out),
            Unit::Load => out.fmt(format_args!("{n:.2}")),
            Unit::Milliseconds => out.fmt(format_args!("{n:.2} ms")),
            Unit::Temperature => out.fmt(format_args!("{n:.0} °C")),
            Unit::Fan => {
                write_count(value, out);
                out.push_str(" RPM");
            }
        }
    }

    #[cfg(test)]
    pub fn format(&self, value: Option<f64>) -> String {
        let mut buf = crate::format::StackBuf::<64>::new();
        self.write_format(value, &mut buf);
        buf.as_str().to_owned()
    }

    pub fn write_reading(&self, value: Option<f64>, out: &mut crate::format::StackBuf<64>) {
        let Some(n) = value else {
            out.push_str(crate::format::UNAVAILABLE);
            return;
        };
        if matches!(self.unit, Unit::Rate) {
            crate::format::write_rate(out, value);
            return;
        }
        if !matches!(self.unit, Unit::Bytes) {
            self.write_format(value, out);
            return;
        }

        let mut used = crate::format::StackBuf::<32>::new();
        crate::format::write_memory(&mut used, n as u64);
        match self.total {
            Some(0) => out.push_str("Disabled"),
            Some(total) => {
                let mut limit = crate::format::StackBuf::<32>::new();
                write_capacity(total, &mut limit);
                let label = used
                    .as_str()
                    .strip_suffix(" GB")
                    .filter(|_| limit.as_str().ends_with(" GB"))
                    .unwrap_or(used.as_str());
                out.push_str(label);
                out.push_str(" / ");
                out.push_str(&limit);
            }
            None => out.push_str(&used),
        }
    }

    #[cfg(test)]
    pub fn reading(&self, value: Option<f64>) -> String {
        let mut buf = crate::format::StackBuf::<64>::new();
        self.write_reading(value, &mut buf);
        buf.as_str().to_owned()
    }
}

fn write_capacity<const N: usize>(bytes: u64, out: &mut crate::format::StackBuf<N>) {
    let mut tmp = crate::format::StackBuf::<32>::new();
    crate::format::write_memory(&mut tmp, bytes);
    if let Some(head) = tmp.as_str().strip_suffix(".00 GB") {
        out.push_str(head);
        out.push_str(" GB");
    } else {
        out.push_str(&tmp);
    }
}

fn write_count(value: Option<f64>, out: &mut crate::format::StackBuf<64>) {
    match value {
        Some(n) => {
            let mut digits = crate::format::StackBuf::<32>::new();
            digits.fmt(format_args!("{}", n.round() as u64));
            let s = digits.as_str();
            for (i, byte) in s.bytes().enumerate() {
                if i > 0 && (s.len() - i).is_multiple_of(3) {
                    out.push_str(",");
                }

                let ch = [byte];
                if let Ok(part) = std::str::from_utf8(&ch) {
                    out.push_str(part);
                }
            }
        }
        None => out.push_str(crate::format::UNAVAILABLE),
    }
}

pub(super) fn capacity(bytes: u64) -> String {
    let mut buf = crate::format::StackBuf::<32>::new();
    write_capacity(bytes, &mut buf);
    buf.as_str().to_owned()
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
