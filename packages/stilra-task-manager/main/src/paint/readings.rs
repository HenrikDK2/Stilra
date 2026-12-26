use super::{UNAVAILABLE, inset};
use crate::{metrics::Point, performance::Metric};
use std::fmt::Write;
use stilra_ui::{Brush, Rect, Scale, Text, text::Style};

const GB: f64 = 1_000_000_000.0;

pub(crate) fn memory(bytes: u64) -> String {
    let mut text = String::new();
    write_memory(&mut text, bytes);
    text
}

/// Appends the memory reading to `out`, so per-row painting can reuse one buffer.
pub(crate) fn write_memory(out: &mut String, bytes: u64) {
    let size = bytes as f64;
    let _ = match bytes {
        0 => write!(out, "0 MB"),
        1..1_000 => write!(out, "{bytes} B"),
        1_000..1_000_000 => write!(out, "{:.0} KB", size / 1_000.0),
        1_000_000..1_000_000_000 => write!(out, "{:.0} MB", size / 1_000_000.0),
        _ => write!(out, "{:.2} GB", size / GB),
    };
}

pub(crate) fn percent(cpu: Option<f64>) -> String {
    let mut text = String::new();
    write_percent(&mut text, cpu);
    text
}

pub(crate) fn write_percent(out: &mut String, cpu: Option<f64>) {
    match cpu {
        Some(usage) => _ = write!(out, "{usage:.1}%"),
        None => out.push_str(UNAVAILABLE),
    }
}

fn speed(bytes: Option<f64>) -> (String, &'static str) {
    let mut number = String::new();
    let unit = write_speed(&mut number, bytes);
    (number, unit)
}

/// Appends the number and returns its unit, empty when unavailable.
fn write_speed(out: &mut String, bytes: Option<f64>) -> &'static str {
    let Some(value) = bytes else {
        out.push_str(UNAVAILABLE);
        return "";
    };
    if value > 0. && value < 1000. {
        _ = write!(out, "{value:.0}");
        return "B/s";
    }
    let mut reading = value / 1000.;
    for unit in ["KB/s", "MB/s", "GB/s", "TB/s"] {
        if reading < 999.5 {
            let places = usize::from(unit != "KB/s");
            _ = write!(out, "{reading:.places$}");
            return unit;
        }
        reading /= 1000.;
    }
    _ = write!(out, "{reading:.0}");
    "PB/s"
}

pub(crate) fn rate(bytes: Option<f64>) -> String {
    let mut text = String::new();
    write_rate(&mut text, bytes);
    text
}

pub(crate) fn write_rate(out: &mut String, bytes: Option<f64>) {
    let unit = write_speed(out, bytes);
    if !unit.is_empty() {
        out.push(' ');
        out.push_str(unit);
    }
}

impl Metric {
    pub(super) fn sample(self, point: Point) -> Option<f64> {
        match self {
            Self::Gpu => None,
            Self::Cpu => point.cpu,
            Self::Memory => point.memory_used.map(|size| size as f64 / GB),
            Self::Disk => point.disk,
            Self::Network => point.network,
        }
    }

    pub(super) fn reading(self, point: Point) -> (String, String) {
        let Some(value) = self.sample(point) else {
            return (UNAVAILABLE.to_owned(), String::new());
        };
        match self {
            Self::Cpu | Self::Gpu => (format!("{value:.0}%"), String::new()),
            Self::Memory => {
                let total = point.memory_total.map(|size| size as f64 / GB);
                let unit = match total {
                    Some(size) => format!("/ {size:.1} GB"),
                    None => "GB".to_owned(),
                };
                (format!("{value:.1}"), unit)
            }
            Self::Disk | Self::Network => {
                let (number, unit) = speed(Some(value));
                (number, unit.to_owned())
            }
        }
    }
}

pub(super) fn reading_styles(
    text: &mut Text,
    scale: Scale,
    line: Rect,
    value: &str,
    unit: &str,
    size: i32,
) -> (Style, Style, Rect) {
    // Match the raster's physical glyph margins before placing the suffix.
    let mut style = Style::new(size, 400);
    let mut suffix = Style::new(
        if size >= 24 && line.width >= 160 {
            14
        } else {
            12
        },
        400,
    );
    loop {
        let width = scale.logical_ceil(text.measure(value, style.scaled(scale)) + 2);
        let baseline = (style.px - suffix.px) * 2 / 5;
        let area = inset(line, width + 4, 0).offset(0, baseline);
        if unit.is_empty() || text.line_end(unit, suffix, area, scale) == unit.len() {
            return (style, suffix, area);
        }
        if style.px > suffix.px.max(11) {
            style.px -= 1;
        } else if suffix.px > 10 {
            suffix.px -= 1;
        } else {
            return (Style::new(size, 400), suffix, Rect::default());
        }
    }
}

pub(super) fn reading(brush: &mut Brush, line: Rect, (value, unit): (String, String), size: i32) {
    let (style, suffix, area) =
        reading_styles(brush.text, brush.painter.scale(), line, &value, &unit, size);
    brush.label_left(&value, style, line, brush.theme.text1);
    if !area.is_empty() {
        brush.label_left(&unit, suffix, area, brush.theme.text2);
    }
}

#[test]
fn memory_capacity_uses_the_same_precision_as_usage() {
    let point = Point {
        memory_total: Some(16_000_000 * 1024),
        memory_used: Some(15_900_000 * 1024),
        ..Default::default()
    };
    assert_eq!(
        Metric::Memory.reading(point),
        ("16.3".into(), "/ 16.4 GB".into())
    );
}
