//! Combine related manager signals before notifying. A brief handoff, a manual
//! disconnect reason arriving after State, and a VPN following its uplink down
//! must not each produce a separate warning.
use crate::System;
use std::collections::BTreeMap;
use stilra_network_api::{Connectivity, Link, LinkEvent};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NetworkAlert {
    VpnConnected,
    VpnDisconnected,
    VpnFailed,
    InternetDisconnected,
    InternetFailed,
}

const SETTLE_NS: u64 = 2_000_000_000;
const RETRY_NS: u64 = 15_000_000_000;

#[derive(Default)]
struct Failure {
    pending: Option<(u64, NetworkAlert)>,
    quiet_until: u64,
}

impl Failure {
    fn schedule(&mut self, now: u64, alert: NetworkAlert) {
        if now >= self.quiet_until {
            self.pending.get_or_insert((now + SETTLE_NS, alert));
        }
    }

    fn silence(&mut self, until: u64) {
        self.pending = None;
        self.quiet_until = until;
    }

    fn take(&mut self, now: u64) -> Option<NetworkAlert> {
        let (deadline, alert) = self.pending?;
        if now < deadline {
            return None;
        }
        self.silence(now + RETRY_NS);
        Some(alert)
    }
}

#[derive(Default)]
pub(super) struct Alerts {
    ready: bool,
    state: Option<Connectivity>,
    wireless: bool,
    active: BTreeMap<String, (Link, bool)>,
    connected: bool,
    vpn: Failure,
    internet: Failure,
}

impl Alerts {
    pub(super) fn observe(&mut self, events: &[LinkEvent]) {
        if !events.is_empty() {
            let now = stilra_sys::time::monotonic_ns();
            for event in events {
                self.update(event, now);
            }
        }
    }

    fn update(&mut self, event: &LinkEvent, now: u64) {
        match event {
            LinkEvent::Reset => *self = Self::default(),
            LinkEvent::Ready => self.ready = true,
            LinkEvent::Connectivity { state, wireless } => {
                if self.wireless && !wireless || *state == Connectivity::Disabled {
                    self.manual(Link::Internet, now);
                }
                self.wireless = *wireless;
                if self.ready && self.state != Some(*state) {
                    self.connectivity(*state, now);
                }
                self.state = Some(*state);
            }
            LinkEvent::Active {
                path,
                link,
                connected,
            } => {
                let old = if let Some(entry) = self.active.get_mut(path) {
                    let prev = *entry;
                    *entry = (*link, *connected);
                    Some(prev)
                } else {
                    self.active.insert(path.clone(), (*link, *connected))
                };
                if *link == Link::Vpn && *connected && old != Some((*link, true)) && self.ready {
                    // A tunnel that recovers before the loss warning is a single session.
                    self.connected =
                        !matches!(self.vpn.pending, Some((_, NetworkAlert::VpnDisconnected)));
                    self.vpn = Failure::default();
                }
            }
            LinkEvent::Removed(path) => {
                if let Some((link, up)) = self.active.remove(path) {
                    self.lost(link, up, now);
                }
            }
            LinkEvent::Failed(link) => self.lost(*link, false, now),
            LinkEvent::Manual(link, path) => {
                if let Some(path) = path {
                    self.active.remove(path);
                }
                self.manual(*link, now);
            }
        }
    }

    fn connectivity(&mut self, state: Connectivity, now: u64) {
        match state {
            Connectivity::Online => self.internet = Failure::default(),
            Connectivity::Offline => {
                if self.state == Some(Connectivity::Online) {
                    self.internet
                        .schedule(now, NetworkAlert::InternetDisconnected);
                } else if self.state == Some(Connectivity::Connecting) {
                    self.internet.schedule(now, NetworkAlert::InternetFailed);
                }
            }
            Connectivity::Disabled | Connectivity::Connecting => {}
        }
    }

    fn manual(&mut self, link: Link, now: u64) {
        if link == Link::Internet {
            self.internet.silence(now + SETTLE_NS);
        }
        self.connected = false;
        self.vpn.silence(now + SETTLE_NS);
    }

    fn lost(&mut self, link: Link, up: bool, now: u64) {
        if !self.ready || self.state == Some(Connectivity::Disabled) {
            return;
        }
        match link {
            Link::Vpn => {
                self.connected = false;
                let alert = if up {
                    NetworkAlert::VpnDisconnected
                } else {
                    NetworkAlert::VpnFailed
                };
                self.vpn.schedule(now, alert);
            }
            // Only the manager knows if another device is still providing internet.
            Link::Internet if !up && self.state != Some(Connectivity::Online) => {
                self.internet.schedule(now, NetworkAlert::InternetFailed);
            }
            Link::Internet => {}
        }
    }

    fn take(&mut self, now: u64) -> Option<NetworkAlert> {
        if std::mem::take(&mut self.connected) {
            return Some(NetworkAlert::VpnConnected);
        }
        if let Some(alert) = self.internet.take(now) {
            self.vpn.silence(now + SETTLE_NS);
            return Some(alert);
        }
        if self.internet.pending.is_some() {
            return None;
        }
        self.vpn.take(now)
    }

    fn deadline(&self) -> Option<u64> {
        self.internet.pending.or(self.vpn.pending).map(|(at, _)| at)
    }
}

impl System {
    pub fn network_deadline(&self) -> Option<u64> {
        self.alerts.deadline()
    }

    pub fn take_network_alert(&mut self, now: u64) -> Option<NetworkAlert> {
        self.alerts.take(now)
    }
}

#[cfg(test)]
mod tests;
