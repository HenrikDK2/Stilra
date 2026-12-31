use panel_dashboard::{
    Control, Indicator, TextStyle as Style,
    drawer::{self, BUTTONS, Hit, Layout, MediaFocus, MediaState, Zone},
};
use stilra_ui::{Painter, Rect};

use stilra_ui::{
    interact::{PointerFeedback, State},
    widgets::{SettingsTile, Slider, Tooltip},
};

mod header;

/// Pointer, keyboard and expansion marks of the dashboard rows.
#[derive(Clone, Copy)]
pub struct Marks {
    pub pointer: PointerFeedback<Hit>,
    pub title: f32,
    pub active: [f32; drawer::CONTROLS.len()],
    pub keyboard: PointerFeedback<usize>,
    pub playback: MediaState,
    pub sample: u64,
    pub track: PointerFeedback<usize>,
    pub focus: Option<usize>,
    /// Slot whose detail card shows under it.
    pub open: Option<(usize, f32)>,
    /// Battery level and charging state for the header pill.
    pub battery: Option<panel_system::battery::Battery>,
    pub usage: Option<panel_dashboard::ResourceUsage>,
    pub actions: drawer::Header,
}

impl Marks {
    fn tint(self, index: usize, zone: Zone) -> f32 {
        self.pointer.amount(Hit { index, zone }, self.sample)
    }
}

/// Dashboard glass, header and every control row that intersects the clip.
pub fn drawer<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    layout: Layout,
    marks: Marks,
    (view, body): (drawer::View, Rect),
) {
    let clip = painter.clip();
    if !clip.intersects(layout.glass) {
        return;
    }

    let theme = content.theme;

    let tint = if matches!(view, drawer::View::Section(_)) {
        theme.panel_detail()
    } else {
        theme.panel_popover()
    };

    painter.widgets(content.text, theme).shadowed_panel_glass(
        layout.glass,
        drawer::POPOVER_RADIUS,
        drawer::POPOVER_SHADOW,
        tint,
    );
    painter.set_clip(clip.intersection(layout.glass.inset(2)));

    if let drawer::View::Section(control) = view {
        header::section_heading(painter, content, body, control);

        if control == Control::Battery {
            painter.set_clip(clip);
            return;
        }
    }

    if clip.intersects(layout.header) {
        header::drawer_header(painter, content, layout.header, marks);
    }

    if layout.tiles.slots().next().is_none() && layout.header.height == 0 {
        let theme = content.theme;
        let note = Rect::new(
            layout.glass.x + 14,
            layout.glass.y + 14,
            layout.glass.width - 28,
            drawer::EMPTY_HEIGHT,
        );

        painter.widgets(content.text, theme).label(
            "No controls available",
            Style::Caption,
            note,
            theme.text3,
        );
        painter.set_clip(clip);
        return;
    }

    let indicators = content.indicators;

    for (slot, (&control, rect)) in drawer::CONTROLS.iter().zip(layout.controls).enumerate() {
        if !layout.tiles.shown(slot) || rect.height <= 0 || !clip.intersects(rect.inset(-2)) {
            continue;
        }

        let indicator = drawer::indicator(content.services, &indicators, control);
        let state = State {
            focus: marks.focus == Some(slot),
            ..State::default()
        };

        let row = Row {
            slot,
            rect,
            indicator,
            state,
            open: marks
                .open
                .filter(|(index, _)| *index == slot)
                .map_or(0., |(_, amount)| amount),
            marks,
        };

        if drawer::SLIDERS.contains(&slot) && matches!(view, drawer::View::Section(_)) {
            header::section_slider(painter, content, row);
        } else if drawer::SLIDERS.contains(&slot) {
            slider_row(painter, content, row);
        } else if matches!(control, Control::Media | Control::Notifications) {
            wide_row(painter, content, row, layout, view);
        } else {
            tile(painter, content, row);
        }
    }

    painter.set_clip(clip);

    if layout.glass == body
        && let Some(slot) = drawer::slot_of(Control::Media)
        && layout.tiles.shown(slot)
        && marks.title > 0.
    {
        let (_, name) = Control::Media.description(content.services);
        Tooltip::new(name)
            .reveal(marks.title)
            .style(SettingsTile::TITLE)
            .overflow_name(
                &mut painter.widgets(content.text, content.theme),
                layout.tiles.media.layout(layout.controls[slot]).title,
                Rect::new(body.x + 6, 6, body.width - 12, body.bottom() - 6),
            );
    }
}

