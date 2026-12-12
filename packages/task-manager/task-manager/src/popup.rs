use crate::{Action, App, Hit, LEVELS, NICE, Process, Request, Scope, level, paint};
use stilra_app::{ui::Rect, wl::KeyMods};

const MENU_WIDTH: i32 = 232;
const LEVEL_WIDTH: i32 = 166;
const GAP: i32 = 8;
const MARGIN: i32 = 8;
pub(crate) const LEVEL_SPACE: i32 = LEVEL_WIDTH + GAP + MARGIN;

pub(crate) struct Menu {
    pub bounds: Rect,
    pub title: String,
    pub items: [Rect; 7],
    pub levels: Option<Rect>,
    pub choices: [Rect; 5],
    pub checked: Option<usize>,
}

pub(crate) struct Dialog {
    pub bounds: Rect,
    pub title: String,
    pub lines: Vec<(String, String)>,
    pub cancel: Rect,
    pub confirm: Rect,
    pub action: Option<&'static str>,
    change: Option<Action>,
    page: usize,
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
        }
    }

    pub fn place(&mut self, window: Rect) {
        let height = 140 + 28 * self.lines.len() as i32;
        let area = window.place((window.width - 32).min(440), height, 0.5, 0.5);
        let right = area.right() - 24;
        let y = area.bottom() - 54;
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
        ("Status".into(), process.status.into()),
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

    pub fn open_menu(&mut self, index: usize, x: i32, y: i32) {
        if !self.selected(index) {
            self.select(index, KeyMods::NONE);
        }
        let p = self.row(index);
        let checked = self
            .eligible()
            .map(|p| level(p.nice))
            .next()
            .filter(|&value| self.eligible().all(|p| level(p.nice) == value));
        let skipped = self.count() - self.eligible().count();
        let title = match (self.count(), skipped) {
            (1, 0) => p.name.clone(),
            (1, _) => format!("{} · Protected", p.name),
            (n, 0) => format!("{n} selected"),
            (n, _) => format!("{n} selected · {skipped} protected"),
        };
        let bounds = self.layout.bounds;
        let x = x.clamp(MARGIN, (bounds.width - MENU_WIDTH - MARGIN).max(MARGIN));
        // Reserve a complete side for the submenu before the parent opens.
        let x = if x < LEVEL_SPACE {
            x.min((bounds.width - MENU_WIDTH - LEVEL_SPACE).max(8))
        } else {
            x
        };
        let y = y.clamp(8, (bounds.height - 323).max(8));
        self.cursor = Some(p.key);
        self.opener = Hit::Row(index);
        self.menu = Some(Menu {
            bounds: Rect::new(x, y, MENU_WIDTH, 315),
            title,
            items: [47, 81, 126, 160, 194, 239, 273].map(|dy| Rect::new(x + 7, y + dy, 218, 34)),
            levels: None,
            choices: Default::default(),
            checked,
        });
        self.focus = Hit::Item(0);
        self.hover = Hit::None;
        self.pressed = Hit::None;
    }

    pub fn levels(&mut self, keyboard: bool) {
        if !self.enabled(Hit::Item(2)) {
            return;
        }
        let Some(menu) = &mut self.menu else {
            return;
        };
        let window = self.layout.bounds;
        let x = if menu.bounds.right() + LEVEL_SPACE <= window.width {
            menu.bounds.right() + GAP
        } else {
            (menu.bounds.x - LEVEL_WIDTH - GAP).max(MARGIN)
        };
        let y = (menu.items[2].y - 7).clamp(8, (window.height - 192).max(8));
        menu.levels = Some(Rect::new(x, y, LEVEL_WIDTH, 184));
        menu.choices =
            std::array::from_fn(|i| Rect::new(x + 7, y + 7 + (4 - i as i32) * 34, 152, 34));
        if keyboard {
            self.focus = Hit::Level(menu.checked.unwrap_or(4));
        }
    }

    pub fn show_details(&mut self, page: usize) {
        let Some(p) = self.targets().nth(page) else {
            return;
        };
        let multiple = self.count() > 1;
        let title = if multiple {
            format!("{} / {}   {}", page + 1, self.count(), p.name)
        } else {
            p.name.clone()
        };
        let mut dialog = Dialog::new(title, details(p), multiple.then_some("Next"));
        dialog.page = page;
        dialog.place(self.layout.bounds);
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
            self.focus = focus;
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
            .map(|p| (p.name.clone(), format!("PID {}", p.key.pid)))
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
            .map(|p| p.key)
            .collect();
        if keys.is_empty() {
            return;
        }
        let skipped = self.count() - keys.len();
        self.pending = Some(action);
        self.request = Some(Request::Change(action, keys, skipped));
    }

    pub fn popup_action(&mut self, hit: Hit) {
        if hit == Hit::Item(2) {
            self.levels(true);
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
        if self.menu.is_some() || self.dialog.is_some() {
            self.dismiss();
        } else {
            self.opener = self.focus;
        }
        match hit {
            Hit::Details | Hit::Item(0) => self.show_details(0),
            Hit::Item(1) => self.copy(),
            Hit::Item(3) => self.change(Action::Suspend),
            Hit::Item(4) => self.change(Action::Resume),
            Hit::End | Hit::Item(5) => self.confirm(false),
            Hit::Item(6) => self.confirm(true),
            Hit::Level(i) => self.change(Action::Priority(NICE[i])),
            _ => {}
        }
    }
}
