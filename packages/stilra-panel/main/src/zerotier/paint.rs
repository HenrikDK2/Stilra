//! Native ZeroTier popover. The header stays pinned when the list scrolls.
mod detail;
mod list;
mod members;
mod menu;
mod peers;

use super::input::{Hit, Page, View};
use crate::dashboard::drawer::ServiceCard;
use panel_system::zerotier::{Health, Snapshot};
use stilra_ui::{
    Brush, IconKind as I, Rect,
    text::Style,
    widgets::{Button, CopyFeedback},
};

const ROW: i32 = ServiceCard::ROW;
const SUBHEADER: i32 = 44;

impl View {
    pub(super) fn hidden_ids(&self) -> i32 {
        2 * ROW - self.ids.height(2 * ROW)
    }

    pub(crate) fn height(&self, data: &Snapshot) -> i32 {
        let full = self.reserved_height(data);
        if matches!(self.page.details(data), Some((_, None))) {
            full - self.hidden_ids()
        } else {
            full
        }
    }

    // The popup reserves one fixed Wayland size, even while the body animates.
    pub(crate) fn reserved_height(&self, data: &Snapshot) -> i32 {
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

    pub(crate) fn paint(&mut self, brush: &mut Brush, area: Rect, visible: Rect, data: &Snapshot) {
        if !self.page.available(data) {
            self.navigate(Page::List);
        }
        let clip = brush.painter.clip();
        let outer = clip.intersection(visible.inset(-crate::dashboard::drawer::POPOVER_SHADOW));
        brush.painter.set_clip(outer);
        brush.shadowed_panel_glass(
            visible,
            crate::dashboard::drawer::POPOVER_RADIUS,
            crate::dashboard::drawer::POPOVER_SHADOW,
            brush.theme.panel_detail(),
        );
        brush.painter.set_clip(clip.intersection(visible));
        self.targets.clear();
        let details = self.page.details(data);
        self.viewport = if self.page == Page::List {
            let card = ServiceCard(area);
            self.header(brush, card, data);
            card.viewport()
        } else {
            let title = details.map_or("Join network", |(n, d)| {
                d.map_or(n.name.as_str(), |d| d.name)
            });
            self.subheader(brush, area, title);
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
        brush
            .painter
            .set_clip(self.viewport.intersection(visible).intersection(clip));
        if let Some((network, device)) = details {
            self.properties(brush, data, network, device);
        } else if self.page == Page::Join {
            self.join(brush);
        } else {
            self.list(brush, data);
        }
        self.reconcile();
        brush.painter.set_clip(clip);
        self.paint_menu(brush, visible, data);
    }

    fn row(&self, index: i32) -> Rect {
        let v = self.viewport;
        let shift = if index >= 5 && matches!(self.page, Page::Details(_, None)) {
            self.hidden_ids()
        } else {
            0
        };
        ServiceCard::row(v, v.y + ROW * index - self.offset - shift, ROW)
    }

    fn header(&mut self, brush: &mut Brush, card: ServiceCard, data: &Snapshot) {
        let t = brush.theme;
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
        brush.label_right(status, Style::new(12, 400), card.title(), ink);
        let state = if matches!(data.health, Health::Starting | Health::Stopping) {
            Default::default()
        } else {
            self.target(card.switch(), Hit::Switch(on))
        };
        let tint = if state.hover { 1. } else { 0. };
        card.paint_header(brush, "ZeroTier", I::ZeroTier, Some((on, state, tint)));
    }

    fn subheader(&mut self, brush: &mut Brush, area: Rect, title: &str) {
        let back = Rect::new(area.x + 8, area.y + 8, 32, 32);
        Button::glyph(back, I::ChevronLeft, 195, 18).paint(brush, self.target(back, Hit::Back));
        let rect = Rect::new(back.right(), back.y, area.width - 56, 32);
        let mut heading = rect;
        if self.page != Page::Join {
            heading.width -= CopyFeedback::reserve(brush.text);
            self.notice().paint(brush, rect);
        }
        brush.label_left(
            title,
            Style::from(crate::render::text::Style::Heading).with_weight(600),
            heading,
            brush.theme.text1,
        );
        brush.separator(Rect::new(
            area.x + 12,
            back.bottom() + 2,
            area.width - 24,
            1,
        ));
    }

    fn caption(&self, brush: &mut Brush, index: i32, label: &str) {
        brush.label_left(
            label,
            Style::new(13, 400),
            self.row(index).inset(6),
            brush.theme.text2,
        );
    }
}
