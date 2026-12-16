//! Revoke owns its clearing verdict until the old approval can no longer finish.
use super::{Approval, GlobalShortcuts, Item, Pending, Trigger, Verdict, WmLink};
use crate::picker::Picker;

impl Verdict {
    pub(super) fn waiting(self) -> bool {
        matches!(self, Self::Waiting | Self::Retiring(_))
    }

    pub(super) fn answer(&mut self, bound: bool) {
        *self = match *self {
            Self::Waiting if bound => Self::Bound,
            Self::Waiting => Self::Rejected,
            Self::Retiring(remaining) if remaining > 1 => Self::Retiring(remaining - 1),
            Self::Retiring(_) => Self::Retired,
            terminal => terminal,
        };
    }
}

impl Item {
    fn retire(&mut self, session: &str, wm: Option<&mut WmLink>) -> bool {
        if matches!(self.verdict, Verdict::Retiring(_) | Verdict::Retired) {
            return false;
        }

        let clear = Trigger::parse(&self.trigger).is_some();
        let mut remaining = u8::from(self.verdict == Verdict::Waiting);
        self.trigger.clear();
        self.trigger_description.clear();
        self.edited = false;

        // Blank/invalid originals already requested a clear when they were bound.
        if clear && let Some(wm) = wm.filter(|wm| wm.shortcuts_supported()) {
            wm.bind_shortcut(session, &self.id, "");
            remaining += 1;
        }
        self.verdict = if remaining == 0 {
            Verdict::Retired
        } else {
            Verdict::Retiring(remaining)
        };
        true
    }
}

impl Pending {
    fn retire(&mut self, id: &str, wm: Option<&mut WmLink>) -> bool {
        if matches!(self.approval, Approval::Needed | Approval::Focused) {
            return false;
        }
        self.items
            .iter_mut()
            .find(|item| item.id == id)
            .is_some_and(|item| item.retire(&self.session, wm))
    }
}

impl GlobalShortcuts {
    pub(in crate::shortcuts) fn retire_pending(
        &mut self,
        app_id: &str,
        id: &str,
        mut wm: Option<&mut WmLink>,
        picker: &mut dyn Picker,
    ) -> Vec<Pending> {
        let mut ready = Vec::new();
        let mut index = 0;
        while let Some(pending) = self.pending.get_mut(index) {
            let changed = self
                .sessions
                .get(&pending.session)
                .is_some_and(|session| session.app_id == app_id)
                && pending.retire(id, wm.as_deref_mut());

            if changed && pending.asking {
                picker.close_bind(pending.ticket);
                self.next_ticket += 1;
                pending.ticket = self.next_ticket;
                pending.asking = false;
                pending.approval = Approval::Reopened;
            }

            if changed
                && pending.focus_available.is_some()
                // perf-ok: security-sensitive path
                && !pending.items.iter().any(|item| item.verdict.waiting())
            {
                ready.push(self.pending.remove(index));
            } else {
                index += 1;
            }
        }
        ready
    }
}

#[cfg(test)]
mod fixture;
#[cfg(test)]
mod ready_tests;
#[cfg(test)]
mod tests;
