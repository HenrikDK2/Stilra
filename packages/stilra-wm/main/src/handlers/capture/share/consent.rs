//! Consent for direct capture clients under `screenshare.direct = ask`.
//!
//! wm asks the portal (`consent_request`); the held sessions and lists wait for its answer.
//! Behavior: `docs/usage/capture.md` `# Screen sharing`, direct clients.

use super::protocol::{
    wm_share_consent_v1::{self as consent, Answer, WmShareConsentV1},
    wm_share_v1::SourceKind,
};

use crate::{
    capture::{
        CaptureEvent, Source, StopReason,
        policy::{Grant, List, Origin, Verdict},
    },
    state::State,
    trace::Event,
};

use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, Resource, WEnum};

/// What waits for an answer.
pub(crate) enum Held {
    Session(u32),
    List(List),
}

/// One consent dialog: every session and list of one client waiting on it.
pub(crate) struct Pending {
    consent: WmShareConsentV1,
    client: Client,
    exe: String,
    /// What the dialog authorizes, independent of its display label.
    permission: Permission,
    sessions: Vec<u32>,
    lists: Vec<List>,
}

/// Most gated lists tracked per consent dialog.
const MAX_PENDING_LISTS: usize = 32;

impl Pending {
    fn add(&mut self, held: Held) {
        match held {
            Held::Session(id) => self.sessions.push(id),
            Held::List(list) => {
                if self.lists.len() < MAX_PENDING_LISTS
                    && !self.lists.iter().any(|existing| existing == &list)
                {
                    self.lists.push(list);
                }
            }
        }
    }
}

/// A capture source or independent permission named by a consent dialog.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Permission {
    Source(Source),
    Cursor,
    List,
}

impl Permission {
    /// What answering this dialog may allow beyond the held requests.
    fn grant(self) -> Grant {
        match self {
            Self::Source(_) => Grant::Capture,
            Self::Cursor => Grant::Cursor,
            Self::List => Grant::List,
        }
    }
}

/// The permission being requested and its display label.
pub(crate) struct Subject<'a> {
    pub(crate) permission: Permission,
    pub(crate) kind: SourceKind,
    pub(crate) label: &'a str,
}

impl State {
    /// Hold `held` until the portal answers. One dialog per client and source:
    /// only requests for the same source join it; a different source asks
    /// anew, so one answer never releases it.
    ///
    /// Without a portal that can ask, the request is denied at once.
    pub(crate) fn hold(
        &mut self,
        client: &Client,
        handle: &DisplayHandle,
        held: Held,
        subject: &Subject<'_>,
    ) {
        match &held {
            Held::Session(id) => {
                if let Some(session) = self.capture.session_mut(*id) {
                    session.held = true;
                }
            }
            Held::List(list) => self.policy.gate(list.clone()),
        }

        let joined = self.policy.pending.iter_mut().find(|pending| {
            pending.client.id() == client.id() && pending.permission == subject.permission
        });

        if let Some(pending) = joined {
            pending.add(held);
            return;
        }

        let Some(consent) = self.request_consent(client, handle, subject) else {
            self.refuse_held(held);
            return;
        };

        let exe = origin_exe(client);
        let mut pending = Pending {
            consent,
            client: client.clone(),
            exe,
            permission: subject.permission,
            sessions: Vec::new(),
            lists: Vec::new(),
        };

        pending.add(held);
        self.policy.pending.push(pending);
    }

    /// Gate a new toplevel list by the direct-capture policy.
    pub(crate) fn gate_list(&mut self, client: &Client, handle: &DisplayHandle, list: &List) {
        match self.admit_for(client, Grant::List) {
            Verdict::Allow => {}
            Verdict::Deny => self.policy.gate(list.clone()),
            Verdict::Ask => {
                let subject = Subject {
                    permission: Permission::List,
                    kind: SourceKind::Toplevel,
                    label: "",
                };

                self.hold(client, handle, Held::List(list.clone()), &subject);
            }
        }
    }

    fn request_consent(
        &self,
        client: &Client,
        handle: &DisplayHandle,
        subject: &Subject<'_>,
    ) -> Option<WmShareConsentV1> {
        let bind = self.ready_bind()?;

        let consent = bind
            .client()?
            .create_resource::<WmShareConsentV1, (), State>(handle, 1, ())
            .ok()?;

        bind.consent_request(
            &consent,
            origin_exe(client),
            self.client_app_id(client),
            subject.kind,
            subject.label.to_owned(),
        );

        Some(consent)
    }

