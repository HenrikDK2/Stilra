//! `org.freedesktop.impl.portal.ScreenCast` v6 with its Request and Session
//! objects. The frontend holds every call open until the reply, so Start
//! replies late: after the picker (or a live grant) and the stream handoff.
mod lifecycle;
mod session;

use crate::{
    capture::streams::{StreamRequest, Streams},
    dbus::bus::Bus,
    permissions::grants::{Grant, Grants, Persist, source::Source},
    picker::{PickKind, PickRequest, Picker},
};

use session::{PendingStart, Phase, Session, SourceRequest};
pub use session::{RESPONSE_CANCELLED, RESPONSE_OTHER, RESPONSE_SUCCESS, response};

use std::{collections::BTreeMap, io};
use stilra_dbus::{Message, Value};

pub const INTERFACE: &str = "org.freedesktop.impl.portal.ScreenCast";
pub const REQUEST: &str = "org.freedesktop.impl.portal.Request";
pub const SESSION: &str = "org.freedesktop.impl.portal.Session";

/// Monitor and window; virtual follows multi-output.
pub const SOURCE_TYPES: u32 = 3;

/// Hidden, embedded and metadata.
pub const CURSOR_MODES: u32 = 7;

/// `(2, {})`: the request failed for a reason other than the user.
pub fn response_other(call: &Message) -> Message {
    response(call, RESPONSE_OTHER, vec![])
}

/// Grant changes wm mirrors for the panel's Saved permissions view.
pub enum GrantNotice {
    Added {
        id: String,
        app_key: String,
        label: String,
        persist: Persist,
    },
    /// A re-pick replaced this grant.
    Removed { id: String },
}

/// Everything a ScreenCast step may touch besides its own sessions.
pub struct Services<'a> {
    pub bus: &'a mut Bus,
    pub grants: &'a mut Grants,
    pub picker: &'a mut dyn Picker,
    pub streams: &'a mut dyn Streams,
    pub notices: &'a mut Vec<GrantNotice>,
    /// Config `remember = ask`.
    pub remember: bool,
}

/// Upper bound on live ScreenCast sessions to prevent unbounded memory growth.
const MAX_SESSIONS: usize = 64;
/// Upper bound on cached per-app last sources.
pub(super) const MAX_LAST_SOURCES: usize = 64;

/// Sessions keyed by session object path.
#[derive(Default)]
pub struct ScreenCast {
    sessions: BTreeMap<String, Session>,
    next_ticket: u64,
    last_source: BTreeMap<String, Source>,
}

impl ScreenCast {
    /// Handles a ScreenCast, Request or Session method call from the frontend.
    pub fn call(&mut self, call: &Message, services: &mut Services) -> io::Result<()> {
        let interface = call.interface.as_deref().unwrap_or("");
        let member = call.member.as_deref().unwrap_or("");
        let path = call.path.as_deref().unwrap_or("");

        match (interface, member, call.body.as_slice()) {
            (
                INTERFACE,
                "CreateSession",
                [
                    Value::Path(_),
                    Value::Path(session),
                    Value::String(app_id),
                    _,
                ],
            ) => self.create_session(call, session, app_id, services.bus),
            (INTERFACE, "SelectSources", [Value::Path(_), Value::Path(session), _, options]) => {
                self.select_sources(call, session, options, services.bus)
            }
            (INTERFACE, "Start", [Value::Path(handle), Value::Path(session), _, _, _]) => {
                self.start(call, handle, session, services)
            }
            (REQUEST, "Close", []) => {
                self.close_request(path, services)?;
                services.bus.send(call.reply(vec![]))
            }
            (SESSION, "Close", []) => {
                self.close_session(path, services)?;
                services.bus.send(call.reply(vec![]))
            }
            _ => services.bus.send(call.error(
                "org.freedesktop.DBus.Error.InvalidArgs",
                "unknown method or arguments",
            )),
        }
    }

    fn can_accept_session(&self, session_handle: &str) -> bool {
        !self.sessions.contains_key(session_handle) && self.sessions.len() < MAX_SESSIONS
    }

    fn create_session(
        &mut self,
        call: &Message,
        session_handle: &str,
        app_id: &str,
        bus: &mut Bus,
    ) -> io::Result<()> {
        if !self.can_accept_session(session_handle) {
            stilra_log::warn!(
                "app",
                "wm-portal: CreateSession refused: duplicate handle or session limit ({MAX_SESSIONS}) reached"
            );
            return bus.send(response(call, RESPONSE_OTHER, vec![]));
        }

        let Some(frontend) = call.sender.clone() else {
            return bus.send(response(call, RESPONSE_OTHER, vec![]));
        };

        self.next_ticket += 1;

        let session = Session::new(self.next_ticket, app_id.into(), frontend);

        self.sessions.insert(session_handle.into(), session);
        bus.send(response(call, RESPONSE_SUCCESS, vec![]))
    }

