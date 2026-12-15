//! Geometry and paint for the same service list in a dashboard card or rail popup.
use stilra_ui::{
    Brush, IconKind, Rect,
    interact::State,
    text::Style,
    widgets::{IconDisc, Toggle},
};

const ICON: i32 = 32;
const HEADER_INSET: i32 = 12;
const SIDE: i32 = 16;

#[derive(Clone, Copy)]
pub(crate) struct ServiceCard(pub Rect);

impl ServiceCard {
    pub(crate) const HEADER: i32 = ICON + HEADER_INSET * 2;
    pub(crate) const ROW: i32 = 36;
    pub(crate) const BOTTOM: i32 = 8;

    pub(crate) fn height(list: i32) -> i32 {
        Self::HEADER + list + Self::BOTTOM
    }

    pub(crate) fn viewport(self) -> Rect {
        let r = self.0;
        Rect::new(
            r.x,
            r.y + Self::HEADER,
            r.width,
            (r.height - Self::height(0)).max(0),
        )
    }

    pub(crate) fn row(list: Rect, top: i32, height: i32) -> Rect {
        const INSET: i32 = 12;
        Rect::new(list.x + INSET, top, list.width - 2 * INSET, height)
    }

    fn icon(self) -> Rect {
        Rect::new(self.0.x + SIDE, self.0.y + HEADER_INSET, ICON, ICON)
    }

    pub(crate) fn title(self) -> Rect {
        let icon = self.icon();
        Rect::from_edges(
            icon.right() + 12,
            icon.y,
            self.switch().x - 10,
            icon.bottom(),
        )
    }

    pub(crate) fn switch(self) -> Rect {
        const WIDTH: i32 = 44;
        Rect::new(
            self.0.right() - SIDE - WIDTH,
            self.0.y + HEADER_INSET,
            WIDTH,
            ICON,
        )
    }

    pub(crate) fn paint_header(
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
