use super::{Painter, Rect, Style};
use crate::{
    Content,
    drawer::{Hit, Layout, Zone},
    popup::Control,
    providers::Indicator,
};

use crate::drawer::{BUTTONS, MediaFocus, MediaState};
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
    pub playback: MediaState,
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
                self.wide_row(content, row, layout, view);
            } else {
                self.tile(content, row);
            }
        }

        self.ui.set_clip(self.clip);

        if layout.glass == body
            && let Some(slot) = crate::drawer::slot_of(Control::Media)
            && layout.tiles.shown(slot)
            && (marks.media_name_hovered
                || marks.focus == Some(slot) && marks.playback.focus == MediaFocus::Title)
        {
            let (_, name) = Control::Media.description(&content.services);
            Tooltip::new(name)
                .style(stilra_ui::text::Style::new(13, 600))
                .overflow_name(
                    &mut self.brush(&mut content.text, &content.config.theme),
                    layout.tiles.media.layout(layout.controls[slot]).title,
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

    fn wide_row(
        &mut self,
        content: &mut Content,
        row: Row,
        layout: Layout,
        view: crate::drawer::View,
    ) {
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
        let theme = &content.config.theme;
        let mut brush = self.brush(&mut content.text, theme);

        if control == Control::Notifications {
            SettingsTile::new(row.rect, first, second, icon, 100 + row.slot)
                .wide(112)
                .expander(row.open, false, 120 + row.slot)
                .pointer_tint(row.tint(Zone::Body), row.tint(Zone::Chevron), [0.; 3])
                .paint(&mut brush, row.state);
            return;
        }

        let media = layout.tiles.media;
        let mut geometry = media.layout(row.rect);
        let focus = row.state.focus.then_some(row.marks.playback.focus);
        if let Some(MediaFocus::Button(i)) = focus {
            geometry.focus = Some(i);
        }
        let mut setting = SettingsTile::new(row.rect, first, second, icon, 140 + row.slot * 3)
            .transport(geometry);
        if matches!(view, crate::drawer::View::Section(_)) {
            setting = setting.flat();
        }
        let transport = BUTTONS.map(|action| row.tint(Zone::Transport(action)));
        setting
            .pointer_tint(row.tint(Zone::Body), 0., transport)
            .paint(
                &mut brush,
                State {
                    focus: focus == Some(MediaFocus::Title),
                    ..row.state
                },
            );

        if let (Some(track), Some(length)) = (geometry.track, media.length) {
            row.timeline(&mut brush, track, length, media.target.is_some(), focus);
        }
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

    fn timeline(
        self,
        brush: &mut stilra_ui::Brush,
        track: Rect,
        length: i64,
        seekable: bool,
        focus: Option<MediaFocus>,
    ) {
        let theme = brush.theme;
        let playback = self.marks.playback;
        let at = playback.drag.unwrap_or(playback.position).clamp(0, length);
        let mut slider = Slider::fraction(track, at as f64 / length as f64);
        if seekable {
            let tint = self
                .marks
                .track
                .filter(|(slot, _)| *slot == self.slot)
                .map_or(0., |(_, tint)| tint);
            slider = slider
                .knob(10)
                .focused(focus == Some(MediaFocus::Timeline))
                .pointer_tint(0., 0., if playback.drag.is_some() { 1. } else { tint });
        }

        slider.paint(brush);
        let label = Rect::new(self.rect.x + 16, track.center().1 - 9, 56, 18);
        let style = stilra_ui::text::Style::new(11, 400);
        brush.label_left(&timestamp(at), style, label, theme.text2);
        brush.label_right(
            &timestamp(length),
            style,
            Rect::new(track.right() + 8, label.y, label.width, label.height),
            theme.text2,
        );
    }
}

fn timestamp(microseconds: i64) -> String {
    let seconds = microseconds / 1_000_000;
    let minutes = seconds / 60;
    if minutes < 60 {
        format!("{minutes}:{:02}", seconds % 60)
    } else {
        format!("{}:{:02}:{:02}", minutes / 60, minutes % 60, seconds % 60)
    }
}
