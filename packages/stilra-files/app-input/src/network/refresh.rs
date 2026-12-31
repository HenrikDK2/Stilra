use files_app_state::{App, Host};

use super::{browse::NetworkBrowseImpl, discovery::Action};

pub trait NetworkRefreshImpl {
    fn network_discovery_deadline(&self) -> Option<u64>;
    fn poll_network_discovery(&mut self, now: u64);
}

impl<D: Host> NetworkRefreshImpl for App<D> {
    fn network_discovery_deadline(&self) -> Option<u64> {
        self.network
            .active
            .browse()?
            .discovery
            .as_ref()?
            .next_deadline()
    }

    fn poll_network_discovery(&mut self, now: u64) {
        let Some(dialog) = self.network.active.browse_mut() else {
            return;
        };
        let action = dialog
            .discovery
            .as_mut()
            .map_or(Action::Wait, |discovery| discovery.poll(now));

        match action {
            Action::Refresh => {
                let location = dialog.location.clone();
                self.list_network(self.network.token, location);
            }
            Action::Finished => {
                dialog.discovery = None;
                self.invalidate();
            }
            Action::Wait => {}
        }
    }
}
