//! `org.freedesktop.impl.portal.GlobalShortcuts` v1.
//!
//! An app creates a session and binds shortcuts with an optional preferred
//! trigger. The user approves them in a dialog (`bind`); an app whose
//! shortcuts are all configured or remembered skips it. wm owns the keys
//! (`wm_share_v1` v2): it rejects triggers that do not parse, that a wm key
//! bind owns, or that another shortcut holds, and rejected shortcuts are left
//! out of the answer. wm reports presses and releases, which leave as
//! `Activated` and `Deactivated` signals. `manage` edits or revokes triggers
//! later and sends `ShortcutsChanged`.
//! v5 also supports session-only shortcuts pinned to a verified focused Wayland client.
//! Without wm, or with a wm older than v2, nothing with a trigger binds.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
#[doc(hidden)]
pub mod bench;
mod bind;
mod manage;
mod preferences;
mod request;
mod store;
#[cfg(test)]
mod tests;
pub(crate) use wm_portal_picker::trigger;

use wm_portal_core::bus::Bus;
use wm_portal_core::compositor::wm::WmLink;
use wm_portal_core::reply::{RESPONSE_OTHER, RESPONSE_SUCCESS, SESSION, response};
use wm_portal_picker::Picker;

use bind::Pending;
use manage::{Edit, Management};
pub use manage::{MANAGE, edits_without_dialog};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};
use stilra_dbus::{Interface, Message, Type, Value};
use store::Store;

pub const INTERFACE: &str = "org.freedesktop.impl.portal.GlobalShortcuts";

const VERSION: u32 = 1;

pub fn interface() -> Interface {
    let mut interface = Interface::default();

    interface.property("version", Value::U32(VERSION), false);

    interface
}

/// What a GlobalShortcuts step may touch besides its own sessions.
pub struct Env<'a> {
    pub bus: &'a mut Bus,
    pub wm: Option<&'a mut WmLink>,
    pub picker: &'a mut dyn Picker,
}

/// A shortcut wm holds a trigger for (or one without any trigger).
#[derive(Clone)]
struct Bound {
    id: String,
    focused: bool,
    description: String,
    /// The trigger in the XDG spelling; empty when none.
    trigger: String,
    /// Empty when the app asked for no trigger.
    trigger_description: String,
}

struct Session {
    app_id: String,
    frontend: String,
    /// Only activations actually delivered can produce a matching release.
    active: BTreeSet<String>,
    bound: Vec<Bound>,
}

/// Sessions by session object path, and binds waiting for wm.
pub struct GlobalShortcuts {
    sessions: BTreeMap<String, Session>,
    pending: Vec<Pending>,
    /// Manage edits waiting for wm's verdict.
    edits: Vec<Edit>,
    management: Vec<Management>,
    /// Last time a management dialog was opened or answered, for DoS cooldown.
    last_manage: Option<std::time::Instant>,
    /// Last approval dialog ticket handed out.
    next_ticket: u64,
    store: Store,
}

impl Default for GlobalShortcuts {
    fn default() -> Self {
        Self::new()
    }
}

impl GlobalShortcuts {
    pub fn new() -> Self {
        Self {
            sessions: BTreeMap::new(),
            pending: Vec::new(),
            edits: Vec::new(),
            management: Vec::new(),
            last_manage: None,
            next_ticket: 0,
            store: Store::load(),
        }
    }

    /// The call is a GlobalShortcuts method or a Session method of ours.
    pub fn handles(&self, call: &Message) -> bool {
        match call.interface.as_deref() {
            Some(INTERFACE | MANAGE) => true,
            Some(SESSION) => call
                .path
                .as_deref()
                .is_some_and(|path| self.sessions.contains_key(path)),
            _ => false,
        }
    }

