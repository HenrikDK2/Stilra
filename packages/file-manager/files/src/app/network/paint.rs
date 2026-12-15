use stilra_app::ui::{
    Brush, IconKind, Rect,
    interact::State,
    widgets::{Button, DialogActions, DialogHeading, FormNotice, Modal, Row},
};

use super::{Dialog, Focus, Network, Target, auth, layout::Geometry, manual};
use crate::app::ops_ui::Layer;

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
        if dialog.authentication.is_some() {
            auth::paint(brush, &geometry, dialog);
        } else {
            geometry.modal.paint_card(brush);
            if dialog.manual {
                manual::paint(brush, &geometry, dialog);
            } else {
                paint_browser(brush, &geometry, dialog);
            }
        }

        let mut actions = DialogActions::new(dialog.primary_label())
            .enabled(dialog.enabled(Focus::Open))
            .focus_rings(Some(
                [Focus::Cancel, Focus::Open]
                    .map(|f| dialog.focus.amount(f as usize, dialog.sample)),
            ))
            .pointer_tint(
                [Target::Cancel, Target::Open].map(|t| dialog.pointer.amount(t, dialog.sample)),
            );
        if !dialog.manual && dialog.busy() && !dialog.enabled(Focus::Open) {
            actions = actions.busy(if dialog.phase == super::Phase::Listing {
                "Loading…"
            } else {
                "Connecting…"
            });
        }
        actions.paint_in(brush, geometry.actions);
    }
}

impl Dialog {
    pub(super) fn browser_message(&self) -> String {
        if !self.lists_servers() {
            return if self.busy() {
                "Contacting the server…"
            } else {
                "No shared folders found."
            }
            .into();
        }
        match self.entries.len() {
            _ if self.error.is_some() => "Network discovery failed.".into(),
            0 if self.busy() || self.discovery.is_some() => "Looking for servers…".into(),
            0 => "No servers found.".into(),
            _ if self.discovery.is_some() => "Looking for more servers…".into(),
            1 => "1 server found".into(),
            count => format!("{count} servers found"),
        }
    }
}

fn paint_browser(brush: &mut Brush, geometry: &Geometry, dialog: &Dialog) {
    let root = dialog.lists_servers();
    let top = geometry.modal.title();
    if root {
        let message = dialog.browser_message();
        DialogHeading::new(IconKind::Ethernet, "Nearby servers", &message)
            .wrap(brush, top.width - 100)
            .paint(brush, Rect::new(top.x, top.y, top.width - 100, 44));
    } else {
        let message = if dialog.location.is_share() {
            "Connect to shared folder"
        } else if dialog.error.is_some() {
            "Couldn’t load shared folders"
        } else {
            "Shared folders"
        };
        DialogHeading::new(IconKind::Folder, message, "")
            .paint(brush, Rect::new(top.x, top.y, top.width - 100, 36));
        dialog.navigation.paint(brush, dialog);
    }
    if dialog.enabled(Focus::Refresh) {
        Button::new(geometry.refresh, "Refresh")
            .radius(8)
            .focus_gap(0)
            .focus_amount(dialog.focus.amount(Focus::Refresh as usize, dialog.sample))
            .pointer_tint(dialog.pointer.amount(Target::Refresh, dialog.sample))
            .paint(brush, State::default());
    }
    Button::new(geometry.manual, "Enter address…")
        .radius(8)
        .focus_gap(0)
        .focus_amount(dialog.focus.amount(Focus::Manual as usize, dialog.sample))
        .pointer_tint(dialog.pointer.amount(Target::Manual, dialog.sample))
        .paint(
            brush,
            State {
                disabled: !dialog.enabled(Focus::Manual),
                ..State::default()
            },
        );
    let list = geometry.list;
    if let Some(error) = dialog.error.as_deref() {
        let lines = brush
            .text
            .wrap(error, Modal::BODY, Modal::wrap_width(list.width), 2)
            .to_vec();
        for (i, line) in lines.iter().enumerate() {
            FormNotice::Error(line).paint(
                brush,
                Rect::new(top.x, list.y + 20 * i as i32, top.width, 20),
            );
        }
        return;
    }
    if !root && dialog.entries.is_empty() {
        FormNotice::Info(&dialog.browser_message()).paint(brush, list);
    }
    paint_entries(brush, geometry, dialog);
}

fn paint_entries(brush: &mut Brush, geometry: &Geometry, dialog: &Dialog) {
    let list = geometry.list;
    let clip = brush.painter.clip();
    brush.painter.set_clip(clip.intersection(list));

    for index in dialog.scroll.visible() {
        let Some(entry) = dialog.entries.get(index) else {
            continue;
        };
        let row = geometry.row(dialog.scroll.row_top(index));
        let selected = dialog.selected == Some(index);
        let icon = if entry.location.is_share() {
            IconKind::Folder
        } else {
            IconKind::Ethernet
        };

        let share = entry.location.is_share();

        let control = Row::choice(row, &entry.name, 0)
            .leading_icon(Some(icon))
            .trailing_space(if share { 0 } else { 24 })
            .active(selected)
            .pointer_tint(dialog.pointer.amount(Target::Entry(index), dialog.sample));
        if selected {
            brush.tint(row, 10, brush.theme.accent, 0.12);
        }
        control.paint(brush, State::default());
        if !share {
            // Keep the disclosure in its own column when the selection check appears.
            let arrow = Rect::new(row.right() - 44, row.y, 44, row.height);
            Row::choice(arrow, "", 0)
                .trailing_icon(Some(IconKind::ChevronRight))
                .paint(brush, State::default());
        }
        if selected {
            Button::flat_tile(row)
                .radius(10)
                .focus_amount(dialog.focus.amount(Focus::Entries as usize, dialog.sample))
                .focus(brush, State::default());
        }
    }

    brush.painter.set_clip(clip);
    brush.scroll_thumb(
        geometry.track(),
        dialog.scroll.offset(),
        dialog.scroll.max(),
    );
}
