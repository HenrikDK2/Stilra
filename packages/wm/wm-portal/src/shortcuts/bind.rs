//! BindShortcuts: parsing the request, asking wm to judge each trigger, the
//! approval dialog and the answer.
//!
//! wm v5 checks conflicts without taking input. Older versions bind tentatively.
//! Only the final, confirmed scope can produce signals.
mod answer;
mod owner;
mod retire;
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
    /// Old bind and clearing-bind verdicts still owned by this request.
    Retiring(u8),
    /// Revoked; completion must not change a newer stored approval.
    Retired,
}

/// Whether the dialog applies to a call and what the user said.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Approval {
    /// Everything is declared or remembered, or wm cannot bind: no dialog.
    NotNeeded,
    Needed,
    Given,
    /// A revoke invalidated an approved call's reopened refusal dialog.
    Reopened,
    Focused,
}

/// A shortcut of a call being judged and approved.
struct Item {
    id: String,
    description: String,
    /// App preference, independent of stored global settings or dialog edits.
    preferred: String,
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
    /// None while resolving the caller via D-Bus and wm.
    focus_available: Option<bool>,
    remember: bool,
    items: Vec<Item>,
}

impl Item {
    fn new(request: Request, trigger: String) -> Self {
        Self {
            id: request.id,
            description: request.description,
            preferred: request.preferred_trigger,
            trigger,
            trigger_description: String::new(),
            verdict: Verdict::Waiting,
            edited: false,
        }
    }

    /// Sends the trigger to wm; the verdict follows as `shortcut_status`.
    fn bind(&mut self, session: &str, wm: Option<&mut WmLink>, approval: Approval) {
        self.verdict = Verdict::Rejected;
        self.trigger_description.clear();

        let Some(trigger) = Trigger::parse(&self.trigger) else {
            // A blank or invalid replacement must also release any older wm grab.
            if let Some(wm) = wm {
                wm.bind_shortcut(session, &self.id, "");
            }
            if self.trigger.is_empty() {
                self.verdict = Verdict::Bound;
            } else {
                stilra_log::info!(
                    "action",
                    trigger = self.trigger.as_str(),
                    "global shortcut trigger does not parse"
                );
            }
            return;
        };

        let Some(wm) = wm.filter(|wm| wm.shortcuts_supported()) else {
            return;
        };

        match approval {
            Approval::Needed | Approval::Reopened if wm.focused_shortcuts_supported() => {
                wm.check_shortcut(session, &self.id, &trigger.combo)
            }
            Approval::Focused => wm.bind_focused_shortcut(session, &self.id, &trigger.combo),
            _ => wm.bind_shortcut(session, &self.id, &trigger.combo),
        }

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

        // An older request or management edit must not decide a later binding's scope.
        if self
            .pending
            .iter()
            .any(|pending| pending.session == session_handle)
            || self.edits.iter().any(|edit| edit.session == session_handle)
        {
            return env.bus.send(response(call, RESPONSE_OTHER, vec![]));
        }

        let supported = env.wm.as_deref().is_some_and(WmLink::shortcuts_supported);
        let preferences = super::preferences::Preferences::load();
        let mut all_authorized = true;
        let mut items = Vec::new();

        for request in requests {
            // A rebind replaces what the session held under this id.
            session.bound.retain(|bound| bound.id != request.id);

            // Check the requested chord before granting configured access.
            let remembered = self.store.trigger(&session.app_id, &request.id);
            let (trigger, approved) = preferences.propose(
                &session.app_id,
                &request.id,
                remembered,
                &request.preferred_trigger,
            );

            all_authorized &= approved;
            items.push(Item::new(request, trigger));
        }

        self.next_ticket += 1;
        let mut focus_available = Some(false);
        let approval = if supported && !all_authorized {
            if env
                .wm
                .as_deref()
                .is_some_and(WmLink::focused_shortcuts_supported)
            {
                focus_available = owner::lookup(session_handle, self.next_ticket, env)?;
            }
            Approval::Needed
        } else {
            Approval::NotNeeded
        };
        for item in &mut items {
            item.bind(session_handle, env.wm.as_deref_mut(), approval);
        }

        let pending = Pending {
            call: call.clone(),
            session: session_handle.into(),
            ticket: self.next_ticket,
            asking: false,
            approval,
            focus_available,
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
                    .any(|item| item.id == id && item.verdict.waiting())
        }) else {
            return Ok(());
        };

        let pending = &mut self.pending[index];

        for item in &mut pending.items {
            if item.id == id {
                item.verdict.answer(bound);
            }
        }

        let pending = self.pending.remove(index);

        self.advance(pending, env)
    }

    /// Every verdict is in: opens the dialog, reopens it for refused edits,
    /// or answers the call.
    pub(super) fn advance(&mut self, mut pending: Pending, env: &mut Env) -> io::Result<()> {
        if pending.focus_available.is_none()
            || pending.items.iter().any(|item| item.verdict.waiting())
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
            Approval::Needed | Approval::Reopened => true,
            Approval::Given | Approval::Focused => refused_edit,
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
                focus_available: pending.focus_available == Some(true),
                items,
            });

            pending.asking = true;
            self.pending.push(pending);

            return Ok(());
        }

        self.finish(pending, env)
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
