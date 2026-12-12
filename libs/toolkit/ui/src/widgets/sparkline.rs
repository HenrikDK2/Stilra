use super::Brush;
use crate::{Rect, Rgba};
use stilra_raster::{Cap, FillRule, Mask, Path};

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
        let rect = area.scaled(brush.painter.scale());
        if samples.len() < 2 || rect.is_empty() || !area.intersects(brush.painter.clip()) {
            return;
        }
        let height = rect.height as f32;
        let step = rect.width as f32 / (samples.len() - 1) as f32;
        let Self { line, fill, mask } = self;
        line.clear();
        fill.clear();
        let mut connected = false;
        let mut values = samples
            .map(|sample| sample.filter(|n| n.is_finite()))
            .enumerate()
            .peekable();
        while let Some((index, sample)) = values.next() {
            let Some(sample) = sample else { continue };
            let x = step * index as f32;
            let y = height * (0.95 - 0.87 * sample.clamp(0., 1.) as f32);
            if connected {
                line.line_to(x, y);
            } else {
                line.move_to(x, y);
                fill.move_to(x, height);
            }
            fill.line_to(x, y);
            connected = matches!(values.peek(), Some((_, Some(_))));
            if !connected {
                fill.line_to(x, height);
                fill.close();
            }
        }
        mask.resize(rect.width as usize, rect.height as usize);
        mask.fill(fill, FillRule::NonZero);
        for (index, row) in mask.pixels.chunks_mut(mask.width).enumerate() {
            let amount = (height - index as f32) / height;
            for coverage in row {
                *coverage = (*coverage as f32 * amount) as u8;
            }
        }
        let canvas = &mut brush.painter.canvas;
        let tint = Rgba {
            alpha: color.alpha / 3,
            ..color
        };
        canvas.composite(mask, rect.x, rect.y, tint.into());
        mask.stroke(line, 1.75 * height / area.height as f32, Cap::Round);
        canvas.composite(mask, rect.x, rect.y, color.into());
    }
}
