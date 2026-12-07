use super::{Painter, Rect, Style};
use crate::{Content, drawer::Layout, popup::Control, providers::Indicator};

use stilra_raster::IconKind;
use stilra_ui::{
    interact::State,
    widgets::{SettingsTile, Slider},
};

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
        self.brush(&mut content.text, theme)
            .panel_glass(layout.glass, true);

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

            self.brush(&mut content.text, theme).label(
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

        self.brush(&mut content.text, theme).label_left(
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

    fn tile(&mut self, content: &mut Content, row: Row) {
        let control = crate::drawer::CONTROLS[row.slot];
        let (title, _) = control.description(&content.services);
        let subtitle = control.subtitle(&content.services);
        let icon = row
            .indicator
            .map_or_else(|| crate::drawer::fallback_icon(control), |item| item.icon);
        let mut setting = SettingsTile::new(row.rect, title, &subtitle, icon, 100 + row.slot)
            .active(control.active(&content.services));

        if crate::drawer::has_chevron(control) {
            setting = setting.expander(row.open, crate::drawer::is_split(control), 120 + row.slot);
        }

        setting.paint(
            &mut self.brush(&mut content.text, &content.config.theme),
            row.state,
        );
    }

    fn wide_row(&mut self, content: &mut Content, row: Row) {
        let control = crate::drawer::CONTROLS[row.slot];
        let (title, value) = control.description(&content.services);
        let icon = row
            .indicator
            .map_or_else(|| crate::drawer::fallback_icon(control), |item| item.icon);
        let (first, second) = if value.is_empty() {
            (title, "")
        } else {
            (value, title)
        };
        let media = control == Control::Media;
        let mut setting = SettingsTile::new(row.rect, first, second, icon, 100 + row.slot).wide(112);

        if !media {
            setting = setting.expander(row.open, false, 120 + row.slot);
        }

        let theme = &content.config.theme;
        setting.paint(&mut self.brush(&mut content.text, theme), row.state);

        if media {
            self.transport_buttons(row.rect, icon, theme.text1, row.slot);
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
