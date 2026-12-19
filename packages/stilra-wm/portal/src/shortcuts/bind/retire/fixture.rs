//! Production pending/completion owners and a WM socket; no D-Bus replacement.
use super::{Approval, GlobalShortcuts, Item, Pending, Verdict};
use crate::{
    picker::BindRequest,
    shortcuts::{
        Session,
        request::Request,
        store::Store,
        tests::{fixture::Dialogs, wm::Wm},
    },
    wm::WmEvent,
};
use std::collections::{BTreeMap, BTreeSet};
use stilra_dbus::{Message, Value};

pub(super) const APP: &str = "org.stilra.ShortcutOwnerTests";
pub(super) const SESSION: &str = "/session/old";

pub(super) fn session() -> Session {
    Session {
        app_id: APP.into(),
        frontend: ":1.1".into(),
        active: BTreeSet::new(),
        bound: Vec::new(),
    }
}

pub(super) fn pending(approval: Approval) -> Pending {
    Pending {
        call: Message::call(
            "org.example.Portal",
            "/request",
            "org.example.Shortcuts",
            "Bind",
            vec![],
        ),
        session: SESSION.into(),
        ticket: 1,
        asking: false,
        approval,
        focus_available: Some(false),
        remember: true,
        items: Vec::new(),
    }
}

pub(super) fn item(id: &str, trigger: &str) -> Item {
    Item::new(
        Request {
            id: id.into(),
            description: id.into(),
            preferred_trigger: trigger.into(),
        },
        trigger.into(),
        false,
    )
}

pub(super) struct Owner {
    pub shortcuts: GlobalShortcuts,
    pub wm: Wm,
    pub dialogs: Dialogs,
    pub drained: Vec<Pending>,
}

impl Owner {
    pub fn new(approval: Approval) -> Self {
        Self {
            shortcuts: GlobalShortcuts {
                sessions: BTreeMap::from([(SESSION.into(), session())]),
                pending: vec![pending(approval)],
                edits: Vec::new(),
                management: Vec::new(),
                last_manage: None,
                next_ticket: 1,
                store: Store::in_memory(),
            },
            wm: Wm::new(5),
            dialogs: Dialogs::default(),
            drained: Vec::new(),
        }
    }

    pub fn add(&mut self, id: &str, trigger: &str) {
        let mut item = item(id, trigger);
        item.bind(
            SESSION,
            Some(&mut self.wm.link),
            self.shortcuts.pending[0].approval,
        );
        self.shortcuts.pending[0].items.push(item);
        assert!(self.wm.pump().is_empty());
    }

    pub fn retire(&mut self, id: &str) {
        self.drained.extend(self.shortcuts.retire_pending(
            APP,
            id,
            Some(&mut self.wm.link),
            &mut self.dialogs,
        ));
        assert!(self.wm.pump().is_empty());
    }

    pub fn status(&mut self, id: &str, accepted: bool) {
        self.wm.answer(SESSION, id, accepted);
        let events = self.wm.pump();
        assert_eq!(events.len(), 1);
        let WmEvent::ShortcutStatus { session, id, bound } = &events[0] else {
            panic!("expected shortcut verdict")
        };
        assert_eq!(session, SESSION);
        self.shortcuts.pending[0]
            .items
            .iter_mut()
            .find(|item| item.id == *id)
            .unwrap()
            .verdict
            .answer(*bound);
    }

    pub fn verdict(&self, id: &str) -> Verdict {
        self.shortcuts.pending[0]
            .items
            .iter()
            .find(|item| item.id == id)
            .unwrap()
            .verdict
    }

    pub fn ready(&self) -> bool {
        self.shortcuts.pending[0]
            .items
            .iter()
            .all(|item| !item.verdict.waiting())
    }

    pub fn complete(&mut self) {
        assert!(self.ready());
        let pending = self.shortcuts.pending.remove(0);
        let reply = self
            .shortcuts
            .complete(pending)
            .expect("session still owns the call");
        assert!(matches!(reply.body.first(), Some(Value::U32(0))));
    }

    pub fn show_refusal(&mut self) -> u64 {
        let pending = &mut self.shortcuts.pending[0];
        pending.asking = true;
        self.dialogs.open.insert(
            pending.ticket,
            BindRequest {
                ticket: pending.ticket,
                app_id: APP.into(),
                manage: false,
                focus_available: false,
                items: vec![],
            },
        );
        pending.ticket
    }

    pub fn fresh_completion(&mut self, trigger: &str) {
        let mut fresh = pending(Approval::Given);
        fresh.session = "/session/fresh".into();
        let mut item = item("talk", trigger);
        item.verdict = Verdict::Bound;
        fresh.items.push(item);
        self.shortcuts
            .sessions
            .insert(fresh.session.clone(), session());
        assert!(self.shortcuts.complete(fresh).is_some());
    }
}
