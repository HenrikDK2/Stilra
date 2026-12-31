//! Lockouts, temporary blocks and permanent bans. Pure state: the daemon
//! feeds events with their time and carries out the returned actions. Windows
//! slide on each event, so nothing needs a timer; the kernel expires blocks.
use std::{collections::BTreeMap, io, net::IpAddr};
use stilra_samba_admin_api::devices::{Bans, Device, Entry, Reason};

use super::limits::{
    LOCKOUT_MINUTES, SOURCE_BLOCK_SECS, SOURCE_FAILURES, SOURCE_WINDOW_SECS, STRIKE_WINDOW_SECS,
    TRACKED_SOURCES,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Action {
    /// Drop the source for `secs`; the firewall element expires on its own.
    Block { devices: Vec<Device>, secs: u64 },
    /// Persisted and dropped first, before any allow rule.
    Ban {
        devices: Vec<Device>,
        reason: Reason,
    },
    /// Lock the share account for good; the owner can re-enable it.
    Disable { account: String },
    /// The owner hears about the account by name.
    Lockout { account: String },
    /// Something changed in `bans`; write it.
    Save,
}

/// One source of failed sign-ins: its counting key and its IP.
#[derive(Clone, Copy, Debug)]
pub struct Source {
    pub device: Device,
    pub ip: IpAddr,
}

impl Source {
    /// A LAN device is blocked by its hardware address and its IP. A ZeroTier
    /// node is blocked by node; its IP belongs to the controller.
    fn devices(self) -> Vec<Device> {
        match self.device {
            Device::Mac(_) => vec![self.device, Device::Ip(self.ip)],
            _ => vec![self.device],
        }
    }

    /// A LAN IP moves to other devices with DHCP, so only a block holds it,
    /// never a ban.
    fn leased(self) -> Option<Device> {
        matches!(self.device, Device::Mac(_)).then_some(Device::Ip(self.ip))
    }
}

/// Ban `sources` by their lasting identity and block their LAN IPs for a while.
fn ban_actions(sources: &[Source]) -> (Vec<Device>, Option<Action>) {
    let devices = sources.iter().map(|s| s.device).collect();
    let leased: Vec<_> = sources.iter().filter_map(|s| s.leased()).collect();
    let block = (!leased.is_empty()).then_some(Action::Block {
        devices: leased,
        secs: SOURCE_BLOCK_SECS,
    });
    (devices, block)
}

#[derive(Default)]
pub struct Defense {
    pub bans: Bans,
    /// Bans made since the last save. The helper may change the file
    /// meanwhile, so saving merges these into what is on disk.
    fresh: Vec<Entry>,
    failures: BTreeMap<Device, Vec<u64>>,
    /// Sources that failed for each account within the strike window.
    contributors: BTreeMap<String, Vec<(Source, u64)>>,
}

fn recent(at: u64, now: u64, window: u64) -> bool {
    now.saturating_sub(at) < window
}

impl Defense {
    pub fn new(bans: Bans) -> Self {
        Self {
            bans,
            ..Self::default()
        }
    }

    fn prune(&mut self, now: u64) {
        self.bans
            .strikes
            .retain(|e| recent(e.at, now, STRIKE_WINDOW_SECS));
        self.failures.retain(|_, times| {
            times.retain(|t| recent(*t, now, SOURCE_WINDOW_SECS));
            !times.is_empty()
        });
        self.contributors.retain(|_, list| {
            list.retain(|(_, t)| recent(*t, now, STRIKE_WINDOW_SECS));
            !list.is_empty()
        });
    }

    fn strike(&mut self, key: String, reason: Reason, now: u64) -> bool {
        let repeat = self.bans.strikes.iter().any(|e| e.key == key);
        self.bans.strikes.push(Entry {
            key,
            reason,
            at: now,
            owner: None,
        });
        repeat
    }

    fn ban(&mut self, devices: &[Device], reason: Reason, now: u64, owner: Option<u32>) -> Action {
        for device in devices {
            if !self.bans.is_banned(device) {
                let entry = Entry {
                    key: device.to_string(),
                    reason,
                    at: now,
                    owner,
                };
                self.fresh.push(entry.clone());
                self.bans.banned.push(entry);
            }
        }
        Action::Ban {
            devices: devices.to_vec(),
            reason,
        }
    }

    fn add_pending(&self, on_disk: &mut Bans) {
        for entry in &self.fresh {
            let present = on_disk
                .banned
                .iter()
                .any(|e| e.key == entry.key && e.owner == entry.owner);
            if !present {
                on_disk.banned.push(entry.clone());
            }
        }
    }

    /// Adopt the helper's latest bans. Pending bans and guard-owned strikes
    /// remain in force across a reload.
    pub fn reload(&mut self, mut on_disk: Bans) {
        self.add_pending(&mut on_disk);
        on_disk.strikes = std::mem::take(&mut self.bans.strikes);
        self.bans = on_disk;
    }

    /// Retain pending bans until their merged state is published successfully.
    pub fn persist(
        &mut self,
        mut on_disk: Bans,
        write: impl FnOnce(&Bans) -> io::Result<()>,
    ) -> io::Result<()> {
        self.add_pending(&mut on_disk);
        on_disk.strikes.clone_from(&self.bans.strikes);
        write(&on_disk)?;
        self.bans = on_disk;
        self.fresh.clear();
        Ok(())
    }

    /// A failed sign-in or a refused connection. `account` is set when it
    /// named an existing share account.
    pub fn failure(&mut self, now: u64, source: Source, account: Option<&str>) -> Vec<Action> {
        self.prune(now);
        if self.bans.is_banned(&source.device) {
            return Vec::new();
        }
        if let Some(account) = account {
            if let Some(list) = self.contributors.get_mut(account) {
                list.retain(|(s, _)| s.device != source.device);
                list.push((source, now));
            } else {
                self.contributors
                    .insert(account.into(), vec![(source, now)]);
            }
        }
        if self.failures.len() >= TRACKED_SOURCES && !self.failures.contains_key(&source.device) {
            // Under a flood, forget the quietest source rather than grow.
            if let Some(key) = self
                .failures
                .iter()
                .min_by_key(|(_, t)| t.len())
                .map(|(k, _)| *k)
            {
                self.failures.remove(&key);
            }
        }
        let times = self.failures.entry(source.device).or_default();
        times.push(now);
        if times.len() < SOURCE_FAILURES {
            return Vec::new();
        }
        self.failures.remove(&source.device);
        if self.strike(source.device.to_string(), Reason::Source, now) {
            let (devices, block) = ban_actions(&[source]);
            let mut actions = vec![self.ban(&devices, Reason::Source, now, None)];
            actions.extend(block);
            actions.push(Action::Save);
            return actions;
        }
        let devices = source.devices();
        let action = Action::Block {
            devices,
            secs: SOURCE_BLOCK_SECS,
        };
        vec![action, Action::Save]
    }

    /// The owner allowed `device`: forget its failures and strikes. Its bans
    /// are the helper's to lift on disk. `true` when strikes changed.
    pub fn release(&mut self, device: &Device) -> bool {
        let key = device.to_string();
        self.failures.remove(device);
        self.fresh.retain(|e| e.key != key);
        for list in self.contributors.values_mut() {
            list.retain(|(s, _)| s.device != *device);
        }
        let strikes = self.bans.strikes.len();
        self.bans.strikes.retain(|e| e.key != key);
        strikes != self.bans.strikes.len()
    }

    /// Samba reports `account`, invited by `owner`, locked. One episode is
    /// reported once. Bans it causes are the owner's to see and lift.
    pub fn lockout(&mut self, now: u64, account: &str, owner: Option<u32>) -> Vec<Action> {
        self.prune(now);
        let key = format!("account:{account}");
        let episode = LOCKOUT_MINUTES * 60;
        if self
            .bans
            .strikes
            .iter()
            .any(|e| e.key == key && recent(e.at, now, episode))
        {
            return Vec::new();
        }
        let mut actions = vec![Action::Lockout {
            account: account.into(),
        }];
        if self.strike(key, Reason::Lockout, now) {
            actions.push(Action::Disable {
                account: account.into(),
            });
            let sources: Vec<Source> = self
                .contributors
                .remove(account)
                .unwrap_or_default()
                .into_iter()
                .map(|(s, _)| s)
                .collect();
            let (devices, block) = ban_actions(&sources);
            if !devices.is_empty() {
                actions.push(self.ban(&devices, Reason::Lockout, now, owner));
            }
            actions.extend(block);
        }
        actions.push(Action::Save);
        actions
    }
}

#[cfg(test)]
mod tests;
