//! What the worker does, and when: nothing while the popup is closed beyond
//! hearing about the unit; events while it is open; and live data every two
//! seconds only on a network's member list.
//!
//! No clock or thread here: callers pass the current time and run whatever
//! `deadline` asks for, so the cadence and the "nothing runs" guarantee are
//! tested without sleeping.
use std::time::Duration;

use super::{
    Command, Health, Snapshot, Watch,
    clock::Moment,
    live::{self, Live},
    local::{Client, Monitor},
    nicknames::Nicknames,
    units,
};

/// Live refresh period on a member list.
pub(super) const TICK: Duration = Duration::from_secs(2);
/// A tick that overruns still leaves the worker this much idle.
const MIN_GAP: Duration = Duration::from_millis(250);
/// Burst of link, address and unit events settles into one refresh.
pub(super) const SETTLE: Duration = Duration::from_millis(300);
/// Service-level facts (node online, networks) change without any event, so a
/// member list re-reads them now and then.
pub(super) const FULL: Duration = Duration::from_secs(30);

pub(super) enum Step {
    Continue,
    Quit,
}

pub(super) struct Session<C: Client> {
    pub monitor: Monitor,
    pub client: C,
    pub current: Snapshot,
    pub watch: Watch,
    live: Live,
    nicknames: Nicknames,
    settle: Option<Moment>,
    tick: Option<Moment>,
    full: Option<Moment>,
}

impl<C: Client> Session<C> {
    pub(super) fn new(client: C, nicknames: Nicknames) -> Self {
        Self {
            monitor: Monitor::default(),
            client,
            current: Snapshot::default(),
            watch: Watch::Closed,
            live: Live::default(),
            nicknames,
            settle: None,
            tick: None,
            full: None,
        }
    }

    /// The first snapshot, read once at startup.
    pub(super) fn start(&mut self) -> Snapshot {
        self.current = self.read();
        self.current.clone()
    }

    /// When the worker must next wake itself. None when nothing is scheduled,
    /// which is always the case while the popup is closed and no event is pending.
    pub(super) fn deadline(&self) -> Option<Moment> {
        [self.settle, self.tick, self.full]
            .into_iter()
            .flatten()
            .min()
    }

    /// Whether the worker should watch interface events at all.
    pub(super) fn wants_links(&self) -> bool {
        self.watch != Watch::Closed
    }

    fn read(&mut self) -> Snapshot {
        let mut snapshot = self.monitor.read(&mut self.client);
        self.nicknames.reload();
        for network in &mut snapshot.networks {
            live::present(network, &self.nicknames);
        }
        if let Watch::Members(id) = &self.watch {
            let (local, now) = (snapshot.device_id.clone(), Moment::now());
            if let Some(network) = snapshot.networks.iter_mut().find(|n| n.id == *id) {
                let peers = self.live.peers(
                    &mut self.client,
                    network,
                    local.as_deref(),
                    &self.nicknames,
                    now,
                );
                network.peers = peers;
            }
        }
        snapshot
    }

    fn emit(&mut self, next: Snapshot, publish: &mut impl FnMut(Snapshot) -> bool) -> Step {
        if next == self.current {
            return Step::Continue;
        }
        if !publish(next.clone()) {
            return Step::Quit;
        }
        self.current = next;
        self.current.reply = None;
        Step::Continue
    }

    /// A link or address event on a ZeroTier interface, or any unit change
    /// while open: refresh once the burst settles.
    pub(super) fn event(&mut self, now: Moment) {
        if self.watch != Watch::Closed {
            self.settle.get_or_insert(now + SETTLE);
        }
    }

    /// A unit's state arrived over the bus. Closed: fold it in and nothing
    /// more, spawning nothing. Open: also refresh the service data once.
    pub(super) fn unit(
        &mut self,
        state: &units::State,
        now: Moment,
        publish: &mut impl FnMut(Snapshot) -> bool,
    ) -> Step {
        let Some(next) = self.monitor.fold(state, &self.current) else {
            return Step::Continue;
        };
        if next.health.running() && next.health != Health::Online && self.watch != Watch::Closed {
            self.settle.get_or_insert(now + SETTLE);
        }
        self.emit(next, publish)
    }

