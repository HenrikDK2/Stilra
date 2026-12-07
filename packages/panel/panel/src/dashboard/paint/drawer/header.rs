use super::{Content, Marks, Painter, Rect, State};
use stilra_raster::IconKind;
use stilra_ui::widgets::{Reading, paint_readings};

impl Painter<'_> {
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
