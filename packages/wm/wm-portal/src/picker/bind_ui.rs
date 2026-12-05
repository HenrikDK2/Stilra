//! Approval dialog for GlobalShortcuts: each shortcut with its trigger, an
//! editable trigger (press Enter or click, then the keys), Remember, Allow
//! and Deny. Rows start focused, so a stray Enter edits instead of allowing.
use super::{
    bind::{BindItem, BindOutcome},
    bind_keys,
    keys::Reply,
    ui::{
        dialog,
        input::{Key, Pointer},
        painter::{Painter, State},
        widgets::{Kind, SMALL},
    },
};

use crate::shortcuts::trigger::Trigger;

use stilra_ui::{Rect, text::Style};

use stilra_keymap::keysyms::{
    BACKSPACE, DELETE, DOWN, ESCAPE, KP_ENTER, LEFT, RETURN, RIGHT, SPACE, TAB, UP,
};

const WIDTH: i32 = 560;
const ROW: i32 = 48;
const HEADER: i32 = 92;
const FOOTER: i32 = 124;
const MAX_ROWS: usize = 6;
const TITLE: Style = Style::new(17, 650);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Zone {
    Rows,
    Deny,
    Allow,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    Trigger(usize),
    Remember,
    Deny,
    Allow,
}

pub struct BindUi {
    pub app_id: String,
    items: Vec<BindItem>,
    /// Row with the focus (and the first visible row follows it).
    row: usize,
    zone: Zone,
    capturing: bool,
    remember: bool,
    hover: Option<Hit>,
}

struct Areas {
    dialog: Rect,
    first: usize,
    remember: Rect,
    deny: Rect,
    allow: Rect,
}

impl BindUi {
    pub fn new(app_id: String, items: Vec<BindItem>) -> Self {
        Self {
            app_id,
            items,
            row: 0,
            zone: Zone::Rows,
            capturing: false,
            remember: true,
            hover: None,
        }
    }

    /// Dialog height for `rows` shown shortcuts.
    pub fn height(rows: usize) -> i32 {
        HEADER + ROW * rows.min(MAX_ROWS) as i32 + FOOTER
    }

    fn areas(&self, width: i32, height: i32) -> Areas {
        let wanted = (WIDTH, Self::height(self.items.len()));
        let dialog = dialog::frame(width, height, wanted, 16);
        let buttons = dialog.bottom() - 62;

        Areas {
            dialog,
            first: self.row.saturating_sub(MAX_ROWS - 1),
            remember: Rect::new(dialog.x + 24, buttons - 4, 36, 20),
            deny: Rect::new(dialog.right() - 24 - 110 - 12 - 110, buttons, 110, 40),
            allow: Rect::new(dialog.right() - 24 - 110, buttons, 110, 40),
        }
    }

    /// Trigger button of visible row `index`.
    fn trigger_area(areas: &Areas, index: usize) -> Rect {
        let top = areas.dialog.y + HEADER + ROW * (index - areas.first) as i32;

        Rect::new(areas.dialog.right() - 24 - 200, top + 6, 200, 32)
    }

    pub fn key(&mut self, key: &Key) -> (Reply, Option<BindOutcome>) {
        if self.capturing {
            self.capture(key);

            return (Reply::Redraw, None);
        }

        let mut outcome = None;

        match key.sym {
            ESCAPE => outcome = Some(BindOutcome::Deny),
            UP if self.zone != Zone::Rows => self.zone = Zone::Rows,
            UP => self.row = self.row.saturating_sub(1),
            DOWN if self.zone == Zone::Rows && self.row + 1 < self.items.len() => self.row += 1,
            TAB => self.zone = next_zone(self.zone),
            LEFT | RIGHT if self.zone != Zone::Rows => {
                self.zone = if self.zone == Zone::Deny {
                    Zone::Allow
                } else {
                    Zone::Deny
                };
            }
            RETURN | KP_ENTER | SPACE => outcome = self.activate(),
            DELETE | BACKSPACE if self.zone == Zone::Rows => self.set_trigger(String::new()),
            _ if key.text == Some('r') => self.remember = !self.remember,
            _ => {}
        }

        (Reply::Redraw, outcome)
    }

    /// Enter on the focused part.
    fn activate(&mut self) -> Option<BindOutcome> {
        match self.zone {
            Zone::Rows => {
                self.capturing = !self.items.is_empty();

                None
            }
            Zone::Deny => Some(BindOutcome::Deny),
            Zone::Allow => Some(self.allow()),
        }
    }

    /// The next key press becomes the row's trigger; Escape gives up.
    fn capture(&mut self, key: &Key) {
        if key.sym == ESCAPE {
            self.capturing = false;
        } else if let Some(trigger) = bind_keys::capture(key) {
            self.capturing = false;
            self.set_trigger(trigger);
        }
    }

    fn set_trigger(&mut self, trigger: String) {
        if let Some(item) = self.items.get_mut(self.row) {
            item.trigger = trigger;
            item.conflict = false;
        }
    }

