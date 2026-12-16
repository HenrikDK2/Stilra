//! Events that only become a token for `poll` and `await`: picker and scope
//! requests, grant revokes and portal shortcut status and activation.
use super::{Portal, protocol::wm_share_v1 as share};
use wayland_client::Proxy;

impl Portal {
    /// Records `event` as an event token; other events are not notifications.
    pub(super) fn note_notification(&mut self, event: share::Event) {
        let token = match event {
            share::Event::PickerRequest { kind, session } => {
                let name = session
                    .as_ref()
                    .and_then(|session| session.data::<String>())
                    .map_or("-", String::as_str);

                format!("picker:{}:{name}", u32::from(kind))
            }
            share::Event::ScopeRequest { pid, desktop_id } => format!("scope:{pid}:{desktop_id}"),
            share::Event::RevokeGrant { id } => format!("revoke:{id}"),
            share::Event::ShortcutStatus { session, id, bound } => {
                format!("shortcut-status:{session}:{id}:{bound}")
            }
            share::Event::ShortcutActivated {
                session,
                id,
                pressed,
                ..
            } => format!("shortcut:{session}:{id}:{pressed}"),
            other => panic!("not a notification: {other:?}"),
        };

        self.events.push(token);
    }
}
