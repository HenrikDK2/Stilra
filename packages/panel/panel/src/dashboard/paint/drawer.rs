use super::{Painter, Rect, Style};
use crate::{
    Content,
    drawer::{Hit, Layout, Zone},
    popup::Control,
    providers::Indicator,
};

use panel_media::Transport;
use stilra_raster::IconKind;
use stilra_ui::{
    interact::{PointerFeedback, State},
    widgets::{Badge, SettingsTile, Slider, Tooltip},
};

#[path = "drawer/header.rs"]
mod header;

/// Pointer, keyboard and expansion marks of the dashboard rows.
#[derive(Clone, Copy)]
pub struct Marks {
    pub pointer: PointerFeedback<Hit>,
    pub media_name_hovered: bool,
    pub sample: u64,
    pub track: Option<(usize, f32)>,
    pub focus: Option<usize>,
    /// Slot whose detail card shows under it.
    pub open: Option<usize>,
    /// Battery level and charging state for the header pill.
    pub battery: Option<(u8, bool)>,
    pub usage: Option<stilra_os::usage::Usage>,
    pub actions: crate::drawer::Header,
}

impl Marks {
    fn tint(self, index: usize, zone: Zone) -> f32 {
        self.pointer.amount(Hit { index, zone }, self.sample)
    }
}

impl Painter<'_> {
    /// Dashboard glass, header and every control row that intersects the clip.
    pub fn drawer(
        &mut self,
        content: &mut Content,
        layout: Layout,
        marks: Marks,
        (view, body): (crate::drawer::View, Rect),
    ) {
        if !self.clip.intersects(layout.glass) {
            return;
        }

        let theme = &content.config.theme;

        let tint = if matches!(view, crate::drawer::View::Section(_)) {
            theme.glass.lerp(theme.text2, 0.13)
        } else {
            theme.glass
        };
        self.brush(&mut content.text, theme).shadowed_panel_glass(
            layout.glass,
            crate::drawer::POPOVER_RADIUS,
            crate::drawer::POPOVER_SHADOW,
            tint,
        );
        self.ui
            .set_clip(self.clip.intersection(layout.glass.inset(2)));

        if let crate::drawer::View::Section(control) = view {
            self.section_heading(content, body, control);

            if control == Control::Battery {
                return;
            }
        }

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
            if !layout.tiles.shown(slot)
                || rect.height <= 0
                || !self.clip.intersects(rect.inset(-2))
            {
                continue;
            }

            let indicator = crate::drawer::indicator(&content.services, &indicators, control);
            let state = State {
                focus: marks.focus == Some(slot),
                ..State::default()
            };

            let row = Row {
                slot,
                rect,
                indicator,
                state,
                open: marks.open == Some(slot),
                marks,
            };

            if crate::drawer::SLIDERS.contains(&slot)
                && matches!(view, crate::drawer::View::Section(_))
            {
                self.section_slider(content, row);
            } else if crate::drawer::SLIDERS.contains(&slot) {
                self.slider_row(content, row);
            } else if matches!(control, Control::Media | Control::Notifications) {
                self.wide_row(
                    content,
                    row,
                    matches!(view, crate::drawer::View::Section(_)),
                );
            } else {
                self.tile(content, row);
            }
        }

        self.ui.set_clip(self.clip);

        if view == crate::drawer::View::Section(Control::Media)
            && layout.glass == body
            && (marks.media_name_hovered || marks.focus.is_some())
            && let Some(slot) = layout.tiles.slots().next()
        {
            let (_, name) = Control::Media.description(&content.services);
            Tooltip::new(name)
                .style(stilra_ui::text::Style::new(13, 600))
                .overflow_name(
                    &mut self.brush(&mut content.text, &content.config.theme),
                    Layout::media_name(layout.controls[slot]),
                    Rect::new(body.x + 6, 6, body.width - 12, body.bottom() - 6),
                );
        }
    }

    /// Battery glyph and percentage in a pill at the left of the header.
    fn battery_pill(&mut self, content: &mut Content, header: Rect, (level, charging): (u8, bool)) {
        let theme = &content.config.theme;
        // Full charge needs room for a third digit and the percent sign.
        let width = if level == 100 { 84 } else { 76 };
        let pill = Rect::new(header.x, header.y + 2, width, header.height - 4);
        let low = level < 15 && !charging;
        let color = if low { theme.danger } else { theme.text1 };

        Badge::new(pill, &format!("{level} %"))
            .style(Style::Title)
            .tint(theme.card, color)
            .leading_icon(IconKind::Battery { level, charging }, 180)
            .paint(&mut self.brush(&mut content.text, theme));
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

        setting
            .pointer_tint(row.tint(Zone::Body), row.tint(Zone::Chevron), [0.; 3])
            .paint(
                &mut self.brush(&mut content.text, &content.config.theme),
                row.state,
            );
    }

    fn wide_row(&mut self, content: &mut Content, row: Row, standalone: bool) {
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
        let setting = SettingsTile::new(row.rect, first, second, icon, 100 + row.slot);

        let setting = if control == Control::Media {
            let transport = setting.transport(icon, 140 + row.slot * 3);

            if standalone {
                transport.flat()
            } else {
                transport
            }
        } else {
            setting.wide(112).expander(row.open, false, 120 + row.slot)
        };

        let theme = &content.config.theme;
        let transport = [Transport::Previous, Transport::PlayPause, Transport::Next]
            .map(|action| row.tint(Zone::Transport(action)));
        setting
            .pointer_tint(row.tint(Zone::Body), row.tint(Zone::Chevron), transport)
            .paint(&mut self.brush(&mut content.text, theme), row.state);
    }

    fn slider_row(&mut self, content: &mut Content, row: Row) {
        let control = crate::drawer::CONTROLS[row.slot];
        let icon = row
            .indicator
            .map_or_else(|| crate::drawer::fallback_icon(control), |item| item.icon);
        let level = row.indicator.and_then(|item| item.percent);
        let mut slider = Slider::control(row.rect, icon, 100 + row.slot, level);

        if crate::drawer::has_chevron(control) {
            slider = slider.expander(row.open, 120 + row.slot);
        }

        slider
            .interaction(row.state)
            .pointer_tint(
                row.tint(Zone::Icon),
                row.tint(Zone::Chevron),
                row.marks
                    .track
                    .filter(|(slot, _)| *slot == row.slot)
                    .map_or(0., |(_, tint)| tint),
            )
            .paint(&mut self.brush(&mut content.text, &content.config.theme));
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
    marks: Marks,
}

impl Row {
    fn tint(self, zone: Zone) -> f32 {
        self.marks.tint(self.slot, zone)
    }
}
