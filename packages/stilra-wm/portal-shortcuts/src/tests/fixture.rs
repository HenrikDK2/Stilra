//! Private bus calls plus a scripted ownership verdict; process identity is not under test.
use super::wm::Wm;
use crate::{Env, GlobalShortcuts, INTERFACE, MANAGE, store::Store};
use std::{collections::BTreeMap, os::fd::AsFd, time::Duration};
use stilra_dbus::{
    Kind, Message, Type, Value,
    testing::{ScriptedPeer, TestBus},
};
use stilra_sys::event::wait_readable;
use wm_portal_core::bus::Bus;
use wm_portal_core::compositor::wm::WmEvent;
use wm_portal_picker::{BindOutcome, BindRequest, PickOutcome, PickRequest, Picker};

const DESTINATION: &str = "org.freedesktop.impl.portal.desktop.wm";
const OBJECT: &str = "/org/freedesktop/portal/desktop";
pub(super) const APP: &str = "org.stilra.ShortcutTests";

#[derive(Default)]
pub(crate) struct Dialogs {
    pub open: BTreeMap<u64, BindRequest>,
    pub closed: Vec<u64>,
}

impl Picker for Dialogs {
    fn open(&mut self, _: PickRequest) {}
    fn close(&mut self, _: u64) {}
    fn take_outcomes(&mut self, _: &mut Vec<(u64, PickOutcome)>) {}
    fn bind(&mut self, request: BindRequest) {
        self.open.insert(request.ticket, request);
    }
    fn close_bind(&mut self, ticket: u64) {
        self.open.remove(&ticket);
        self.closed.push(ticket);
    }
    fn take_binds(&mut self, _: &mut Vec<(u64, BindOutcome)>) {}
}

pub(super) struct Fixture {
    pub shortcuts: GlobalShortcuts,
    pub wm: Wm,
    pub dialogs: Dialogs,
    bus: Bus,
    frontend: ScriptedPeer,
    sender: String,
    _bus: TestBus,
}

impl Fixture {
    pub fn new() -> Self {
        Self::version(5)
    }

    pub fn version(version: u32) -> Self {
        let test_bus = TestBus::start().expect("private D-Bus fixture is required");
        let mut backend = test_bus.peer();
        let serial = backend.bus.request_name(DESTINATION, 0).unwrap();
        backend.reply(serial);
        let mut frontend = test_bus.peer();
        let serial = frontend
            .bus
            .request_name("org.freedesktop.portal.Desktop", 0)
            .unwrap();
        frontend.reply(serial);
        let serial = frontend
            .bus
            .send(Message::call(DESTINATION, OBJECT, APP, "Identify", vec![]))
            .unwrap();
        let call = backend.receive(|message| message.kind == Kind::Call);
        let sender = call.sender.clone().unwrap();
        backend.bus.send(call.reply(vec![])).unwrap();
        frontend.reply(serial);
        Self {
            shortcuts: GlobalShortcuts {
                sessions: BTreeMap::new(),
                pending: Vec::new(),
                edits: Vec::new(),
                management: Vec::new(),
                last_manage: None,
                next_ticket: 0,
                store: Store::in_memory(),
            },
            wm: Wm::new(version),
            dialogs: Dialogs::default(),
            bus: Bus::new(backend.bus),
            frontend,
            sender,
            _bus: test_bus,
        }
    }

