//! ICCCM core focus and the asynchronous seat-key handover.

use super::{arrange::focus_plan, *};

const ATOM_WINDOW: u32 = 33;
const PROPERTY_WORDS: u8 = 32;
const MAX_PARENT_DEPTH: u8 = 32;

type Ticket = (u32, u64);

#[derive(Default)]
pub(super) struct FocusSync {
    applied: u32,
    generation: u64,
    dirty: bool,
    /// ChangeProperty on our own supporting-WM window produces a fresh X time.
    clock: Option<u16>,
    time: Option<u32>,
    reply: Option<(u16, Ticket)>,
    input: bool,
    /// Only an explicit click may renew an unanswered offer for this ticket.
    retry: Option<Ticket>,
}

/// The parent window in a QueryTree reply.
pub(super) fn tree_parent(reply: &stilra_x11::Reply<'_>) -> io::Result<u32> {
    let parent = reply.bytes().get(12..).and_then(|rest| rest.first_chunk());
    let parent = parent.ok_or(io::ErrorKind::InvalidData)?;
    Ok(u32::from_le_bytes(*parent))
}

impl FocusSync {
    fn current(&self, desired: u32, ticket: Ticket) -> bool {
        ticket == (desired, self.generation)
            && self.applied == desired
            && !self.dirty
            && self.clock.is_none()
    }
}

impl Manager {
    pub(super) fn sync_focus(&mut self, host: &mut impl XwmHost) -> io::Result<()> {
        let desired = self.focused;
        let delivery = &mut host.x().focus;
        let sync = &mut self.focus_sync;
        sync.dirty |= delivery.take_dirty(desired);
        let clicked = std::mem::take(&mut delivery.clicked);

        let renewed = desired != 0 && delivery.generation() != sync.generation;
        let Some(plan) = focus_plan(
            sync.applied,
            desired,
            self.windows.get(&desired),
            sync.dirty || renewed,
        ) else {
            sync.dirty = false;
            sync.time = None;

            if clicked && desired != 0 && delivery.window == Some(desired) {
                sync.retry = delivery.pending();
                return self.query_focus(host);
            }
            return Ok(());
        };

        if desired != 0 && delivery.window != Some(desired) {
            delivery.change(Some(desired));
        }

        // Old replies cannot release keys during a replacement plan.
        sync.retry = None;
        sync.reply = None;
        let atoms = interned(&self.atoms);
        let Some(time) = sync.time.take() else {
            if sync.clock.is_none() {
                // Replace the existing property with its identical value, without
                // changing EWMH semantics or reusing the clipboard transfer property.
                sync.clock = Some(self.conn.change_property(
                    self.owner,
                    atoms.check,
                    ATOM_WINDOW,
                    PROPERTY_WORDS,
                    &self.owner.to_le_bytes(),
                )?);
            }

            return Ok(());
        };

        self.conn.set_input_focus(plan.set_input_focus, time)?;

        if plan.take_focus {
            atoms.take_focus(&mut self.conn, desired, time)?;
        }

        if plan.set_active {
            atoms.set_active(&mut self.conn, self.root, desired)?;
        }

        sync.applied = desired;
        sync.generation = delivery.generation();
        sync.dirty = false;
        sync.input = desired != 0 && (plan.set_input_focus == desired || plan.take_focus);

        self.query_focus(host)
    }

    pub(super) fn note_focus_clock(&mut self, time: u32) {
        if self.focus_sync.clock.take().is_some() && time != 0 {
            self.focus_sync.time = Some(time);
        }
    }

    pub(super) fn focus_error(&mut self, sequence: u16) -> io::Result<()> {
        let sync = &mut self.focus_sync;

        if sync.clock == Some(sequence) {
            return Err(io::Error::other("X11 focus clock request failed"));
        }

        if sync.reply.is_some_and(|(seq, _)| seq == sequence) {
            sync.reply = None;
        }

        Ok(())
    }

    pub(super) fn focus_event(&mut self, entered: bool, host: &mut impl XwmHost) -> io::Result<()> {
        let delivery = &mut host.x().focus;
        // A child may vanish or lose focus after the initial acknowledgement.
        // Pause delivery until the server confirms the focused subtree again.
        if !entered
            && self.focus_sync.input
            && self
                .focus_sync
                .current(self.focused, (self.focused, delivery.generation()))
        {
            delivery.window = Some(self.focused);
        }
        self.query_focus(host)
    }

    fn query_focus(&mut self, host: &mut impl XwmHost) -> io::Result<()> {
        let delivery = &mut host.x().focus;
        let Some(ticket) = delivery.pending() else {
            return Ok(());
        };

        if !self.focus_sync.current(self.focused, ticket)
            || delivery.dirty_windows.contains(&ticket.0)
        {
            return Ok(());
        }

        let sequence = self.conn.get_input_focus()?;
        self.focus_sync.reply = Some((sequence, ticket));
        self.replies.insert(sequence, Reply::Focus);

        Ok(())
    }

    pub(super) fn checked_focus(
        &mut self,
        sequence: u16,
        actual: u32,
        depth: u8,
        host: &mut impl XwmHost,
    ) -> io::Result<()> {
        let sync = &mut self.focus_sync;
        let Some((_, ticket)) = sync.reply.filter(|(seq, _)| *seq == sequence) else {
            return Ok(());
        };

        sync.reply = None;

        let delivery = &mut host.x().focus;

        if delivery.pending() != Some(ticket)
            || !sync.current(self.focused, ticket)
            || delivery.dirty_windows.contains(&ticket.0)
        {
            return Ok(());
        }

        if !sync.input {
            sync.retry = None;
            if actual == 0 {
                delivery.change(None);
                sync.generation = delivery.generation();
            }
        } else if actual == ticket.0 {
            sync.retry = None;
            host.finish_focus(ticket.0);
        } else if actual > 1
            && actual != self.root
            && !self.windows.contains_key(&actual)
            && depth < MAX_PARENT_DEPTH
        {
            // Wine may focus a child. Verify ancestry rather than assuming
            // that another window owned by the same X client is the target.
            let next = self.conn.query_tree(actual)?;
            sync.reply = Some((next, ticket));
            self.replies.insert(next, Reply::FocusParent(depth + 1));
        } else if sync.retry.take() == Some(ticket) {
            // The clicked window still lacks core focus. Retry once with a
            // fresh server timestamp and its current ICCCM input model.
            sync.dirty = true;
        }

        // None, PointerRoot or an unrelated window is not an acknowledgement.
        // Wait for FocusChange; never poll the server on every compositor pass.
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::FocusSync;

    #[test]
    fn stale_focus_generation_cannot_acknowledge_reentered_window() {
        let sync = FocusSync {
            applied: 10,
            generation: 3,
            ..FocusSync::default()
        };

        assert!(!sync.current(10, (10, 1)));
        assert!(!sync.current(11, (10, 3)));
        assert!(sync.current(10, (10, 3)));
    }
}
