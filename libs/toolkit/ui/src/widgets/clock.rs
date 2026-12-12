use super::Brush;
use crate::{Rect, Rgba, text::Style};

/// Large time over a date line, for surfaces drawn over a wallpaper. The caller formats both
/// strings.
///
/// ```text
/// use stilra_ui::{Rect, widgets::Clock};
/// let time = Rect::new(0, 95, 800, 66);
/// let date = Rect::new(0, 163, 800, 24);
/// let clock = Clock::new("12:45", "Thursday, 10 December", time, date);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Clock<'a> {
    time: &'a str,
    date: &'a str,
    time_area: Rect,
    date_area: Rect,
    sizes: (i32, i32),
}

impl<'a> Clock<'a> {
    pub fn new(time: &'a str, date: &'a str, time_area: Rect, date_area: Rect) -> Self {
        Self {
            time,
            date,
            time_area,
            date_area,
            sizes: (57, 17),
        }
    }

    /// Font sizes of the time and the date.
    pub fn sizes(mut self, time: i32, date: i32) -> Self {
        self.sizes = (time, date);
        self
    }

    pub fn paint(self, brush: &mut Brush) {
        let theme = brush.theme;
        let (time, date) = self.sizes;
        brush.caption(self.time, Style::mono(time), self.time_area, theme.text1);
        brush.caption(
            self.date,
            Style::new(date, 500),
            self.date_area,
            theme.text2,
        );
    }

    /// Center the hour and minute in a tile, stacked or on one compact line.
    /// The caller supplies one or two hour digits and two minute digits.
    pub fn paint_tile(
        brush: &mut Brush,
        rect: Rect,
        compact: bool,
        [hour, minute]: [&str; 2],
        [primary, secondary]: [Rgba; 2],
    ) {
        if !(1..=2).contains(&hour.len()) || minute.len() != 2 {
            return;
        }
        let mut time = [b':'; 5];
        time[..hour.len()].copy_from_slice(hour.as_bytes());
        time[hour.len() + 1..hour.len() + 3].copy_from_slice(minute.as_bytes());
        let joined = std::str::from_utf8(&time[..hour.len() + 3]).unwrap_or_default();
        let scale = brush.painter.scale();
        // Centred in the tile, so its outline pads the digits equally above and below.
        let (slot_top, slot) = scale.physical_span(rect.y, rect.height);

        let (style, height, gap) = if compact {
            (Style::new(17, 600), rect.height, 0)
        } else {
            (Style::new(20, 600), 20, scale.physical(6))
        };
        // Ink of a reference digit places the lines, so the clock never shifts with the time.
        let Some(ink) = brush
            .text
            .label("1", style, height, scale)
            .map(|label| label.ink_bounds())
        else {
            return;
        };

        let lines: &[(&str, _)] = if compact {
            &[(joined, primary)]
        } else {
            &[(hour, primary), (minute, secondary)]
        };
        let top = (slot - ink.height * lines.len() as i32 - gap) / 2;
        let tops = [top, top + ink.height + gap];
        let (x, width) = scale.physical_span(rect.x, rect.width);

        for (&(value, color), top) in lines.iter().zip(tops) {
            if let Some(label) = brush.text.label(value, style, height, scale) {
                let left = x + (width - label.width()) / 2;
                label.draw_at_mask(
                    &mut brush.painter.canvas,
                    (left, slot_top + top - ink.y),
                    color,
                );
            }
        }
    }
}

#[test]
fn tile_digits_have_balanced_outer_padding_and_keep_a_clear_gap() {
    use crate::{Scale, Shapes, Text, Theme, Widgets};

    let mut text = Text::new("Inter", "monospace");
    let theme = Theme::default();
    let mut shapes = Shapes::default();
    let mut widgets = Widgets::new(&mut text, &theme, &mut shapes);
    let tile = Rect::new(8, 41, 56, 48);

    for units in [120, 138, 240] {
        let scale = Scale::from_units(units);
        let bounds = tile.scaled(scale);
        for compact in [false, true] {
            for digits in [["11", "11"], ["8", "08"], ["23", "59"]] {
                let mut pixels = vec![0; (bounds.width * bounds.height) as usize];
                widgets.draw(&mut pixels, tile, scale, |brush| {
                    Clock::paint_tile(brush, tile, compact, digits, [theme.text1, theme.text2]);
                });
                let rows: Vec<_> = pixels
                    .chunks_exact(bounds.width as usize)
                    .enumerate()
                    .filter(|(_, row)| row.iter().any(|pixel| *pixel != 0))
                    .map(|(index, _)| index as i32)
                    .collect();
                let top = rows[0];
                let bottom = bounds.height - rows.last().unwrap() - 1;
                assert!((top - bottom).abs() <= 2 && top > 0 && bottom > 0);
                let gap = rows
                    .windows(2)
                    .map(|pair| pair[1] - pair[0] - 1)
                    .max()
                    .unwrap();
                if compact {
                    assert_eq!(gap, 0);
                } else {
                    assert!((gap - scale.physical(6)).abs() <= 2);
                }
            }
        }
    }
}
