//! Approval dialog for GlobalShortcuts: each shortcut with its trigger, an
//! editable trigger (press Enter or click, then the keys), Remember, Allow
//! and Deny. Rows start focused, so a stray Enter edits instead of allowing.
mod paint;
mod search;

use super::{
    bind::{BindItem, BindOutcome},
    bind_keys,
    keys::Reply,
    ui::{
        dialog,
        input::{Key, Pointer},
    },
};

use crate::shortcuts::trigger::recordable_button;

use stilra_ui::{
    Rect,
    interact::{PointerFeedback, PointerHit},
};

use stilra_keymap::keysyms::{
    BACKSPACE, DELETE, DOWN, ESCAPE, KP_ENTER, LEFT, RETURN, RIGHT, SPACE, TAB, UP,
};

const WIDTH: i32 = 560;
const ROW: i32 = 48;
const HEADER: i32 = 118;
const FOOTER: i32 = 124;
const MAX_ROWS: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Zone {
    Rows,
    Deny,
    Allow,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Edit {
    None,
    Search,
    Trigger,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Hit {
    Trigger(usize),
    Remove(usize),
    Remember,
    Deny,
    Allow,
}

pub struct BindUi {
    pub app_id: String,
    items: Vec<BindItem>,
    /// Row with the focus (and the first visible row follows it).
    row: usize,
    first: usize,
    rows: usize,
    matches: Vec<usize>,
    query: stilra_ui::TextEdit,
    edit: Edit,
    manage: bool,
    zone: Zone,
    remember: bool,
    pub feedback: PointerFeedback<Hit>,
}

struct Areas {
    dialog: Rect,
    search: Rect,
    remember: Rect,
    deny: Rect,
    allow: Rect,
}

impl BindUi {
    pub fn new(app_id: String, items: Vec<BindItem>, manage: bool) -> Self {
        Self {
            app_id,
            matches: (0..items.len()).collect(),
            items,
            first: 0,
            rows: MAX_ROWS,
            query: stilra_ui::TextEdit::default(),
            edit: Edit::None,
            manage,
            row: 0,
            zone: Zone::Rows,
            remember: true,
            feedback: PointerFeedback::default(),
        }
    }

    pub fn resize(&mut self, height: i32) {
        let room = height - 32 - HEADER - FOOTER;
        self.rows = (room / ROW).clamp(1, MAX_ROWS as i32) as usize;
        self.focus_row(self.row);
    }

    fn areas(&self, width: i32, height: i32) -> Areas {
        let rows = self.items.len().clamp(1, self.rows) as i32;
        let wanted = (WIDTH, HEADER + ROW * rows + FOOTER);
        let dialog = dialog::frame(width, height, wanted, 16);
        let buttons = dialog.bottom() - 62;

        Areas {
            dialog,
            search: Rect::new(dialog.x + 24, dialog.y + 75, dialog.width - 48, 32),
            remember: Rect::new(dialog.x + 24, buttons - 4, 36, 20),
            deny: Rect::new(dialog.right() - 24 - 110 - 12 - 110, buttons, 110, 40),
            allow: Rect::new(dialog.right() - 24 - 110, buttons, 110, 40),
        }
    }

    /// Trigger button of visible row `index`.
    fn trigger_area(&self, areas: &Areas, index: usize) -> Rect {
        let top = areas.dialog.y + HEADER + ROW * (index) as i32;

        let width = if self.manage { 112 } else { 200 };

        Rect::new(areas.dialog.right() - 24 - 200, top + 6, width, 32)
    }

    fn remove_area(&self, areas: &Areas, index: usize) -> Rect {
        let trigger = self.trigger_area(areas, index);

        Rect::new(trigger.right() + 8, trigger.y, 80, trigger.height)
    }

    pub fn key(&mut self, key: &Key) -> (Reply, Option<BindOutcome>) {
        self.feedback.track(None, stilra_wlclient::monotonic_ns());

        if self.edit == Edit::Trigger {
            self.capture(key);

            return (Reply::Redraw, None);
        }

        if self.edit == Edit::Search {
            return self.search_key(key);
        }

        let mut outcome = None;

        match key.sym {
            ESCAPE => outcome = Some(BindOutcome::Deny),
            UP if self.zone != Zone::Rows => self.zone = Zone::Rows,
            UP => self.focus_row(self.row.saturating_sub(1)),
            DOWN if self.zone == Zone::Rows => self.focus_row(self.row + 1),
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
            _ if key.mods.ctrl() && matches!(key.sym, 0x46 | 0x66) => self.edit = Edit::Search,
            _ if !self.manage && key.text == Some('r') => self.remember = !self.remember,
            _ => {}
        }

        (Reply::Redraw, outcome)
    }

    /// Enter on the focused part.
    fn activate(&mut self) -> Option<BindOutcome> {
        match self.zone {
            Zone::Rows => {
                if !self.matches.is_empty() {
                    self.edit = Edit::Trigger;
                }

                None
            }
            Zone::Deny => Some(BindOutcome::Deny),
            Zone::Allow => Some(self.allow()),
        }
    }

    /// The next key press becomes the row's trigger; Escape gives up.
    fn capture(&mut self, key: &Key) {
        if key.sym == ESCAPE {
            self.edit = Edit::None;
        } else if let Some(trigger) = bind_keys::capture(key) {
            self.edit = Edit::None;
            self.set_trigger(trigger);
        }
    }

    /// A pointer button went down: while a trigger is being recorded it becomes
    /// the trigger (left and right are clicks and never recorded).
    pub fn button(&mut self, code: u32) -> (Reply, Option<BindOutcome>) {
        match recordable_button(code).filter(|_| self.edit == Edit::Trigger) {
            Some(trigger) => {
                self.edit = Edit::None;
                self.set_trigger(trigger.to_owned());

                (Reply::Redraw, None)
            }
            None => (Reply::None, None),
        }
    }

    fn set_trigger(&mut self, trigger: String) {
        if let Some(&index) = self.matches.get(self.row) {
            let item = &mut self.items[index];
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

    fn focus_row(&mut self, row: usize) {
        self.row = row.min(self.matches.len().saturating_sub(1));
        self.first = self
            .first
            .min(self.row)
            .max(self.row.saturating_sub(self.rows - 1));
    }

    fn visible(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.matches
            .iter()
            .copied()
            .enumerate()
            .skip(self.first)
            .take(self.rows)
    }

    fn remember_area(areas: &Areas) -> Rect {
        Rect::new(areas.remember.x, areas.remember.y, 240, 20)
    }

    pub fn pointer_hit(&self, width: i32, height: i32, x: i32, y: i32) -> PointerHit<Hit> {
        let areas = self.areas(width, height);

        if self.query.pointer_dragging() || areas.search.contains(x, y) {
            return PointerHit::Text;
        }

        let hit = self
            .visible()
            .find(|(row, _)| self.trigger_area(&areas, row - self.first).contains(x, y))
            .map(|(row, _)| Hit::Trigger(row))
            .or_else(|| {
                self.manage
                    .then(|| {
                        self.visible().find(|(row, index)| {
                            !self.items[*index].trigger.is_empty()
                                && self.remove_area(&areas, row - self.first).contains(x, y)
                        })
                    })
                    .flatten()
                    .map(|(row, _)| Hit::Remove(row))
            })
            .or_else(|| areas.deny.contains(x, y).then_some(Hit::Deny))
            .or_else(|| areas.allow.contains(x, y).then_some(Hit::Allow))
            .or_else(|| {
                (!self.manage && Self::remember_area(&areas).contains(x, y))
                    .then_some(Hit::Remember)
            });

        hit.map_or(PointerHit::None, PointerHit::Action)
    }

    pub fn pointer(
        &mut self,
        width: i32,
        height: i32,
        event: Pointer,
    ) -> (Reply, Option<BindOutcome>) {
        let mut feedback = self.feedback;
        let (changed, action) =
            event.feedback(&mut feedback, |x, y| self.pointer_hit(width, height, x, y));
        self.feedback = feedback;

        if let Some(action) = action {
            return (Reply::Redraw, self.click(action));
        }

        match event {
            Pointer::Down(x, y) if self.pointer_hit(width, height, x, y) == PointerHit::Text => {
                self.focus_search();
                (Reply::Redraw, None)
            }
            Pointer::Scroll(_) if event.scroll_step() != 0 => {
                let last = self.matches.len().saturating_sub(self.rows);
                self.first = self
                    .first
                    .saturating_add_signed(event.scroll_step() as isize)
                    .min(last);
                self.row = self.row.clamp(self.first, self.first + self.rows - 1);

                if self.edit == Edit::Trigger {
                    self.edit = Edit::None;
                }

                self.feedback = PointerFeedback::default();

                (Reply::Redraw, None)
            }
            _ if changed => (Reply::Redraw, None),
            _ => (Reply::None, None),
        }
    }

    fn click(&mut self, hit: Hit) -> Option<BindOutcome> {
        self.edit = Edit::None;

        match hit {
            Hit::Remove(row) => {
                self.focus_row(row);
                self.zone = Zone::Rows;
                self.set_trigger(String::new());
                self.feedback.track(None, stilra_wlclient::monotonic_ns());

                None
            }
            Hit::Trigger(index) => {
                self.row = index;
                self.zone = Zone::Rows;
                self.edit = Edit::Trigger;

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
}

fn next_zone(zone: Zone) -> Zone {
    match zone {
        Zone::Rows => Zone::Deny,
        Zone::Deny => Zone::Allow,
        Zone::Allow => Zone::Rows,
    }
}
