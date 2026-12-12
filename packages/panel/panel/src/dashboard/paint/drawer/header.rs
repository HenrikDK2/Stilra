use super::{Content, Marks, Painter, Rect, State, Style};
use stilra_raster::IconKind;
use stilra_ui::text::Style as TextStyle;
use stilra_ui::widgets::{Badge, IconDisc, LevelRow, Reading, paint_readings};

impl Painter<'_> {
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

    pub(super) fn section_slider(&mut self, content: &mut Content, row: super::Row) {
        let Some(indicator) = row.indicator else {
            return;
        };

        let Some(level) = indicator.percent else {
            return;
        };

        let theme = &content.config.theme;
        let y = row.rect.center().1 - 16;
        let track = crate::drawer::section_level_track(row.rect);

        LevelRow::new(track, level, 16)
            .focused(row.state.focus)
            .track_tint(row.track_tint())
            .reading(
                level,
                Rect::new(track.right() + 14, y, 36, 32),
                Style::Caption,
            )
            .paint(&mut self.brush(&mut content.text, theme));
    }

    pub(super) fn section_heading(
        &mut self,
        content: &mut Content,
        glass: Rect,
        control: crate::popup::Control,
    ) {
        use crate::popup::Control;
        let theme = &content.config.theme;
        let area = Rect::new(glass.x + 16, glass.y + 8, glass.width - 32, 36);

        if control == Control::Brightness {
            let badge = area.place(32, 32, 0., 0.5).offset(0, 2);
            let mut brush = self.brush(&mut content.text, theme);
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
            IconDisc::blank(badge).paint(&mut self.brush(&mut content.text, theme));
            self.battery_icon(
                180,
                badge,
                crate::popup::battery_glyph(battery),
                [ink, theme.text1],
            );
            let reading = area.offset(0, 2);
            let mut brush = self.brush(&mut content.text, theme);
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
                &crate::popup::battery_status(battery),
                TextStyle::new(12, 400),
                Rect::new(reading.right() - 88, reading.y, 88, reading.height),
                theme.text2,
            );
        }
    }

    pub(super) fn drawer_header(&mut self, content: &mut Content, row: Rect, marks: Marks) {
        if !self.draw_resources(content, row, marks)
            && let Some(battery) = marks.battery
        {
            self.battery_pill(content, row, battery);
        }

        let theme = &content.config.theme;

        for (slot, button) in marks.actions.buttons(row) {
            let state = State {
                focus: marks.focus == Some(slot),
                ..State::default()
            };

            button
                .pointer_tint(marks.tint(slot, crate::drawer::Zone::Body))
                .paint(&mut self.brush(&mut content.text, theme), state);
        }
    }

    fn draw_resources(&mut self, content: &mut Content, row: Rect, marks: Marks) -> bool {
        let Some(usage) = marks.usage else {
            return false;
        };

        let theme = &content.config.theme;
        let right = marks
            .actions
            .buttons(row)
            .last()
            .map_or(row.right(), |(_, button)| button.bounds().x - 8);
        let area = Rect::new(row.x, row.y + 2, right - row.x, row.height - 4);
        let battery = marks.battery.map(|(level, charging)| {
            Reading::new(IconKind::Battery { level, charging }, 180, Some(level)).tint(
                if level < 15 && !charging {
                    theme.danger
                } else {
                    theme.text1
                },
            )
        });

        paint_readings(
            &mut self.brush(&mut content.text, theme),
            area,
            [
                battery,
                Some(Reading::new(IconKind::Processor, 181, usage.cpu)),
                Some(Reading::new(IconKind::Memory, 182, usage.ram)),
            ],
        )
    }
}
