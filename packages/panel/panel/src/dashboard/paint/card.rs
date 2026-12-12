//! The detail card that opens under a dashboard row.

use super::{Painter, Rect, Style};
#[path = "card/audio.rs"]
mod audio;
#[path = "card/entry.rs"]
mod entry;
#[path = "card/notice.rs"]
mod notice;
#[path = "card/overflow.rs"]
mod overflow;

use crate::{
    Content,
    details::{Kind, Options, Row},
    drawer::{Card, CardHit},
    popup::Control,
};

use stilra_raster::IconKind;
use stilra_ui::text::Style as TextStyle;
use stilra_ui::{
    interact::{PointerFeedback, State},
    widgets::{Button, IconDisc, Row as ChoiceRow, Toggle},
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
    pub fn card(
        &mut self,
        content: &mut Content,
        view: CardView,
        options: &Options,
        drawer: crate::drawer::View,
    ) {
        let card = view.card;
        let outer = self.ui.clip();

        self.ui.set_clip(outer.intersection(card.rect));
        let standalone = matches!(drawer, crate::drawer::View::Section(_));

        if !standalone {
            self.ui.fill(card.rect, 12, content.config.theme.card);
        }

        self.card_heading(content, view, options);
        self.card_rows(content, view, options);

        self.ui.set_clip(outer);
    }

    fn card_heading(&mut self, content: &mut Content, view: CardView, options: &Options) {
        let card = view.card;

        let on = match view.control {
            Control::Notifications => content.services.media.notifications().dnd(),
            control => control.active(&content.services),
        };

        let (title, mut glyph) = heading(view.control);

        if view.control == Control::Vpn {
            glyph = content.services.vpn_glyph();
        }

        let theme = &content.config.theme;
        let icon = card.icon();

        let (fill, ink) = if card.has_switch() && on {
            (theme.accent, theme.ink)
        } else {
            (theme.off, theme.text2)
        };

        if view.control == Control::Volume {
            self.audio_tabs(&mut content.text, theme, view, options);
        } else {
            let mut brush = self.brush(&mut content.text, theme);
            IconDisc::new(icon, glyph, 190)
                .fill(fill)
                .ink(ink)
                .paint(&mut brush);
            brush.label_left(title, TextStyle::new(15, 400), card.title(), theme.text1);
        }

        if card.has_switch() {
            if view.control == Control::Notifications {
                // Same row as the title, ending one gap before the switch track.
                let track = Toggle::new(card.switch(), on).track();
                self.brush(&mut content.text, theme).label_right(
                    "Do not disturb",
                    Style::Caption.into(),
                    Rect::new(track.x - 108, card.title().y, 100, card.title().height),
                    theme.text2,
                );
            }

            Toggle::new(card.switch(), on).compact().paint_feedback(
                &mut self.brush(&mut content.text, theme),
                State {
                    focus: options.focus == crate::details::CardFocus::Switch,
                    ..State::default()
                },
                view.tint(CardHit::Switch),
            );
        }
    }

    fn card_rows(&mut self, content: &mut Content, view: CardView, options: &Options) {
        let card = view.card;
        let theme = &content.config.theme;

        if options.rows.is_empty() {
            let note = card.empty();
            let text = Rect::new(note.x + 12, note.y, note.width - 24, note.height);

            self.brush(&mut content.text, theme).label_left(
                if view.control == Control::Volume && options.applications() {
                    "No applications playing audio"
                } else if view.control == Control::Notifications
                    && !content.services.media.notifications().available()
                {
                    "History unavailable"
                } else {
                    empty_note(view.control)
                },
                Style::Row,
                text,
                theme.text3,
            );
        }

        let outer = self.ui.clip();
        if view.control == Control::Notifications {
            self.ui.set_clip(outer.intersection(card.list_viewport()));
        }

        for (index, rect) in card.rows(options) {
            let row = &options.rows[index];
            let selected =
                options.focus == crate::details::CardFocus::Row && index == options.selected;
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
            } else if view.control == Control::Notifications {
                self.notice_row(content, (index, rect), row, (tint, selected));
            } else if view.control == Control::Volume {
                self.audio_row(content, (index, rect), row, (tint, selected));
            } else {
                let trust = options
                    .rows
                    .get(index + 1)
                    .is_some_and(crate::drawer::trust);
                self.card_row(content, (index, rect), row, (tint, selected, trust));
            }
        }

        if let Some(entry) = card.entry(options) {
            self.entry(content, entry, options, view);
        }

        if view.control == Control::Volume {
            self.audio_tip(content, view, options);
        }

        if let Some(overflow) = card.overflow(options) {
            self.overflow_marks(content, card.rect, &overflow);
        }

        if view.control == Control::Notifications {
            self.ui.set_clip(outer);
            self.notice_footer(content, view, options);
        }
    }

    /// One list row: icon, label, and a note, lock or check at the right end.
    fn card_row(
        &mut self,
        content: &mut Content,
        (index, rect): (usize, Rect),
        row: &Row,
        (tint, focused, trust): (f32, bool, bool),
    ) {
        let theme = &content.config.theme;

        if crate::drawer::trust(row) {
            Button::new(rect.inset(3), &row.label)
                .kind(stilra_ui::widgets::Kind::Plain)
                .pointer_tint(tint)
                .paint(
                    &mut self.brush(&mut content.text, theme),
                    State {
                        focus: focused,
                        ..State::default()
                    },
                );
            return;
        }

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
                let area = text(6, 6);

                self.brush(&mut content.text, theme).label_left(
                    &row.label,
                    Style::Caption,
                    area,
                    theme.text3,
                );
                return;
            }
            Kind::Text => {
                let mut brush = self.brush(&mut content.text, theme);

                if row.note.is_empty() {
                    brush.label_left(&row.label, TextStyle::new(14, 400), text(6, 6), theme.text2);
                } else {
                    brush.label_left(
                        &row.label,
                        TextStyle::new(14, 400),
                        text(6, rect.width / 2),
                        theme.text1,
                    );
                    brush.label_right(
                        &row.note,
                        TextStyle::new(12, 400),
                        text(rect.width / 2, 6),
                        theme.text2,
                    );
                }

                return;
            }
            // Painted by their own row painters.
            Kind::Level(..)
            | Kind::Notice { .. }
            | Kind::Line
            | Kind::Close
            | Kind::Button { .. }
            | Kind::Gap => return,
            Kind::Item => {}
        }

        ChoiceRow::choice(rect, &row.label, 200 + index % 24)
            .style(TextStyle::new(14, 400))
            .active(row.active)
            .highlight_active()
            .leading_icon(row.icon)
            .leading_badge(!matches!(row.icon, Some(IconKind::Wifi(_))))
            .trailing_icon(match row.icon {
                Some(IconKind::Wifi(_)) => Some(if row.secured {
                    IconKind::Lock
                } else {
                    IconKind::LockOpen
                }),
                _ => None,
            })
            .note(&row.note)
            .trailing_space(if trust { 64 } else { 0 })
            .pointer_tint(tint)
            .paint(
                &mut self.brush(&mut content.text, theme),
                State {
                    focus: focused,
                    ..State::default()
                },
            );
    }
}
