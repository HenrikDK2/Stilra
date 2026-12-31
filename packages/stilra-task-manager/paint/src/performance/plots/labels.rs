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

    pub(super) fn time_labels(&self, brush: &mut Brush, area: Rect, main: bool, span: f64) {
        let theme = brush.theme;
        let labels = Rect::new(area.x, area.bottom() + 12, area.width, 24);
        let color = ink(self.viewport, labels, theme.text2);

        brush.label_right("Now", SMALL, labels, color);
        if span == 0. {
            return;
        }

        let mut buf = crate::format::StackBuf::<32>::new();
        write_ago(span, &mut buf);
        brush.label_left(&buf, SMALL, labels, color);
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
                buf.clear();
                write_ago(span * f64::from(4 - i) / 4., &mut buf);
                brush.caption(&buf, SMALL, tick, color);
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
        let mut reading = crate::format::StackBuf::<64>::new();
        self.write_reading(series, &mut reading);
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
            self.time_labels(
                brush,
                area,
                false,
                series.axis(self.seconds, self.interval).span,
            );
        }
    }
}

fn write_ago(span: f64, out: &mut crate::format::StackBuf<32>) {
    // The priming read can be only 160 ms after launch. Give each
    // quarter tick its own label even during this first short interval.
    if span < 1. {
        out.fmt(format_args!("{:.0} ms ago", span * 1000.));
        return;
    }
    let tenths = (span * 10.).round() as u64;
    if span < 60. && !tenths.is_multiple_of(10) {
        out.fmt(format_args!("{span:.1} s ago"));
        return;
    }
    let seconds = span.round() as u64;
    if seconds == 60 {
        out.push_str("60 s ago");
        return;
    }
    match (seconds / 60, seconds % 60) {
        (0, s) => out.fmt(format_args!("{s} s ago")),
        (m, 0) => out.fmt(format_args!("{m} min ago")),
        (m, s) => out.fmt(format_args!("{m}m {s}s ago")),
    }
}

#[cfg(test)]
fn ago(span: f64) -> String {
    let mut buf = crate::format::StackBuf::<32>::new();
    write_ago(span, &mut buf);
    buf.as_str().to_owned()
}

#[test]
fn age_labels_cover_priming_then_seconds_and_full_windows() {
    assert_eq!(ago(0.16), "160 ms ago");
    assert_eq!(ago(0.04), "40 ms ago");
    assert_eq!(ago(2.5), "2.5 s ago");
    assert_eq!(ago(10.001), "10 s ago");
    assert_eq!(ago(60.), "60 s ago");
    assert_eq!(ago(300.), "5 min ago");
    assert_eq!(ago(900.), "15 min ago");
}
