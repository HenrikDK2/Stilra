//! A service popover: icon, title, status and an on/off switch above headed
//! rows, as in the panel's service cards and Files' share popover.
use super::{Brush, Button, IconDisc, Toggle};
use crate::{IconKind, Rect, interact::State, text::Style};

const ICON: i32 = 32;
const HEADER_INSET: i32 = 12;
const SIDE: i32 = 16;

/// ```
/// use stilra_ui_lists::{Rect, widgets::ServiceCard};
/// let card = ServiceCard(Rect::new(0, 0, 368, ServiceCard::height(72)));
/// assert_eq!(card.viewport().height, 72);
/// assert_eq!(ServiceCard::height(0), ServiceCard::HEADER);
/// ```
#[derive(Clone, Copy)]
pub struct ServiceCard(pub Rect);

impl ServiceCard {
    pub const HEADER: i32 = ICON + HEADER_INSET * 2;
    pub const ROW: i32 = 36;
    pub const BOTTOM: i32 = 8;

    /// An empty list takes no bottom margin, so the header content sits
    /// centred in the card instead of 8 px high.
    pub fn height(list: i32) -> i32 {
        Self::HEADER + list + Self::BOTTOM.min(list)
    }

    pub fn viewport(self) -> Rect {
        let r = self.0;
        Rect::new(
            r.x,
            r.y + Self::HEADER,
            r.width,
            (r.height - Self::HEADER - Self::BOTTOM).max(0),
        )
    }

    pub fn row(list: Rect, top: i32, height: i32) -> Rect {
        const INSET: i32 = 12;
        Rect::new(list.x + INSET, top, list.width - 2 * INSET, height)
    }

    fn icon(self) -> Rect {
        Rect::new(self.0.x + SIDE, self.0.y + HEADER_INSET, ICON, ICON)
    }

    pub fn title(self) -> Rect {
        let icon = self.icon();
        Rect::from_edges(
            icon.right() + 12,
            icon.y,
            self.switch().x - 10,
            icon.bottom(),
        )
    }

    pub fn switch(self) -> Rect {
        const WIDTH: i32 = 44;
        Rect::new(
            self.0.right() - SIDE - WIDTH,
            self.0.y + HEADER_INSET,
            WIDTH,
            ICON,
        )
    }

    pub fn paint_header(
        self,
        brush: &mut Brush,
        title: &str,
        glyph: IconKind,
        switch: Option<(bool, State, f32)>,
    ) {
        let t = brush.theme;
        let (fill, ink) = if switch.is_some_and(|(on, _, _)| on) {
            (t.accent, t.ink)
        } else {
            (t.off, t.text2)
        };
        IconDisc::new(self.icon(), glyph, 190)
            .fill(fill)
            .ink(ink)
            .paint(brush);
        brush.label_left(title, Style::new(15, 400), self.title(), t.text1);
        if let Some((on, state, tint)) = switch {
            Toggle::new(self.switch(), on)
                .compact()
                .paint_feedback(brush, state, tint);
        }
    }
}

/// A section heading inside a card, set apart from rows by a trailing rule
/// and an optional quiet note at the end.
pub fn paint_group(brush: &mut Brush, row: Rect, title: &str, note: &str) {
    let area = row.inset(6);
    let style = Style::new(14, 600);
    let left = area.x + brush.text.measure(title, style) + 12;
    brush.label_left(title, style, area, brush.theme.text1);
    let mut right = area.right();
    if !note.is_empty() {
        let note_style = Style::new(12, 400);
        let space = Rect::from_edges(left, area.y, right, area.bottom());
        brush.label_right(note, note_style, space, brush.theme.text2);
        right -= brush.text.measure(note, note_style) + 12;
    }
    if right - left >= 12 {
        brush.separator(Rect::new(left, area.center().1, right - left, 1));
    }
}

/// A card page heading: Back, the page title and a rule under both.
/// Returns the Back target so input shares the painted geometry.
pub fn back_target(area: Rect) -> Rect {
    Rect::new(area.x + 8, area.y + 8, 32, 32)
}

pub fn paint_back_heading(brush: &mut Brush, area: Rect, title: &str, back: State) {
    let target = back_target(area);
    Button::glyph(target, IconKind::ChevronLeft, 195, 18).paint(brush, back);
    let heading = Rect::from_edges(
        target.right() + 4,
        target.y,
        area.right() - 12,
        target.bottom(),
    );
    brush.label_left(title, Style::new(15, 600), heading, brush.theme.text1);
    brush.separator(Rect::new(
        area.x + 12,
        target.bottom() + 2,
        area.width - 24,
        1,
    ));
}