    /// The app id of the client's first toplevel; display only.
    fn client_app_id(&self, client: &Client) -> String {
        self.surfaces
            .iter()
            .filter(|surface| surface.obj.client().is_some_and(|c| c.id() == client.id()))
            .find_map(|surface| surface.app_id.clone())
            .unwrap_or_default()
    }

    /// Apply the portal's answer. `sticky` denials also refuse the client's later sessions.
    fn finish_consent(&mut self, object: &WmShareConsentV1, answer: Answer, sticky: bool) {
        let Some(index) = self
            .policy
            .pending
            .iter()
            .position(|p| p.consent == *object)
        else {
            return;
        };

        let pending = self.policy.pending.remove(index);
        let origin = pending.client.get_data::<Origin>();

        let id = pending.sessions.first().copied().unwrap_or(0);
        let exe = pending.exe.clone();
        // The answer belongs to the executable shown when the prompt opened.
        let answer = if origin.is_some_and(Origin::changed_image)
            || matches!(self.admit(&pending.client), Verdict::Deny)
        {
            Answer::Deny
        } else {
            answer
        };
        let name = answer_name(answer);

        self.trace.push(Event::Capture(CaptureEvent::Consent {
            id,
            exe,
            answer: name,
        }));

        match answer {
            Answer::Deny => {
                if let (true, Some(origin)) = (sticky, origin) {
                    origin.deny_for_connection();
                }

                for id in pending.sessions {
                    self.refuse_held(Held::Session(id));
                }
            }
            allowed => {
                let grant = pending.permission.grant();

                match (allowed, origin) {
                    (Answer::Session, Some(origin)) => origin.allow_for_connection(grant),
                    // Saved grants authorize pixel capture: narrower answers last the connection.
                    (Answer::Always, Some(origin)) if grant == Grant::Capture => {
                        self.policy.save(origin);
                    }
                    (Answer::Always, Some(origin)) => origin.allow_for_connection(grant),
                    _ => {}
                }

                self.release(&pending);
            }
        }
    }

    /// Let the held sessions deliver and the held lists announce.
    fn release(&mut self, pending: &Pending) {
        for id in &pending.sessions {
            if let Some(session) = self.capture.session_mut(*id) {
                session.held = false;
            }
        }

        for list in &pending.lists {
            self.policy.ungate(list);
        }

        self.foreign.changed();

        // Recompose once so the next flush delivers frames requested while asking.
        self.dirty.add(self.bounds());
    }

    /// A refused session ends with `denied`; a refused list stays empty.
    fn refuse_held(&mut self, held: Held) {
        let Held::Session(id) = held else {
            return;
        };

        if let Some(session) = self.capture.session_mut(id)
            && let Some(object) = &session.object
        {
            object.stopped();
        }

        self.end_capture(id, StopReason::Denied);
    }

    /// Drop dialogs of disconnected clients or whose held sessions and lists all died; the portal cancels them.
    pub(crate) fn forget_dead_consents(&mut self) {
        self.policy.forget_dead_lists();

        let (dead, live): (Vec<_>, Vec<_>) = std::mem::take(&mut self.policy.pending)
            .into_iter()
            .map(|mut pending| {
                pending
                    .sessions
                    .retain(|id| self.capture.sessions.iter().any(|s| s.id == *id));
                pending.lists.retain(List::is_alive);
                pending
            })
            .partition(|pending| {
                pending
                    .client
                    .get_data::<Origin>()
                    .is_some_and(Origin::is_gone)
                    || (pending.sessions.is_empty() && pending.lists.is_empty())
            });

        self.policy.pending = live;

        for pending in dead {
            if pending.consent.is_alive() {
                pending.consent.cancelled();
            }
        }
    }
}

fn origin_exe(client: &Client) -> String {
    client
        .get_data::<Origin>()
        .map(|origin| origin.exe.clone())
        .unwrap_or_default()
}

fn answer_name(answer: Answer) -> &'static str {
    match answer {
        Answer::Once => "once",
        Answer::Session => "session",
        Answer::Always => "always",
        Answer::Deny => "deny",
        _ => "deny",
    }
}

impl Dispatch<WmShareConsentV1, ()> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        object: &WmShareConsentV1,
        request: consent::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let consent::Request::Answer { answer } = request else {
            return;
        };

        let answer = match answer {
            WEnum::Value(answer) => answer,
            WEnum::Unknown(_) => Answer::Deny,
        };

        state.finish_consent(object, answer, true);
    }

    /// The portal went away without answering: deny, without refusing later sessions.
    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        object: &WmShareConsentV1,
        _: &(),
    ) {
        state.finish_consent(object, Answer::Deny, false);
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
