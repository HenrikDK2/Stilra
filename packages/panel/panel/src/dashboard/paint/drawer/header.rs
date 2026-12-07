use super::{Content, Marks, Painter, Rect, State, Style};
use stilra_raster::IconKind;
use stilra_ui::text::Style as TextStyle;
use stilra_ui::widgets::{Button, Reading, Slider, paint_readings};

impl Painter<'_> {
    pub(super) fn section_slider(&mut self, content: &mut Content, row: super::Row) {
        let control = crate::drawer::CONTROLS[row.slot];
        let Some(indicator) = row.indicator else {
            return;
        };

        let Some(level) = indicator.percent else {
            return;
        };

        let expander = crate::drawer::has_chevron(control);
        let theme = &content.config.theme;
        let y = row.rect.center().1 - 16;
        let track = crate::drawer::section_level_track(row.rect, expander);
        let mut brush = self.brush(&mut content.text, theme);

        if expander {
            Button::glyph(
                Rect::new(row.rect.x + 4, y, 32, 32),
                indicator.icon,
                100 + row.slot,
                18,
            )
            .pointer_tint(row.tint(super::Zone::Icon))
            .paint(&mut brush, State::default());
        }

        Slider::new(track, level)
            .knob(16)
            .focused(row.state.focus)
            .pointer_tint(0., 0., row.marks.track.map_or(0., |(_, tint)| tint))
            .paint(&mut brush);

        brush.label(
            &format!("{level}%"),
            Style::Caption,
            Rect::new(track.right() + 14, y, 36, 32),
            theme.text2,
        );

        if expander {
            Button::glyph(
                Rect::new(row.rect.right() - 36, y, 32, 32),
                IconKind::ChevronDown,
                120 + row.slot,
                14,
            )
            .pointer_tint(row.tint(super::Zone::Chevron))
            .paint(&mut brush, State::default());
        }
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
            self.round(badge, 16, theme.card, 0);
            self.icon(189, IconKind::Brightness, badge, 18, theme.text1);
            self.brush(&mut content.text, theme).label_left(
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
            self.round(badge, 16, theme.card, 0);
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
