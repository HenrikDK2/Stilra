use super::*;

impl Timeline<'_> {
    pub(super) fn trace(&mut self, brush: &mut Brush, area: Rect, color: Rgba, series: &Series) {
        let color = alpha(color, self.opacity);
        let history = self.history;
        let view = &self.app.performance;
        let detail = &self.app.snapshot.detail;
        let points = |progress, shift: f64| {
            series.samples.iter().enumerate().flat_map(move |(i, &v)| {
                let gap = i > 0
                    && history[i]
                        .at
                        .saturating_sub(history[i - 1].at)
                        .as_secs_f64()
                        > 4.;
                let point = v.map(|value| {
                    let value = if i + 1 == history.len() && i > 0 && progress < 1. {
                        series.samples[i - 1].map_or(value, |old| old + (value - old) * progress)
                    } else {
                        value
                    };
                    let x = (view.fraction(detail, history[i].at) + shift).min(1.);
                    let y = (2. + (value / series.max).clamp(0., 1.) * f64::from(area.height - 4))
                        / f64::from(area.height);
                    (x, y)
                });
                gap.then_some(None)
                    .into_iter()
                    .chain(std::iter::once(point))
            })
        };
        // Linear interpolation is a sliding viewport over a single path.
        // Cache its two coverage masks for this dashboard only. Keep the
        // final frame, resizes and very large plots on the direct path.
        if self.progress < 1. && history.len() > 1 {
            let scale = brush.painter.scale();
            let rect = area.scaled(scale);
            let extended = Rect {
                width: area.width + (self.step * f64::from(area.width)).ceil() as i32 + 1,
                ..area
            };
            let width = extended.scaled(scale).width;
            let margin = f64::from(width - rect.width);
            let key = (rect.width, rect.height, area.height, width);
            let pixels = view.strip_pixels.get() + width as usize * rect.height as usize;
            // Bound retained masks at four MB across all visible series.
            if series.strip.get().is_none() && pixels <= 2_000_000 {
                let extend = |(x, y): (f64, f64)| {
                    ((x * f64::from(rect.width) + margin) / f64::from(width), y)
                };
                let samples = points(1., 0.).map(|point| point.map(extend));
                series.strip.get_or_init(|| {
                    view.strip_pixels.set(pixels);
                    (key, self.line.strip(extended, scale, samples))
                });
            }
            if let Some((size, strip)) = series.strip.get()
                && *size == key
            {
                self.line.paint_strip(
                    brush,
                    area,
                    color,
                    strip,
                    margin - self.shift * f64::from(rect.width),
                );
                return;
            }
        }
        self.line
            .paint_points(brush, area, color, points(self.progress, self.shift));
    }
}
