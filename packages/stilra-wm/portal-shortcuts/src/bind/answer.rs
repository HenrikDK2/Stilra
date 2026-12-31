//! Apply the chosen scope after the permission dialog has closed.
use super::{
    Approval, BindOutcome, Bound, Env, GlobalShortcuts, Pending, RESPONSE_CANCELLED, Trigger,
    Verdict, WmLink, bound_response, io, response,
};

impl GlobalShortcuts {
    /// The user answered the dialog of `ticket`.
    pub fn bind_answer(
        &mut self,
        ticket: u64,
        outcome: BindOutcome,
        env: &mut Env,
    ) -> io::Result<()> {
        if self.management_answer(ticket, &outcome, env)? {
            return Ok(());
        }

        let Some(index) = self
            .pending
            .iter()
            .position(|pending| pending.asking && pending.ticket == ticket)
        else {
            return Ok(());
        };

        let mut pending = self.pending.remove(index);

        pending.asking = false;

        let BindOutcome::Allow { triggers, remember } = outcome else {
            return self.deny(pending, env);
        };

        pending.approval = Approval::Given;
        pending.remember = remember;
        let checked = env
            .wm
            .as_deref()
            .is_some_and(WmLink::focused_shortcuts_supported);

        let session = pending.session.clone();
        for item in &mut pending.items {
            // perf-ok: security-sensitive path
            let chosen = triggers
                .iter()
                .find(|(id, _)| *id == item.id)
                .map(|(_, trigger)| trigger.as_str());

            match chosen {
                Some(trigger) => {
                    if !checked && item.trigger == trigger {
                        continue;
                    }
                    item.edited = item.trigger != trigger;
                    item.trigger = trigger.to_owned();
                    item.bind(&session, env.wm.as_deref_mut(), Approval::Given);
                }
                None if checked && item.verdict != Verdict::Retired => {
                    // v5 only ran check_shortcut before approval; bind the item so
                    // wm and portal stay synchronized even when the dialog omits it.
                    item.edited = false;
                    item.bind(&session, env.wm.as_deref_mut(), Approval::Given);
                }
                None => {}
            }
        }

        self.advance(pending, env)
    }

    /// Denial applies to background access. A verified app that relies on
    /// Activated instead of handling local key events still needs a successful
    /// bind reply. Ignore unconfirmed edits made inside the global dialog.
    fn deny(&mut self, mut pending: Pending, env: &mut Env) -> io::Result<()> {
        if pending.focus_available == Some(true) {
            if let Some(session) = self.sessions.get(&pending.session) {
                // The session loses global access below. An approval left in the store would
                // give it back on the next call without asking.
                for item in &pending.items {
                    self.store.forget(&session.app_id, &item.id);
                }
            }

            pending.approval = Approval::Focused;
            pending.remember = false;
            for item in &mut pending.items {
                item.trigger.clone_from(&item.preferred);
                item.edited = false;
                item.bind(&pending.session, env.wm.as_deref_mut(), Approval::Focused);
            }
            return self.advance(pending, env);
        }

        // Without proof of ownership the normal client input path is the only one.
        // Cancel must preserve already-approved persisted shortcuts and existing
        // session bindings, restoring prior wm triggers if pre-v5 bound tentatively.
        if let Some(wm) = env.wm.as_deref_mut() {
            let checked = wm.focused_shortcuts_supported();
            let session = self.sessions.get(&pending.session);
            for item in &pending.items {
                let existing =
                    session.and_then(|s| s.bound.iter().find(|bound| bound.id == item.id));
                match existing {
                    Some(bound) if !checked && bound.trigger != item.trigger => {
                        let combo = Trigger::parse(&bound.trigger)
                            .map(|trigger| trigger.combo)
                            .unwrap_or_default();
                        wm.bind_shortcut(&pending.session, &item.id, &combo);
                    }
                    Some(_) => {}
                    None if !item.trigger.is_empty() => {
                        wm.bind_shortcut(&pending.session, &item.id, "");
                    }
                    None => {}
                }
            }
        }

        env.bus
            .send(response(&pending.call, RESPONSE_CANCELLED, vec![]))
    }

    /// Approved: bound shortcuts join the session and, when asked, the store.
    pub(super) fn finish(&mut self, pending: Pending, env: &mut Env) -> io::Result<()> {
        match self.complete(pending) {
            Some(reply) => env.bus.send(reply),
            None => Ok(()),
        }
    }

    /// Apply a completed call before sending its response on the bus.
    pub(super) fn complete(&mut self, pending: Pending) -> Option<stilra_dbus::Message> {
        let session = self.sessions.get_mut(&pending.session)?;

        for item in pending.items {
            // A rebind replaces what the session held under this id once approved.
            session.bound.retain(|bound| bound.id != item.id);

            if !matches!(item.verdict, Verdict::Bound | Verdict::Retired) {
                continue;
            }

            if item.verdict == Verdict::Bound && pending.approval == Approval::Given {
                if pending.remember && !item.trigger.is_empty() {
                    self.store
                        .remember(&session.app_id, &item.id, &item.trigger);
                } else {
                    self.store.forget(&session.app_id, &item.id);
                }
            }

            session.bound.push(Bound {
                focused: pending.approval == Approval::Focused,
                id: item.id,
                description: item.description,
                trigger: item.trigger,
                trigger_description: item.trigger_description,
            });
        }

        Some(bound_response(&pending.call, session))
    }
}
