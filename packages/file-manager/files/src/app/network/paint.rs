use stilra_app::ui::{
    Brush, IconKind, Rect,
    interact::State,
    widgets::{Button, Checkbox, CredentialDialog, LabeledInput, Leading, Modal, Row, TextField},
};

use super::{Dialog, Focus, Network, Phase, Target, fields, layout::Geometry};
use crate::app::ops_ui::Layer;

impl Network {
    pub(in crate::app) fn paint(&self, brush: &mut Brush, area: Rect, layer: Layer) {
        let Some(dialog) = &self.dialog else {
            return;
        };

        if layer.scrim() {
            Modal::paint_scrim(brush, area);
        }

        if !layer.card() {
            return;
        }

        let geometry = Geometry::new(area);

        if dialog.authentication.is_some() {
            let bounds = geometry.modal.bounds();
            CredentialDialog::new(bounds, bounds.height).paint(brush);
            brush.label_left(
                "Sign in to server",
                Modal::TITLE,
                geometry.modal.title(),
                brush.theme.text1,
            );
            paint_authentication(brush, &geometry, dialog);
        } else {
            geometry.modal.paint(brush, "Network");
            paint_browser(brush, &geometry, dialog);
        }

        let primary = if dialog.authentication.is_some() {
            if dialog.error.is_some() {
                "Retry"
            } else {
                "Connect"
            }
        } else {
            "Open"
        };
        paint_button(brush, geometry.actions[0], "Cancel", Target::Cancel, dialog);
        paint_button(brush, geometry.actions[1], primary, Target::Open, dialog);
    }
}

fn paint_browser(brush: &mut Brush, geometry: &Geometry, dialog: &Dialog) {
    let field = LabeledInput::new(geometry.address, "Server or share");
    field.paint_label(brush);
    TextField::new(field.input())
        .placeholder("smb://server/share")
        .paint(brush, &dialog.address, dialog.focus() == Focus::Address);
    paint_button(brush, geometry.back, "Back", Target::Back, dialog);
    paint_button(brush, geometry.refresh, "Refresh", Target::Refresh, dialog);

    let message = dialog.error.as_deref().unwrap_or(match dialog.phase {
        Phase::Connecting => "Connecting to the network…",
        Phase::Listing => "Looking for servers and shared folders…",
        Phase::Ready if dialog.entries.is_empty() => {
            "No servers found. Enter an SMB address to connect."
        }
        Phase::Ready => "Choose a server or shared folder, then Open.",
    });
    Modal::paint_body(brush, message, geometry.notice, 2);

    let clip = brush.painter.clip();
    brush.painter.set_clip(clip.intersection(geometry.list));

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

        Row::new(row, &entry.name)
            .detail(entry.location.uri())
            .leading(Leading::Icon(icon))
            .active(selected)
            .pointer_tint(dialog.pointer.amount(Target::Entry(index), dialog.sample))
            .paint(
                brush,
                State {
                    focus: selected
                        && dialog.focus.amount(Focus::Entries as usize, dialog.sample) > 0.0,
                    ..State::default()
                },
            );
    }

    brush.painter.set_clip(clip);
}

fn paint_authentication(brush: &mut Brush, geometry: &Geometry, dialog: &Dialog) {
    let auth = dialog.authentication.as_ref().expect("network sign-in");
    let destination = format!("Connect to {}", dialog.location.label());
    let message = if dialog.busy() {
        "Signing in…"
    } else {
        dialog.error.as_deref().unwrap_or(&destination)
    };
    Modal::paint_body(brush, message, geometry.auth_notice(), 2);

    for (index, focus) in auth.fields().enumerate() {
        let field = LabeledInput::new(geometry.auth_row(index), fields::label(focus));
        let focused = dialog.focus() == focus && dialog.enabled(focus);

        if auth.guest {
            field.paint_label(brush);
            TextField::new(field.input()).paint_value(brush, "Guest access", false);
        } else {
            match focus {
                Focus::Username => field.paint_text(brush, &auth.username, focused),
                Focus::Domain => field.paint_text(brush, &auth.domain, focused),
                Focus::Password => field.paint_secret(
                    brush,
                    &auth.password,
                    false,
                    dialog.error.is_some(),
                    focused,
                ),
                _ => {}
            }
        }
    }

    if auth.prompt.anonymous() {
        Checkbox::new(auth.guest_area(geometry), auth.guest)
            .label("Connect as guest")
            .pointer_tint(dialog.pointer.amount(Target::Guest, dialog.sample))
            .paint(
                brush,
                State {
                    disabled: dialog.busy(),
                    focus: dialog.focus.amount(Focus::Guest as usize, dialog.sample) > 0.0,
                    ..State::default()
                },
            );
    }
}

fn paint_button(brush: &mut Brush, area: Rect, label: &str, target: Target, dialog: &Dialog) {
    let focus = match target {
        Target::Back => Focus::Back,
        Target::Refresh => Focus::Refresh,
        Target::Cancel => Focus::Cancel,
        _ => Focus::Open,
    };
    let button = Button::new(area, label)
        .radius(8)
        .focus_gap(0)
        .focus_amount(dialog.focus.amount(focus as usize, dialog.sample))
        .pointer_tint(dialog.pointer.amount(target, dialog.sample));
    let button = if target == Target::Open {
        button.primary()
    } else {
        button
    };
    button.paint(
        brush,
        State {
            disabled: !dialog.enabled(focus),
            ..State::default()
        },
    );
}
