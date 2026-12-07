//! The detail card that opens under a dashboard row.

use super::{Painter, Rect, Style};
use crate::{
    Content,
    details::{Kind, Options, Prompt, Row},
    drawer::{Card, CardHit},
    popup::Control,
};

use stilra_raster::IconKind;
use stilra_ui::{
    interact::{PointerFeedback, State},
    widgets::{Button, Row as ChoiceRow, Slider, TextField, Toggle},
};

/// What the card shows: its geometry and the control it belongs to.
#[derive(Clone, Copy)]
pub struct CardView {
    pub card: Card,
    pub control: Control,
    pub pointer: PointerFeedback<CardHit>,
    pub sample: u64,
    pub hit: Option<CardHit>,
}

impl CardView {
    fn tint(self, hit: CardHit) -> f32 {
        self.pointer.amount(hit, self.sample)
    }
}

/// Card title and the header glyph while the service is on.
fn heading(control: Control) -> (&'static str, IconKind) {
    match control {
        Control::Wifi => ("Wi-Fi", IconKind::Wifi(3)),
        Control::Ethernet => ("Ethernet", IconKind::Ethernet),
        Control::Vpn => ("VPN", IconKind::Vpn),
        Control::Bluetooth => ("Bluetooth", IconKind::Bluetooth),
        Control::Volume => ("Sound", IconKind::VolumeHigh),
        Control::Notifications => ("Notifications", IconKind::Bell),
        _ => ("", IconKind::Gear),
    }
}

/// Line shown when the list has no rows.
fn empty_note(control: Control) -> &'static str {
    match control {
        Control::Wifi => "No networks found",
        Control::Vpn => "No VPN connections",
        Control::Bluetooth => "No connected devices",
        Control::Volume => "No outputs",
        Control::Notifications => "No notifications",
        _ => "",
    }
}

