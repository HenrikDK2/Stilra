//! The one modal style every prompt shares: a frosted, content-sized card with
//! 24 px insets, a regular-weight leading heading, stacked content and a
//! trailing Cancel/primary action row.
mod drag;
mod heading;
pub use drag::ModalDrag;

use super::{Brush, dialog_controls::trailing_actions};
use crate::{Rect, Rgba, Text, text::Style};

struct LineStyle {
    font: Style,
    height: i32,
    color: Rgba,
}

/// Geometry and chrome of a modal prompt.
///
/// ```
/// use stilra_ui_dialogs::{Rect, widgets::Modal};
/// let modal = Modal::new(Rect::new(0, 0, 800, 600), Modal::WIDTH, 1, 40);
/// assert_eq!(modal.bounds().height, 128 + 40);
/// assert_eq!(modal.content().y, modal.title().bottom() + 4);
/// assert_eq!(modal.actions().bottom(), modal.bounds().bottom() - Modal::INSET);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Modal {
    card: Rect,
    title_lines: i32,
    heading: Option<i32>,
    content: i32,
}

impl Modal {
    pub const WIDTH: i32 = 432;
    pub const INSET: i32 = 24;
    pub const RADIUS: i32 = 14;
    pub const TITLE: Style = Style::new(18, 400);
    pub const TITLE_LINE: i32 = 24;
    pub const BODY: Style = Style::new(13, 400);
    pub const BODY_LINE: i32 = 20;
    /// Secondary detail under the body, e.g. a tool's raw message.
    pub const DETAIL: Style = Style::new(12, 400);
    pub const DETAIL_LINE: i32 = 18;
    pub const ACTIONS: i32 = 32;
    /// Cancel and primary widths; the primary is the wider, trailing one.
    pub const BUTTONS: [i32; 2] = [88, 124];
    pub const BUTTON_GAP: i32 = 8;
    const TITLE_GAP: i32 = 4;
    const ACTION_GAP: i32 = 20;
    const MAX_TITLE_LINES: usize = 2;

    /// Center a card `width` wide for `title_lines` heading lines and `content` px.
    pub fn new(backdrop: Rect, width: i32, title_lines: usize, content: i32) -> Self {
        let title_lines = title_lines.clamp(1, Self::MAX_TITLE_LINES) as i32;
        let content = content.max(0);
        let gap = if content > 0 { Self::TITLE_GAP } else { 0 };
        let height = 2 * Self::INSET
            + title_lines * Self::TITLE_LINE
            + gap
            + content
            + Self::ACTION_GAP
            + Self::ACTIONS;
        let card = Self::centered(backdrop, width, height.min(backdrop.height));

        Self {
            card,
            title_lines,
            heading: None,
            content,
        }
    }

    /// A `width` x `height` card centered in `backdrop`, at least 24 px narrower.
    pub fn centered(backdrop: Rect, width: i32, height: i32) -> Rect {
        let width = width.min(backdrop.width.saturating_sub(24)).max(1);

        Rect::new(
            backdrop.x + (backdrop.width - width) / 2,
            backdrop.y + (backdrop.height - height) / 2,
            width,
            height,
        )
    }

    /// A card filling the width of an already constrained `area`, centered vertically.
    pub fn within(area: Rect, height: i32) -> Self {
        let card = Rect::new(
            area.x,
            area.y + (area.height - height) / 2,
            area.width,
            height,
        );

        Self::at(card, 1)
    }

    /// Dim `area` behind a modal: the one scrim every dialog shares.
    pub fn paint_scrim(brush: &mut Brush, area: Rect) {
        let scrim = brush.theme.overlay_scrim;

        brush.painter.fill(area, 0, scrim);
    }

    /// Lay out inside an already placed `card`; content fills to the actions.
    pub fn at(card: Rect, title_lines: usize) -> Self {
        let title_lines = title_lines.clamp(1, Self::MAX_TITLE_LINES) as i32;
        let used = 2 * Self::INSET
            + title_lines * Self::TITLE_LINE
            + Self::TITLE_GAP
            + Self::ACTION_GAP
            + Self::ACTIONS;

        Self {
            card,
            title_lines,
            heading: None,
            content: (card.height - used).max(0),
        }
    }

    /// Size the default-width card for a heading wrapped to two lines.
    pub fn fit(text: &mut Text, backdrop: Rect, title: &str, content: i32) -> Self {
        let width = Self::wrap_width(Self::inner(Self::WIDTH.min(backdrop.width - 24)));
        let lines = text
            .wrap(title, Self::TITLE, width, Self::MAX_TITLE_LINES)
            .len();

        Self::new(backdrop, Self::WIDTH, lines, content)
    }

    /// Width left for content inside a card `width` wide.
    pub const fn inner(width: i32) -> i32 {
        let inner = width - 2 * Self::INSET;

        if inner > 1 { inner } else { 1 }
    }

    /// Wrap width for an area `width` wide: hinted glyphs at fractional scales
    /// run a little wider than their logical advance, so leave slack.
    pub const fn wrap_width(width: i32) -> i32 {
        let width = width - width / 24;

        if width > 1 { width } else { 1 }
    }

    /// Lines of `body` wrapped to the content width, capped at `max_lines`.
    pub fn body_lines(text: &mut Text, body: &str, max_lines: usize) -> i32 {
        if body.is_empty() {
            return 0;
        }

        let width = Self::wrap_width(Self::inner(Self::WIDTH));

        text.wrap(body, Self::BODY, width, max_lines).len() as i32
    }

