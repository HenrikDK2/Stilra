//! Tells the worker what the user is looking at.
use super::Service;
use crate::{State, dashboard::popup::Detail};
use panel_system::zerotier::{Command, Snapshot, Watch};

impl Service {
    /// Tell the worker what the user is looking at. Only changes are sent, and
    /// a closed popup is the default, so an idle panel sends nothing.
    pub(super) fn watch(&mut self, watch: Watch) {
        if watch == self.watching {
            return;
        }
        let Some(sender) = &self.sender else {
            return;
        };
        // Contacting members is allowed only while their list is on screen:
        // switched on before the list's first refresh, off before it ends.
        let probing = matches!(watch, Watch::Members(_));
        if probing != self.probing {
            if sender.send(Command::Probing(probing)).is_err() {
                return;
            }
            self.probing = probing;
        }
        if sender.send(Command::Watch(watch.clone())).is_ok() {
            self.watching = watch;
        }
    }

    /// A member's own page reads the list it was opened from. The worker drops
    /// live data once the list is left, so keep the last list while the popup
    /// stays open, and forget it when the popup closes.
    pub(super) fn keep_members(&self, snapshot: &mut Snapshot) {
        if self.watching != Watch::Open {
            return;
        }
        for network in &mut snapshot.networks {
            if network.peers.is_none()
                && let Some(old) = self.current.networks.iter().find(|n| n.id == network.id)
            {
                network.peers = old.peers.clone();
            }
        }
    }
}

impl State {
    /// A name being edited when its popup goes away is saved, like leaving the field.
    fn save_closed_renames(&mut self) {
        let mut saved = Vec::new();
        for (_, screen) in self.screens.iter_mut() {
            if screen.detail != Some(Detail::ZeroTier) {
                saved.extend(screen.zerotier.view.finish_rename(true));
            }
        }
        for command in saved {
            self.zerotier.send(command);
        }
    }

    /// The most the worker may do: live data on a visible member list, events
    /// while the popup is open elsewhere, nothing when it is closed.
    pub(crate) fn sync_zerotier_watch(&mut self) {
        self.save_closed_renames();
        let mut watch = Watch::Closed;
        for (_, screen) in self.screens.iter() {
            if screen.detail != Some(Detail::ZeroTier) {
                continue;
            }
            match screen.zerotier.view.listed_network() {
                Some(network) => {
                    watch = Watch::Members(network.to_owned());
                    break;
                }
                None => watch = Watch::Open,
            }
        }
        self.zerotier.watch(watch);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use panel_system::zerotier::Handle;
    use panel_system::zerotier::Snapshot;
    use std::sync::mpsc;

    #[test]
    fn watching_sends_each_change_once_and_a_closed_popup_sends_nothing() {
        let (sender, inbox) = mpsc::channel();
        let mut service = Service {
            sender: Some(Handle::detached(sender)),
            ..Default::default()
        };
        for _ in 0..3 {
            service.watch(Watch::Closed);
        }
        assert!(inbox.try_recv().is_err(), "closed is the starting state");
        let members = Watch::Members("0123456789abcdef".into());
        service.watch(members.clone());
        service.watch(members.clone());
        assert_eq!(inbox.try_recv(), Ok(Command::Probing(true)));
        assert_eq!(inbox.try_recv(), Ok(Command::Watch(members)));
        assert!(inbox.try_recv().is_err());
        service.watch(Watch::Open);
        service.watch(Watch::Closed);
        assert_eq!(inbox.try_recv(), Ok(Command::Probing(false)));
        assert_eq!(inbox.try_recv(), Ok(Command::Watch(Watch::Open)));
        assert_eq!(inbox.try_recv(), Ok(Command::Watch(Watch::Closed)));
        assert!(inbox.try_recv().is_err());
        assert!(
            service.pending.is_none(),
            "watching never locks the buttons"
        );
    }

    #[test]
    fn a_failed_nickname_becomes_one_notice_and_never_an_inline_error() {
        let mut service = Service::default();
        service.receive(Snapshot {
            name_failure: Some("Couldn’t save the device name".into()),
            reply: Some(Command::Nickname("0123456789".into(), Some("x".into()))),
            ..Default::default()
        });
        assert_eq!(
            service.notice.as_deref(),
            Some("Couldn’t save the device name")
        );
        assert!(service.current.error.is_none(), "no inline text");
        assert!(service.current.name_failure.is_none());
        assert_eq!(
            service.notice.take().as_deref(),
            Some("Couldn’t save the device name")
        );
        service.receive(Snapshot::default());
        assert!(service.notice.is_none());
    }

    #[test]
    fn members_are_contacted_only_while_their_list_is_shown() {
        let (sender, inbox) = mpsc::channel();
        let mut service = Service {
            sender: Some(Handle::detached(sender)),
            ..Default::default()
        };
        let probing = |inbox: &mpsc::Receiver<Command>| {
            inbox
                .try_iter()
                .filter_map(|command| match command {
                    Command::Probing(on) => Some(on),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        service.watch(Watch::Open);
        assert!(probing(&inbox).is_empty(), "open elsewhere never probes");
        service.watch(Watch::Members("0123456789abcdef".into()));
        service.watch(Watch::Members("fedcba9876543210".into()));
        assert_eq!(probing(&inbox), [true], "another list keeps it on");
        service.watch(Watch::Closed);
        assert_eq!(probing(&inbox), [false]);
        service.watch(Watch::Members("0123456789abcdef".into()));
        service.watch(Watch::Open);
        assert_eq!(probing(&inbox), [true, false]);
    }

    #[test]
    fn a_member_page_keeps_the_list_it_was_opened_from_until_the_popup_closes() {
        use panel_system::zerotier::{Network, Peers};
        let list = Snapshot {
            networks: vec![Network {
                id: "0123456789abcdef".into(),
                peers: Some(Peers::default()),
                ..Network::default()
            }],
            ..Default::default()
        };
        let bare = Snapshot {
            networks: vec![Network {
                id: "0123456789abcdef".into(),
                ..Network::default()
            }],
            ..Default::default()
        };
        let mut service = Service {
            watching: Watch::Members("0123456789abcdef".into()),
            ..Default::default()
        };
        service.receive(list);
        service.watching = Watch::Open;
        service.receive(bare.clone());
        assert!(service.current.networks[0].peers.is_some());
        service.watching = Watch::Closed;
        service.receive(bare);
        assert!(service.current.networks[0].peers.is_none());
    }

    #[test]
    fn a_rename_waits_for_the_command_in_flight_instead_of_being_lost() {
        let (sender, inbox) = mpsc::channel();
        let mut service = Service {
            sender: Some(Handle::detached(sender)),
            ..Default::default()
        };
        let rename = Command::Nickname("0123456789".into(), Some("Ann".into()));
        service.send(Command::Refresh);
        service.send(rename.clone());
        service.send(Command::Stop);
        assert_eq!(inbox.try_recv(), Ok(Command::Refresh));
        assert!(inbox.try_recv().is_err());
        service.receive(Snapshot {
            reply: Some(Command::Refresh),
            ..Default::default()
        });
        assert_eq!(inbox.try_recv(), Ok(rename));
        assert!(inbox.try_recv().is_err(), "only renames are kept");
    }
}
