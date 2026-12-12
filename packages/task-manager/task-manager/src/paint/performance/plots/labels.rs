use super::*;

/// A line approaching either edge fades out before any glyph can be cut.
/// Use the full scroll viewport even for a partial damage repaint.
pub(super) fn ink(viewport: Rect, label: Rect, color: Rgba) -> Rgba {
    let center = label.center().1;
    let space = (center - viewport.y).min(viewport.bottom() - center);
    let coverage = (space - 12).clamp(0, 4);
    alpha(color, (i32::from(color.alpha) * coverage / 4) as u8)
}

impl Timeline<'_> {
    pub(super) fn processor_scale(&self, brush: &mut Brush, plot: Rect, axis_width: i32) {
        let theme = brush.theme;
        let bottom = plot.bottom() - 2;
        brush.frame(
            Rect::new(plot.x, bottom, plot.width, 1),
            0,
            alpha(theme.text2, 72),
            None,
        );
        if axis_width == 0 {
            return;
        }
        for (y, tick) in [
            (plot.y + 2, "100%"),
            (plot.center().1, "50%"),
            (bottom, "0%"),
        ] {
            let label = Rect::new(plot.right(), y - 12, axis_width, 24);
            brush.label_right(tick, SMALL, label, ink(self.viewport, label, theme.text2));
        }
    }

    pub(super) fn time_labels(&self, brush: &mut Brush, area: Rect, main: bool) {
        let theme = brush.theme;
        let labels = Rect::new(area.x, area.bottom() + 12, area.width, 24);
        let color = ink(self.viewport, labels, theme.text2);
        brush.label_left(&ago(self.seconds), SMALL, labels, color);
        brush.label_right("Now", SMALL, labels, color);
        if main {
            for i in 1..4 {
                if i != 2 && area.width < 480 {
                    continue;
                }
                let tick = Rect::new(
                    labels.x + labels.width * i / 4 - 48,
                    labels.y,
                    96,
                    labels.height,
                );
                brush.caption(&ago(self.seconds * (4 - i as u64) / 4), SMALL, tick, color);
            }
        }
    }

    pub(super) fn small(
        &mut self,
        brush: &mut Brush,
        cell: Rect,
        color: Rgba,
        series: &Series,
        timeline: bool,
    ) {
        let theme = brush.theme;
        let title = Rect { height: 28, ..cell };
        let reading = self.reading(series);
        let width = brush.text.measure(&reading, Style::new(14, 400)) + 12;
        let name = brush.text.measure(&series.title, BODY);
        if name + width > title.width {
            let top = title.offset(0, -8);
            let bottom = title.offset(0, 10);
            brush.label_left(
                &series.title,
                SMALL,
                top,
                ink(self.viewport, top, theme.text2),
            );
            brush.label_right(
                &reading,
                SMALL,
                bottom,
                ink(self.viewport, bottom, theme.text1),
            );
        } else {
            brush.label_left(
                &series.title,
                BODY,
                title,
                ink(self.viewport, title, theme.text2),
            );
            brush.label_right(
                &reading,
                Style::new(14, 400),
                title,
                ink(self.viewport, title, theme.text1),
            );
        }
        let area = Charts::plot(cell);
        self.draw(brush, area, color, series, false);
        if timeline {
            self.time_labels(brush, area, false);
        }
    }
}

fn ago(seconds: u64) -> String {
    if seconds == 60 {
        return "60 s ago".into();
    }
    match (seconds / 60, seconds % 60) {
        (0, s) => format!("{s} s ago"),
        (m, 0) => format!("{m} min ago"),
        (m, s) => format!("{m}m {s}s ago"),
    }
}
