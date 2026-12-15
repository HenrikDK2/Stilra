use super::{Dialog, Focus, Network, Target, auth, layout::Geometry};
use crate::app::ops_ui::Layer;
use stilra_app::ui::{
    Brush, IconKind, Rect,
    interact::State,
    text::Style,
    widgets::{Button, DialogActions, DialogHeading, Modal, Row, TextField},
};

impl Network {
    pub(in crate::app) fn paint(&self, brush: &mut Brush, area: Rect, layer: Layer) {
        if !self.open() {
            return;
        }
        if layer.scrim() {
            Modal::paint_scrim(brush, area);
        }
        if !layer.card() {
            return;
        }
        if let Some(sharing) = &self.sharing {
            sharing.paint(brush, area);
            return;
        }
        let dialog = self.dialog.as_ref().expect("network dialog");
        let geometry = Geometry::for_dialog(area, dialog);
        if dialog.authentication.is_none() {
            geometry.modal.paint_card(brush);
            dialog.paint_browser(brush, &geometry);
            return;
        }
        auth::paint(brush, &geometry, dialog);
        let mut actions = DialogActions::new(dialog.primary_label())
            .enabled(dialog.enabled(Focus::Open))
            .focus_rings(Some([Focus::Cancel, Focus::Open].map(|f| dialog.ring(f))))
            .pointer_tint([Target::Cancel, Target::Open].map(|t| dialog.tint(t)));
        if dialog.busy() {
            actions = actions.busy("Connecting…");
        }
        actions.paint_in(brush, geometry.actions);
    }
}

impl Dialog {
    fn ring(&self, focus: Focus) -> f32 {
        self.focus.amount(focus as usize, self.sample)
    }
    fn tint(&self, target: Target) -> f32 {
        self.pointer.amount(target, self.sample)
    }

    pub(super) fn browser_message(&self) -> &'static str {
        if self.busy() {
            if self.location.lists_servers() {
                "Looking for servers…"
            } else {
                "Contacting the server…"
            }
        } else if self.error.is_some() && self.location.lists_servers() {
            "Network discovery failed."
        } else if !self.lists_servers() {
            "No shared folders found."
        } else if self.discovery.is_some() {
            "Looking for servers…"
        } else {
            "No servers found"
        }
    }

    fn paint_browser(&self, b: &mut Brush, g: &Geometry) {
        let top = g.modal.title();
        let error = self.address_error();
        let subtitle = if self.lists_servers() {
            "Enter an address or pick a server."
        } else {
            "Choose a shared folder."
        };
        let heading = Rect::new(top.x, top.y, top.width - 36, 44);
        DialogHeading::new(
            IconKind::Ethernet,
            "Connect to server",
            error.unwrap_or(subtitle),
        )
        .error(error.is_some())
        .paint(b, heading);
        self.glyph(
            b,
            g.actions[0],
            Target::Cancel,
            Focus::Cancel,
            IconKind::Close,
        );
        TextField::new(g.address)
            .rounded(6, 12)
            .style(Style::new(14, 400))
            .placeholder("smb://server/share")
            .error(error.is_some())
            .paint(
                b,
                &self.address,
                self.focus() == Focus::Address && self.enabled(Focus::Address),
            );
        Button::new(
            g.actions[1],
            if self.connecting() {
                "Opening…"
            } else {
                self.primary_label()
            },
        )
        .primary()
        .radius(8)
        .focus_gap(0)
        .focus_amount(self.ring(Focus::Open))
        .pointer_tint(self.tint(Target::Open))
        .paint(
            b,
            State {
                disabled: !self.enabled(Focus::Open),
                ..State::default()
            },
        );
        self.paint_location(b, g);
        if self.entries.is_empty() || self.busy() {
            b.label(self.browser_message(), Modal::BODY, g.list, b.theme.text2);
        } else {
            self.paint_entries(b, g);
        }
    }

    fn glyph(&self, b: &mut Brush, area: Rect, target: Target, focus: Focus, icon: IconKind) {
        Button::glyph(area, icon, focus as usize, 18)
            .focus_amount(self.ring(focus))
            .pointer_tint(self.tint(target))
            .paint(b, State::default());
    }

    fn paint_location(&self, b: &mut Brush, g: &Geometry) {
        if self.enabled(Focus::Location) {
            self.glyph(
                b,
                g.back,
                Target::Parent,
                Focus::Location,
                IconKind::ChevronLeft,
            );
        }
        let mut title = g.location;
        if self.enabled(Focus::Refresh) {
            self.glyph(
                b,
                g.refresh,
                Target::Refresh,
                Focus::Refresh,
                IconKind::Restart,
            );
            if self.pointer.hovered() == Some(Target::Refresh) || self.ring(Focus::Refresh) > 0. {
                let key = b.text.measure("F5", Modal::BODY);
                b.label_right("F5", Modal::BODY, title, b.theme.text2);
                title.width -= key + 24;
                b.label_right("Refresh", Modal::BODY, title, b.theme.text2);
                title.width -= b.text.measure("Refresh", Modal::BODY) + 12;
            }
        } else {
            Button::glyph(g.refresh, IconKind::Restart, Focus::Refresh as usize, 18)
                .ink_color(b.theme.text3)
                .paint(
                    b,
                    State {
                        disabled: true,
                        ..State::default()
                    },
                );
        }
        let heading;
        let label = if let Some(host) = self.listing.smb_authority() {
            heading = format!("Folders on {host}");
            &heading
        } else {
            "Nearby servers"
        };
        b.label_left(label, Style::new(14, 500), title, b.theme.text1);
    }

    fn paint_entries(&self, b: &mut Brush, g: &Geometry) {
        let clip = b.painter.clip();
        b.painter.set_clip(clip.intersection(g.list));
        for index in self.scroll.visible() {
            let Some(entry) = self.entries.get(index) else {
                continue;
            };
            let row = g.row(self.scroll.row_top(index));
            let folder = entry.location.is_share();
            let selected = self.selected == Some(index)
                && (self.focus() == Focus::Entries
                    || folder && self.address.value() == entry.location.uri());
            if selected {
                b.tint(row, 10, b.theme.accent, 0.12);
            }
            let icon = if folder {
                IconKind::Folder
            } else {
                IconKind::Ethernet
            };
            Row::choice(row, &entry.name, 0)
                .leading_file_symbol(icon)
                .pointer_tint(self.tint(Target::Entry(index)))
                .trailing_icon((!folder).then_some(IconKind::ChevronRight))
                .active(selected && folder)
                .paint(b, State::default());
            if selected {
                Button::flat_tile(row)
                    .radius(10)
                    .focus_amount(self.ring(Focus::Entries))
                    .focus(b, State::default());
            }
        }
        b.painter.set_clip(clip);
        b.scroll_thumb(g.track(), self.scroll.offset(), self.scroll.max());
    }
}