    fn select_sources(
        &mut self,
        call: &Message,
        session_handle: &str,
        options: &Value,
        bus: &mut Bus,
    ) -> io::Result<()> {
        let request = SourceRequest::parse(options, SOURCE_TYPES, CURSOR_MODES);

        let code = match (self.sessions.get_mut(session_handle), request) {
            (Some(session), Some(request))
                if matches!(session.phase, Phase::Created | Phase::Selected) =>
            {
                session.request = Some(request);
                session.phase = Phase::Selected;
                RESPONSE_SUCCESS
            }

            (None, _) => {
                stilra_log::warn!("app", "wm-portal: SelectSources refused: unknown session");
                RESPONSE_OTHER
            }
            (_, None) => {
                stilra_log::warn!(
                    "app",
                    "wm-portal: SelectSources refused: options not understood (types, cursor_mode or persist_mode)"
                );
                RESPONSE_OTHER
            }
            _ => {
                stilra_log::warn!(
                    "app",
                    "wm-portal: SelectSources refused: session already started"
                );
                RESPONSE_OTHER
            }
        };

        bus.send(response(call, code, vec![]))
    }

    fn start(
        &mut self,
        call: &Message,
        handle: &str,
        session_handle: &str,
        services: &mut Services,
    ) -> io::Result<()> {
        let Some(session) = self
            .sessions
            .get_mut(session_handle)
            .filter(|session| session.phase == Phase::Selected)
        else {
            stilra_log::warn!(
                "app",
                "wm-portal: Start refused: unknown session or sources not selected"
            );
            return services.bus.send(response(call, RESPONSE_OTHER, vec![]));
        };

        stilra_app::profiling::milestone("service:portal-start", [session.ticket, 0, 0]);
        let mut pending = PendingStart {
            call: call.clone(),
            handle: handle.into(),
            selection: None,
            persist: None,
            grant: None,
        };

        let request = session
            .request
            .clone()
            .expect("selected session has a request");
        let restored = restore(&request, session, services.grants, services.remember);

        if let Some((id, grant)) = restored {
            pending.persist = session.persist(grant.persist as u32, services.remember);
            pending.selection = Some(grant.selection.clone());
            pending.grant = Some(id);
            session.phase = Phase::Starting;

            services.streams.start(StreamRequest {
                ticket: session.ticket,
                app_id: session.app_id.clone(),
                selection: grant.selection,
                cursor_mode: request.cursor_mode,
            });
        } else {
            session.phase = Phase::Picking;

            services.picker.open(PickRequest {
                ticket: session.ticket,
                kind: PickKind::ScreenCast,
                app_id: session.app_id.clone(),
                types: request.types,
                preselect: self.last_source.get(&session.app_id).cloned(),
                remember: session.remember_allowed(services.remember),
            });
        }

        session.pending = Some(pending);
        Ok(())
    }
}

/// The live grant named by restore_data for this session's app key.
fn restore(
    request: &SourceRequest,
    session: &Session,
    grants: &Grants,
    remember: bool,
) -> Option<(String, Grant)> {
    let id = request.restore.as_deref()?;

    // Remember = never: every grant is ignored, the picker decides.
    if !remember {
        return None;
    }

    let grant = grants.find(id, &session.app_id)?;

    // A grant of another source type than the one asked for goes to the picker.
    if grant.selection.source.source_type() & request.types == 0 {
        return None;
    }

    Some((id.to_owned(), grant.clone()))
}

impl ScreenCast {
    pub(super) fn record_last_source(&mut self, app_key: String, source: Source) {
        if !self.last_source.contains_key(&app_key) && self.last_source.len() >= MAX_LAST_SOURCES {
            self.last_source.pop_first();
        }
        self.last_source.insert(app_key, source);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screencast_caps_reject_excess_sessions_and_evict_last_source() {
        let mut sc = ScreenCast::default();
        for i in 0..MAX_SESSIONS {
            sc.sessions.insert(
                format!("/session/{i}"),
                Session::new(i as u64, "app".into(), ":1.1".into()),
            );
        }
        assert_eq!(sc.sessions.len(), MAX_SESSIONS);
        assert!(!sc.can_accept_session("/session/0"));
        assert!(!sc.can_accept_session("/session/overflow"));

        for i in 0..=MAX_LAST_SOURCES {
            sc.record_last_source(
                format!("app-{i:03}"),
                Source::Output {
                    name: format!("DP-{i}"),
                },
            );
        }
        assert_eq!(sc.last_source.len(), MAX_LAST_SOURCES);
        assert!(!sc.last_source.contains_key("app-000"));
        assert!(
            sc.last_source
                .contains_key(&format!("app-{MAX_LAST_SOURCES:03}"))
        );
    }
}
