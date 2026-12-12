use super::{Brush, SettingsTile};
use crate::{Rect, text::Style};

const PADDING: i32 = 12;
const GAP: i32 = 8;
const RADIUS: i32 = 12;

/// A tooltip with a title and optional detail. The caller owns its popup and hover policy.
///
/// ```text
/// use stilra_ui::widgets::Tooltip;
/// let tooltip = Tooltip::new("Calendar").detail("Sunday, December 6");
/// assert_eq!(tooltip.size().1, 52);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Tooltip<'a> {
    title: &'a str,
    detail: &'a str,
    style: Style,
    reveal: f32,
}

impl<'a> Tooltip<'a> {
    pub fn new(title: &'a str) -> Self {
        Self {
            title,
            detail: "",
            style: SettingsTile::TITLE,
            reveal: 1.,
        }
    }

    pub fn detail(mut self, detail: &'a str) -> Self {
        self.detail = detail;
        self
    }

    pub fn style(mut self, style: impl Into<Style>) -> Self {
        self.style = style.into();
        self
    }

    /// Slide a complete overflow bubble toward its label within the available bounds.
    pub fn reveal(mut self, amount: f32) -> Self {
        self.reveal = amount.clamp(0., 1.);
        self
    }

    pub fn size(self) -> (i32, i32) {
        let characters = self
            .title
            .chars()
            .count()
            .max(self.detail.chars().count())
            .min(34);
        let height = if self.detail.is_empty() { 32 } else { 52 };

        (
            (characters as i32 * 8 + 2 * PADDING).clamp(120, 300),
            height,
        )
    }

    pub fn paint(self, brush: &mut Brush, rect: Rect) {
        brush.popover(rect, RADIUS, true);
        self.dashboard_text(brush, rect);
    }

    /// Paint only the text of a tooltip whose caller draws the dashboard popover surface:
    /// 12 px insets, tile-title type over a caption-type detail, centred in `rect`.
    pub fn dashboard_text(self, brush: &mut Brush, rect: Rect) {
        let theme = brush.theme;
        let two = !self.detail.is_empty();
        let top = rect.y + (rect.height - if two { 34 } else { 18 }) / 2;

        brush.label_left(
            self.title,
            self.style,
            Rect::new(rect.x + PADDING, top, rect.width - 2 * PADDING, 18),
            theme.text1,
        );

        if two {
            brush.label_left(
                self.detail,
                SettingsTile::DETAIL,
                Rect::new(rect.x + PADDING, top + 18, rect.width - 2 * PADDING, 16),
                theme.text2,
            );
        }
    }

    /// Fit a one-line shortcut hint above its anchor, with equal label insets.
    pub fn above(self, brush: &mut Brush, anchor: Rect, bounds: Rect) {
        self.paint_above(brush, anchor, bounds);
    }

    /// Draw above the anchor and return the area a later frame must restore.
    pub fn paint_above(self, brush: &mut Brush, anchor: Rect, bounds: Rect) -> Rect {
        if self.title.is_empty() || bounds.is_empty() {
            return Rect::default();
        }

        let width = (brush.text.measure(self.title, self.style) + 2 * PADDING).min(bounds.width);
        let height = 32.min(bounds.height);
        let x = (anchor.x + (anchor.width - width) / 2).clamp(bounds.x, bounds.right() - width);
        let y = (anchor.y - height - GAP).clamp(bounds.y, bounds.bottom() - height);
        let area = Rect::new(x, y, width, height);
        brush.popover(area, RADIUS, true);
        brush.label_ellipsized(self.title, self.style, area, brush.theme.text1);
        area
    }

    /// Show a truncated label in a name bubble. Wrap when it cannot fit on one line.
    pub fn overflow_name(self, brush: &mut Brush, label: Rect, bounds: Rect) {
        self.paint_overflow_name(brush, label, bounds);
    }

    /// Return the actual bubble bounds, or an empty rectangle if the label fits.
    pub fn paint_overflow_name(self, brush: &mut Brush, label: Rect, bounds: Rect) -> Rect {
        if self.reveal == 0.
            || self.title.is_empty()
            || bounds.width <= 2 * PADDING
            || bounds.height <= PADDING
        {
            return Rect::default();
        }

        let label = label.offset(0, -((1. - self.reveal) * 6.).round() as i32);
        let measured = brush.text.measure(self.title, self.style);

        if measured <= label.width {
            return Rect::default();
        }

        if measured + 2 * PADDING <= bounds.width && bounds.height >= 32 {
            return self.paint_above(brush, label, bounds);
        }

        let width = bounds.width - 2 * PADDING;
        let scale = brush.painter.scale();
        let style = self.style.scaled(scale);
        let lines = (scale.physical(bounds.height - PADDING) / style.line()).max(0) as usize;

        if lines == 0 {
            return Rect::default();
        }

        let (_, physical_width) = scale.physical_span(bounds.x + PADDING, width);
        let count = brush
            .text
            .wrap(self.title, style, physical_width, lines)
            .len() as i32;

        if count == 0 {
            return Rect::default();
        }

        let height = (scale.logical_ceil(count * style.line()) + PADDING).min(bounds.height);
        let y = (label.y - height - GAP).clamp(bounds.y, bounds.bottom() - height);
        let area = Rect::new(bounds.x, y, bounds.width, height);
        let body = Rect::new(bounds.x + PADDING, y + 6, width, height - PADDING);
        brush.popover(area, RADIUS, true);
        brush.paragraph(self.title, self.style, body, lines, brush.theme.text1);
        area
    }
}

#[test]
fn wrapped_reveal_preserves_the_whole_bubble() {
    use crate::{Scale, Shapes, Text, Theme, Widgets};

    let mut text = Text::new("Inter", "monospace");
    for units in [120, 138, 240] {
        let scale = Scale::from_units(units);
        let area = Rect::new(0, 0, 224, 172);
        let bounds = area.scaled(scale);
        let mut paint = |amount| {
            let mut pixels = vec![0; (bounds.width * bounds.height) as usize];
            Widgets::new(&mut text, &Theme::default(), &mut Shapes::default()).draw(
                &mut pixels,
                area,
                scale,
                |brush| {
                    let clip = brush.painter.clip();
                    Tooltip::new(
                        "A live performance at the studio with an instrumental introduction",
                    )
                    .reveal(amount)
                    .overflow_name(
                        brush,
                        Rect::new(12, 144, 84, 18),
                        area.inset(6),
                    );
                    assert_eq!(brush.painter.clip(), clip);
                },
            );
            let mut occupied = pixels
                .chunks(bounds.width as usize)
                .enumerate()
                .filter_map(|(y, row)| row.iter().any(|pixel| *pixel != 0).then_some(y));
            occupied
                .next()
                .map(|top| (top, occupied.next_back().unwrap()))
        };
        assert_eq!(paint(0.), None);
        let half = paint(0.5).unwrap();
        let full = paint(1.).unwrap();
        assert!(half.0 < full.0);
        assert!(((half.1 - half.0) as i32 - (full.1 - full.0) as i32).abs() <= 1);
        assert!(full.1 < scale.physical(144) as usize);
    }
}
