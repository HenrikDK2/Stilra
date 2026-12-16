use crate::{Action, App, Hit, LEVELS, NICE, Process, Request, Scope, level, paint};
use stilra_app::ui::{Brush, Rect, widgets::DetailList};

pub(crate) mod command;
mod menu;
pub(crate) use menu::{Item, LEVEL_SPACE, Menu};

pub(crate) struct Dialog {
    pub bounds: Rect,
    pub title: String,
    pub lines: Vec<(String, String)>,
    pub cancel: Rect,
    pub confirm: Rect,
    pub action: Option<&'static str>,
    change: Option<Action>,
    page: usize,
    pub list: Option<DetailList>,
    pub pending_command: Option<command::Ticket>,
    pub body: Rect,
    pub copy: stilra_app::text_field::CopyStatus<usize>,
    pub targets: Vec<Rect>,
    pub header: i32,
    pub footer: i32,
}

impl Dialog {
    pub fn destructive(&self) -> bool {
        self.change.is_some()
    }

    fn new(title: String, lines: Vec<(String, String)>, action: Option<&'static str>) -> Self {
        Self {
            bounds: Rect::default(),
            title,
            lines,
            cancel: Rect::default(),
            confirm: Rect::default(),
            action,
            change: None,
            page: 0,
            list: None,
            pending_command: None,
            body: Rect::default(),
            copy: Default::default(),
            targets: Vec::new(),
            header: 58,
            footer: 70,
        }
    }

    // The final wrapped command is display-only, even after its asynchronous replacement.
    pub fn properties(&self) -> &[(String, String)] {
        if self.list.is_none() {
            return &[];
        }
        self.lines.split_last().map_or(&[], |(_, public)| public)
    }

    pub fn property(&self, index: usize) -> Option<&str> {
        let (_, value) = self.properties().get(index)?;
        (!value.is_empty() && value != paint::UNAVAILABLE).then_some(value)
    }

    pub fn place(&mut self, window: Rect) {
        if self.list.is_some() {
            // The first paint measures the value at the actual output scale.
            // Keep the previous hit geometry until that frame is ready.
            return;
        }
        let height = 140 + 28 * self.lines.len() as i32;
        let area = window.place((window.width - 32).min(440), height, 0.5, 0.5);
        self.buttons(area);
    }

    pub fn layout_details(&mut self, brush: &mut Brush, window: Rect, animate: bool) {
        let Some(list) = &mut self.list else {
            return;
        };
        let compact = window.height < 460;
        self.header = if compact { 48 } else { 56 };
        self.footer = if compact { 56 } else { 64 };
        let chrome = self.header + self.footer + 16;
        let width = (window.width - 32).min(568);
        let room = Rect::new(0, 0, width - 48, window.height - 32 - chrome);
        let height = list.layout(brush.text, brush.painter.scale(), room, &self.lines);
        list.scroll.set_animate(animate);
        let area = window.place(width, chrome + height, 0.5, 0.5);
        self.body = Rect::new(area.x + 24, area.y + self.header + 8, room.width, height);
        self.targets.clear();
        self.targets.extend(
            (0..self.lines.len().saturating_sub(1))
                .map(|index| list.property_target(brush.text, self.body, &self.lines, index)),
        );
        self.buttons(area);
    }

    fn buttons(&mut self, area: Rect) {
        let right = area.right() - 24;
        let y = area.bottom()
            - if self.destructive() {
                54
            } else {
                (self.footer + 32) / 2
            };
        self.bounds = area;
        self.confirm = if self.action.is_some() {
            Rect::new(right - 124, y, 124, 32)
        } else {
            Rect::default()
        };
        self.cancel = Rect::new(
            if self.confirm.is_empty() {
                right
            } else {
                self.confirm.x - 8
            } - 88,
            y,
            88,
            32,
        );
    }
}

fn details(process: &Process) -> Vec<(String, String)> {
    let scope = match process.scope {
        Scope::Application => "Applications",
        Scope::Background => "Background",
        Scope::System => "System",
    };
    let suffix = if process.protected() {
        " · Protected"
    } else {
        ""
    };
    vec![
        (
            "Process ID".into(),
            format!("{} · {scope}{suffix}", process.key.pid),
        ),
        ("Process name".into(), process.name.clone()),
        ("Main thread".into(), process.leader_description()),
        (
            "Priority".into(),
            format!("{} · nice {}", LEVELS[level(process.nice)], process.nice),
        ),
        ("Threads".into(), process.threads.to_string()),
        ("CPU".into(), paint::percent(process.cpu)),
        ("Memory".into(), paint::memory(process.memory)),
        ("Disk".into(), paint::rate(process.disk)),
    ]
}

