use super::{CardHit, CardView, Content, IconKind, Options, Painter, Rect, Row, State};
use crate::details::{CardFocus, Kind};
use stilra_ui::text::Style;
use stilra_ui::widgets::{Button, Slider};

const NAME: Style = Style::new(14, 400);

fn name_bounds(rect: Rect, level: bool) -> Rect {
    let right = if level {
        crate::drawer::level_track(rect).x - 8
    } else {
        rect.right() - 8
    };
    Rect::from_edges(rect.x + 32, rect.y, right, rect.bottom())
}

impl Painter<'_> {
    pub(super) fn audio_tabs(
        &mut self,
        text: &mut stilra_ui::Text,
        theme: &stilra_ui::Theme,
        view: CardView,
        options: &Options,
    ) {
        let card = view.card;

        if let Some(rect) = card.close_audio() {
            Button::glyph(rect, IconKind::ChevronUp, 191, 16)
                .pointer_tint(view.tint(CardHit::CloseAudio))
                .paint(&mut self.brush(text, theme), State::default());
        }

        let tabs = card.audio_tabs();
        let underline = tabs[0].bottom() - 1;
        self.round(
            Rect::new(tabs[0].x, underline, tabs[1].right() - tabs[0].x, 1),
            0,
            theme.border,
            0,
        );

        for (index, (rect, label)) in tabs
            .into_iter()
            .zip(["Devices", "Applications"])
            .enumerate()
        {
            let active = options.applications() == (index == 1);
            let tint = view.tint(CardHit::AudioTab(index == 1));
            let ink = if active { theme.text1 } else { theme.text2 };
            let mut brush = self.brush(text, theme);
            brush.label(
                label,
                Style::new(14, 400),
                rect.offset(0, -2),
                ink.lerp(theme.text1, tint),
            );
            Button::flat_tile(rect).radius(6).focus(
                &mut brush,
                State {
                    focus: active && options.focus == CardFocus::AudioTab,
                    ..State::default()
                },
            );

            if active {
                self.round(
                    Rect::new(rect.center().0 - 16, underline - 1, 32, 2),
                    1,
                    theme.accent,
                    0,
                );
            }
        }
    }

    pub(super) fn audio_tip(&mut self, content: &mut Content, view: CardView, options: &Options) {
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
                &mut self.brush(&mut content.text, &content.config.theme),
                label,
                bounds,
            );
    }

    pub(super) fn audio_row(
        &mut self,
        content: &mut Content,
        (index, rect): (usize, Rect),
        row: &Row,
        (tint, focused): (f32, bool),
    ) {
        let theme = &content.config.theme;
        let mut brush = self.brush(&mut content.text, theme);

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
                brush.painter.glyph(
                    300 + index % 24,
                    icon,
                    crate::drawer::level_mute(rect),
                    14,
                    theme.text2,
                );
            }

            brush.label_left(&row.label, NAME, name_bounds(rect, false), theme.text1);
        }
    }

    /// Audio row with mute, name, track and numeric reading.
    pub(super) fn level_row(
        &mut self,
        content: &mut Content,
        (index, rect): (usize, Rect),
        row: &Row,
        (percent, muted): (u8, bool),
        (focused, mute, track_tint): (bool, f32, f32),
    ) {
        let theme = &content.config.theme;
        let track = crate::drawer::level_track(rect);
        let label = name_bounds(rect, true);

        if row.active {
            self.brush(&mut content.text, theme).choice_surface(rect);
        }

        let glyph = match (row.icon, muted) {
            (Some(IconKind::Microphone), true) => IconKind::MicrophoneOff,
            (Some(IconKind::Microphone), false) => IconKind::Microphone,
            (_, true) => IconKind::VolumeMute,
            (_, false) => IconKind::VolumeHigh,
        };

        Button::glyph(crate::drawer::level_mute(rect), glyph, 300 + index % 24, 14)
            .pointer_tint(mute)
            .paint(&mut self.brush(&mut content.text, theme), State::default());

        self.brush(&mut content.text, theme)
            .label_left(&row.label, NAME, label, theme.text1);

        Slider::new(track, percent)
            .knob(14)
            .focused(focused)
            .pointer_tint(0., 0., track_tint)
            .paint(&mut self.brush(&mut content.text, theme));
        self.brush(&mut content.text, theme).label_right(
            &format!("{percent}%"),
            Style::new(12, 400),
            Rect::new(track.right() + 7, rect.y, 40, rect.height),
            theme.text2,
        );
    }
}
