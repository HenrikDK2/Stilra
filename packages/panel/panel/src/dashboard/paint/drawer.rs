use super::{Painter, Rect, Style};
use crate::{
    Content,
    drawer::{CHEVRON_ZONE, Layout},
    popup::Control,
    providers::Indicator,
};

use stilra_raster::IconKind;
use stilra_ui::{interact::State, widgets::Slider};

#[path = "drawer/header.rs"]
mod header;

const GLYPH: i32 = 18;
/// Round icon and chevron buttons of the slider rows.
const BUTTON: i32 = 32;

/// Pointer, keyboard and expansion marks of the dashboard rows.
#[derive(Clone, Copy)]
pub struct Marks {
    pub hover: Option<usize>,
    pub focus: Option<usize>,
    /// Slot whose detail card shows under it.
    pub open: Option<usize>,
    /// Battery level and charging state for the header pill.
    pub battery: Option<(u8, bool)>,
    pub actions: crate::drawer::Header,
}

impl Painter<'_> {
    /// Dashboard glass, header and every control row that intersects the clip.
    pub fn drawer(&mut self, content: &mut Content, layout: Layout, marks: Marks) {
        if !self.clip.intersects(layout.glass) {
            return;
        }

        let theme = &content.config.theme;
        self.round(layout.glass, 22, theme.glass, 0);
        self.round(layout.glass, 22, theme.border, 1);

        if self.clip.intersects(layout.header) {
            self.drawer_header(content, layout.header, marks);
        }

        if layout.tiles.slots().next().is_none() && layout.header.height == 0 {
            let theme = &content.config.theme;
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

            let indicator = crate::drawer::indicator(&content.services, &indicators, control);
            let state = State {
                hover: marks.hover == Some(slot),
                focus: marks.focus == Some(slot),
                ..State::default()
            };

            let row = Row {
                slot,
                rect,
                indicator,
                state,
                open: marks.open == Some(slot),
            };

            if crate::drawer::SLIDERS.contains(&slot) {
                self.slider_row(content, row);
            } else if matches!(control, Control::Media | Control::Notifications) {
                self.wide_row(content, row);
            } else {
                self.tile(content, row);
            }
        }
    }

    /// Battery glyph and percentage in a pill at the left of the header.
    fn battery_pill(&mut self, content: &mut Content, header: Rect, (level, charging): (u8, bool)) {
        let theme = &content.config.theme;
        let pill = Rect::new(header.x, header.y + 2, 76, header.height - 4);
        let low = level < 15 && !charging;
        let color = if low { theme.danger } else { theme.text1 };

        self.round(pill, pill.height / 2, theme.card, 0);

        let glyph = Rect::new(pill.x + 10, pill.y, 20, pill.height);
        let icon = IconKind::Battery { level, charging };

        self.icon(180, icon, glyph, 16, color);

        let text = Rect::new(pill.x + 34, pill.y, pill.width - 40, pill.height);

        self.ui.label_left(
            &mut content.text,
            &format!("{level} %"),
            Style::Title,
            text,
            color,
        );
    }

    /// Hover tint and keyboard focus ring of a dashboard row.
    fn row_marks(&mut self, content: &Content, rect: Rect, radius: i32, state: State) {
        let theme = &content.config.theme;

        if state.hover {
            self.ui.hover(rect, radius, theme);
        }

        if state.focus {
            self.ui.focus_ring_gap(rect, radius, 2, theme);
        }
    }

    /// Chevron that points down while the card is closed and up while it is open.
    fn chevron(&mut self, slot: usize, cell: Rect, open: bool, color: stilra_ui::Rgba) {
        let kind = if open {
            IconKind::ChevronUp
        } else {
            IconKind::ChevronDown
        };

        self.icon(120 + slot, kind, cell, 14, color);
    }

    /// Pill toggle: icon, title and state on the left; a chevron part on the right for
    /// controls with a detail card. Accent fill while the service is on.
    fn tile(&mut self, content: &mut Content, row: Row) {
        let Row {
            slot, rect, state, ..
        } = row;
        let control = crate::drawer::CONTROLS[slot];
        let on = control.active(&content.services);
        let subtitle = control.subtitle(&content.services).into_owned();
        let (title, _) = control.description(&content.services);
        let theme = &content.config.theme;
        let radius = rect.height / 2;

        let (fill, ink, soft) = if on {
            (theme.accent, theme.ink, theme.ink)
        } else {
            (theme.card, theme.text1, theme.text2)
        };

        self.round(rect, radius, fill, 0);
        self.row_marks(content, rect, radius, state);

        let icon = row
            .indicator
            .map_or_else(|| crate::drawer::fallback_icon(control), |item| item.icon);
        let glyph = Rect::new(rect.x + 12, rect.y, 22, rect.height);

        self.icon(100 + slot, icon, glyph, GLYPH, ink);

        let chevron = crate::drawer::has_chevron(control);
        let reserved = if chevron { CHEVRON_ZONE } else { 14 };
        let text_x = rect.x + 42;
        let width = rect.x + rect.width - reserved - text_x - 2;
        let line = |top: i32, height: i32| Rect::new(text_x, rect.y + top, width, height);
        let theme = &content.config.theme;

        self.ui
            .label_left(&mut content.text, title, Style::Title, line(8, 19), ink);
        self.ui.label_left(
            &mut content.text,
            &subtitle,
            Style::Caption,
            line(27, 16),
            soft,
        );

        if !chevron {
            return;
        }

        let zone = Rect::new(
            rect.x + rect.width - CHEVRON_ZONE,
            rect.y,
            CHEVRON_ZONE - 4,
            rect.height,
        );

        if crate::drawer::is_split(control) {
            // On the accent fill the divider is faint ink.
            let divider = if on {
                stilra_ui::Rgba {
                    alpha: 60,
                    ..theme.ink
                }
            } else {
                theme.separator
            };
            let line = Rect::new(zone.x, rect.y + 14, 1, rect.height - 28);

            self.ui.line(line, divider);
        }

        self.chevron(slot, zone, row.open, ink);
    }

    /// Full-width card: the media player or the newest notification.
    fn wide_row(&mut self, content: &mut Content, row: Row) {
        let Row {
            slot, rect, state, ..
        } = row;
        let control = crate::drawer::CONTROLS[slot];
        let (title, value) = control.description(&content.services);
        let theme = &content.config.theme;

        self.round(rect, 18, theme.card, 0);
        self.row_marks(content, rect, 18, state);

        let icon = row
            .indicator
            .map_or_else(|| crate::drawer::fallback_icon(control), |item| item.icon);
        let art = Rect::new(rect.x + 10, rect.y + (rect.height - 36) / 2, 36, 36);

        self.round(art, 12, theme.soft, 0);
        self.icon(100 + slot, icon, art, GLYPH, theme.accent_text);

        let media = control == Control::Media;
        let reserved = if media { 112 } else { CHEVRON_ZONE + 4 };
        let text_x = art.x + art.width + 12;
        let width = rect.x + rect.width - reserved - text_x;
        let middle = rect.y + rect.height / 2;
        let theme = &content.config.theme;

        let (first, second) = if value.is_empty() {
            (title, "")
        } else {
            (value, title)
        };

        self.ui.label_left(
            &mut content.text,
            first,
            Style::Title,
            Rect::new(text_x, middle - 18, width, 19),
            theme.text1,
        );
        self.ui.label_left(
            &mut content.text,
            second,
            Style::Caption,
            Rect::new(text_x, middle + 1, width, 16),
            theme.text2,
        );

        if media {
            self.transport_buttons(rect, icon, theme.text1, slot);
        } else {
            let zone = Rect::new(rect.x + rect.width - CHEVRON_ZONE, rect.y, 36, rect.height);

            self.chevron(slot, zone, row.open, theme.text2);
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

    /// Round icon button, full-width track with knob, and the chevron button of volume.
    fn slider_row(&mut self, content: &mut Content, row: Row) {
        let Row {
            slot, rect, state, ..
        } = row;
        let control = crate::drawer::CONTROLS[slot];
        let theme = &content.config.theme;
        let icon = row
            .indicator
            .map_or_else(|| crate::drawer::fallback_icon(control), |item| item.icon);
        let level = row.indicator.and_then(|item| item.percent);
        let middle = rect.y + rect.height / 2;
        let button = Rect::new(rect.x + 4, middle - BUTTON / 2, BUTTON, BUTTON);

        self.round(button, BUTTON / 2, theme.card, 0);
        self.row_marks(
            content,
            button,
            BUTTON / 2,
            State {
                focus: false,
                ..state
            },
        );
        self.icon(100 + slot, icon, button, GLYPH, theme.text1);

        let chevron = crate::drawer::has_chevron(control);
        let track = crate::drawer::slider_track(rect, chevron);

        if let Some(level) = level {
            Slider::new(track, level)
                .knob(16)
                .focused(state.focus)
                .paint(&mut self.brush(&mut content.text, theme));
        } else if state.focus {
            self.ui.focus_ring_gap(button, BUTTON / 2, 2, theme);
        }

        if chevron {
            let cell = Rect::new(
                rect.x + rect.width - BUTTON - 4,
                middle - BUTTON / 2,
                BUTTON,
                BUTTON,
            );
            let fill = if row.open { theme.soft } else { theme.card };

            self.round(cell, BUTTON / 2, fill, 0);
            self.chevron(slot, cell, row.open, theme.text1);
        }
    }
}

/// One dashboard row to paint.
#[derive(Clone, Copy)]
struct Row {
    slot: usize,
    rect: Rect,
    indicator: Option<Indicator>,
    state: State,
    open: bool,
}