impl App {
    pub fn dismiss(&mut self) {
        self.motion.closing_menu = self.menu.take();
        self.motion.closing_dialog = self.dialog.take();
        self.pressed = Hit::None;
        self.focus = self.opener;
        self.track_pointer();
    }

    pub fn show_details(&mut self, page: usize) {
        let Some(p) = self.targets().nth(page) else {
            return;
        };
        let multiple = self.count() > 1;
        let title = if multiple {
            format!("{} / {}   {}", page + 1, self.count(), p.display_name())
        } else {
            p.display_name().to_owned()
        };
        let mut dialog = Dialog::new(title, details(p), multiple.then_some("Next"));
        dialog
            .lines
            .push(("Command line".into(), "Loading…".into()));
        dialog.pending_command = Some(command::Ticket::new(p.key));
        dialog.list = Some(DetailList::default());
        dialog.page = page;
        self.dialog = Some(dialog);
        self.focus = Hit::Cancel;
        self.hover = Hit::None;
    }

    pub fn next_detail(&mut self, reverse: bool) {
        if self.count() < 2 {
            return;
        }
        if let Some(dialog) = &self.dialog
            && dialog.change.is_none()
        {
            let n = self.count();
            let page = (dialog.page + if reverse { n - 1 } else { 1 }) % n;
            let focus = self.focus;
            self.show_details(page);
            if !matches!(focus, Hit::Property(_)) {
                self.focus = focus;
            }
        }
    }

    fn confirm(&mut self, force: bool) {
        let count = self.eligible().count();
        if count == 0 {
            return;
        }
        let verb = if force { "Force end" } else { "End" };
        let label = if force {
            "Force end"
        } else if count == 1 {
            "End process"
        } else {
            "End processes"
        };
        let title = format!(
            "{verb} {count} process{}?",
            if count == 1 { "" } else { "es" }
        );
        let mut lines: Vec<_> = self
            .eligible()
            .take(4)
            .map(|p| (p.display_name().to_owned(), format!("PID {}", p.key.pid)))
            .collect();
        if count > lines.len() {
            lines.push((format!("And {} more", count - lines.len()), String::new()));
        }
        if self.count() > count {
            lines.push((
                "Protected · skipped".into(),
                (self.count() - count).to_string(),
            ));
        }
        let warning = if force {
            "Stops immediately. Unsaved changes will be lost."
        } else {
            "Unsaved changes may be lost."
        };
        lines.push((String::new(), warning.into()));
        let mut dialog = Dialog::new(title, lines, Some(label));
        dialog.change = Some(if force { Action::ForceEnd } else { Action::End });
        dialog.place(self.layout.bounds);
        self.dialog = Some(dialog);
        self.focus = Hit::Cancel;
        self.hover = Hit::None;
    }

    fn change(&mut self, action: Action) {
        if self.pending.is_some() {
            return;
        }
        let keys: Vec<_> = self
            .eligible()
            .filter(|p| match action {
                Action::Suspend => !p.suspended(),
                Action::Resume => p.suspended(),
                _ => true,
            })
            .map(|p| (p.key, p.uid))
            .collect();
        if keys.is_empty() {
            return;
        }
        let skipped = self.count() - keys.len();
        self.pending = Some(action);
        self.request = Some(Request::Change(action, keys, skipped));
    }

    pub fn popup_action(&mut self, hit: Hit) {
        if let Hit::Property(index) = hit {
            if let Some(value) = self.dialog.as_ref().and_then(|d| d.property(index)) {
                self.request = Some(Request::CopyProperty(index, value.to_owned()));
            }
            return;
        }
        if hit == Hit::Confirm
            && let Some(dialog) = &self.dialog
        {
            if let Some(action) = dialog.change {
                self.dismiss();
                self.change(action);
            } else {
                self.next_detail(false);
            }
            return;
        }
        // A submenu stays attached to its parent. All other actions close the popup.
        if hit != Hit::Menu(Item::Priority) {
            if self.menu.is_some() || self.dialog.is_some() {
                self.dismiss();
            } else {
                self.opener = self.focus;
            }
        }
        let item = match hit {
            Hit::Details => Item::Details,
            Hit::End => Item::End,
            Hit::Menu(item) => item,
            Hit::Level(i) => return self.change(Action::Priority(NICE[i])),
            _ => return,
        };
        match item {
            Item::Details => self.show_details(0),
            Item::Copy => self.copy(),
            Item::Priority => self.levels(true),
            Item::Suspend => self.change(Action::Suspend),
            Item::Resume => self.change(Action::Resume),
            Item::End => self.confirm(false),
            Item::ForceEnd => self.confirm(true),
        }
    }
}

#[cfg(test)]
mod tests;
