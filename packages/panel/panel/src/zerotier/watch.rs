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
