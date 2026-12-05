mod rows;

use crate::{
    popup::{Control, Detail},
    screen::Screen,
    services::Services,
};

use stilra_raster::IconKind;

/// What the open text entry of a detail list is for.
#[derive(Clone, PartialEq)]
pub enum Prompt {
    /// Inline reply to notification `id`.
    Reply(u32),
    /// Password for the Wi-Fi access point at this path.
    Password(String),
}

/// What the rail popups paint besides the shared content.
pub struct DetailData<'a> {
    pub desktop: &'a crate::desktop::Desktop,
    pub menu: Option<&'a crate::app_menu::AppMenu>,
    pub tip: Option<&'a crate::app_tip::Tip>,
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
    /// A secured Wi-Fi network without a saved profile: asks for its password.
    Secure(String),
    Notify(u32, String),
    /// Mark every open notification read.
    ClearAll,
}

/// How a detail list row looks and whether the keyboard can select it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Selectable entry: a network, device, output or action.
    Item,
    /// Small heading between groups.
    Section,
    /// Plain information line.
    Text,
    /// Volume of one application: Pulse stream index, level in percent and mute state.
    Level(u32, u8, bool),
}

#[derive(PartialEq)]
pub struct Row {
    pub label: String,
    pub action: Option<Action>,
    /// Connected, default or current: painted with a check mark.
    pub active: bool,
    pub kind: Kind,
    pub icon: Option<IconKind>,
    /// Theme icon name of the application a volume row belongs to.
    pub app_icon: Option<String>,
    /// Painted with a lock at the right end.
    pub secured: bool,
    /// Short state text at the right end, such as "Paired".
    pub note: &'static str,
}

impl Row {
    pub fn selectable(&self) -> bool {
        self.kind == Kind::Item
    }
}

#[derive(Default)]
pub struct Options {
    pub control: Option<Control>,
    pub rows: Vec<Row>,
    pub selected: usize,
    /// Text entry open in the list, and what it is for.
    pub reply: Option<(Prompt, String)>,
    /// The selection moved by key: it is highlighted until the pointer moves over a row.
    pub keyboard: bool,
}

impl Options {
    /// Next selectable row after `from` (or before it when `forward` is false), staying
    /// put at either end.
    pub fn step(&self, from: usize, forward: bool) -> usize {
        let found = if forward {
            (from + 1..self.rows.len()).find(|&index| self.rows[index].selectable())
        } else {
            (0..from).rev().find(|&index| self.rows[index].selectable())
        };

        found.unwrap_or(from)
    }

    /// The first selectable row, or 0.
    pub fn first_selectable(&self) -> usize {
        self.rows.iter().position(Row::selectable).unwrap_or(0)
    }
}

impl Screen {
    pub fn refresh_details(&mut self, services: &Services, service_event: bool) {
        let control = match self.detail {
            Some(Detail::Status(control)) => Some(control),
            _ => None,
        };

        let switched = self.options.control != control;

        if !switched && (!service_event || control.is_none()) {
            return;
        }

        let rows = rows::snapshot(control, services);

        if !switched && rows == self.options.rows {
            return;
        }

        // The selection follows its row when the list reorders, for example after a scan.
        let previous = self.options.rows.get(self.options.selected);
        let kept = previous.and_then(|old| {
            rows.iter()
                .position(|row| row.selectable() && row.label == old.label)
        });

        self.options.control = control;
        self.options.rows = rows;
        self.options.selected = match (switched, kept) {
            (false, Some(index)) => index,
            _ => self.options.first_selectable(),
        };

        if switched {
            self.options.reply = None;
        }

        self.damage_detail();
    }

    pub fn damage_detail(&mut self) {
        if self.drawer.is_some()
            && let Some(rail) = &self.rail
        {
            self.dirty[rail.widgets.len() + 3] = true;
        }
    }

    pub fn choose(&mut self) {
        let Some(row) = self.options.rows.get(self.options.selected) else {
            return;
        };

        let Some(action) = row.action.clone() else {
            return;
        };

        match action {
            Action::Reply(id) => self.options.reply = Some((Prompt::Reply(id), String::new())),
            Action::Secure(path) => {
                self.options.reply = Some((Prompt::Password(path), String::new()));
            }
            action => self.commands.push(crate::drawer::Command::Choose(action)),
        }

        self.damage_detail();
    }
}