    pub fn call(&mut self, call: &Message, env: &mut Env) -> io::Result<()> {
        let interface = call.interface.as_deref().unwrap_or("");
        let member = call.member.as_deref().unwrap_or("");
        let path = call.path.as_deref().unwrap_or("");

        if interface == MANAGE {
            return self.manage(call, env);
        }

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
            ) => self.create_session(call, session, app_id, env),
            (
                INTERFACE,
                "BindShortcuts",
                [
                    Value::Path(_),
                    Value::Path(session),
                    shortcuts,
                    Value::String(_),
                    _,
                ],
            ) => self.bind_shortcuts(call, session, shortcuts, env),
            (INTERFACE, "ListShortcuts", [Value::Path(_), Value::Path(session)]) => {
                self.list_shortcuts(call, session, env)
            }
            (SESSION, "Close", []) => {
                self.close_session(path, env)?;
                env.bus.send(call.reply(vec![]))
            }
            _ => env.bus.send(call.error(
                "org.freedesktop.DBus.Error.InvalidArgs",
                "unknown method or arguments",
            )),
        }
    }

    fn can_accept_session(&self, session_handle: &str) -> bool {
        const MAX_SESSIONS: usize = 64;
        !self.sessions.contains_key(session_handle) && self.sessions.len() < MAX_SESSIONS
    }

    fn create_session(
        &mut self,
        call: &Message,
        session_handle: &str,
        app_id: &str,
        env: &mut Env,
    ) -> io::Result<()> {
        if !self.can_accept_session(session_handle) {
            return env.bus.send(response(call, RESPONSE_OTHER, vec![]));
        }

        let Some(frontend) = call.sender.clone() else {
            return env.bus.send(response(call, RESPONSE_OTHER, vec![]));
        };
        let session = Session {
            app_id: app_id.into(),
            frontend,
            active: BTreeSet::new(),
            bound: Vec::new(),
        };

        self.sessions.insert(session_handle.into(), session);
        env.bus.send(response(call, RESPONSE_SUCCESS, vec![]))
    }

    fn list_shortcuts(&mut self, call: &Message, session: &str, env: &mut Env) -> io::Result<()> {
        let reply = match self.sessions.get(session) {
            Some(session) => bound_response(call, session),
            None => response(call, RESPONSE_OTHER, vec![]),
        };

        env.bus.send(reply)
    }

    /// Session.Close: wm forgets the session's shortcuts; its waiting binds fail.
    fn close_session(&mut self, path: &str, env: &mut Env) -> io::Result<()> {
        if self.sessions.remove(path).is_none() {
            return Ok(());
        }

        if let Some(wm) = env.wm.as_deref_mut() {
            wm.unbind_shortcuts(path);
        }

        self.edits.retain(|edit| edit.session != path);

        for pending in self.take_pending(path) {
            if pending.asking {
                env.picker.close_bind(pending.ticket);
            }

            env.bus
                .send(response(&pending.call, RESPONSE_OTHER, vec![]))?;
        }

        Ok(())
    }

    /// A new frontend owner ends every session of the old one.
    pub fn close_all(&mut self, env: &mut Env) -> io::Result<()> {
        let paths: Vec<String> = self.sessions.keys().cloned().collect();

        for path in paths {
            self.close_session(&path, env)?;
        }

        Ok(())
    }

    /// wm reports a pressed or released shortcut: `Activated` or `Deactivated`.
    pub fn activated(
        &mut self,
        session: &str,
        id: &str,
        time: u32,
        pressed: bool,
        env: &mut Env,
    ) -> io::Result<()> {
        let Some(owner) = self.sessions.get_mut(session) else {
            return Ok(());
        };

        // New presses require a confirmed binding. Finish a previous press
        // even when a rebind or revocation has already removed it.
        let report = if pressed {
            owner.bound.iter().any(|bound| bound.id == id)
                && !owner.active.contains(id)
                && owner.active.insert(id.into())
        } else {
            owner.active.remove(id)
        };
        if !report {
            return Ok(());
        }

        let member = if pressed { "Activated" } else { "Deactivated" };

        let body = vec![
            Value::Path(session.into()),
            Value::String(id.into()),
            Value::U64(u64::from(time)),
            Value::dict_sv([]),
        ];

        let mut signal = Message::signal(wm_portal_core::OBJECT_PATH, INTERFACE, member, body);
        // Only the frontend that created this session forwards its activations.
        signal.destination = Some(owner.frontend.clone());
        env.bus.send(signal)
    }
}

/// `(0, {shortcuts: a(sa{sv})})` for every shortcut of the session.
fn bound_response(call: &Message, session: &Session) -> Message {
    response(
        call,
        RESPONSE_SUCCESS,
        vec![("shortcuts".into(), shortcut_array(session.bound.iter()))],
    )
}

/// `a(sa{sv})` of id, description and trigger description.
fn shortcut_array<'bound>(shortcuts: impl Iterator<Item = &'bound Bound>) -> Value {
    let entries = shortcuts.map(|bound| {
        let properties = Value::dict_sv([
            (
                "description".into(),
                Value::String(bound.description.clone()),
            ),
            (
                "trigger_description".into(),
                Value::String(bound.trigger_description.clone()),
            ),
        ]);

        Value::Struct(vec![Value::String(bound.id.clone()), properties])
    });

    let dictionary = Type::Array(Box::new(Type::Entry(
        Box::new(Type::Basic('s')),
        Box::new(Type::Basic('v')),
    )));

    let entry_type = Type::Struct(vec![Type::Basic('s'), dictionary]);

    Value::Array(entry_type, entries.collect())
}

#[cfg(test)]
mod cap_tests {
    use super::*;

    #[test]
    fn shortcuts_session_cap_rejects_cap_plus_one() {
        let mut gs = GlobalShortcuts {
            sessions: BTreeMap::new(),
            pending: Vec::new(),
            edits: Vec::new(),
            management: Vec::new(),
            last_manage: None,
            next_ticket: 0,
            store: Store::in_memory(),
        };
        for i in 0..64 {
            assert!(gs.can_accept_session(&format!("/s/{i}")));
            gs.sessions.insert(
                format!("/s/{i}"),
                Session {
                    app_id: "app".into(),
                    frontend: ":1.1".into(),
                    active: BTreeSet::new(),
                    bound: Vec::new(),
                },
            );
        }
        assert!(!gs.can_accept_session("/s/0"));
        assert!(!gs.can_accept_session("/s/64"));
    }
}
