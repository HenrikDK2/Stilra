use super::{UNAVAILABLE, inset};
use crate::{metrics::Point, performance::Metric};
use stilra_ui::{Brush, Rect, Scale, Text, text::Style};

const GB: f64 = 1_000_000_000.0;

pub(crate) fn memory(bytes: u64) -> String {
    let size = bytes as f64;
    match bytes {
        0 => "0 MB".to_owned(),
        1..1_000 => format!("{bytes} B"),
        1_000..1_000_000 => format!("{:.0} KB", size / 1_000.0),
        1_000_000..1_000_000_000 => format!("{:.0} MB", size / 1_000_000.0),
        _ => format!("{:.2} GB", size / GB),
    }
}

pub(crate) fn percent(cpu: Option<f64>) -> String {
    cpu.map_or_else(|| UNAVAILABLE.to_owned(), |usage| format!("{usage:.1}%"))
}

fn speed(bytes: Option<f64>) -> (String, &'static str) {
    let Some(value) = bytes else {
        return (UNAVAILABLE.to_owned(), "");
    };
    if value > 0. && value < 1000. {
        return (format!("{value:.0}"), "B/s");
    }
    let mut reading = value / 1000.;
    for unit in ["KB/s", "MB/s", "GB/s", "TB/s"] {
        if reading < 999.5 {
            let places = usize::from(unit != "KB/s");
            return (format!("{reading:.places$}"), unit);
        }
        reading /= 1000.;
    }
    (format!("{reading:.0}"), "PB/s")
}

pub(crate) fn rate(bytes: Option<f64>) -> String {
    let (number, unit) = speed(bytes);
    if unit.is_empty() {
        number
    } else {
        format!("{number} {unit}")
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
                    Some(size) if size >= 1.0 => format!("/ {size:.0} GB"),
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
