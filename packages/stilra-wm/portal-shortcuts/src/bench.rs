//! Benchmark and allocation-test entry points of the shortcut hot paths.
use super::{Bound, Session, bound_response, store::Store};

use std::collections::BTreeSet;
use stilra_dbus::Message;

/// A session with `count` bound shortcuts and a ListShortcuts call for it.
pub struct ShortcutReply {
    call: Message,
    session: Session,
}

impl ShortcutReply {
    pub fn new(count: usize) -> Self {
        let bound = (0..count)
            .map(|index| Bound {
                id: format!("shortcut-{index}"),
                focused: false,
                description: "Push to talk".into(),
                trigger: "CTRL+ALT+j".into(),
                trigger_description: "Ctrl+Alt+J".into(),
            })
            .collect();
        let mut call = Message::call(
            "org.freedesktop.impl.portal.desktop.wm",
            "/org/freedesktop/portal/desktop",
            super::INTERFACE,
            "ListShortcuts",
            vec![],
        );
        call.sender = Some(":1.1".into());

        Self {
            call,
            session: Session {
                app_id: "org.example.App".into(),
                frontend: ":1.1".into(),
                active: BTreeSet::new(),
                bound,
            },
        }
    }

    pub fn reply(&self) -> Message {
        bound_response(&self.call, &self.session)
    }
}

/// An in-memory store holding `count` remembered triggers.
pub struct ShortcutStore {
    store: Store,
    text: String,
    last: String,
}

impl ShortcutStore {
    pub fn new(count: usize) -> Self {
        let mut store = Store::in_memory();

        for index in 0..count {
            store.remember(
                "org.example.App",
                &format!("shortcut-{index}"),
                "CTRL+ALT+j",
            );
        }

        let text = store.encode();

        Self {
            store,
            text,
            last: format!("shortcut-{}", count.saturating_sub(1)),
        }
    }

    pub fn encode(&self) -> usize {
        self.store.encode().len()
    }

    pub fn decode(&self) -> usize {
        super::store::decode_lines(&self.text)
    }

    /// Finds the last entry and remembers an unchanged trigger.
    pub fn unchanged(&mut self) {
        self.store
            .remember("org.example.App", &self.last, "CTRL+ALT+j");
    }
}
