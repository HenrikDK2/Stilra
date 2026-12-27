use super::{Brush, CopyFeedback, PropertyRow, Row, TextField};
use crate::{IconKind, Rect, Text, TextEdit, TextStorage, interact::State, text::Style};

const NAME: Style = Style::new(14, 400);
const NOTE: Style = Style::new(12, 400);
const ADDRESS: Style = Style::new(13, 400);
const ICON: (i32, i32) = (12, 28);
// The chevron's column at the trailing edge, and the gap left of the address.
const CHEVRON: i32 = 30;
const GAP: i32 = 4;
// Chevron and its margin, as `Row::choice` lays them out.
const TRAILING: i32 = 34;
const UNKNOWN: &str = "IP unknown";

/// Whether a device answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Presence {
    Online,
    Unreachable,
    /// Nothing is known: drawn as a hollow ring rather than a verdict.
    #[default]
    Unknown,
}

/// A device in a list: its name and where the name came from, a presence dot
/// on its icon, a copyable address and a chevron. The address copies like a
/// [`PropertyRow`] value; the rest of the row is the caller's to open.
///
/// ```ignore
/// let row = DeviceRow::new(rect, "ANNS-PC", 0).source("NetBIOS").address(Some("10.0.0.4"));
/// let copy = row.paint(brush, row_state, address_state);
/// ```
#[derive(Clone, Copy)]
pub struct DeviceRow<'a> {
    rect: Rect,
    name: &'a str,
    source: &'a str,
    address: Option<&'a str>,
    presence: Presence,
    slot: usize,
    feedback: CopyFeedback,
}

impl<'a> DeviceRow<'a> {
    /// `slot` keys the row's glyphs; use one per visible row.
    pub fn new(rect: Rect, name: &'a str, slot: usize) -> Self {
        Self {
            rect,
            name,
            source: "",
            address: None,
            presence: Presence::Unknown,
            slot,
            feedback: CopyFeedback::Idle,
        }
    }

    /// Where the name came from, shown quietly after it.
    pub fn source(mut self, source: &'a str) -> Self {
        self.source = source;
        self
    }

    /// The device's address; `None` shows that it is unknown and offers no copy.
    pub fn address(mut self, address: Option<&'a str>) -> Self {
        self.address = address.filter(|address| !address.is_empty());
        self
    }

    pub fn presence(mut self, presence: Presence) -> Self {
        self.presence = presence;
        self
    }

    pub fn feedback(mut self, feedback: CopyFeedback) -> Self {
        self.feedback = feedback;
        self
    }

    fn property(&self) -> Option<PropertyRow<'a>> {
        let address = self.address?;
        let width = (self.rect.width / 2 - 24).max(0);
        let column = Rect::new(
            self.rect.right() - CHEVRON - width,
            self.rect.y,
            width,
            self.rect.height,
        );
        Some(
            PropertyRow::value(column, address, self.slot + 32)
                .value_style(ADDRESS)
                .feedback(self.feedback),
        )
    }

    /// The address's copy target, empty when the address is unknown.
    pub fn target(&self, text: &mut Text) -> Rect {
        self.property()
            .map_or_else(Rect::default, |property| property.target(text))
    }

    /// Paint the row; the returned rectangle is the address's copy target.
    pub fn paint(self, brush: &mut Brush, row: State, address: State) -> Rect {
        let target = self.target(brush.text);
        let width = if self.address.is_some() {
            target.width
        } else {
            brush.text.measure(UNKNOWN, ADDRESS) + 12
        };
        let source = match self.source {
            "" => 0,
            source => brush.text.measure(source, NOTE) + 8,
        };
        // The name gets what the address and the source leave. The source
        // follows the name as drawn, so a truncated name keeps it in view.
        let room = (self.rect.width - ICON.1 - TRAILING - width - source).max(0);
        Row::choice(self.rect, self.name, self.slot)
            .style(NAME)
            .leading_icon(Some(IconKind::Monitor))
            .leading_insets(ICON.0, ICON.1)
            .trailing_icon(Some(IconKind::ChevronRight))
            .reserve_right(width + source)
            .paint(brush, row);
        let edge = self.rect.right() - CHEVRON;
        let ink = brush.theme.text2;
        match self.property() {
            Some(property) => {
                property.paint(brush, address);
            }
            None => {
                let space =
                    Rect::from_edges(edge - width, self.rect.y, edge - 6, self.rect.bottom());
                brush.label_right(UNKNOWN, ADDRESS, space, ink);
            }
        }
        if source > 0 {
            let start = self.rect.x + ICON.1 + brush.text.measure(self.name, NAME).min(room) + 8;
            let end = (edge - width - GAP).max(start);
            let space = Rect::from_edges(start, self.rect.y, end, self.rect.bottom());
            brush.label_left(self.source, NOTE, space, ink);
        }
        paint_dot(brush, self.rect, self.presence);
        target
    }

    /// The row while its name is edited in place: the field takes the name's
    /// place, the icon and the dot stay. `placeholder` shows while empty.
    pub fn edit(
        brush: &mut Brush,
        rect: Rect,
        slot: usize,
        presence: Presence,
        edit: &TextEdit<impl TextStorage>,
        placeholder: &str,
    ) -> Rect {
        Row::choice(rect, "", slot)
            .leading_icon(Some(IconKind::Monitor))
            .leading_insets(ICON.0, ICON.1)
            .paint(brush, State::default());
        paint_dot(brush, rect, presence);
        let field = Rect::from_edges(
            rect.x + ICON.1,
            rect.y + 2,
            rect.right() - 4,
            rect.bottom() - 2,
        );
        TextField::new(field)
            .placeholder(placeholder)
            .paint(brush, edit, true);
        field
    }
}

fn paint_dot(brush: &mut Brush, rect: Rect, presence: Presence) {
    let theme = brush.theme;
    let (fill, solid) = match presence {
        Presence::Online => (theme.positive(), true),
        Presence::Unreachable => (theme.error_text(), true),
        Presence::Unknown => (theme.text2, false),
    };
    let center = (rect.x + ICON.0 + 7, rect.y + 25);
    let disc = Rect::new(center.0 - 4, center.1 - 4, 8, 8);
    brush.painter.fill(disc.inset(-2), 6, theme.panel_detail());
    if solid {
        brush.painter.fill(disc, 4, fill);
    } else {
        brush.painter.ring(disc, 4, 1, fill);
    }
}

#[cfg(test)]
mod tests;
