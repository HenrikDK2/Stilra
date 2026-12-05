//! BindShortcuts: parsing the request, asking wm to bind each trigger, and
//! answering once wm has judged every one of them.
use super::{Bound, Env, GlobalShortcuts, bound_response, trigger::Trigger};

use crate::screencast::{RESPONSE_OTHER, response};

use std::io;
use stilra_dbus::{Message, Value};

/// One shortcut of a BindShortcuts call.
struct Request {
    id: String,
    description: String,
    /// The app's `preferred_trigger`; empty for none.
    preferred_trigger: String,
}

/// A trigger wm has not answered yet.
struct Candidate {
    id: String,
    description: String,
    /// The trigger in the spec's spelling; what the store remembers.
    trigger: String,
    trigger_description: String,
}

/// A BindShortcuts call waiting for wm's `shortcut_status` answers.
pub struct Pending {
    pub call: Message,
    session: String,
    waiting: Vec<Candidate>,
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

        let mut waiting = Vec::new();

        for request in requests {
            // A rebind replaces what the session held under this id.
            session.bound.retain(|bound| bound.id != request.id);

            // The remembered trigger wins over the app's preference.
            let remembered = self.store.trigger(&session.app_id, &request.id);
            let text = remembered.unwrap_or(&request.preferred_trigger);

            if text.is_empty() {
                session.bound.push(Bound {
                    id: request.id,
                    description: request.description,
                    trigger_description: String::new(),
                });
                continue;
            }

            let Some(trigger) = Trigger::parse(text) else {
                continue;
            };

            let Some(wm) = env.wm.as_deref_mut().filter(|wm| wm.shortcuts_supported()) else {
                continue;
            };

            wm.bind_shortcut(session_handle, &request.id, &trigger.combo);

            waiting.push(Candidate {
                id: request.id,
                description: request.description,
                trigger: text.to_owned(),
                trigger_description: trigger.description,
            });
        }

        if waiting.is_empty() {
            return env.bus.send(bound_response(call, session));
        }

        self.pending.push(Pending {
            call: call.clone(),
            session: session_handle.into(),
            waiting,
        });

        Ok(())
    }

    /// wm's verdict on one trigger; the last one answers the call.
    pub fn status(
        &mut self,
        session_handle: &str,
        id: &str,
        bound: bool,
        env: &mut Env,
    ) -> io::Result<()> {
        let Some(index) = self.pending.iter().position(|pending| {
            pending.session == session_handle
                && pending.waiting.iter().any(|candidate| candidate.id == id)
        }) else {
            return Ok(());
        };

        let pending = &mut self.pending[index];
        let position = pending
            .waiting
            .iter()
            .position(|candidate| candidate.id == id)
            .expect("pending waits for this id");

        let candidate = pending.waiting.remove(position);
        let done = pending.waiting.is_empty();
        let call = pending.call.clone();

        let Some(session) = self.sessions.get_mut(session_handle) else {
            return Ok(());
        };

        if bound {
            self.store
                .remember(&session.app_id, &candidate.id, &candidate.trigger);

            session.bound.push(Bound {
                id: candidate.id,
                description: candidate.description,
                trigger_description: candidate.trigger_description,
            });
        }

        if !done {
            return Ok(());
        }

        self.pending.remove(index);
        env.bus.send(bound_response(&call, session))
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

/// `a(sa{sv})` of id and properties; `None` when the shape is wrong.
fn parse_requests(shortcuts: &Value) -> Option<Vec<Request>> {
    let Value::Array(_, items) = shortcuts else {
        return None;
    };

    items.iter().map(parse_request).collect()
}

fn parse_request(item: &Value) -> Option<Request> {
    let Value::Struct(fields) = item else {
        return None;
    };

    let [Value::String(id), properties] = fields.as_slice() else {
        return None;
    };

    let properties = properties.as_dict_sv().ok()?;

    let text = |key: &str| match properties.get(key) {
        None => Some(String::new()),
        Some(Value::String(text)) => Some(text.clone()),
        Some(_) => None,
    };

    if id.is_empty() {
        return None;
    }

    Some(Request {
        id: id.clone(),
        description: text("description")?,
        preferred_trigger: text("preferred_trigger")?,
    })
}
