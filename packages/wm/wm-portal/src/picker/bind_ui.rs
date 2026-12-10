//! Approval dialog for GlobalShortcuts: each shortcut with its trigger, an
//! editable trigger (press Enter or click, then the keys), Remember, Allow
//! and Deny. Rows start focused, so a stray Enter edits instead of allowing.
mod paint;
mod pointer;
mod search;

use super::{
    bind::{BindItem, BindOutcome},
    bind_keys,
    keys::Reply,
    ui::input::Key,
};

use crate::shortcuts::trigger::recordable_button;

use std::cell::Cell;
use stilra_ui::{Rect, interact::PointerFeedback, widgets::Modal};

use stilra_keymap::keysyms::{
    BACKSPACE, DELETE, DOWN, ESCAPE, KP_ENTER, LEFT, RETURN, RIGHT, SPACE, TAB, UP,
};

const ROW: i32 = 40;
const SEARCH: i32 = 32;
const REMEMBER: i32 = 24;
const GAP: i32 = 8;
const TRIGGER: i32 = 160;
const MANAGED_TRIGGER: i32 = 112;
const REMOVE: i32 = 80;
const MAX_ROWS: usize = 6;
/// Card chrome without rows: insets, one heading line, gaps and actions.
const CHROME: i32 = 128;
const MARGIN: i32 = 32;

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
    /// Card as last painted; hits follow what the user saw.
    modal: Cell<Option<Modal>>,
}

struct Areas {
    content: Rect,
    search: Option<Rect>,
    rows: Rect,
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
            modal: Cell::new(None),
        }
    }

    pub fn resize(&mut self, height: i32) {
        let room = height - MARGIN - CHROME - self.extras();
        self.rows = (room / ROW).clamp(1, MAX_ROWS as i32) as usize;
        self.focus_row(self.row);
    }

    /// Search only earns its space on a long list, or once the user asks for it.
    fn search_shown(&self) -> bool {
        self.items.len() > MAX_ROWS || self.edit == Edit::Search || !self.query.value().is_empty()
    }

    /// Height of the search field and remember row around the shortcut rows.
    fn extras(&self) -> i32 {
        let search = if self.search_shown() { SEARCH + GAP } else { 0 };
        let remember = if self.manage { 0 } else { GAP + REMEMBER };

        search + remember
    }

    fn title(&self) -> String {
        if self.manage {
            format!("Shortcuts for {}", self.app_id)
        } else {
            format!("Allow {} to set shortcuts?", self.app_id)
        }
    }

    fn content_height(&self) -> i32 {
        ROW * self.items.len().clamp(1, self.rows) as i32 + self.extras()
    }

    fn areas(&self) -> Option<Areas> {
        let modal = self.modal.get()?;
        let content = modal.content();
        let search = self
            .search_shown()
            .then(|| Rect::new(content.x, content.y, content.width, SEARCH));
        let top = search.map_or(content.y, |search| search.bottom() + GAP);
        let rows = ROW * self.items.len().clamp(1, self.rows) as i32;
        let rows = Rect::new(content.x, top, content.width, rows);
        let [deny, allow] = modal.buttons();

        Some(Areas {
            content,
            search,
            rows,
            remember: Rect::new(content.x, rows.bottom() + GAP, content.width, REMEMBER),
            deny,
            allow,
        })
    }

    /// Trigger button of visible row `index`, in one column at the trailing edge.
    fn trigger_area(&self, areas: &Areas, index: usize) -> Rect {
        let top = areas.rows.y + ROW * index as i32 + (ROW - 32) / 2;

        if self.manage {
            let right = areas.content.right() - REMOVE - GAP;
            Rect::new(right - MANAGED_TRIGGER, top, MANAGED_TRIGGER, 32)
        } else {
            Rect::new(areas.content.right() - TRIGGER, top, TRIGGER, 32)
        }
    }

    fn remove_area(&self, areas: &Areas, index: usize) -> Rect {
        let trigger = self.trigger_area(areas, index);

        Rect::new(trigger.right() + GAP, trigger.y, REMOVE, trigger.height)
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
}

fn next_zone(zone: Zone) -> Zone {
    match zone {
        Zone::Rows => Zone::Deny,
        Zone::Deny => Zone::Allow,
        Zone::Allow => Zone::Rows,
    }
}