    pub fn bounds(self) -> Rect {
        self.card
    }

    fn area(self) -> Rect {
        self.card.inset(Self::INSET)
    }

    pub fn title(self) -> Rect {
        let area = self.area();

        Rect::new(
            area.x,
            area.y,
            area.width,
            self.heading.unwrap_or(self.title_lines * Self::TITLE_LINE),
        )
    }

    pub fn content(self) -> Rect {
        let title = self.title();
        let top = title.bottom() + self.heading.map_or(Self::TITLE_GAP, |_| Self::CONTENT_GAP);

        Rect::new(title.x, top, title.width, self.content)
    }

    pub fn actions(self) -> Rect {
        let area = self.area();

        Rect::new(
            area.x,
            area.bottom() - Self::ACTIONS,
            area.width,
            Self::ACTIONS,
        )
    }

    /// Cancel and primary buttons anchored to the trailing edge.
    pub fn buttons(self) -> [Rect; 2] {
        trailing_actions(self.actions(), Self::BUTTON_GAP, Self::BUTTONS)
    }

    /// Paint the glass card and its wrapped heading.
    /// Paint only the glass card, for dialogs that lay out their own content.
    pub fn paint_card(self, brush: &mut Brush) {
        brush.popover(self.card, Self::RADIUS, true);
    }

    pub fn paint(self, brush: &mut Brush, title: &str) {
        self.paint_card(brush);
        let area = self.title();
        let lines = brush
            .text
            .wrap(
                title,
                Self::TITLE,
                Self::wrap_width(area.width),
                self.title_lines as usize,
            )
            .to_vec();

        for (index, line) in lines.iter().enumerate() {
            let row = Rect::new(
                area.x,
                area.y + index as i32 * Self::TITLE_LINE,
                area.width,
                Self::TITLE_LINE,
            );
            brush.label_left(line, Self::TITLE, row, brush.theme.text1);
        }
    }

    /// Paint wrapped body text from the top of `area`; returns the height used.
    pub fn paint_body(brush: &mut Brush, body: &str, area: Rect, max_lines: usize) -> i32 {
        let color = brush.theme.text2;

        Self::paint_lines(
            brush,
            body,
            area,
            max_lines,
            LineStyle {
                font: Self::BODY,
                height: Self::BODY_LINE,
                color,
            },
        )
    }

    /// Paint secondary detail, such as a tool's raw error output, below the body.
    pub fn paint_detail(brush: &mut Brush, detail: &str, area: Rect, max_lines: usize) -> i32 {
        let color = brush.theme.text3;
        let style = LineStyle {
            font: Self::DETAIL,
            height: Self::DETAIL_LINE,
            color,
        };

        Self::paint_lines(brush, detail, area, max_lines, style)
    }

    /// Lines of `detail` wrapped to a content area `width` wide.
    pub fn detail_lines(text: &mut Text, detail: &str, width: i32, max_lines: usize) -> i32 {
        if detail.is_empty() {
            return 0;
        }

        let width = Self::wrap_width(width);

        text.wrap(detail, Self::DETAIL, width, max_lines).len() as i32
    }

    fn paint_lines(
        brush: &mut Brush,
        body: &str,
        area: Rect,
        max_lines: usize,
        LineStyle {
            font,
            height,
            color,
        }: LineStyle,
    ) -> i32 {
        let width = Self::wrap_width(area.width);
        let lines = brush.text.wrap(body, font, width, max_lines).to_vec();

        for (index, line) in lines.iter().enumerate() {
            let row = Rect::new(area.x, area.y + index as i32 * height, area.width, height);
            brush.label_left(line, font, row, color);
        }

        lines.len() as i32 * height
    }

    /// Width of an action labelled `label`: at least the Cancel or primary width,
    /// wider for long labels. Estimated from the label so hit tests need no text.
    pub fn button_width(label: &str, primary: bool) -> i32 {
        let min = Self::BUTTONS[usize::from(primary)];

        (label.chars().count() as i32 * 7 + 32).max(min)
    }

    fn row_widths<'a>(labels: &'a [&str]) -> impl Iterator<Item = i32> + 'a {
        let last = labels.len().saturating_sub(1);

        labels
            .iter()
            .enumerate()
            .map(move |(index, label)| Self::button_width(label, index == last))
    }

    /// Card width that fits `labels` on one row, never below [`Self::WIDTH`].
    pub fn width_for(labels: &[&str]) -> i32 {
        let gaps = Self::BUTTON_GAP * labels.len().saturating_sub(1) as i32;

        (Self::row_widths(labels).sum::<i32>() + gaps + 2 * Self::INSET).max(Self::WIDTH)
    }

    /// Action buttons in reading order, anchored to the trailing edge. Dismissive
    /// choices lead; the last label is the primary (or destructive) action.
    pub fn action_row(self, labels: &[&str]) -> Vec<Rect> {
        let actions = self.actions();
        let mut right = actions.right();
        let mut rects: Vec<Rect> = Self::row_widths(labels)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|width| {
                let rect = Rect::new(right - width, actions.y, width, actions.height);
                right = rect.x - Self::BUTTON_GAP;
                rect
            })
            .collect();
        rects.reverse();

        rects
    }
}
