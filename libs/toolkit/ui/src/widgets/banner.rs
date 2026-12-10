use crate::{Painter, Rect, Rgba, Scale, Text, text::Style};
use std::ops::Range;

const BODY: Style = Style::new(14, 500);
const SOURCE: Style = Style::mono(13);
const PAD: i32 = 14;
const GAP: i32 = 2;
const RADIUS: i32 = 10;
const WRAP_LINES: usize = 4;

/// Which banner colour a line is drawn in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Text,
    Muted,
}

/// Banner colours (the theme's `banner-*` tokens).
#[derive(Clone, Copy, Debug)]
pub struct BannerColors {
    pub background: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub accent: Rgba,
}

/// One logical line of banner text; wraps to the card width.
pub struct BannerLine {
    text: String,
    tone: Tone,
    mono: bool,
    mark: Range<usize>,
}

impl BannerLine {
    pub fn new(text: impl Into<String>, tone: Tone) -> Self {
        Self {
            text: text.into(),
            tone,
            mono: false,
            mark: 0..0,
        }
    }

    /// Monospace source line with the bytes in `mark` drawn in the accent colour.
    pub fn source(text: impl Into<String>, mark: Range<usize>) -> Self {
        Self {
            mono: true,
            mark,
            ..Self::new(text, Tone::Muted)
        }
    }

    fn style(&self) -> Style {
        if self.mono { SOURCE } else { BODY }
    }
}

struct Row {
    text: String,
    style: Style,
    tone: Tone,
    mark: Range<usize>,
    width: i32,
}

/// A centered notice card: stacked wrapped lines on the banner background.
///
/// ```ignore
/// let layout = Banner::new(vec![BannerLine::new("Saved.", Tone::Text)])
///     .layout(&mut text, Scale::ONE, (800, 400));
/// layout.paint(&mut painter, &mut text, colors);
/// ```
pub struct Banner {
    lines: Vec<BannerLine>,
}

/// A measured banner in buffer pixels, ready to paint at the origin of its own buffer.
pub struct BannerLayout {
    rows: Vec<Row>,
    size: (i32, i32),
    pad: i32,
    gap: i32,
    radius: i32,
    glyphless: bool,
}

impl Banner {
    pub fn new(lines: Vec<BannerLine>) -> Self {
        Self { lines }
    }

    /// Measures the card at `scale`, at most `max` buffer pixels. Rows past the height
    /// are dropped and the last visible row becomes an ellipsis.
    pub fn layout(&self, text: &mut Text, scale: Scale, max: (i32, i32)) -> BannerLayout {
        let (pad, gap, radius) = (
            scale.physical(PAD),
            scale.physical(GAP),
            scale.physical(RADIUS),
        );

        let inner = (max.0 - 2 * pad).max(1);
        let mut rows = Vec::new();
        let mut glyphless = false;

        for line in &self.lines {
            let style = line.style().scaled(scale);
            let mut wrapped = text.wrap(&line.text, style, inner, WRAP_LINES).to_vec();

            // No face loaded: wrapping shapes nothing, so the line stays whole and is
            // drawn as a placeholder below; dropping it would leave an empty card.
            if wrapped.is_empty() && !line.text.trim().is_empty() {
                wrapped.push(line.text.clone());
            }

            let single = wrapped.len() <= 1;

            for part in wrapped {
                let measured = text.measure(&part, style);
                // No face loaded: nothing can be shaped, so the card is sized from
                // the character count and paints placeholders instead.
                let blank = measured == 0 && !part.trim().is_empty();
                glyphless |= blank;

                let width = if blank {
                    part.chars().count() as i32 * style.px / 2
                } else {
                    measured
                };

                rows.push(Row {
                    mark: if single { line.mark.clone() } else { 0..0 },
                    text: part,
                    style,
                    tone: line.tone,
                    width: width.min(inner),
                });
            }
        }

        let height = |count: usize, style: Style| {
            let line = style.line();
            (count as i32 * (line + gap) - gap).max(0) + 2 * pad
        };

        let line = BODY.scaled(scale).line();
        let fit = ((max.1 - 2 * pad + gap) / (line + gap)).max(1) as usize;

        if rows.len() > fit {
            rows.truncate(fit);

            if let Some(last) = rows.last_mut() {
                last.text = "…".into();
                last.mark = 0..0;
                last.width = text.measure("…", last.style).min(inner);
            }
        }

        let widest = rows.iter().map(|row| row.width).max().unwrap_or(0);
        let size = (
            (widest + 2 * pad).min(max.0),
            height(rows.len(), BODY.scaled(scale)).min(max.1),
        );

        BannerLayout {
            rows,
            size,
            pad,
            gap,
            radius,
            glyphless,
        }
    }
}

impl BannerLayout {
    /// Card size in buffer pixels.
    pub fn size(&self) -> (i32, i32) {
        self.size
    }

    /// Whether no font face could shape the text (placeholders are drawn instead).
    pub fn glyphless(&self) -> bool {
        self.glyphless
    }

    /// Paints the card at the origin of `painter`'s buffer (drawn at scale 1).
    pub fn paint(&self, painter: &mut Painter, text: &mut Text, colors: BannerColors) {
        let card = Rect::new(0, 0, self.size.0, self.size.1);
        painter.fill(card, self.radius, colors.background);

        if self.glyphless {
            painter.ring(card, self.radius, 2, colors.accent);
        }

        let mut y = self.pad;

        for row in &self.rows {
            let ink = match row.tone {
                Tone::Text => colors.text,
                Tone::Muted => colors.muted,
            };

            let line = row.style.line();

            if self.glyphless {
                let bar = Rect::new(self.pad, y + line / 3, row.width, line / 3);
                painter.fill(bar, line / 6, ink);
            } else {
                self.paint_row(painter, text, row, y, [ink, colors.accent]);
            }

            y += line + self.gap;
        }
    }

    fn paint_row(
        &self,
        painter: &mut Painter,
        text: &mut Text,
        row: &Row,
        y: i32,
        [ink, accent]: [Rgba; 2],
    ) {
        let end = row.mark.end.min(row.text.len());
        let start = row.mark.start.min(end);
        let split = row.text.is_char_boundary(start) && row.text.is_char_boundary(end);

        let parts: [(&str, Rgba); 3] = if split && start < end {
            [
                (&row.text[..start], ink),
                (&row.text[start..end], accent),
                (&row.text[end..], ink),
            ]
        } else {
            [(&row.text, ink), ("", ink), ("", ink)]
        };

        let mut x = self.pad;

        for (part, color) in parts {
            text.draw(&mut painter.canvas, part, row.style, (x, y), color);
            x += text.measure(part, row.style);
        }
    }
}