    fn allow(&self) -> BindOutcome {
        BindOutcome::Allow {
            triggers: self
                .items
                .iter()
                .map(|item| (item.id.clone(), item.trigger.clone()))
                .collect(),
            remember: self.remember,
        }
    }

    pub fn pointer(
        &mut self,
        width: i32,
        height: i32,
        event: Pointer,
    ) -> (Reply, Option<BindOutcome>) {
        let areas = self.areas(width, height);

        let at = |x: i32, y: i32| {
            let shown = self.items.len().min(MAX_ROWS);

            (areas.first..areas.first + shown)
                .find(|&index| Self::trigger_area(&areas, index).contains(x, y))
                .map(Hit::Trigger)
                .or_else(|| areas.deny.contains(x, y).then_some(Hit::Deny))
                .or_else(|| areas.allow.contains(x, y).then_some(Hit::Allow))
                .or_else(|| {
                    let label = Rect::new(areas.remember.x, areas.remember.y, 240, 20);

                    label.contains(x, y).then_some(Hit::Remember)
                })
        };

        match event {
            Pointer::Move(x, y) => {
                let now = at(x, y);
                let changed = now != self.hover;

                self.hover = now;

                (if changed { Reply::Redraw } else { Reply::None }, None)
            }
            Pointer::Down(x, y) => (Reply::Redraw, self.click(at(x, y))),
            _ => (Reply::None, None),
        }
    }

    fn click(&mut self, hit: Option<Hit>) -> Option<BindOutcome> {
        match hit? {
            Hit::Trigger(index) => {
                self.row = index;
                self.zone = Zone::Rows;
                self.capturing = true;

                None
            }
            Hit::Remember => {
                self.remember = !self.remember;

                None
            }
            Hit::Deny => Some(BindOutcome::Deny),
            Hit::Allow => Some(self.allow()),
        }
    }

    pub fn paint(&self, painter: &mut Painter<'_>, width: i32, height: i32) {
        let areas = self.areas(width, height);
        let theme = painter.theme;
        let dialog = areas.dialog;

        painter.dialog(dialog);

        let title = format!("{} wants to set shortcuts", self.app_id);
        let title = painter.text.ellipsize(&title, TITLE, dialog.width - 48);

        painter.label(&title, TITLE, dialog.x + 24, dialog.y + 22, theme.text1);
        painter.label(
            "Enter or click a shortcut, then press its keys. Delete clears it.",
            SMALL,
            dialog.x + 24,
            dialog.y + 54,
            theme.text3,
        );

        self.paint_rows(painter, &areas);

        painter.toggle(areas.remember, self.remember, State::default());
        painter.label(
            "Remember my choice (R)",
            SMALL,
            areas.remember.right() + 12,
            areas.remember.y + 2,
            theme.text2,
        );

        let deny = State {
            hover: self.hover == Some(Hit::Deny),
            focus: self.zone == Zone::Deny,
            ..State::default()
        };

        let allow = State {
            hover: self.hover == Some(Hit::Allow),
            focus: self.zone == Zone::Allow,
            ..State::default()
        };

        painter.button(areas.deny, "Deny", Kind::Secondary, deny);
        painter.button(areas.allow, "Allow", Kind::Primary, allow);
    }

    fn paint_rows(&self, painter: &mut Painter<'_>, areas: &Areas) {
        let theme = painter.theme;
        let shown = self.items.len().min(MAX_ROWS);

        for index in areas.first..areas.first + shown {
            let item = &self.items[index];
            let area = Self::trigger_area(areas, index);
            let text_width = area.x - areas.dialog.x - 40;
            let label = painter.text.ellipsize(&item.description, SMALL, text_width);

            painter.label(&label, SMALL, areas.dialog.x + 24, area.y + 2, theme.text1);

            if item.conflict {
                painter.label(
                    "Taken by wm or another app",
                    SMALL,
                    areas.dialog.x + 24,
                    area.y + 18,
                    theme.danger,
                );
            }

            let focused = index == self.row && self.zone == Zone::Rows;
            let capturing = focused && self.capturing;

            let text = if capturing {
                "Press keys...".to_owned()
            } else {
                describe(&item.trigger)
            };

            let state = State {
                hover: self.hover == Some(Hit::Trigger(index)),
                focus: focused,
                ..State::default()
            };

            let kind = if capturing {
                Kind::Primary
            } else {
                Kind::Secondary
            };

            painter.button(area, &text, kind, state);
        }
    }
}

fn next_zone(zone: Zone) -> Zone {
    match zone {
        Zone::Rows => Zone::Deny,
        Zone::Deny => Zone::Allow,
        Zone::Allow => Zone::Rows,
    }
}

/// `Ctrl+Alt+A` for a trigger, "Not set" for none.
fn describe(trigger: &str) -> String {
    match Trigger::parse(trigger) {
        Some(parsed) => parsed.description,
        None if trigger.is_empty() => "Not set".to_owned(),
        None => trigger.to_owned(),
    }
}
