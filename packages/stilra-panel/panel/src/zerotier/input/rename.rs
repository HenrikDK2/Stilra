//! Renaming a device in place: F2 or the row menu starts it, Enter or leaving
//! the field saves, Esc restores. Nothing but the row changes.
use super::{Command, Effect, Hit, Page, Snapshot, View, entry::Field};
use panel_system::zerotier::{Peer, Source};

pub(in crate::zerotier) struct Rename {
    pub(in crate::zerotier) id: String,
    /// The name on screen when editing began, to tell a change from none.
    current: String,
    nickname: bool,
}

impl View {
    pub(in crate::zerotier) fn peer<'a>(&self, data: &'a Snapshot, id: &str) -> Option<&'a Peer> {
        let (network, None) = self.page.details(data)? else {
            return None;
        };
        network.peers.as_ref()?.list.iter().find(|p| p.id == id)
    }

    pub(super) fn start_rename(&mut self, id: &str, data: &Snapshot) {
        let Some(peer) = self.peer(data, id) else {
            return;
        };
        self.rename = Some(Rename {
            id: id.to_owned(),
            current: peer.name.text.clone(),
            nickname: peer.name.source == Source::Nickname,
        });
        self.field = Field::name(&peer.name.text);
        self.menu = None;
        self.pressed = None;
        self.feedback = Default::default();
        self.focus = Some(Hit::Field);
    }

    /// The device being renamed, while it is still listed.
    pub(super) fn renaming<'a>(&self, data: &'a Snapshot) -> Option<&'a Peer> {
        self.peer(data, &self.rename.as_ref()?.id)
    }

    /// Leave the field. A save becomes the command to send; the row keeps the
    /// keyboard focus it had before.
    pub(crate) fn finish_rename(&mut self, save: bool) -> Option<Command> {
        let rename = self.rename.take()?;
        let text = self.field.value().trim().to_owned();
        self.field = Field::default();
        if let Page::Details(network, None) = &self.page {
            let page = Page::Details(network.clone(), Some(rename.id.clone()));
            self.focus = Some(Hit::Open(page));
        }
        if !save {
            return None;
        }
        match text {
            text if text.is_empty() => rename
                .nickname
                .then_some(Command::Nickname(rename.id, None)),
            text if text == rename.current => None,
            text => Some(Command::Nickname(rename.id, Some(text))),
        }
    }

    pub(super) fn leave_field(&mut self, save: bool) -> Option<Effect> {
        self.finish_rename(save).map(Effect::Command)
    }
}
