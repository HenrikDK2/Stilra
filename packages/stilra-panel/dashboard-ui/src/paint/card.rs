//! The detail card that opens under a dashboard row.

use panel_dashboard::{
    Control, TextStyle as Style,
    details::{Kind, Options, Row},
    drawer::{Card, CardHit, ServiceCard},
};
use stilra_ui::{Painter, Rect};
mod audio;
mod entry;
mod notice;
mod overflow;

use stilra_raster::IconKind;
use stilra_ui::text::Style as TextStyle;
use stilra_ui::{
    interact::{PointerFeedback, State},
    widgets::{Button, Row as ChoiceRow, Toggle},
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

/// A list row's position among the rows and on screen.
#[derive(Clone, Copy)]
struct RowSlot {
    index: usize,
    rect: Rect,
}

/// Pointer and keyboard feedback of one list row.
#[derive(Clone, Copy)]
struct RowFeedback {
    tint: f32,
    focused: bool,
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

/// Card background, header with icon, title and switch, then the list rows. Only the
/// part inside the (animated) card rectangle paints.
pub fn card<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    view: CardView,
    options: &Options,
    drawer: panel_dashboard::drawer::View,
) {
    let card = view.card;
    let outer = painter.clip();

    painter.set_clip(outer.intersection(card.rect));
    let standalone = matches!(drawer, panel_dashboard::drawer::View::Section(_));

    if !standalone {
        let theme = content.theme;
        painter
            .widgets(content.text, theme)
            .frame(card.rect, 12, theme.card, None);
    }

    card_heading(painter, content, view, options);
    card_rows(painter, content, view, options);

    painter.set_clip(outer);
}

fn card_heading<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    view: CardView,
    options: &Options,
) {
    let card = view.card;

    let on = match view.control {
        Control::Notifications => content.services.media.notifications().dnd(),
        control => control.active(content.services),
    };

    let (title, mut glyph) = heading(view.control);

    if view.control == Control::Vpn {
        glyph = content.services.vpn_glyph();
    }

    let theme = content.theme;
    if view.control == Control::Volume {
        audio::audio_tabs(painter, content.text, theme, view, options);
        return;
    }
    let service = ServiceCard(card.rect);
    let switch = card.has_switch().then(|| {
        let state = State {
            focus: options.focus == panel_dashboard::details::CardFocus::Switch,
            ..State::default()
        };
        (on, state, view.tint(CardHit::Switch))
    });
    let mut brush = painter.widgets(content.text, theme);
    service.paint_header(&mut brush, title, glyph, switch);
    options
        .properties
        .status
        .feedback()
        .paint(&mut brush, service.title());
    if view.control == Control::Notifications {
        let track = Toggle::new(service.switch(), on).track();
        let title = service.title();
        brush.label_right(
            "Do not disturb",
            Style::Caption.into(),
            Rect::new(track.x - 108, title.y, 100, title.height),
            theme.text2,
        );
    }
}

fn card_rows<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    view: CardView,
    options: &Options,
) {
    let card = view.card;
    let theme = content.theme;

    if options.rows.is_empty() {
        let note = card.empty();
        let text = Rect::new(note.x + 12, note.y, note.width - 24, note.height);

        painter.widgets(content.text, theme).label_left(
            if view.control == Control::Volume && options.applications() {
                "No applications with sound"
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

    let outer = painter.clip();
    if view.control == Control::Notifications {
        painter.set_clip(outer.intersection(card.list_viewport()));
    }

    for (index, rect) in card.rows(options) {
        let row = &options.rows[index];
        let selected =
            options.focus == panel_dashboard::details::CardFocus::Row && index == options.selected;
        let tint = view
            .tint(CardHit::Row(index))
            .max(if selected { 1. } else { 0. });
        let slot = RowSlot { index, rect };
        let feedback = RowFeedback {
            tint,
            focused: selected,
        };
        if row.kind == Kind::Property {
            let mut brush = painter.widgets(content.text, content.theme);
            options.paint_property(&mut brush, index, rect, view.hit);
        } else if let Kind::Level(target, percent, muted) = row.kind {
            let mute = view.tint(CardHit::Mute {
                row: index,
                target,
                muted,
            });
            let track = if matches!(view.hit, Some(CardHit::Level { row, .. }) if row == index) {
                0.65
            } else {
                0.
            };

            let level = audio::LevelReading { percent, muted };
            let feedback = audio::LevelFeedback {
                focused: selected,
                mute,
                track,
            };
            audio::level_row(painter, content, slot, row, level, feedback);
        } else if view.control == Control::Notifications {
            notice::notice_row(painter, content, slot, row, feedback);
        } else if view.control == Control::Volume {
            audio::audio_row(painter, content, slot, row, feedback);
        } else {
            let trust = options
                .rows
                .get(index + 1)
                .is_some_and(panel_dashboard::drawer::trust);
            card_row(painter, content, slot, row, feedback, trust);
        }
    }

    if let Some(entry) = card.entry(options) {
        entry::entry(painter, content, entry, options, view);
    }

    if view.control == Control::Volume {
        audio::audio_tip(painter, content, view, options);
    }

    if let Some(overflow) = card.overflow(options) {
        overflow::overflow_marks(painter, content, card.rect, &overflow);
    }

    if view.control == Control::Notifications {
        painter.set_clip(outer);
        notice::notice_footer(painter, content, view, options);
    }
}

/// One list row: icon, label, and a note, lock or check at the right end.
fn card_row<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    slot: RowSlot,
    row: &Row,
    feedback: RowFeedback,
    trust: bool,
) {
    let RowSlot { index, rect } = slot;
    let RowFeedback { tint, focused } = feedback;
    let theme = content.theme;

    if panel_dashboard::drawer::trust(row) {
        Button::new(rect.inset(3), &row.label)
            .kind(stilra_ui::widgets::Kind::Plain)
            .pointer_tint(tint)
            .paint(
                &mut painter.widgets(content.text, theme),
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

            painter.widgets(content.text, theme).label_left(
                &row.label,
                Style::Caption,
                area,
                theme.text3,
            );
            return;
        }
        Kind::Text => {
            painter.widgets(content.text, theme).label_left(
                &row.label,
                TextStyle::new(14, 400),
                text(6, 6),
                theme.text2,
            );
            return;
        }
        Kind::Property => return,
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
            &mut painter.widgets(content.text, theme),
            State {
                focus: focused,
                ..State::default()
            },
        );
}