    pub fn with<R>(&mut self, step: impl FnOnce(&mut GlobalShortcuts, &mut Env<'_>) -> R) -> R {
        let mut env = Env {
            bus: &mut self.bus,
            wm: Some(&mut self.wm.link),
            picker: &mut self.dialogs,
        };
        step(&mut self.shortcuts, &mut env)
    }

    pub fn session(&mut self, token: &str, app: &str) -> String {
        let sender = self.sender.trim_start_matches(':').replace('.', "_");
        let path = format!("/org/freedesktop/portal/desktop/session/{sender}/{token}");
        let serial = self.invoke(
            INTERFACE,
            "CreateSession",
            vec![
                Value::Path("/request/create".into()),
                Value::Path(path.clone()),
                Value::String(app.into()),
                Value::dict_sv([]),
            ],
        );
        assert_eq!(self.response(serial), 0);
        path
    }

    pub fn bind(&mut self, session: &str, shortcuts: &[(&str, &str)], focused: bool) -> u32 {
        let entries = shortcuts
            .iter()
            .map(|(id, trigger)| {
                Value::Struct(vec![
                    Value::String((*id).into()),
                    Value::dict_sv([
                        ("description".into(), Value::String((*id).into())),
                        ("preferred_trigger".into(), Value::String((*trigger).into())),
                    ]),
                ])
            })
            .collect();
        let dictionary = Type::Array(Box::new(Type::Entry(
            Box::new(Type::Basic('s')),
            Box::new(Type::Basic('v')),
        )));
        let serial = self.invoke(
            INTERFACE,
            "BindShortcuts",
            vec![
                Value::Path("/request/bind".into()),
                Value::Path(session.into()),
                Value::Array(Type::Struct(vec![Type::Basic('s'), dictionary]), entries),
                Value::String(String::new()),
                Value::dict_sv([]),
            ],
        );
        // The socket fixture controls this independent prerequisite explicitly.
        self.with(|shortcuts, env| shortcuts.owner_status(session, focused, env))
            .unwrap();
        self.pump();
        serial
    }

    pub fn ticket(&self) -> u64 {
        *self
            .dialogs
            .open
            .keys()
            .next_back()
            .expect("open bind dialog")
    }

    pub fn allow(&mut self, ticket: u64, triggers: &[(&str, &str)], remember: bool) {
        self.answer(
            ticket,
            BindOutcome::Allow {
                triggers: triggers
                    .iter()
                    .map(|(id, trigger)| ((*id).into(), (*trigger).into()))
                    .collect(),
                remember,
            },
        );
    }

    pub fn answer(&mut self, ticket: u64, outcome: BindOutcome) {
        self.dialogs.open.remove(&ticket);
        self.with(|shortcuts, env| shortcuts.bind_answer(ticket, outcome, env))
            .unwrap();
        self.pump();
    }

    pub fn revoke(&mut self, app: &str, id: &str) {
        let serial = self.invoke(
            MANAGE,
            "Revoke",
            vec![Value::String(app.into()), Value::String(id.into())],
        );
        assert!(self.frontend.reply(serial).body.is_empty());
        self.pump();
    }

    pub fn status(&mut self, session: &str, id: &str, accepted: bool) {
        self.wm.answer(session, id, accepted);
        self.pump();
    }

    pub fn pump(&mut self) {
        for event in self.wm.pump() {
            match event {
                WmEvent::ShortcutStatus { session, id, bound } => {
                    self.with(|shortcuts, env| shortcuts.status(&session, &id, bound, env))
                        .unwrap();
                }
                _ => panic!("unexpected WM event in shortcut fixture"),
            }
        }
    }

    pub fn response(&mut self, serial: u32) -> u32 {
        let reply = self.frontend.reply(serial);
        let [Value::U32(code), _] = reply.body.as_slice() else {
            panic!("{reply:?}")
        };
        *code
    }

    pub fn trigger(&self, session: &str, id: &str) -> Option<&str> {
        self.shortcuts
            .sessions
            .get(session)?
            .bound
            .iter()
            .find(|bound| bound.id == id)
            .map(|bound| bound.trigger.as_str())
    }

    pub fn saved(&self, app: &str, id: &str) -> Option<&str> {
        self.shortcuts.store.trigger(app, id)
    }

    pub fn remember(&mut self, app: &str, id: &str, trigger: &str) {
        self.shortcuts.store.remember(app, id, trigger);
    }

    pub fn pending(&self) -> usize {
        self.shortcuts.pending.len()
    }

    pub fn close(&mut self, session: &str) {
        self.with(|shortcuts, env| shortcuts.close_session(session, env))
            .unwrap();
        self.pump();
    }

    pub fn close_all(&mut self) {
        self.with(|shortcuts, env| shortcuts.close_all(env))
            .unwrap();
        self.pump();
    }

    fn invoke(&mut self, interface: &str, member: &str, body: Vec<Value>) -> u32 {
        let serial = self
            .frontend
            .bus
            .send(Message::call(DESTINATION, OBJECT, interface, member, body))
            .unwrap();
        loop {
            let messages = self.bus.read().unwrap();
            if let Some(call) = messages
                .into_iter()
                .find(|message| message.kind == Kind::Call && message.serial == serial)
            {
                self.with(|shortcuts, env| shortcuts.call(&call, env))
                    .unwrap();
                return serial;
            }
            assert!(wait_readable(self.bus.as_fd(), Duration::from_secs(1)).unwrap());
        }
    }
}
