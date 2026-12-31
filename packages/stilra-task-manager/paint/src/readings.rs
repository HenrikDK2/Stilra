use super::{UNAVAILABLE, inset};
pub use crate::format::{memory, percent, rate, write_memory, write_percent, write_rate};
use crate::{
    format::{GB, StackBuf, write_speed},
    metrics::Point,
};
use stilra_ui::{Brush, Rect, Scale, Text, text::Style};
use task_views::performance::Metric;

pub(super) fn metric_sample(metric: Metric, point: Point) -> Option<f64> {
    match metric {
        Metric::Gpu => None,
        Metric::Cpu => point.cpu,
        Metric::Memory => point.memory_used.map(|size| size as f64 / GB),
        Metric::Disk => point.disk,
        Metric::Network => point.network,
    }
}

pub(super) fn write_metric_reading(
    metric: Metric,
    point: Point,
    val: &mut StackBuf<32>,
    unit: &mut StackBuf<32>,
) {
    let Some(value) = metric_sample(metric, point) else {
        val.push_str(UNAVAILABLE);
        return;
    };

    match metric {
        Metric::Cpu | Metric::Gpu => val.fmt(format_args!("{value:.0}%")),
        Metric::Memory => {
            val.fmt(format_args!("{value:.1}"));
            match point.memory_total.map(|size| size as f64 / GB) {
                Some(size) => unit.fmt(format_args!("/ {size:.1} GB")),
                None => unit.push_str("GB"),
            }
        }
        Metric::Disk | Metric::Network => {
            let u = write_speed(val, Some(value));
            unit.push_str(u);
        }
    }
}

#[cfg(test)]
fn metric_reading(metric: Metric, point: Point) -> (String, String) {
    let mut val = StackBuf::<32>::new();
    let mut unit = StackBuf::<32>::new();
    write_metric_reading(metric, point, &mut val, &mut unit);
    (val.as_str().to_owned(), unit.as_str().to_owned())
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

pub(super) fn reading(brush: &mut Brush, line: Rect, (value, unit): (&str, &str), size: i32) {
    let (style, suffix, area) =
        reading_styles(brush.text, brush.painter.scale(), line, value, unit, size);
    brush.label_left(value, style, line, brush.theme.text1);
    if !area.is_empty() {
        brush.label_left(unit, suffix, area, brush.theme.text2);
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
        metric_reading(Metric::Memory, point),
        ("16.3".into(), "/ 16.4 GB".into())
    );
}
