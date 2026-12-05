mod rows;

use crate::{
    popup::{Control, Detail},
    screen::Screen,
    services::Services,
};

use stilra_ui::Rect;

pub struct DetailData<'a> {
    pub desktop: &'a crate::desktop::Desktop,
    pub options: &'a Options,
    pub calendar: &'a crate::calendar::Calendar,
    pub live: &'a mut crate::live::Capture,
}

#[derive(Clone, PartialEq)]
pub enum Action {
    Output(String),
    Network(String),
    Vpn(String),
    Dismiss(u32),
    Reply(u32),
    Notify(u32, String),
    Dnd(bool),
}

#[derive(PartialEq)]
pub struct Row {
    pub label: String,
    pub action: Option<Action>,
    pub active: bool,
}

#[derive(Default)]
pub struct Options {
    pub control: Option<Control>,
    pub rows: Vec<Row>,
    pub selected: usize,
    pub reply: Option<(u32, String)>,
}

impl Options {
    pub fn first(&self) -> usize {
        self.selected.saturating_sub(2)
    }

    pub fn row_rect(area: Rect, row: usize) -> Rect {
        let height = ((area.height - 30) / 3).clamp(1, 32);
        Rect::new(
            area.x + 12,
            area.y + 26 + row as i32 * height,
            area.width - 24,
            height,
        )
    }
}

impl Screen {
    pub fn refresh_details(&mut self, services: &Services, service_event: bool) {
        let control = match self.detail {
            Some(Detail::Status(control)) => Some(control),
            _ => None,
        };

        let switched = self.options.control != control;

        if !switched && self.pending_reply.is_none() && (!service_event || control.is_none()) {
            return;
        }

        let rows = rows::snapshot(control, services);

        if switched || rows != self.options.rows {
            self.options.control = control;
            self.options.selected = if switched {
                0
            } else {
                self.options.selected.min(rows.len().saturating_sub(1))
            };

            if switched {
                self.options.reply = None;
            }

            self.options.rows = rows;
            self.damage_detail();
        }

        if let Some(id) = self.pending_reply.take()
            && let Some(index) =
                self.options.rows.iter().position(
                    |row| matches!(row.action, Some(Action::Reply(target)) if target == id),
                )
        {
            self.options.selected = index;
            self.options.reply = Some((id, String::new()));
            self.damage_detail();
        }
    }

    pub fn damage_detail(&mut self) {
        if self.inline_detail()
            && let Some(rail) = &self.rail
        {
            self.dirty[rail.widgets.len() + 3] = true;
        }

        if let Some(popup) = &mut self.popup {
            popup.dirty = true;
        }
    }

    pub fn choose(&mut self) {
        if let Some(action) = self
            .options
            .rows
            .get(self.options.selected)
            .and_then(|row| row.action.clone())
        {
            match action {
                Action::Reply(id) => self.options.reply = Some((id, String::new())),
                action => self.commands.push(crate::drawer::Command::Choose(action)),
            }

            self.damage_detail();
        }
    }
}
