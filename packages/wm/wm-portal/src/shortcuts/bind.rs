//! BindShortcuts: parsing the request, asking wm to judge each trigger, the
//! approval dialog and the answer.
//!
//! Every trigger is bound in wm first, tentatively: wm's verdict marks the
//! conflicts the dialog shows. Nothing fires before approval because only
//! shortcuts in the session's `bound` list produce signals. An app whose
//! shortcuts are all remembered skips the dialog.
use super::{
    Bound, Env, GlobalShortcuts, bound_response,
    request::{Request, parse_requests},
    trigger::Trigger,
};

use crate::{
    picker::{BindItem, BindOutcome, BindRequest},
    screencast::{RESPONSE_CANCELLED, RESPONSE_OTHER, response},
    wm::WmLink,
};

use std::io;
use stilra_dbus::{Message, Value};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Verdict {
    /// wm has not answered yet.
    Waiting,
    /// Bound, or no trigger to bind.
    Bound,
    Rejected,
}

/// Whether the dialog applies to a call and what the user said.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Approval {
    /// Everything is remembered, or wm cannot bind: no dialog.
    NotNeeded,
    Needed,
    Given,
}

/// A shortcut of a call being judged and approved.
struct Item {
    id: String,
    description: String,
    /// The trigger in the spec's spelling; what the store remembers.
    trigger: String,
    trigger_description: String,
    verdict: Verdict,
    /// The user changed the trigger: a refusal reopens the dialog.
    edited: bool,
}

/// A BindShortcuts call waiting for wm's verdicts or for the user.
pub struct Pending {
    pub call: Message,
    session: String,
    pub(super) ticket: u64,
    /// The dialog is up.
    pub(super) asking: bool,
    approval: Approval,
    remember: bool,
    items: Vec<Item>,
}

impl Item {
    fn new(request: Request, trigger: String) -> Self {
        Self {
            id: request.id,
            description: request.description,
            trigger,
            trigger_description: String::new(),
            verdict: Verdict::Waiting,
            edited: false,
        }
    }

    /// Sends the trigger to wm; the verdict follows as `shortcut_status`.
    fn bind(&mut self, session: &str, wm: Option<&mut WmLink>) {
        self.verdict = Verdict::Rejected;
        self.trigger_description.clear();

        if self.trigger.is_empty() {
            self.verdict = Verdict::Bound;
            return;
        }

        let Some(trigger) = Trigger::parse(&self.trigger) else {
            stilra_log::info!(
                "action",
                trigger = self.trigger.as_str(),
                "global shortcut trigger does not parse"
            );
            return;
        };

        let Some(wm) = wm.filter(|wm| wm.shortcuts_supported()) else {
            return;
        };

        wm.bind_shortcut(session, &self.id, &trigger.combo);

        self.trigger_description = trigger.description;
        self.verdict = Verdict::Waiting;
    }
}

impl GlobalShortcuts {
    pub(super) fn bind_shortcuts(
        &mut self,
        call: &Message,
        session_handle: &str,
        shortcuts: &Value,
        env: &mut Env,
    ) -> io::Result<()> {
        let (Some(session), Some(requests)) = (
            self.sessions.get_mut(session_handle),
            parse_requests(shortcuts),
        ) else {
            return env.bus.send(response(call, RESPONSE_OTHER, vec![]));
        };

        let supported = env.wm.as_deref().is_some_and(WmLink::shortcuts_supported);
        let mut all_remembered = true;
        let mut items = Vec::new();

        for request in requests {
            // A rebind replaces what the session held under this id.
            session.bound.retain(|bound| bound.id != request.id);

            // The remembered trigger wins over the app's preference.
            let remembered = self.store.trigger(&session.app_id, &request.id);
            let trigger = remembered.unwrap_or(&request.preferred_trigger).to_owned();

            all_remembered &= remembered.is_some();
            items.push(Item::new(request, trigger));
        }

        for item in &mut items {
            item.bind(session_handle, env.wm.as_deref_mut());
        }

        self.next_ticket += 1;

        let pending = Pending {
            call: call.clone(),
            session: session_handle.into(),
            ticket: self.next_ticket,
            asking: false,
            approval: if supported && !all_remembered {
                Approval::Needed
            } else {
                Approval::NotNeeded
            },
            remember: true,
            items,
        };

        self.advance(pending, env)
    }

