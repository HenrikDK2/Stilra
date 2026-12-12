use stilra_ui::widgets::Sparkline;
use stilra_ui::{Brush, IconKind, Rect, Rgba, Theme, text::Style};

use super::{BODY, SMALL, UNAVAILABLE, alpha, inset, symbol};
use crate::metrics::{Point, Snapshot};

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

#[derive(Clone, Copy)]
enum Metric {
    Cpu,
    Memory,
    Disk,
    Network,
}

impl Metric {
    fn style(self, theme: &Theme) -> (&'static str, IconKind, Rgba) {
        let dark = theme.prefers_dark();
        match self {
            Self::Cpu => ("CPU", IconKind::Processor, theme.accent_text),
            Self::Memory => (
                "Memory",
                IconKind::Memory,
                if dark {
                    Rgba::opaque(180, 154, 250)
                } else {
                    Rgba::opaque(106, 65, 172)
                },
            ),
            Self::Disk => (
                "Disk",
                IconKind::Drive,
                if dark {
                    Rgba::opaque(117, 200, 255)
                } else {
                    Rgba::opaque(24, 105, 163)
                },
            ),
            Self::Network => (
                "Network",
                IconKind::Ethernet,
                if dark {
                    Rgba::opaque(100, 216, 188)
                } else {
                    Rgba::opaque(14, 109, 87)
                },
            ),
        }
    }

    fn sample(self, point: Point) -> Option<f64> {
        match self {
            Self::Cpu => point.cpu,
            Self::Memory => point.memory_used.map(|size| size as f64 / GB),
            Self::Disk => point.disk,
            Self::Network => point.network,
        }
    }

    fn reading(self, point: Point) -> (String, String) {
        let Some(value) = self.sample(point) else {
            return (UNAVAILABLE.to_owned(), String::new());
        };
        match self {
            Self::Cpu => (format!("{value:.0}%"), String::new()),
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

pub(super) fn paint(brush: &mut Brush, snapshot: &Snapshot, cards: [Rect; 4]) {
    let mut chart = Sparkline::default();
    let metrics = [Metric::Cpu, Metric::Memory, Metric::Disk, Metric::Network];
    for (area, metric) in cards.into_iter().zip(metrics) {
        if area.is_empty() || !area.intersects(brush.painter.clip()) {
            continue;
        }
        let theme = brush.theme;
        let (label, glyph, color) = metric.style(theme);
        let (pad, top, size, height) = match area.height {
            ..80 => (8, 4, 17, 22),
            80..120 => (12, 12, 22, 38),
            _ => (16, 14, 26, 48),
        };
        brush.frame(area, 12, alpha(theme.card, 9), Some(theme.separator));
        let content = inset(area, pad, pad);
        let heading = Rect::new(content.x, area.y + top, content.width, 18);
        let title = if size < 20 { SMALL } else { BODY };
        symbol(brush, glyph, heading.place(18, 18, 0., 0.5), 18, color);
        brush.label_left(label, title, inset(heading, 24, 0), theme.text2);
        let plot = area.inset(1).place(area.width - 2, height, 0., 1.);
        let line = Rect::from_edges(content.x, heading.bottom(), content.right(), plot.y);
        reading(brush, line, metric.reading(snapshot.current), size);
        let values = snapshot.history.iter().map(|&point| metric.sample(point));
        let mut high = values.clone().flatten().fold(1., f64::max);
        let low = if matches!(metric, Metric::Memory) {
            // Reserve headroom around the much smaller variations in RAM usage.
            high += 0.25;
            (values.clone().flatten().fold(high, f64::min) - 0.65).max(0.)
        } else {
            0.
        };
        let samples = values.map(|value| value.map(|sample| (sample - low) / (high - low)));
        chart.paint(brush, plot, color, samples);
    }
}

fn reading(brush: &mut Brush, line: Rect, (value, unit): (String, String), size: i32) {
    let unit_style = Style::new(if size >= 24 { 14 } else { 12 }, 400);
    let reserved = brush.text.measure(&unit, unit_style) + 6;
    let mut style = Style::new(size, 400);
    while style.px > 12 && brush.text.measure(&value, style) + reserved > line.width {
        style.px -= 1;
    }
    let width = brush.text.measure(&value, style);
    let baseline = (style.px - unit_style.px) * 2 / 5;
    brush.label_left(&value, style, line, brush.theme.text1);
    brush.label_left(
        &unit,
        unit_style,
        inset(line, width + 6, 0).offset(0, baseline),
        brush.theme.text2,
    );
}
