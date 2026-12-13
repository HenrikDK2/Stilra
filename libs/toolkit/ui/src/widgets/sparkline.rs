mod strip;
mod trend;
use super::Brush;
use crate::{Rect, Rgba};
use stilra_raster::{Cap, FillRule, Mask, Path};
pub use strip::SparklineStrip;
pub use trend::SparklineTrend;

/// Antialiased trend line with a fading fill. Reuse its scratch space across plots.
///
/// ```
/// use stilra_ui::{Brush, Rect, widgets::Sparkline};
/// let draw = |brush: &mut Brush| {
///     let history = [Some(0.1), Some(0.5), Some(0.2)];
///     Sparkline::default().paint(brush, Rect::new(0, 0, 128, 40), brush.theme.accent, history.into_iter());
/// };
/// ```
#[derive(Default)]
pub struct Sparkline {
    line: Path,
    fill: Path,
    mask: Mask,
    columns: Mask,
}

impl Sparkline {
    /// Values are fractions of the vertical range, oldest first. Missing or
    /// nonfinite observations break the curve instead of implying a zero.
    pub fn paint(
        &mut self,
        brush: &mut Brush,
        area: Rect,
        color: Rgba,
        samples: impl ExactSizeIterator<Item = Option<f64>>,
    ) {
        if samples.len() == 1 {
            if let Some(Some(y)) = samples.last() {
                let y = 0.05 + 0.87 * y.clamp(0., 1.);
                self.paint_points(
                    brush,
                    area,
                    color,
                    [Some((0., y)), Some((1., y))].into_iter(),
                );
            }
            return;
        }
        if samples.len() == 0 {
            return;
        }
        let intervals = (samples.len() - 1) as f64;
        let points = samples.enumerate().map(|(index, sample)| {
            sample.map(|value| (index as f64 / intervals, 0.05 + 0.87 * value.clamp(0., 1.)))
        });
        self.paint_points(brush, area, color, points);
    }

    /// Draw samples at explicit fractional coordinates, left to right with y
    /// measured from the bottom. Use None to break the curve across gaps.
    pub fn paint_points(
        &mut self,
        brush: &mut Brush,
        area: Rect,
        color: Rgba,
        samples: impl Iterator<Item = Option<(f64, f64)>>,
    ) {
        self.draw(brush, area, color, samples, 0);
    }

    /// Draw a rolling trend flush with the rounded bottom of a card.
    pub fn paint_trend(
        &mut self,
        brush: &mut Brush,
        area: Rect,
        color: Rgba,
        trend: &SparklineTrend,
        radius: i32,
    ) {
        self.draw(brush, area, color, trend.points(), radius);
    }

    fn draw(
        &mut self,
        brush: &mut Brush,
        area: Rect,
        color: Rgba,
        samples: impl Iterator<Item = Option<(f64, f64)>>,
        radius: i32,
    ) {
        let rect = area.scaled(brush.painter.scale());
        if rect.is_empty() || !area.intersects(brush.painter.clip()) {
            return;
        }
        let radius = brush.painter.scale().physical(radius);
        self.rasterize(rect, area.height, samples, |mask, stroke| {
            let ink = if stroke { color } else { tint(color) };
            brush
                .painter
                .composite_bottom(mask, rect, radius, ink.into());
        });
    }

    fn rasterize(
        &mut self,
        rect: Rect,
        logical_height: i32,
        samples: impl Iterator<Item = Option<(f64, f64)>>,
        mut layer: impl FnMut(&mut Mask, bool),
    ) {
        let height = rect.height as f32;
        // Scan along time. A horizontal scanline can intersect every spike
        // in a dense graph, while a vertical one crosses only nearby segments.
        // Keep all observations and the same antialiased path and stroke.
        let Self {
            line,
            fill,
            mask,
            columns,
        } = self;
        line.clear();
        fill.clear();
        let mut connected = false;
        let mut values = samples
            .map(|sample| sample.filter(|(x, y)| x.is_finite() && y.is_finite()))
            .peekable();
        while let Some(sample) = values.next() {
            let Some((x, y)) = sample else { continue };
            let x = rect.width as f32 * x.clamp(-1., 1.) as f32;
            let y = height * (1. - y.clamp(0., 1.) as f32);
            if connected {
                line.line_to(y, x);
            } else {
                line.move_to(y, x);
                fill.move_to(height, x);
            }
            fill.line_to(y, x);
            connected = matches!(values.peek(), Some(Some(_)));
            if !connected {
                fill.line_to(height, x);
                fill.close();
            }
        }
        mask.resize(rect.width as usize, rect.height as usize);
        columns.resize(mask.height, mask.width);
        columns.fill(fill, FillRule::NonZero);
        transpose::<true>(columns, mask);
        layer(mask, false);
        columns.stroke(line, 1.75 * height / logical_height as f32, Cap::Round);
        transpose::<false>(columns, mask);
        layer(mask, true);
    }
}

fn tint(color: Rgba) -> Rgba {
    Rgba {
        alpha: color.alpha / 3,
        ..color
    }
}

// Write each row contiguously, fading the fill while the coverage is in hand.
// Keep the original f32 division and truncation at partially covered edges.
fn transpose<const FADE: bool>(columns: &Mask, rows: &mut Mask) {
    let height = rows.height as f32;
    for (y, row) in rows.pixels.chunks_exact_mut(rows.width).enumerate() {
        let amount = (height - y as f32) / height;
        let samples = columns.pixels[y..].iter().step_by(columns.width);
        for (out, &coverage) in row.iter_mut().zip(samples) {
            *out = if FADE {
                (coverage as f32 * amount) as u8
            } else {
                coverage
            };
        }
    }
}

#[cfg(test)]
mod coverage;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Scale, Shapes, Text, Theme, Widgets};

    #[test]
    fn spike_and_missing_samples_survive_non_square_rasterization() {
        let mut line = Sparkline::default();
        let mut text = Text::new("Inter", "Noto Sans Mono");
        let theme = Theme::default();
        let mut shapes = Shapes::default();
        for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
            let area = Rect::new(0, 0, 604, 93);
            let scaled = area.scaled(scale);
            let mut pixels = vec![0; (scaled.width * scaled.height) as usize];
            let samples = (0..451).map(|i| match i {
                120..=160 => None,
                300 => Some(1.),
                _ => Some(0.25),
            });
            Widgets::new(&mut text, &theme, &mut shapes).draw(&mut pixels, area, scale, |brush| {
                line.paint(brush, area, theme.accent, samples)
            });
            let has_ink = |x: i32, y: i32| {
                pixels[(scale.physical(y) * scaled.width + scale.physical(x)) as usize] != 0
            };
            assert!(has_ink(402, 16));
            assert!(!has_ink(390, 16));
            assert!(has_ink(102, 80));
            assert!(!has_ink(102, 20));
            assert!(!has_ink(180, 80));
        }
    }
}
