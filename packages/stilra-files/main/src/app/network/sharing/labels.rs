//! Names and short details the popover's lines show.
use super::{Availability, Sharing};
use files_ops::devices::sharing::{Device, device_label};

impl Sharing {
    pub(super) fn waiting(&self, account: &str) -> Vec<Device> {
        self.status
            .as_ref()
            .and_then(|s| s.people.waiting.get(account))
            .cloned()
            .unwrap_or_default()
    }

    /// Why sharing is listed but not running, if it is not.
    pub(super) fn off(&self) -> Option<&'static str> {
        let people = &self.status.as_ref()?.people;
        people.runtime.off(people.shared)
    }

    /// `Last attempt from 10.147.17.5 · Today: wrong password`, the newest
    /// refused connection to any of this owner's shares.
    pub(super) fn last_attempt(&self) -> Option<String> {
        let people = &self.status.as_ref()?.people;
        let latest = people.attempts.iter().max_by_key(|a| a.at)?;
        let when = super::menus::seen(&self.zone, latest.at);
        let place = [latest.peer.to_string(), when]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        Some(format!(
            "Last attempt from {place}: {}",
            latest.reason.text()
        ))
    }

    pub(super) fn trusted(&self, network: &super::Lan) -> bool {
        self.status
            .as_ref()
            .is_some_and(|s| s.people.trusted.iter().any(|t| &t.network == network))
    }

    pub(super) fn available_label(&self, available: &Availability) -> String {
        match available {
            Availability::Private => "Private networks".into(),
            Availability::All => "All networks".into(),
            Availability::Only(network) => {
                let name = self.network_name(network);
                format!("Only {}", name.as_deref().unwrap_or("one network"))
            }
        }
    }

    /// The name a device announced, else its address.
    pub(super) fn device_label(&self, device: Device) -> String {
        let known = self
            .status
            .as_ref()
            .and_then(|s| s.people.devices.get(&device));
        device_label(device, known)
    }

    /// Its last address unless that is already its label, and when it last
    /// tried to connect: `10.147.17.23 · Today`.
    pub(super) fn device_detail(&self, device: Device) -> String {
        let known = self
            .status
            .as_ref()
            .and_then(|s| s.people.devices.get(&device));
        let label = self.device_label(device);
        let address = known
            .and_then(|k| k.address)
            .map(|ip| ip.to_string())
            .filter(|ip| *ip != label);
        let seen = super::menus::seen(&self.zone, known.map_or(0, |k| k.seen));
        [address.unwrap_or_default(), seen]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    }
}