    /// wm's verdict on one trigger; the last one moves the call on.
    pub fn status(
        &mut self,
        session_handle: &str,
        id: &str,
        bound: bool,
        env: &mut Env,
    ) -> io::Result<()> {
        if self.edit_status(session_handle, id, bound, env)? {
            return Ok(());
        }

        let Some(index) = self.pending.iter().position(|pending| {
            pending.session == session_handle
                && pending
                    .items
                    .iter()
                    .any(|item| item.id == id && item.verdict == Verdict::Waiting)
        }) else {
            return Ok(());
        };

        let pending = &mut self.pending[index];

        for item in &mut pending.items {
            if item.id == id && item.verdict == Verdict::Waiting {
                item.verdict = if bound {
                    Verdict::Bound
                } else {
                    Verdict::Rejected
                };
            }
        }

        if pending
            .items
            .iter()
            .any(|item| item.verdict == Verdict::Waiting)
        {
            return Ok(());
        }

        let pending = self.pending.remove(index);

        self.advance(pending, env)
    }

    /// Every verdict is in: opens the dialog, reopens it for refused edits,
    /// or answers the call.
    fn advance(&mut self, mut pending: Pending, env: &mut Env) -> io::Result<()> {
        if pending
            .items
            .iter()
            .any(|item| item.verdict == Verdict::Waiting)
        {
            self.pending.push(pending);
            return Ok(());
        }

        let refused_edit = pending
            .items
            .iter()
            .any(|item| item.edited && item.verdict == Verdict::Rejected);

        for item in &mut pending.items {
            item.edited = false;
        }

        let asks = match pending.approval {
            Approval::NotNeeded => false,
            Approval::Needed => true,
            Approval::Given => refused_edit,
        };

        if asks {
            let items = pending
                .items
                .iter()
                .map(|item| BindItem {
                    id: item.id.clone(),
                    description: item.description.clone(),
                    trigger: item.trigger.clone(),
                    conflict: item.verdict == Verdict::Rejected,
                })
                .collect();

            let app_id = self.session_app(&pending.session);

            env.picker.bind(BindRequest {
                ticket: pending.ticket,
                app_id,
                manage: false,
                items,
            });

            pending.asking = true;
            self.pending.push(pending);

            return Ok(());
        }

        self.finish(pending, env)
    }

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

        for (id, trigger) in triggers {
            let session = pending.session.clone();

            let Some(item) = pending.items.iter_mut().find(|item| item.id == id) else {
                continue;
            };

            if item.trigger == trigger {
                continue;
            }

            item.trigger = trigger;
            item.edited = true;
            item.bind(&session, env.wm.as_deref_mut());

            // An emptied trigger also drops the tentative bind.
            if item.trigger.is_empty()
                && let Some(wm) = env.wm.as_deref_mut()
            {
                wm.bind_shortcut(&session, &item.id, "");
            }
        }

        self.advance(pending, env)
    }

    /// The user refused: wm forgets the tentative binds and the app hears 1.
    fn deny(&mut self, pending: Pending, env: &mut Env) -> io::Result<()> {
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
    fn finish(&mut self, pending: Pending, env: &mut Env) -> io::Result<()> {
        let Some(session) = self.sessions.get_mut(&pending.session) else {
            return Ok(());
        };

        for item in pending.items {
            if item.verdict != Verdict::Bound {
                continue;
            }

            if pending.approval == Approval::Given && !item.trigger.is_empty() {
                if pending.remember {
                    self.store
                        .remember(&session.app_id, &item.id, &item.trigger);
                } else {
                    self.store.forget(&session.app_id, &item.id);
                }
            }

            session.bound.push(Bound {
                id: item.id,
                description: item.description,
                trigger: item.trigger,
                trigger_description: item.trigger_description,
            });
        }

        env.bus.send(bound_response(&pending.call, session))
    }

    fn session_app(&self, session: &str) -> String {
        self.sessions
            .get(session)
            .map(|session| session.app_id.clone())
            .unwrap_or_default()
    }

    /// Removes and returns the waiting binds of a session.
    pub(super) fn take_pending(&mut self, session_handle: &str) -> Vec<Pending> {
        let (closed, kept) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition(|pending| pending.session == session_handle);

        self.pending = kept;

        closed
    }
}
