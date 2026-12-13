//! Approval dialog for GlobalShortcuts: each shortcut with its trigger, an
//! editable trigger (press Enter or click, then the keys), Remember, Allow
//! and Deny. Rows start focused, so a stray Enter edits instead of allowing.
mod modifiers;
mod paint;
mod pointer;
mod row;
mod search;

use super::{
    bind::{BindItem, BindOutcome, BindRequest},
    bind_keys,
    keys::Reply,
    ui::input::{Key, Navigation},
};

use stilra_wlclient::KeyMods;

use stilra_ui::{Rect, interact::PointerFeedback};

use stilra_keymap::keysyms::{
    BACKSPACE, DELETE, DOWN, ESCAPE, ISO_LEFT_TAB, KP_ENTER, LEFT, RETURN, RIGHT, SPACE, TAB, UP,
};

const ROW: i32 = 56;
const STACKED: i32 = 80;
const SEARCH: i32 = 32;
const REMEMBER: i32 = 28;
const GAP: i32 = 8;
const REMOVE: i32 = 80;
const MAX_ROWS: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Zone {
    Rows,
    Remember,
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
    Modifiers(usize),
    Option(usize),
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
    editor: Option<modifiers::Editor>,
    manage: bool,
    focus_available: bool,
    zone: Zone,
    remember: bool,
    nav: Navigation,
    pub mods: KeyMods,
    pub feedback: PointerFeedback<Hit>,
    /// Card as last painted; hits follow what the user saw.
    areas: Option<Areas>,
}

#[derive(Clone, Copy)]
struct Areas {
    search: Option<Rect>,
    rows: Rect,
    row_height: i32,
    remember: Rect,
    deny: Rect,
    allow: Rect,
}

impl BindUi {
    pub fn new(request: BindRequest) -> Self {
        let BindRequest {
            app_id,
            items,
            manage,
            focus_available,
            ..
        } = request;
        Self {
            app_id,
            matches: (0..items.len()).collect(),
            items,
            first: 0,
            rows: MAX_ROWS,
            query: stilra_ui::TextEdit::default(),
            edit: Edit::None,
            editor: None,
            manage,
            focus_available: focus_available && !manage,
            row: 0,
            zone: Zone::Rows,
            remember: true,
            nav: Navigation::Pointer,
            mods: KeyMods::NONE,
            feedback: PointerFeedback::default(),
            areas: None,
        }
    }

    /// Search only earns its space on a long list, or once the user asks for it.
    fn search_shown(&self) -> bool {
        self.items.len() > MAX_ROWS || self.edit == Edit::Search || !self.query.value().is_empty()
    }

    fn trigger_area(&self, areas: &Areas, index: usize) -> Rect {
        let remove = if self.manage { REMOVE + GAP } else { 0 };
        let rows = areas.rows;
        Rect::new(
            rows.x,
            rows.y + areas.row_height * index as i32,
            rows.width - remove,
            areas.row_height,
        )
    }

    fn remove_area(&self, areas: &Areas, index: usize) -> Rect {
        let trigger = self.trigger_area(areas, index);
        Rect::new(
            trigger.right(),
            trigger.y + (trigger.height - 32) / 2,
            REMOVE,
            32,
        )
    }

    pub fn key(&mut self, key: &Key) -> (Reply, Option<BindOutcome>) {
        self.nav = Navigation::Keyboard;
        self.feedback.track(None, stilra_wlclient::monotonic_ns());

        if self.editor.is_some() {
            self.modifier_key(key);
            return (Reply::Redraw, None);
        }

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
            TAB | ISO_LEFT_TAB => self.tab(key.mods.shift() || key.sym == ISO_LEFT_TAB),
            LEFT | RIGHT if matches!(self.zone, Zone::Deny | Zone::Allow) => {
                self.zone = if self.zone == Zone::Deny {
                    Zone::Allow
                } else {
                    Zone::Deny
                };
            }
            RETURN | KP_ENTER | SPACE => outcome = self.activate(),
            DELETE | BACKSPACE if self.zone == Zone::Rows => self.set_trigger(String::new()),
            _ if key.mods.ctrl() && matches!(key.sym, 0x46 | 0x66) => self.edit = Edit::Search,
            _ if self.zone == Zone::Rows && key.text == Some('m') => self.open_modifiers(self.row),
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
            Zone::Remember => {
                self.remember = !self.remember;
                None
            }
            Zone::Deny => Some(BindOutcome::Deny),
            Zone::Allow => Some(self.allow()),
        }
    }

    /// The next key press becomes the row's trigger; Escape gives up.
    fn capture(&mut self, key: &Key) {
        if key.sym == ESCAPE && key.mods.held() == KeyMods::NONE {
            self.edit = Edit::None;
        } else if let Some(trigger) = bind_keys::capture(key) {
            self.edit = Edit::None;
            self.set_trigger(trigger);
        }
    }

    /// Consumes the press only if it was recorded. Plain clicks still operate the dialog.
    pub fn button(&mut self, code: u32) -> bool {
        if self.edit == Edit::Trigger
            && let Some(trigger) = bind_keys::button(code, self.mods)
        {
            self.edit = Edit::None;
            self.set_trigger(trigger);
            return true;
        }

        false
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

    fn tab(&mut self, backward: bool) {
        use Zone::*;
        self.zone = match (self.zone, backward) {
            (Rows, false) if !self.manage => Remember,
            (Deny, true) if !self.manage => Remember,
            (Rows | Remember, false) | (Allow, true) => Deny,
            (Rows, true) | (Deny, false) => Allow,
            _ => Rows,
        };
    }
}
