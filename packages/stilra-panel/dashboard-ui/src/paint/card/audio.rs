use super::{
    CardHit, CardView, IconKind, Options, Painter, Rect, Row, RowFeedback, RowSlot, State,
};
use panel_dashboard::details::{CardFocus, Kind};
use stilra_ui::text::Style;
use stilra_ui::widgets::{Button, LevelRow, Tabs};

const NAME: Style = Style::new(14, 400);
/// Room for the note of a level that is not known, with a gap to the name.
const NOTE: i32 = 88;

fn name_bounds(rect: Rect, level: bool) -> Rect {
    let right = if level {
        panel_dashboard::drawer::level_track(rect).x - 8
    } else {
        rect.right() - 8
    };
    Rect::from_edges(rect.x + 32, rect.y, right, rect.bottom())
}

pub(super) fn audio_tabs(
    painter: &mut Painter,
    text: &mut stilra_ui::Text,
    theme: &stilra_ui::Theme,
    view: CardView,
    options: &Options,
) {
    let [devices, apps] = view.card.audio_tabs();
    Tabs::paint_strip(
        &mut painter.widgets(text, theme),
        &[(devices, "Devices"), (apps, "Applications")],
        usize::from(options.applications()),
        options.focus == CardFocus::AudioTab,
        |index| view.tint(CardHit::AudioTab(index == 1)),
    );
}

pub(super) fn audio_tip<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    view: CardView,
    options: &Options,
) {
    let selected = match view.hit {
        Some(CardHit::Row(index)) => Some(index),
        None if options.focus == CardFocus::Row => Some(options.selected),
        _ => None,
    };

    let Some((index, rect)) = view
        .card
        .rows(options)
        .find(|(index, _)| Some(*index) == selected)
    else {
        return;
    };
    let row = &options.rows[index];

    let label = name_bounds(rect, matches!(row.kind, Kind::Level(..)));
    let mut bounds = view.card.rect.inset(6);
    let tab_bottom = view.card.audio_tabs()[0].bottom() + 2;
    bounds.height = bounds.bottom() - tab_bottom;
    bounds.y = tab_bottom;
    stilra_ui::widgets::Tooltip::new(&row.label)
        .style(NAME)
        .overflow_name(
            &mut painter.widgets(content.text, content.theme),
            label,
            bounds,
        );
}

pub(super) fn audio_row<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    slot: RowSlot,
    row: &Row,
    feedback: RowFeedback,
) {
    let RowSlot { index, rect } = slot;
    let RowFeedback { tint, focused } = feedback;
    let theme = content.theme;
    let mut brush = painter.widgets(content.text, theme);

    if matches!(row.kind, Kind::Section) {
        let label = Rect::new(rect.x + 6, rect.bottom() - 18, rect.width - 12, 16);
        brush.label_left(&row.label, Style::new(12, 400), label, theme.text2);
    } else {
        Button::flat_tile(rect).radius(6).pointer_tint(tint).paint(
            &mut brush,
            State {
                focus: focused,
                ..State::default()
            },
        );

        if let Some(icon) = row.icon {
            Button::glyph(
                panel_dashboard::drawer::level_mute(rect),
                icon,
                300 + index % 24,
                14,
            )
            .paint(&mut brush, State::default());
        }

        brush.label_left(&row.label, NAME, name_bounds(rect, false), theme.text1);
    }
}

/// What an audio row reports about its level.
#[derive(Clone, Copy)]
pub(super) struct LevelReading {
    pub percent: u8,
    pub muted: bool,
}

/// Keyboard and pointer feedback of an audio row's controls.
#[derive(Clone, Copy)]
pub(super) struct LevelFeedback {
    pub focused: bool,
    pub mute: f32,
    pub track: f32,
}

/// Audio row with mute, name, track and numeric reading.
pub(super) fn level_row<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    slot: RowSlot,
    row: &Row,
    reading: LevelReading,
    feedback: LevelFeedback,
) {
    let RowSlot { index, rect } = slot;
    let LevelReading { percent, muted } = reading;
    let LevelFeedback {
        focused,
        mute,
        track: track_tint,
    } = feedback;
    let theme = content.theme;
    let track = panel_dashboard::drawer::level_track(rect);
    let mut label = name_bounds(rect, true);
    let reading = Rect::new(track.right() + 7, rect.y, 40, rect.height);
    let small = Style::new(12, 400);
    let known = row.note.is_empty();

    if row.active {
        painter.widgets(content.text, theme).choice_surface(rect);
    }

    let glyph = match (row.icon, muted) {
        (Some(IconKind::Microphone), true) => IconKind::MicrophoneOff,
        (Some(IconKind::Microphone), false) => IconKind::Microphone,
        (_, true) => IconKind::VolumeMute,
        (_, false) => IconKind::VolumeHigh,
    };

    let mut brush = painter.widgets(content.text, theme);

    if !known {
        brush.label_right(&row.note, small, label, theme.text3);
        brush.label_right("–", small, reading, theme.text2);
        label.width = (label.width - NOTE).max(0);
    }

    let level = LevelRow::new(track, percent, 14)
        .focused(focused)
        .track_tint(track_tint)
        .mute(
            panel_dashboard::drawer::level_mute(rect),
            glyph,
            300 + index % 24,
            mute,
        )
        .name(&row.label, label, NAME)
        .quiet(row.quiet);
    let level = if known {
        level.reading_right(percent, reading, small)
    } else {
        level
    };
    level.paint(&mut brush);
}
