//! Native ZeroTier popover. The header stays pinned when the list scrolls.
mod detail;
mod list;
mod members;

use super::input::{Hit, Page, View};
use crate::drawer::ServiceCard;
use panel_system::zerotier::{Health, Snapshot};
use stilra_ui::{
    Brush, IconKind as I, Rect,
    text::Style,
    widgets::{Button, CopyFeedback},
};

const ROW: i32 = ServiceCard::ROW;
const SUBHEADER: i32 = 44;

impl View {
    pub(crate) fn height(&self, data: &Snapshot) -> i32 {
        if let Some((network, device)) = self.page.details(data) {
            let rows = device.map_or_else(
                || members::rows(network),
                |d| 2 + d.addresses.len().max(1) as i32,
            );
            SUBHEADER + ROW * rows + ServiceCard::BOTTOM
        } else if self.page == Page::Join && self.page.available(data) {
            SUBHEADER + ROW * 4 + ServiceCard::BOTTOM
        } else {
            ServiceCard::height(ROW * list::count(data))
        }
    }

    pub(crate) fn paint(&mut self, b: &mut Brush, area: Rect, visible: Rect, data: &Snapshot) {
        if !self.page.available(data) {
            self.navigate(Page::List);
        }
        let clip = b.painter.clip();
        let outer = clip.intersection(visible.inset(-crate::drawer::POPOVER_SHADOW));
        b.painter.set_clip(outer);
        b.shadowed_panel_glass(
            area,
            crate::drawer::POPOVER_RADIUS,
            crate::drawer::POPOVER_SHADOW,
            b.theme.glass.lerp(b.theme.text2, 0.13),
        );
        b.painter.set_clip(clip.intersection(visible));
        self.targets.clear();
        let details = self.page.details(data);
        self.viewport = if self.page == Page::List {
            let card = ServiceCard(area);
            self.header(b, card, data);
            card.viewport()
        } else {
            let title = details.map_or("Join network", |(n, d)| {
                d.map_or(n.name.as_str(), members::name)
            });
            self.subheader(b, area, title);
            Rect::from_edges(
                area.x,
                area.y + SUBHEADER,
                area.right(),
                area.bottom() - ServiceCard::BOTTOM,
            )
        };
        self.max = (self.height(data) - area.height).max(0);
        if let Some((network, None)) = details {
            self.restore_member(network);
        }
        self.offset = self.offset.clamp(0, self.max);
        b.painter
            .set_clip(self.viewport.intersection(visible).intersection(clip));
        if let Some((network, device)) = details {
            self.properties(b, data, network, device);
        } else if self.page == Page::Join {
            self.join(b);
        } else {
            self.list(b, data);
        }
        self.reconcile();
        b.painter.set_clip(clip);
    }

    fn row(&self, index: i32) -> Rect {
        let v = self.viewport;
        ServiceCard::row(v, v.y + ROW * index - self.offset, ROW)
    }

    fn header(&mut self, b: &mut Brush, card: ServiceCard, data: &Snapshot) {
        let t = b.theme;
        let on = data.health.running();
        let status = match data.health {
            Health::Stopping => "Stopping…",
            Health::Starting => "Starting…",
            Health::Stopped => "Off",
            Health::Failed => "Start failed",
            Health::Offline => "Offline",
            Health::Unknown => "Running",
            Health::Online => "",
        };
        let ink = if data.health == Health::Failed {
            t.error_text()
        } else {
            t.text2
        };
        b.label_right(status, Style::new(12, 400), card.title(), ink);
        let state = if matches!(data.health, Health::Starting | Health::Stopping) {
            Default::default()
        } else {
            self.target(card.switch(), Hit::Switch(on))
        };
        let tint = if state.hover { 1. } else { 0. };
        card.paint_header(b, "ZeroTier", I::ZeroTier, Some((on, state, tint)));
    }

    fn subheader(&mut self, b: &mut Brush, area: Rect, title: &str) {
        let back = Rect::new(area.x + 8, area.y + 8, 32, 32);
        Button::glyph(back, I::ChevronLeft, 195, 18).paint(b, self.target(back, Hit::Back));
        let rect = Rect::new(back.right(), back.y, area.width - 56, 32);
        let mut heading = rect;
        if self.page != Page::Join {
            heading.width -= CopyFeedback::reserve(b.text);
            self.notice().paint(b, rect);
        }
        b.label_left(
            title,
            Style::from(crate::text::Style::Heading).with_weight(600),
            heading,
            b.theme.text1,
        );
        b.separator(Rect::new(
            area.x + 12,
            back.bottom() + 2,
            area.width - 24,
            1,
        ));
    }

    fn caption(&self, b: &mut Brush, index: i32, label: &str) {
        b.label_left(
            label,
            Style::new(13, 400),
            self.row(index).inset(6),
            b.theme.text2,
        );
    }
}