impl Painter<'_> {
    /// Card background, header with icon, title and switch, then the list rows. Only the
    /// part inside the (animated) card rectangle paints.
    pub fn card(&mut self, content: &mut Content, view: CardView, options: &Options) {
        let card = view.card;
        let outer = self.ui.clip();

        self.ui.set_clip(outer.intersection(card.rect));
        self.round(card.rect, 18, content.config.theme.card, 0);

        let on = match view.control {
            // The switch shows whether notifications pop up: off in Do not disturb.
            Control::Notifications => !content.services.media.notifications().dnd(),
            control => control.active(&content.services),
        };

        let (title, glyph) = heading(view.control);
        let theme = &content.config.theme;
        let icon = card.icon();

        let (fill, ink) = if on {
            (theme.accent, theme.ink)
        } else {
            (theme.off, theme.text2)
        };

        self.round(icon, icon.width / 2, fill, 0);
        self.icon(190, glyph, icon, 18, ink);
        self.brush(&mut content.text, theme).label_left(
            title,
            Style::Heading,
            card.title(),
            theme.text1,
        );

        if crate::drawer::has_switch(view.control) {
            Toggle::new(card.switch(), on).paint_feedback(
                &mut self.brush(&mut content.text, theme),
                Default::default(),
                view.tint(CardHit::Switch),
            );
        }

        if options.rows.is_empty() {
            let note = card.empty();
            let text = Rect::new(note.x + 12, note.y, note.width - 24, note.height);

            self.brush(&mut content.text, theme).label_left(
                empty_note(view.control),
                Style::Row,
                text,
                theme.text3,
            );
        }

        for (index, rect) in card.rows(options) {
            let row = &options.rows[index];
            let selected = options.keyboard && index == options.selected;
            let tint = view
                .tint(CardHit::Row(index))
                .max(if selected { 1. } else { 0. });

            if let Kind::Level(target, percent, muted) = row.kind {
                let mute = view.tint(CardHit::Mute {
                    row: index,
                    target,
                    muted,
                });
                let track = if matches!(view.hit, Some(CardHit::Level { row, .. }) if row == index)
                {
                    0.65
                } else {
                    0.
                };
                self.level_row(
                    content,
                    (index, rect),
                    row,
                    (percent, muted),
                    (selected, mute, track),
                );
            } else {
                self.card_row(content, (index, rect), row, tint);
            }
        }

        if let Some(entry) = card.entry(options) {
            self.entry(content, entry, options, view);
        }

        self.ui.set_clip(outer);
    }

    /// Application volume row: app icon, name, slider track and mute button.
    fn level_row(
        &mut self,
        content: &mut Content,
        (index, rect): (usize, Rect),
        row: &Row,
        (percent, muted): (u8, bool),
        (focused, mute, track_tint): (bool, f32, f32),
    ) {
        let theme = &content.config.theme;
        let label = Rect::new(rect.x + 38, rect.y, 84, rect.height);

        if let Some(app) = &row.app_icon {
            let cell = crate::drawer::level_icon(rect);

            self.dock_icon(
                cell,
                app,
                &mut content.icons,
                (&mut content.text, theme),
                theme.text2,
            );
        }

        let glyph = if muted {
            IconKind::VolumeMute
        } else {
            IconKind::VolumeHigh
        };

        Button::glyph(crate::drawer::level_mute(rect), glyph, 300 + index % 24, 16)
            .pointer_tint(mute)
            .paint(&mut self.brush(&mut content.text, theme), State::default());

        self.brush(&mut content.text, theme).label_left(
            &row.label,
            Style::Caption,
            label,
            theme.text2,
        );

        let track = crate::drawer::level_track(rect);

        Slider::new(track, percent)
            .knob(14)
            .focused(focused)
            .pointer_tint(0., 0., track_tint)
            .paint(&mut self.brush(&mut content.text, theme));
    }

    /// One list row: icon, label, and a note, lock or check at the right end.
    fn card_row(
        &mut self,
        content: &mut Content,
        (index, rect): (usize, Rect),
        row: &Row,
        tint: f32,
    ) {
        let theme = &content.config.theme;
        let text = |left: i32, right: i32| {
            Rect::new(
                rect.x + left,
                rect.y,
                rect.width - left - right,
                rect.height,
            )
        };

        match row.kind {
            Kind::Section => {
                let area = Rect::new(rect.x + 12, rect.y + 10, rect.width - 24, 16);

                self.brush(&mut content.text, theme).label_left(
                    &row.label,
                    Style::Caption,
                    area,
                    theme.text3,
                );
                return;
            }
            Kind::Text => {
                self.brush(&mut content.text, theme).label_left(
                    &row.label,
                    Style::Row,
                    text(12, 12),
                    theme.text2,
                );
                return;
            }
            Kind::Level(..) => return,
            Kind::Item => {}
        }

        ChoiceRow::choice(rect, &row.label, 200 + index % 24)
            .style(Style::Row)
            .active(row.active)
            .leading_icon(row.icon)
            .trailing_icon(row.secured.then_some(IconKind::Lock))
            .note(row.note)
            .pointer_tint(tint)
            .paint(&mut self.brush(&mut content.text, theme), State::default());
    }

    /// Password or reply field: masked password, typed reply or a placeholder.
    fn entry(&mut self, content: &mut Content, rect: Rect, options: &Options, view: CardView) {
        let Some((prompt, typed)) = &options.reply else {
            return;
        };

        let theme = &content.config.theme;

        let mut brush = self.brush(&mut content.text, theme);

        if let Prompt::Bluetooth(_, kind) = prompt {
            self.pairing_entry(content, rect, *kind, typed, (options.reply_focused, view));
            return;
        }

        if matches!(prompt, Prompt::Password(_)) {
            TextField::authentication(rect, false).paint(&mut brush, typed, options.reply_focused);
        } else {
            TextField::new(rect)
                .rounded(10, 12)
                .style(Style::Row.into())
                .placeholder("Type a reply…")
                .paint(&mut brush, typed, options.reply_focused);
        }
    }

    fn pairing_entry(
        &mut self,
        content: &mut Content,
        rect: Rect,
        kind: panel_system::bluetooth::PairingPrompt,
        typed: &stilra_ui::TextEdit<stilra_app::text_field::Credential>,
        (focused, view): (bool, CardView),
    ) {
        use panel_system::bluetooth::PairingPrompt;

        let theme = &content.config.theme;

        let label = Rect::new(rect.x + 12, rect.y, rect.width - 108, rect.height);
        let mut brush = self.brush(&mut content.text, theme);

        match kind {
            PairingPrompt::Confirm(key) => {
                brush.label_left(
                    &format!("Confirm {key:06}"),
                    Style::Caption,
                    label,
                    theme.text1,
                );
            }
            PairingPrompt::DisplayPasskey(key) => {
                brush.label_left(
                    &format!("Type {key:06} on device"),
                    Style::Caption,
                    label,
                    theme.text1,
                );
            }
            PairingPrompt::Pin | PairingPrompt::Passkey => {
                let placeholder = if matches!(kind, PairingPrompt::Pin) {
                    "Enter PIN"
                } else {
                    "Enter passkey"
                };
                TextField::new(rect)
                    .rounded(10, 12)
                    .reserve_right(96)
                    .style(Style::Caption.into())
                    .placeholder(placeholder)
                    .paint(&mut brush, typed, focused);
            }
        }

        for (index, text) in ["OK", "Cancel"].into_iter().enumerate() {
            if index == 0 && matches!(kind, PairingPrompt::DisplayPasskey(_)) {
                continue;
            }

            let button = Rect::new(
                rect.x + rect.width - 96 + index as i32 * 48,
                rect.y + 3,
                44,
                rect.height - 6,
            );
            Button::inline(button, text, Style::Caption)
                .pointer_tint(view.tint(CardHit::PairingAnswer(index == 0)))
                .paint(&mut brush, State::default());
        }
    }
}
