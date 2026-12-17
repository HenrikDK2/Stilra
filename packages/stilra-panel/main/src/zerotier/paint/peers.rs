//! The live member list: resolved names with their source, presence, and a
//! copyable address on each row.
use super::{Brush, Hit, Page, View, members::FIRST};
use panel_system::zerotier::{Network, Peer, Peers, Presence, Source};
use stilra_ui::widgets::{DeviceRow, Presence as Dot};

fn dot(presence: Presence) -> Dot {
    match presence {
        Presence::Online => Dot::Online,
        Presence::Unreachable => Dot::Unreachable,
        Presence::Unknown => Dot::Unknown,
    }
}

impl View {
    pub(super) fn peers(&mut self, brush: &mut Brush, network: &Network, peers: &Peers) {
        let heading = format!("Other members ({})", peers.list.len());
        self.group(
            brush,
            FIRST - 1,
            &heading,
            if peers.metrics { "Live" } else { "" },
        );
        if peers.list.is_empty() {
            self.caption(brush, FIRST, "No other members seen yet.");
        }
        for (index, peer) in peers.list.iter().enumerate() {
            let rect = self.row(FIRST + index as i32);
            if self.rename.as_ref().is_some_and(|r| r.id == peer.id) {
                let slot = 200 + index % 24;
                let field = DeviceRow::edit(
                    brush,
                    rect,
                    slot,
                    dot(peer.presence),
                    &self.field,
                    &peer.discovered.text,
                );
                self.target(field, Hit::Field);
            } else {
                self.peer_row(brush, network, peer, index);
            }
        }
    }

    fn peer_row(&mut self, brush: &mut Brush, network: &Network, peer: &Peer, index: usize) {
        let rect = self.row(FIRST + index as i32);
        let page = Page::Details(network.id.clone(), Some(peer.id.clone()));
        let state = self.target(rect, Hit::Open(page));
        if !rect.intersects(brush.painter.clip()) {
            return;
        }
        let slot = FIRST as usize + index;
        let address = peer.addresses.first().map(String::as_str);
        let source = if peer.name.source == Source::Nickname {
            ""
        } else {
            peer.name.source.label()
        };
        let row = DeviceRow::new(rect, &peer.name.text, 200 + index % 24)
            .source(source)
            .address(address)
            .presence(dot(peer.presence))
            .feedback(self.feedback.for_row(slot));
        let target = row.target(brush.text);
        let copy = match address {
            Some(ip) if !target.is_empty() => self.target(target, Hit::Copy(slot, ip.to_owned())),
            _ => Default::default(),
        };
        row.paint(brush, state, copy);
    }
}
