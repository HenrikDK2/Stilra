//! Tells the worker what the user is looking at.
use super::Service;
use crate::{State, popup::Detail};
use panel_system::zerotier::{Command, Watch};

impl Service {
    /// Tell the worker what the user is looking at. Only changes are sent, and
    /// a closed popup is the default, so an idle panel sends nothing.
    pub(super) fn watch(&mut self, watch: Watch) {
        if watch == self.watching {
            return;
        }
        if let Some(sender) = &self.sender
            && sender.send(Command::Watch(watch.clone())).is_ok()
        {
            self.watching = watch;
        }
    }
}

impl State {
    /// The most the worker may do: live data on a visible member list, events
    /// while the popup is open elsewhere, nothing when it is closed.
    pub(crate) fn sync_zerotier_watch(&mut self) {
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
        assert_eq!(inbox.try_recv(), Ok(Command::Watch(members)));
        assert!(inbox.try_recv().is_err());
        service.watch(Watch::Open);
        service.watch(Watch::Closed);
        assert_eq!(inbox.try_recv(), Ok(Command::Watch(Watch::Open)));
        assert_eq!(inbox.try_recv(), Ok(Command::Watch(Watch::Closed)));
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
}