    pub(super) fn command(
        &mut self,
        command: Command,
        now: Moment,
        publish: &mut impl FnMut(Snapshot) -> bool,
    ) -> Step {
        match command {
            Command::Watch(watch) => self.set_watch(watch, now, publish),
            Command::Probing(allowed) => {
                self.live.probing = allowed;
                Step::Continue
            }
            Command::Nickname(id, name) => {
                let error = self.nicknames.set(&id, name.as_deref()).err();
                let mut next = self.read();
                if error.is_some() {
                    next.name_failure = Some("Couldn’t save the device name".into());
                }
                next.reply = Some(Command::Nickname(id, name));
                self.finish_action(next, publish)
            }
            action => {
                let current = self.current.clone();
                let Some(mut next) =
                    self.monitor
                        .execute(&mut self.client, &current, action, publish)
                else {
                    return Step::Quit;
                };
                // The action's own read has no nicknames or member list.
                for network in &mut next.networks {
                    live::present(network, &self.nicknames);
                }
                self.finish_action(next, publish)
            }
        }
    }

    /// An answered action is always published, so the panel unlocks its button.
    fn finish_action(
        &mut self,
        next: Snapshot,
        publish: &mut impl FnMut(Snapshot) -> bool,
    ) -> Step {
        if !publish(next.clone()) {
            return Step::Quit;
        }
        self.current = next;
        self.current.reply = None;
        Step::Continue
    }

    fn set_watch(
        &mut self,
        watch: Watch,
        now: Moment,
        publish: &mut impl FnMut(Snapshot) -> bool,
    ) -> Step {
        if watch == self.watch {
            return Step::Continue;
        }
        let was = std::mem::replace(&mut self.watch, watch);
        let next = match &self.watch {
            Watch::Closed | Watch::Open => {
                (self.tick, self.full) = (None, None);
                if self.watch == Watch::Closed {
                    self.settle = None;
                }
                // Opening shows current data: one read, on the user's action.
                let mut next = if was == Watch::Closed {
                    self.read()
                } else {
                    self.current.clone()
                };
                for network in &mut next.networks {
                    network.peers = None;
                }
                next
            }
            Watch::Members(_) => {
                let next = if was == Watch::Closed {
                    self.read()
                } else {
                    self.live_snapshot()
                };
                self.tick = Some(now + TICK);
                self.full = Some(now + FULL);
                next
            }
        };
        self.emit(next, publish)
    }

    /// The current snapshot with a fresh member list, reading no process.
    fn live_snapshot(&mut self) -> Snapshot {
        let mut next = self.current.clone();
        for network in &mut next.networks {
            network.peers = None;
        }
        let Watch::Members(id) = &self.watch else {
            return next;
        };
        let local = next.device_id.clone();
        let now = Moment::now();
        if let Some(index) = next.networks.iter().position(|n| n.id == *id) {
            let peers = self.live.peers(
                &mut self.client,
                &next.networks[index],
                local.as_deref(),
                &self.nicknames,
                now,
            );
            next.networks[index].peers = peers;
        }
        next
    }

    /// Run whatever is due at `now`.
    pub(super) fn due(&mut self, now: Moment, publish: &mut impl FnMut(Snapshot) -> bool) -> Step {
        if self.settle.is_some_and(|at| now >= at) {
            self.settle = None;
            if self.watch != Watch::Closed {
                let next = self.read();
                if let Step::Quit = self.emit(next, publish) {
                    return Step::Quit;
                }
            }
        }
        if self.full.is_some_and(|at| now >= at) && matches!(self.watch, Watch::Members(_)) {
            self.full = Some(now + FULL);
            let next = self.read();
            if let Step::Quit = self.emit(next, publish) {
                return Step::Quit;
            }
        }
        if self.tick.is_some_and(|at| now >= at) && matches!(self.watch, Watch::Members(_)) {
            let next = self.live_snapshot();
            // Leave the worker idle for a moment even when probes ran long.
            let finished = Moment::now();
            self.tick = Some((now + TICK).max(finished + MIN_GAP));
            return self.emit(next, publish);
        }
        Step::Continue
    }
}

#[cfg(test)]
mod tests;
