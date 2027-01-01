//! Consent for direct capture clients under `screenshare.direct = ask`.
//!
//! wm asks the portal (`consent_request`); the held sessions and lists wait for its answer.
//! Behavior: `docs/usage/capture.md` `# Screen sharing`, direct clients.

use super::CaptureEvent;
use super::StopReason;
use super::policy::Grant;
use super::policy::List;
use super::policy::Origin;
use super::policy::Verdict;
use crate::capture::CaptureLifecycle as _;
use crate::capture::policy::CapturePolicy as _;
use crate::capture::share::ShareConfig as _;
use crate::state::access::AccessState as _;
use crate::user_data::Data;

use crate::state::State;
use crate::trace::Event;
use stilra_protocols::server::share::wm_share_consent_v1::Answer;
use stilra_protocols::server::share::wm_share_consent_v1::WmShareConsentV1;
use stilra_protocols::server::share::wm_share_v1::SourceKind;

use wayland_server::Client;
use wayland_server::DisplayHandle;
use wayland_server::Resource;

pub(crate) use wm_capture_model::consent::Consent;
pub(crate) use wm_capture_model::consent::Held;
pub(crate) use wm_capture_model::consent::Pending;
pub(crate) use wm_capture_model::consent::Permission;
pub(crate) use wm_capture_model::consent::Subject;

impl State {
    /// Drop dialogs of disconnected clients or whose held sessions and lists all died; the portal cancels them.
    pub(crate) fn forget_dead_consents(&mut self) {
        self.consent.policy.forget_dead_lists();

        let live_sessions: std::collections::HashSet<u32> =
            self.capture.sessions.iter().map(|s| s.id).collect();
        let (dead, live): (Vec<_>, Vec<_>) = std::mem::take(&mut self.consent.pending)
            .into_iter()
            .map(|mut pending| {
                pending.sessions.retain(|id| live_sessions.contains(id));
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

        self.consent.pending = live;

        for pending in dead {
            if pending.consent.is_alive() {
                pending.consent.cancelled();
            }
        }
    }
}

pub(crate) trait ConsentRequests {
    /// Hold `held` until the portal answers. One dialog per client and source:
    /// only requests for the same source join it; a different source asks
    /// anew, so one answer never releases it.
    ///
    /// Without a portal that can ask, the request is denied at once.
    fn hold(&mut self, client: &Client, handle: &DisplayHandle, held: Held, subject: &Subject<'_>);

    /// Gate a new toplevel list by the direct-capture policy.
    fn gate_list(&mut self, client: &Client, handle: &DisplayHandle, list: &List);

    fn request_consent(
        &self,
        client: &Client,
        handle: &DisplayHandle,
        subject: &Subject<'_>,
    ) -> Option<WmShareConsentV1>;

    /// The app id of the client's first toplevel; display only.
    fn client_app_id(&self, client: &Client) -> String;

    /// Apply the portal's answer. `sticky` denials also refuse the client's later sessions.
    fn finish_consent(&mut self, object: &WmShareConsentV1, answer: Answer, sticky: bool);

    /// Let the held sessions deliver and the held lists announce.
    fn release(&mut self, pending: &Pending);

    /// A refused session ends with `denied`; a refused list stays empty.
    fn refuse_held(&mut self, held: Held);
}

impl ConsentRequests for State {
    fn hold(&mut self, client: &Client, handle: &DisplayHandle, held: Held, subject: &Subject<'_>) {
        let joined = self.consent.pending.iter_mut().find(|pending| {
            pending.client.id() == client.id() && pending.permission == subject.permission
        });

        if let Some(pending) = joined {
            match held {
                Held::Session(id) => {
                    if let Some(session) = self.capture.session_mut(id) {
                        session.held = true;
                    }
                    pending.add(Held::Session(id));
                }
                Held::List(list) => {
                    if pending.add(Held::List(list.clone())) {
                        if !self.consent.policy.gate(list.clone()) {
                            list.finish();
                        }
                    } else {
                        list.finish();
                    }
                }
            }
            return;
        }

        match &held {
            Held::Session(id) => {
                if let Some(session) = self.capture.session_mut(*id) {
                    session.held = true;
                }
            }
            Held::List(list) => {
                if !self.consent.policy.gate(list.clone()) {
                    list.finish();
                    return;
                }
            }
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
        self.consent.pending.push(pending);
    }

    fn gate_list(&mut self, client: &Client, handle: &DisplayHandle, list: &List) {
        match self.admit_for(client, Grant::List) {
            Verdict::Allow => {}
            Verdict::Deny => {
                if !self.consent.policy.gate(list.clone()) {
                    list.finish();
                }
            }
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
            .create_resource::<WmShareConsentV1, Data<()>, State>(handle, 1, Data(()))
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

    fn client_app_id(&self, client: &Client) -> String {
        self.surfaces
            .iter()
            .filter(|surface| surface.obj.client().is_some_and(|c| c.id() == client.id()))
            .find_map(|surface| surface.window.app_id.clone())
            .unwrap_or_default()
    }

    fn finish_consent(&mut self, object: &WmShareConsentV1, answer: Answer, sticky: bool) {
        let Some(index) = self
            .consent
            .pending
            .iter()
            .position(|p| p.consent == *object)
        else {
            return;
        };

        let pending = self.consent.pending.remove(index);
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
                        self.consent.policy.save(origin);
                    }
                    (Answer::Always, Some(origin)) => origin.allow_for_connection(grant),
                    _ => {}
                }

                self.release(&pending);
            }
        }
    }

    fn release(&mut self, pending: &Pending) {
        for id in &pending.sessions {
            if let Some(session) = self.capture.session_mut(*id) {
                session.held = false;
            }
        }

        for list in &pending.lists {
            self.consent.policy.ungate(list);
        }

        self.shell.foreign.changed();

        // Recompose once so the next flush delivers frames requested while asking.
        self.dirty.add(self.bounds());
    }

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

#[cfg(feature = "unit-tests")]
mod tests;
