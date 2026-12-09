//! Eased checkbox and dropdown states of the Permissions tab.

use stilra_app::ui::{interact::Ease, widgets::Checkbox};

use super::{State, actions::Target, pages::permissions::permission_bit};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Slot {
    /// A checkbox's checked amount.
    Check(Target),
    /// The owner (false) or group (true) dropdown while its account list is open.
    Open(bool),
    /// An edit is running: controls look disabled.
    Busy,
}

#[derive(Default)]
pub(super) struct Eases(Vec<(Slot, Ease)>);

impl Eases {
    fn set(&mut self, slot: Slot, on: bool, now: u64) {
        match self.0.iter_mut().find(|(key, _)| *key == slot) {
            Some((_, ease)) => {
                ease.set(on, now);
            }
            None => self.0.push((slot, Ease::resting(on))),
        }
    }

    fn amount(&self, slot: Slot, sample: u64) -> f32 {
        self.0
            .iter()
            .find(|(key, _)| *key == slot)
            .map_or(0.0, |(_, ease)| ease.amount(sample))
    }

    fn moving(&self, now: u64) -> bool {
        self.0.iter().any(|(_, ease)| ease.moving(now))
    }
}

impl State {
    /// Retarget every eased control from the current data; true while one still moves.
    pub(super) fn sync_eases(&mut self, now: u64) -> bool {
        if self.tab != 1 || self.data.is_none() {
            // Back on the tab every control rests at its value again, never mid-fade.
            self.eases.0.clear();

            return false;
        }

        let mut values = vec![(Slot::Busy, self.work.editing)];

        for group in [false, true] {
            let open = self
                .account_picker
                .as_ref()
                .is_some_and(|picker| picker.group() == group);
            values.push((Slot::Open(group), open));
        }

        for class in 0..3 {
            for right in 0..3 {
                let value = self.bit(permission_bit(class, right)).unwrap_or(true);
                values.push((Slot::Check(Target::Permission(class, right)), value));
            }
        }

        let scope = self
            .data
            .as_ref()
            .is_some_and(|data| data.entries.iter().any(|entry| entry.directory));
        let value = if scope {
            self.recursive
        } else {
            self.bit(0o100).unwrap_or(true)
        };
        values.push((Slot::Check(Target::Scope), value));

        for (slot, on) in values {
            self.eases.set(slot, on, now);
        }

        self.eases.moving(now)
    }

    /// Eased amount of a slot at the frame's sample time.
    pub(super) fn ease(&self, slot: Slot) -> f32 {
        self.eases.amount(slot, self.pointer_sample)
    }

    /// A checkbox with this tab's pointer tint and eased checked and disabled amounts.
    pub(super) fn eased<'a>(&self, control: Checkbox<'a>, target: Target) -> Checkbox<'a> {
        control
            .pointer_tint(self.tint(target))
            .check_amount(self.ease(Slot::Check(target)))
            .disabled_amount(self.ease(Slot::Busy))
    }
}
