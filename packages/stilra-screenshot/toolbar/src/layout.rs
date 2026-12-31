use crate::{
    Action, Context, Controls, EXPORT_GROUP, Frame, GAP, HISTORY_GROUP, MODES, OptionsMenu, Rect,
    SIZE, TOOL_GROUP, TOOLS, Tool, Toolbar,
};

impl Toolbar {
    pub(crate) fn actions(&mut self, controls: Controls, tool: Tool) {
        let row = Frame::row(self.bar);
        let mut x = row.x;

        let available = (row.width - SIZE - GAP - 8).max(0);
        let total = self.mode_widths.iter().sum::<i32>().max(1);
        for (mode, width) in MODES.into_iter().zip(self.mode_widths) {
            let width = width * available.min(total) / total;
            self.push_item(Rect::new(x, row.y, width, SIZE), Action::Mode(mode));
            x += width + 4;
        }

        let options = Self::options_button(self.bar);
        self.push_item(options, Action::Options);
        self.dividers[0] = Some(Rect::new(options.x - GAP / 2, row.y, 1, SIZE));

        let Some(editor_bar) = self.editor_bar else {
            return;
        };

        let row = Frame::row(editor_bar);
        let compact = editor_bar.height > 48;
        let center = editor_bar.center().0;
        let tool_width = TOOL_GROUP.min(row.width) / TOOLS.len() as i32;

        let tool_x = if compact {
            center - 5 * tool_width
        } else {
            row.x
        };

        for (index, action) in TOOLS.into_iter().enumerate() {
            let x = tool_x + index as i32 * tool_width;
            self.push_item(Rect::new(x, row.y, tool_width, SIZE), action);
        }

        let history_x = if compact {
            center - (HISTORY_GROUP + GAP + EXPORT_GROUP) / 2
        } else {
            tool_x + TOOL_GROUP + GAP
        };
        let y = row.y + if compact { 40 } else { 0 };
        self.push_item(Rect::new(history_x, y, SIZE, SIZE), Action::Undo);
        self.push_item(Rect::new(history_x + SIZE, y, SIZE, SIZE), Action::Redo);

        let export_x = history_x + HISTORY_GROUP + GAP;
        self.push_item(Rect::new(export_x, y, 60, SIZE), Action::Copy);
        self.push_item(Rect::new(export_x + 64, y, 64, SIZE), Action::Save);
        self.push_item(Rect::new(export_x + 128, y, SIZE, SIZE), Action::SaveAs);

        if !compact {
            self.dividers[1] = Some(Rect::new(history_x - GAP / 2, y, 1, SIZE));
        }

        self.dividers[2] = Some(Rect::new(export_x - GAP / 2, y, 1, SIZE));

        if controls.style
            && controls.options == OptionsMenu::Closed
            && tool != Tool::Select
            && let Some((anchor, _)) = self
                .items()
                .iter()
                .find(|(_, action)| *action == Action::Tool(tool))
        {
            self.context = Some(Context::new(
                *anchor,
                self.panel,
                self.bounds,
                tool.effect(),
            ));
        }
    }
}
