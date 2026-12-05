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

    fn snapshot(control: Option<Control>, services: &Services) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut add = |label, action, active| {
            rows.push(Row {
                label,
                action,
                active,
            })
        };

        match control {
            Some(Control::Volume) => {
                let audio = services.media.audio();

                for sink in &audio.outputs {
                    add(
                        sink.label.clone(),
                        Some(Action::Output(sink.name.clone())),
                        audio.default_name.as_ref() == Some(&sink.name),
                    );
                }
            }
            Some(Control::Wifi) => {
                if let Some(network) = services.system.network() {
                    let active = network.active_wifi();

                    for ap in network.access_points() {
                        let ssid: Vec<_> = ap.ssid().collect();
                        let action = (ap.open || network.saved_profile(&ap).is_some())
                            .then(|| Action::Network(ap.path.to_owned()));
                        add(
                            String::from_utf8_lossy(&ssid).into_owned(),
                            action,
                            active.as_ref().is_some_and(|point| point.path == ap.path),
                        );
                    }
                }
            }
            Some(Control::Vpn) => {
                if let Some(network) = services.system.network() {
                    for vpn in network.vpns() {
                        add(
                            vpn.name.to_owned(),
                            Some(Action::Vpn(vpn.path.to_owned())),
                            vpn.active.is_some(),
                        );
                    }
                }
            }
            Some(Control::Bluetooth) => {
                if let Some(adapter) = services.system.bluetooth() {
                    for name in adapter.connected_devices() {
                        add(name.to_owned(), None, true);
                    }
                }
            }
            Some(Control::Notifications) => {
                let notifications = services.media.notifications();

                for entry in notifications.history().iter().filter(|entry| entry.open) {
                    add(entry.summary.clone(), None, false);

                    if !entry.body.is_empty() {
                        add(entry.body.clone(), None, false);
                    }

                    for action in &entry.actions {
                        let command = if action.key == "inline-reply" {
                            Action::Reply(entry.id)
                        } else {
                            Action::Notify(entry.id, action.key.clone())
                        };
                        add(action.label.clone(), Some(command), false);
                    }

                    add("Mark read".into(), Some(Action::Dismiss(entry.id)), false);
                }

                add(
                    "Do not disturb".into(),
                    Some(Action::Dnd(!notifications.dnd())),
                    notifications.dnd(),
                );
            }
            _ => {}
        }

        rows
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

        let rows = Options::snapshot(control, services);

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