fn tile<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    row: Row,
) {
    let control = drawer::CONTROLS[row.slot];
    let (title, _) = control.description(content.services);
    let subtitle = control.subtitle(content.services);
    let icon = row
        .indicator
        .map_or_else(|| drawer::fallback_icon(control), |item| item.icon);
    let mut setting = SettingsTile::new(row.rect, title, &subtitle, icon, 100 + row.slot)
        .activation(row.marks.active[row.slot]);

    if drawer::has_chevron(control) {
        setting = setting.expander(row.open, drawer::is_split(control), 120 + row.slot);
    }

    setting
        .pointer_tint(row.tint(Zone::Body), row.tint(Zone::Chevron), [0.; 3])
        .paint(&mut painter.widgets(content.text, content.theme), row.state);
}

fn wide_row<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    row: Row,
    layout: Layout,
    view: drawer::View,
) {
    let control = drawer::CONTROLS[row.slot];
    let (title, value) = control.description(content.services);
    let icon = row
        .indicator
        .map_or_else(|| drawer::fallback_icon(control), |item| item.icon);
    let (first, second) = if value.is_empty() {
        (title, "")
    } else {
        (value, title)
    };

    let theme = content.theme;
    let mut brush = painter.widgets(content.text, theme);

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
    let mut setting =
        SettingsTile::new(row.rect, first, second, icon, 140 + row.slot * 3).transport(geometry);
    if matches!(view, drawer::View::Section(_)) {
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

fn slider_row<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    row: Row,
) {
    let control = drawer::CONTROLS[row.slot];
    let icon = row
        .indicator
        .map_or_else(|| drawer::fallback_icon(control), |item| item.icon);
    let level = row.indicator.and_then(|item| item.percent);
    let mut slider = Slider::control(row.rect, icon, 100 + row.slot, level);

    if drawer::has_chevron(control) {
        slider = slider.expander(row.open, 120 + row.slot);
    }

    slider
        .interaction(row.state)
        .pointer_tint(
            row.tint(Zone::Icon),
            row.tint(Zone::Chevron),
            row.track_tint(),
        )
        .paint(&mut painter.widgets(content.text, content.theme));
}

/// One dashboard row to paint.
#[derive(Clone, Copy)]
struct Row {
    slot: usize,
    rect: Rect,
    indicator: Option<Indicator>,
    state: State,
    open: f32,
    marks: Marks,
}

impl Row {
    fn track_tint(self) -> f32 {
        self.marks
            .track
            .amount(self.slot, self.marks.sample)
            .max(self.focus_tint())
    }

    fn focus_tint(self) -> f32 {
        self.marks.keyboard.amount(self.slot, self.marks.sample) * 0.5
    }

    fn tint(self, zone: Zone) -> f32 {
        let tint = self.marks.tint(self.slot, zone);
        if zone == Zone::Body {
            tint.max(self.focus_tint())
        } else {
            tint
        }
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
            let tint = self.marks.track.amount(self.slot, self.marks.sample);
            slider = slider
                .knob(10)
                .focused(focus == Some(MediaFocus::Timeline))
                .pointer_tint(0., 0., if playback.drag.is_some() { 1. } else { tint });
        }

        slider.paint(brush);
        let label = Rect::new(self.rect.x + 16, track.center().1 - 9, 56, 18);
        let style = stilra_ui::text::Style::new(11, 400);
        let mut buf = stilra_os_api::StackBuf::<16>::new();
        format_timestamp(&mut buf, at);
        brush.label_left(&buf, style, label, theme.text2);
        buf.clear();
        format_timestamp(&mut buf, length);
        brush.label_right(
            &buf,
            style,
            Rect::new(track.right() + 8, label.y, label.width, label.height),
            theme.text2,
        );
    }
}

fn format_timestamp(buf: &mut stilra_os_api::StackBuf<16>, microseconds: i64) {
    let seconds = microseconds / 1_000_000;
    let minutes = seconds / 60;
    if minutes < 60 {
        buf.fmt(format_args!("{minutes}:{:02}", seconds % 60));
    } else {
        buf.fmt(format_args!(
            "{}:{:02}:{:02}",
            minutes / 60,
            minutes % 60,
            seconds % 60
        ));
    }
}
