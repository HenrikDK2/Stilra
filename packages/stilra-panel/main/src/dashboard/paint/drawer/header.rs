use super::{Content, Marks, Painter, Rect, State, Style};
use stilra_raster::IconKind;
use stilra_ui::text::Style as TextStyle;
use stilra_ui::widgets::{Button, IconDisc, LevelRow, Reading, paint_readings};

/// Battery glyph and percentage in a pill at the left of the header.
fn battery_pill(
    painter: &mut Painter,
    content: &mut Content,
    header: Rect,
    battery: panel_system::battery::Battery,
) -> i32 {
    let level = battery.percent.round().clamp(0., 100.) as u8;
    let charging = battery.charging;
    let theme = &content.config.theme;
    // Full charge needs room for a third digit and the percent sign.
    let width = if level == 100 { 84 } else { 76 };
    let pill = Rect::new(header.x, header.y + 2, width, header.height - 4);
    let color = if crate::dashboard::popup::battery_low(level, charging) {
        theme.danger
    } else {
        theme.text1
    };

    Button::tile(pill, theme.card)
        .radius(pill.height / 2)
        .backdrop(
            &mut painter.widgets(&mut content.text, theme),
            State::default(),
        );
    let glyph = crate::dashboard::popup::battery_glyph(battery);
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
    painter.widgets(&mut content.text, theme).label_left(
        &format!("{level} %"),
        Style::Title,
        Rect::new(pill.x + 34, pill.y, pill.width - 40, pill.height),
        color,
    );
    pill.right()
}

pub(super) fn section_slider(painter: &mut Painter, content: &mut Content, row: super::Row) {
    let Some(indicator) = row.indicator else {
        return;
    };

    let Some(level) = indicator.percent else {
        return;
    };

    let theme = &content.config.theme;
    let y = row.rect.center().1 - 16;
    let track = crate::dashboard::drawer::section_level_track(row.rect);

    LevelRow::new(track, level, 16)
        .focused(row.state.focus)
        .track_tint(row.track_tint())
        .reading(
            level,
            Rect::new(track.right() + 14, y, 36, 32),
            Style::Caption,
        )
        .paint(&mut painter.widgets(&mut content.text, theme));
}

pub(super) fn section_heading(
    painter: &mut Painter,
    content: &mut Content,
    glass: Rect,
    control: crate::dashboard::popup::Control,
) {
    use crate::dashboard::popup::Control;
    let theme = &content.config.theme;
    let area = Rect::new(glass.x + 16, glass.y + 8, glass.width - 32, 36);

    if control == Control::Brightness {
        let badge = area.place(32, 32, 0., 0.5).offset(0, 2);
        let mut brush = painter.widgets(&mut content.text, theme);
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
        IconDisc::blank(badge).paint(&mut painter.widgets(&mut content.text, theme));
        Reading::new(crate::dashboard::popup::battery_glyph(battery), 180, None).paint_icon(
            painter,
            badge,
            21,
            [ink, theme.text1],
        );
        let reading = area.offset(0, 2);
        let mut brush = painter.widgets(&mut content.text, theme);
        brush.label_left(
            "Battery",
            TextStyle::new(15, 400),
            Rect::new(reading.x + 44, reading.y, 70, reading.height),
            theme.text1,
        );
        brush.label_right(
            &format!("{level}%"),
            TextStyle::new(15, 400),
            Rect::new(reading.right() - 150, reading.y, 50, reading.height),
            theme.text1,
        );
        brush.label_right(
            &crate::dashboard::popup::battery_status(battery),
            TextStyle::new(12, 400),
            Rect::new(reading.right() - 88, reading.y, 88, reading.height),
            theme.text2,
        );
    }
}

pub(super) fn drawer_header(painter: &mut Painter, content: &mut Content, row: Rect, marks: Marks) {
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
            &mut painter.widgets(&mut content.text, &content.config.theme),
            area,
            [
                Some(Reading::new(IconKind::Processor, 181, usage.cpu)),
                Some(Reading::new(IconKind::Memory, 182, usage.ram)),
            ],
        );
    }

    let theme = &content.config.theme;

    for (slot, button) in marks.actions.buttons(row) {
        let state = State {
            focus: marks.focus == Some(slot),
            ..State::default()
        };

        button
            .pointer_tint(marks.tint(slot, crate::dashboard::drawer::Zone::Body))
            .paint(&mut painter.widgets(&mut content.text, theme), state);
    }
}

#[test]
fn dashboard_uses_the_rail_battery_glyph() {
    let mut content = Content::isolated();
    let mut render = |external, charging, resources| {
        let mut pixels = vec![0; 388 * 36];
        let mut shapes = stilra_ui::Shapes::default();
        let mut painter = Painter::new(&mut pixels, (388, 36), 1, &mut shapes);
        let marks = Marks {
            actions: crate::dashboard::drawer::Header {
                lock: true,
                power: true,
            },
            usage: if resources {
                Some(stilra_os::usage::Usage {
                    cpu: Some(100),
                    ram: Some(100),
                })
            } else {
                None
            },
            battery: Some(panel_system::battery::Battery {
                percent: 75.,
                charging,
                external_power: Some(external),
                full: false,
                low: false,
                time_to_full: None,
                time_to_empty: None,
            }),
            pointer: Default::default(),
            keyboard: Default::default(),
            track: Default::default(),
            title: 0.,
            active: Default::default(),
            playback: Default::default(),
            sample: 0,
            focus: None,
            open: None,
        };
        drawer_header(&mut painter, &mut content, Rect::new(0, 0, 388, 36), marks);
        pixels
    };
    let connected = render(true, false, true);
    let alone = render(true, false, false);
    assert!(connected != alone);
    for y in 0..36 {
        assert_eq!(
            &connected[y * 388..y * 388 + 76],
            &alone[y * 388..y * 388 + 76]
        );
    }

    assert!(connected != render(false, false, true));
    let charging = render(true, true, true);
    assert!(connected != charging);
    // Charging changes the battery ink. The plug in the central cutout stays visible.
    assert!((8..28).any(|y| connected[y * 388 + 18] != connected[18]));
    for y in 8..28 {
        assert_eq!(connected[y * 388 + 18], charging[y * 388 + 18]);
    }
}
