use super::{Marks, Painter, Rect, State, Style};
use stilra_raster::IconKind;
use stilra_ui::text::Style as TextStyle;
use stilra_ui::widgets::{Button, IconDisc, LevelRow, Reading, paint_readings};

/// Battery glyph and percentage in a pill at the left of the header.
fn battery_pill<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    header: Rect,
    battery: panel_system::battery::Battery,
) -> i32 {
    let level = battery.percent.round().clamp(0., 100.) as u8;
    let charging = battery.charging;
    let theme = content.theme;
    // Full charge needs room for a third digit and the percent sign.
    let width = if level == 100 { 84 } else { 76 };
    let pill = Rect::new(header.x, header.y + 2, width, header.height - 4);
    let color = if panel_dashboard::battery_low(level, charging) {
        theme.danger
    } else {
        theme.text1
    };

    Button::tile(pill, theme.card)
        .radius(pill.height / 2)
        .backdrop(&mut painter.widgets(content.text, theme), State::default());
    let glyph = panel_dashboard::battery_glyph(battery);
    let ink = if charging { theme.accent_text } else { color };
    Reading::new(glyph, 180, None).paint_icon(
        painter,
        Rect::new(pill.x + 6, pill.y, 24, pill.height),
        if matches!(glyph, IconKind::BatteryExternal { .. }) {
            21
        } else {
            16
        },
        [ink, color],
    );
    let mut label = stilra_os_api::StackBuf::<8>::new();
    label.fmt(format_args!("{level} %"));
    painter.widgets(content.text, theme).label_left(
        &label,
        Style::Title,
        Rect::new(pill.x + 34, pill.y, pill.width - 40, pill.height),
        color,
    );
    pill.right()
}

pub(super) fn section_slider<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    row: super::Row,
) {
    let Some(indicator) = row.indicator else {
        return;
    };

    let Some(level) = indicator.percent else {
        return;
    };

    let theme = content.theme;
    let y = row.rect.center().1 - 16;
    let track = panel_dashboard::drawer::section_level_track(row.rect);

    LevelRow::new(track, level, 16)
        .focused(row.state.focus)
        .track_tint(row.track_tint())
        .reading(
            level,
            Rect::new(track.right() + 14, y, 36, 32),
            Style::Caption,
        )
        .paint(&mut painter.widgets(content.text, theme));
}

pub(super) fn section_heading<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    glass: Rect,
    control: panel_dashboard::Control,
) {
    use panel_dashboard::Control;
    let theme = content.theme;
    let area = Rect::new(glass.x + 16, glass.y + 8, glass.width - 32, 36);

    if control == Control::Brightness {
        let badge = area.place(32, 32, 0., 0.5).offset(0, 2);
        let mut brush = painter.widgets(content.text, theme);
        IconDisc::new(badge, IconKind::Brightness, 189).paint(&mut brush);
        brush.label_left(
            "Brightness",
            TextStyle::new(15, 400),
            Rect::new(badge.right() + 12, badge.y, area.width - 44, badge.height),
            theme.text1,
        );
    } else if control == Control::Battery
        && let Some(battery) = content.services.system.battery()
    {
        let level = battery.percent.round().clamp(0., 100.) as u8;

        let ink = if battery.charging {
            theme.accent_text
        } else {
            theme.text1
        };
        let badge = area.place(32, 32, 0., 0.5).offset(0, 2);
        IconDisc::blank(badge).paint(&mut painter.widgets(content.text, theme));
        Reading::new(panel_dashboard::battery_glyph(battery), 180, None).paint_icon(
            painter,
            badge,
            21,
            [ink, theme.text1],
        );
        let reading = area.offset(0, 2);
        let mut brush = painter.widgets(content.text, theme);
        brush.label_left(
            "Battery",
            TextStyle::new(15, 400),
            Rect::new(reading.x + 44, reading.y, 70, reading.height),
            theme.text1,
        );
        let mut pct = stilra_os_api::StackBuf::<8>::new();
        pct.fmt(format_args!("{level}%"));
        brush.label_right(
            &pct,
            TextStyle::new(15, 400),
            Rect::new(reading.right() - 150, reading.y, 50, reading.height),
            theme.text1,
        );
        brush.label_right(
            &panel_dashboard::battery_status(battery),
            TextStyle::new(12, 400),
            Rect::new(reading.right() - 88, reading.y, 88, reading.height),
            theme.text2,
        );
    }
}

pub(super) fn drawer_header<I: crate::AppIconPainter>(
    painter: &mut Painter,
    content: &mut crate::PaintContext<'_, I>,
    row: Rect,
    marks: Marks,
) {
    // The compact readings widget paints unadorned glyphs. Paint the battery
    // separately so its external-power plug is present with or without CPU/RAM.
    let left = marks.battery.map_or(row.x, |battery| {
        battery_pill(painter, content, row, battery) + 8
    });
    if let Some(usage) = marks.usage {
        let right = marks
            .actions
            .buttons(row)
            .map(|(_, button)| button.bounds().x - 8)
            .min()
            .unwrap_or(row.right());
        let area = Rect::new(left, row.y + 2, right - left, row.height - 4);
        paint_readings(
            &mut painter.widgets(content.text, content.theme),
            area,
            [
                Some(Reading::new(IconKind::Processor, 181, usage.cpu)),
                Some(Reading::new(IconKind::Memory, 182, usage.ram)),
            ],
        );
    }

    let theme = content.theme;

    for (slot, button) in marks.actions.buttons(row) {
        let state = State {
            focus: marks.focus == Some(slot),
            ..State::default()
        };

        button
            .pointer_tint(marks.tint(slot, panel_dashboard::drawer::Zone::Body))
            .paint(&mut painter.widgets(content.text, theme), state);
    }
}
