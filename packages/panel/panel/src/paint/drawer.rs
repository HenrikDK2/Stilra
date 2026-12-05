use super::{Painter, Rect, Style};
use crate::{Content, drawer::Layout, popup::Control, providers::Indicator};
use stilra_raster::IconKind;
use stilra_ui::{
    interact::State,
    widgets::{Button, Slider},
};

/// Icon square inside a tile and its glyph size.
const ICON_SQUARE: i32 = 32;
const GLYPH: i32 = 18;

impl Painter<'_> {
    /// Dashboard glass and every control row that intersects the clip.
    pub fn drawer(
        &mut self,
        content: &mut Content,
        layout: Layout,
        hover: Option<usize>,
        focus: Option<usize>,
    ) {
        if !self.clip.intersects(layout.glass) {
            return;
        }

        let theme = &content.config.theme;
        self.round(layout.glass, 20, theme.glass, 0);
        self.round(layout.glass, 20, theme.border, 1);

        if layout.tiles.slots().next().is_none() {
            let note = Rect::new(
                layout.glass.x + 14,
                layout.glass.y + 14,
                layout.glass.width - 28,
                crate::drawer::EMPTY_HEIGHT,
            );

            self.ui.label(
                &mut content.text,
                "No controls available",
                Style::Caption,
                note,
                theme.text3,
            );

            return;
        }

        let indicators = crate::providers::Status::indicators(&content.services);

        for (slot, (&control, rect)) in crate::drawer::CONTROLS
            .iter()
            .zip(layout.controls)
            .enumerate()
        {
            if !layout.tiles.shown(slot) || !self.clip.intersects(rect.inset(-2)) {
                continue;
            }

            let indicator = indicators
                .iter()
                .flatten()
                .find(|item| Control::from_icon(item.icon) == Some(control))
                .copied();
            let state = State {
                hover: hover == Some(slot),
                focus: focus == Some(slot),
                ..State::default()
            };

            self.drawer_row(content, slot, rect, indicator, state);
        }
    }

    /// Card, content and chevron of one control row.
    fn drawer_row(
        &mut self,
        content: &mut Content,
        slot: usize,
        rect: Rect,
        indicator: Option<Indicator>,
        state: State,
    ) {
        let control = crate::drawer::CONTROLS[slot];
        let theme = &content.config.theme;
        let card = Button::tile(rect, theme.card).focus_gap(2);
        let mut brush = self.brush(&mut content.text, theme);

        card.backdrop(&mut brush, state);
        card.hover(&mut brush, state);
        card.focus(&mut brush, state);

        if crate::drawer::SLIDERS.contains(&slot) {
            self.slider_row(content, slot, rect, indicator);
        } else {
            self.tile_row(content, slot, rect, indicator);
        }

        if crate::drawer::has_chevron(control) {
            let theme = &content.config.theme;
            let chevron = Rect::new(rect.x + rect.width - 28, rect.y, 20, rect.height);

            self.icon(120 + slot, IconKind::ChevronRight, chevron, 12, theme.text3);
        }
    }

    /// Icon square, title and state line.
    fn tile_row(
        &mut self,
        content: &mut Content,
        slot: usize,
        rect: Rect,
        indicator: Option<Indicator>,
    ) {
        let control = crate::drawer::CONTROLS[slot];
        let (title, value) = control.description(&content.services);
        let theme = &content.config.theme;
        let icon =
            indicator.map_or_else(|| crate::drawer::fallback_icon(control), |item| item.icon);
        let on = indicator.is_some() && !matches!(value, "Off" | "Disconnected" | "Unavailable");
        let square = Rect::new(
            rect.x + 10,
            rect.y + (rect.height - ICON_SQUARE) / 2,
            ICON_SQUARE,
            ICON_SQUARE,
        );

        self.round(square, 10, if on { theme.soft } else { theme.off }, 0);
        self.icon(
            100 + slot,
            icon,
            square,
            GLYPH,
            if on { theme.accent_text } else { theme.text3 },
        );

        let (title, value) = match control {
            Control::Media | Control::Notifications if !value.is_empty() => (value, title),
            _ => (title, value),
        };

        let text_x = square.x + square.width + 10;
        let reserved = if control == Control::Media { 100 } else { 30 };
        let width = rect.x + rect.width - text_x - reserved;
        let lines = |top: i32| Rect::new(text_x, rect.y + top, width, rect.height / 2 - 4);

        self.ui.label_left(
            &mut content.text,
            title,
            Style::Title,
            lines(5),
            if indicator.is_some() {
                theme.text1
            } else {
                theme.text3
            },
        );
        self.ui.label_left(
            &mut content.text,
            value,
            Style::Caption,
            lines(rect.height / 2 - 1),
            theme.text2,
        );

        if control == Control::Media {
            self.transport_buttons(rect, icon, theme.text1, slot);
        }
    }

    /// Previous, play or pause (`middle` shows the current state) and next.
    fn transport_buttons(
        &mut self,
        row: Rect,
        middle: IconKind,
        color: stilra_ui::Rgba,
        slot: usize,
    ) {
        let icons = [IconKind::Previous, middle, IconKind::Next];

        for (button, (icon, rect)) in icons
            .into_iter()
            .zip(crate::drawer::media_buttons(row))
            .enumerate()
        {
            self.icon(140 + slot * 3 + button, icon, rect, GLYPH, color);
        }
    }

    /// Icon, track with knob, percent text.
    fn slider_row(
        &mut self,
        content: &mut Content,
        slot: usize,
        rect: Rect,
        indicator: Option<Indicator>,
    ) {
        let control = crate::drawer::CONTROLS[slot];
        let theme = &content.config.theme;
        let icon =
            indicator.map_or_else(|| crate::drawer::fallback_icon(control), |item| item.icon);
        let level = indicator.and_then(|item| item.percent).unwrap_or(0);
        let icon_cell = Rect::new(rect.x + 8, rect.y, 32, rect.height);

        self.icon(100 + slot, icon, icon_cell, GLYPH, theme.accent_text);

        let track = crate::drawer::slider_track(rect);
        let slider = Slider::new(track, level).knob(14);

        slider.paint(&mut self.brush(&mut content.text, theme));

        let percent = format!("{level}%");
        let text = Rect::new(track.x + track.width + 8, rect.y, 34, rect.height);

        self.ui.label(
            &mut content.text,
            &percent,
            Style::Caption,
            text,
            theme.text2,
        );
    }
}
