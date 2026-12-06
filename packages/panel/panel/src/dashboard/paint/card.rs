//! The detail card that opens under a dashboard row.

use super::{Painter, Rect, Style};
use crate::{
    Content,
    details::{Kind, Options, Prompt, Row},
    drawer::Card,
    popup::Control,
};

use stilra_raster::IconKind;
use stilra_ui::widgets::{PasswordField, Slider, Toggle};

/// What the card shows: its geometry and the control it belongs to.
#[derive(Clone, Copy)]
pub struct CardView {
    pub card: Card,
    pub control: Control,
    /// Row under the pointer.
    pub hover: Option<usize>,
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
            Toggle::new(card.switch(), on).paint(
                &mut self.brush(&mut content.text, theme),
                Default::default(),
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
            let marked = view.hover == Some(index) || selected;

            if let Kind::Level(_, percent, muted) = row.kind {
                self.level_row(content, (index, rect), row, (percent, muted), selected);
            } else {
                self.card_row(content, (index, rect), row, marked);
            }
        }

        if let Some(entry) = card.entry(options) {
            self.entry(content, entry, options);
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
        focused: bool,
    ) {
        let theme = &content.config.theme;
        let label = Rect::new(rect.x + 38, rect.y, 84, rect.height);

        if let Some(app) = &row.app_icon {
            let cell = crate::drawer::level_icon(rect);

            self.dock_icon(
                cell,
                app,
                &mut content.icons,
                &mut content.text,
                theme.text2,
            );
        }

        let glyph = if muted {
            IconKind::VolumeMute
        } else {
            IconKind::VolumeHigh
        };

        self.icon(
            300 + index % 24,
            glyph,
            crate::drawer::level_mute(rect),
            16,
            theme.text2,
        );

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
            .paint(&mut self.brush(&mut content.text, theme));
    }

    /// One list row: icon, label, and a note, lock or check at the right end.
    fn card_row(
        &mut self,
        content: &mut Content,
        (index, rect): (usize, Rect),
        row: &Row,
        marked: bool,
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

        if marked {
            self.ui.hover(rect, 10, theme);
        }

        let left = if let Some(icon) = row.icon {
            let cell = Rect::new(rect.x + 8, rect.y, 24, rect.height);

            self.icon(200 + index % 24, icon, cell, 16, theme.text2);
            40
        } else {
            12
        };

        let mut right = 10;
        let end = |right: i32| Rect::new(rect.x + rect.width - right - 20, rect.y, 20, rect.height);

        if row.active {
            self.icon(
                230 + index % 24,
                IconKind::Check,
                end(right),
                14,
                theme.accent_text,
            );
            right += 24;
        }

        if row.secured {
            self.icon(
                260 + index % 24,
                IconKind::Lock,
                end(right),
                14,
                theme.text3,
            );
            right += 24;
        }

        if !row.note.is_empty() {
            let note = Rect::new(rect.x + rect.width - right - 70, rect.y, 70, rect.height);

            self.brush(&mut content.text, theme).label_left(
                row.note,
                Style::Caption,
                note,
                theme.text3,
            );
            right += 74;
        }

        let color = if row.active { theme.text1 } else { theme.text2 };

        self.brush(&mut content.text, theme).label_left(
            &row.label,
            Style::Row,
            text(left, right),
            color,
        );
    }

    /// Password or reply field: masked password, typed reply or a placeholder.
    fn entry(&mut self, content: &mut Content, rect: Rect, options: &Options) {
        let Some((prompt, typed)) = &options.reply else {
            return;
        };

        let theme = &content.config.theme;

        let mut brush = self.brush(&mut content.text, theme);
        brush.frame(rect, 10, theme.popover, Some(theme.focus));

        let masked;

        if let Prompt::Bluetooth(_, kind) = prompt {
            self.pairing_entry(content, rect, *kind, typed);
            return;
        }

        let text = match (prompt, typed.is_empty()) {
            (Prompt::Reply(_), true) => "Type a reply…",
            (Prompt::Password(_), true) => "Password",
            (Prompt::Reply(_), false) => typed.as_str(),
            (Prompt::Password(_), false) => {
                masked = "•".repeat(typed.chars().count());
                masked.as_str()
            }
            (Prompt::Bluetooth(..), _) => unreachable!(),
        };

        let area = Rect::new(rect.x + 12, rect.y, rect.width - 24, rect.height);

        if typed.is_empty() {
            brush.label_left(text, Style::Row, area, theme.text3);
        }

        PasswordField::paint_visible(
            &mut brush,
            area,
            if typed.is_empty() { "" } else { text },
            Style::Row.into(),
            true,
        );
    }

    fn pairing_entry(
        &mut self,
        content: &mut Content,
        rect: Rect,
        kind: panel_system::bluetooth::PairingPrompt,
        typed: &str,
    ) {
        use panel_system::bluetooth::PairingPrompt;

        let theme = &content.config.theme;

        let text = match kind {
            PairingPrompt::Confirm(key) => format!("Confirm {key:06}"),
            PairingPrompt::DisplayPasskey(key) => format!("Type {key:06} on device"),
            PairingPrompt::Pin if typed.is_empty() => "Enter PIN".into(),
            PairingPrompt::Passkey if typed.is_empty() => "Enter passkey".into(),
            _ => typed.into(),
        };

        let label = Rect::new(rect.x + 12, rect.y, rect.width - 108, rect.height);
        self.brush(&mut content.text, theme)
            .label_left(&text, Style::Caption, label, theme.text1);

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
            self.round(button, 8, theme.card, 0);
            self.brush(&mut content.text, theme).label_left(
                text,
                Style::Caption,
                button,
                theme.text1,
            );
        }
    }
}
