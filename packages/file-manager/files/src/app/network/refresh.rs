use super::{App, discovery::Action};

impl App {
    pub(super) fn network_discovery_deadline(&self) -> Option<u64> {
        self.network
            .dialog
            .as_ref()?
            .discovery
            .as_ref()?
            .next_deadline()
    }

    pub(super) fn poll_network_discovery(&mut self, now: u64) {
        let Some(dialog) = &mut self.network.dialog else {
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
