//! Apply the chosen scope after the permission dialog has closed.
use super::{
    Approval, BindOutcome, Bound, Env, GlobalShortcuts, Pending, RESPONSE_CANCELLED, Verdict,
    WmLink, bound_response, io, response,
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

        for (id, trigger) in triggers {
            let session = pending.session.clone();

            // perf-ok: security-sensitive path
            let Some(item) = pending.items.iter_mut().find(|item| item.id == id) else {
                continue;
            };

            if !checked && item.trigger == trigger {
                continue;
            }

            item.edited = item.trigger != trigger;
            item.trigger = trigger;
            item.bind(&session, env.wm.as_deref_mut(), Approval::Given);
        }

        self.advance(pending, env)
    }

    /// Denial applies to background access. A verified app that relies on
    /// Activated instead of handling local key events still needs a successful
    /// bind reply. Ignore unconfirmed edits made inside the global dialog.
    fn deny(&mut self, mut pending: Pending, env: &mut Env) -> io::Result<()> {
        if let Some(session) = self.sessions.get(&pending.session) {
            for item in &pending.items {
                self.store.forget(&session.app_id, &item.id);
            }
        }

        if pending.focus_available == Some(true) {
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
        if let Some(wm) = env.wm.as_deref_mut() {
            for item in &pending.items {
                if !item.trigger.is_empty() {
                    wm.bind_shortcut(&pending.session, &item.id, "");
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
