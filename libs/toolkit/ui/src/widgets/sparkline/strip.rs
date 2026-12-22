use super::{Brush, Rect, Rgba, Sparkline, tint};
use crate::Scale;

/// Immutable coverage for a fixed time series that only translates horizontally.
/// Rebuild when its points, dimensions or scale change.
///
/// ```
/// use stilra_ui::{Rect, Scale, widgets::Sparkline};
/// let points = [Some((0., 0.1)), Some((1., 0.7))];
/// let mut line = Sparkline::default();
/// let strip = line.strip(Rect::new(0, 0, 128, 40), Scale::ONE, points.into_iter());
/// ```
pub struct SparklineStrip {
    width: usize,
    layers: [Vec<u8>; 2],
}

impl Sparkline {
    /// Rasterize samples once over the whole sweep, including the portion
    /// that will scroll out through the left edge.
    pub fn strip(
        &mut self,
        area: Rect,
        scale: Scale,
        samples: impl Iterator<Item = Option<(f64, f64)>>,
    ) -> SparklineStrip {
        let rect = area.scaled(scale);
        let mut layers = [Vec::new(), Vec::new()];
        if !rect.is_empty() {
            self.rasterize(rect, area.height, 0, samples, |mask, top, stroke| {
                let layer = &mut layers[usize::from(stroke)];
                *layer = vec![0; rect.width as usize * rect.height as usize];
                layer[top as usize * mask.width..][..mask.pixels.len()]
                    .copy_from_slice(&mask.pixels);
            });
        }
        SparklineStrip {
            width: rect.width.max(0) as usize,
            layers,
        }
    }

    /// Show a viewport of an existing strip at a physical pixel offset.
    /// Always sample the original coverage, never the previous frame.
    pub fn paint_strip(
        &mut self,
        brush: &mut Brush,
        area: Rect,
        color: Rgba,
        strip: &SparklineStrip,
        offset: f64,
    ) {
        let rect = area.scaled(brush.painter.scale());
        let width = rect.width as usize;
        let height = rect.height as usize;
        if rect.is_empty() || strip.width < width || strip.layers[0].len() / strip.width != height {
            return;
        }
        self.mask.resize(width, height);
        let offset = offset.clamp(0., (strip.width - width) as f64);
        let left = offset as usize;
        let weight = (offset.fract() * 256.).round() as u16;
        for (src, ink) in strip.layers.iter().zip([tint(color), color]) {
            for (row, dst) in src
                .chunks_exact(strip.width)
                .zip(self.mask.pixels.chunks_exact_mut(width))
            {
                let row = &row[left..];
                if weight == 0 {
                    dst.copy_from_slice(&row[..width]);
                } else {
                    for ((out, &a), &b) in dst.iter_mut().zip(row).zip(&row[1..]) {
                        *out = ((u16::from(a) * (256 - weight) + u16::from(b) * weight + 128) >> 8)
                            as u8;
                    }
                }
            }
            brush
                .painter
                .composite_bottom(&mut self.mask, rect, 0, ink.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Shapes, Text, Theme, Widgets};

    #[test]
    fn scrolling_back_after_fractional_steps_retains_the_original_coverage() {
        let mut line = Sparkline::default();
        let scale = Scale::from_units(138);
        let mut text = Text::hermetic();
        let theme = Theme::default();
        let mut shapes = Shapes::default();
        let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
        let area = Rect::new(0, 0, 350, 82);
        let view = Rect::new(0, 0, 310, 82);
        let samples = [
            Some((0., 0.1)),
            Some((0.2, 0.95)),
            Some((0.3, 0.1)),
            None,
            Some((0.75, 0.5)),
            Some((1., 0.5)),
        ];
        let strip = line.strip(area, scale, samples.into_iter());
        let size = area.scaled(scale);
        let width = view.scaled(scale).width as usize;
        let mut original = vec![0; (size.width * size.height) as usize];
        widgets.draw(&mut original, area, scale, |brush| {
            line.paint_points(brush, area, theme.accent, samples.into_iter());
        });
        let mut pixels = vec![0; width * size.height as usize];
        for offset in [1.25, 30.75, 4.] {
            pixels.fill(0);
            widgets.draw(&mut pixels, view, scale, |brush| {
                line.paint_strip(brush, view, theme.accent, &strip, offset);
            });
            assert!(pixels.chunks_exact(width).all(|row| row[width / 2] == 0));
        }
        for (row, source) in pixels
            .chunks_exact(width)
            .zip(original.chunks_exact(size.width as usize))
        {
            assert_eq!(row, &source[4..4 + width]);
        }
    }
}
