//! Pointer input for the shortcuts dialog: hit testing, clicks and row scrolling.

use super::{BindUi, Edit, Hit, Zone};
use crate::{bind::BindOutcome, keys::Reply, ui::input::Pointer};

use stilra_ui::interact::{PointerFeedback, PointerHit};

impl BindUi {
    pub fn pointer_hit(&self, _: i32, _: i32, x: i32, y: i32) -> PointerHit<Hit> {
        if let Some(editor) = &self.editor {
            return editor.hit(x, y);
        }
        let Some(areas) = self.areas else {
            return PointerHit::None;
        };

        if self.query.pointer_dragging() || areas.search.is_some_and(|area| area.contains(x, y)) {
            return PointerHit::Text;
        }

        let hit = self
            .visible()
            .find(|(row, _)| self.trigger_area(&areas, row - self.first).contains(x, y))
            .map(|(row, index)| {
                let area = self.trigger_area(&areas, row - self.first);
                if !self.items[index].trigger.is_empty()
                    && Self::modifiers_area(area).contains(x, y)
                {
                    Hit::Modifiers(row)
                } else {
                    Hit::Trigger(row)
                }
            })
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
            .or_else(|| (!self.manage && areas.remember.contains(x, y)).then_some(Hit::Remember));

        hit.map_or(PointerHit::None, PointerHit::Action)
    }

    pub fn pointer(
        &mut self,
        width: i32,
        height: i32,
        event: Pointer,
    ) -> (Reply, Option<BindOutcome>) {
        self.nav = super::Navigation::Pointer;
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
            Pointer::Scroll(_) if self.editor.is_none() && event.scroll_step() != 0 => {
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
            Hit::Modifiers(row) => {
                self.open_modifiers(row);
                None
            }
            Hit::Option(index) => {
                self.modifier_action(index);
                None
            }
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
