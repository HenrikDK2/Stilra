//! People, devices and private networks around a share. Reads come from the
//! helper's root-owned files; every change goes through the helper.
use std::path::Path;
use stilra_samba_admin::{self as bridge, client, safety};
use stilra_sys::peercred::effective_uid;

use super::{Change, Error, Issued, People};

/// Nothing readable means nobody yet: the helper rechecks every change.
pub(super) fn read() -> People {
    let owner = effective_uid();
    let mut people = bridge::people().unwrap_or_default();
    people.retain(|person| person.owner == owner);
    People {
        people,
        pins: client::pins().unwrap_or_default(),
        waiting: client::waiting().unwrap_or_default(),
        banned: client::bans().map(|bans| bans.banned).unwrap_or_default(),
        trusted: client::trusted_networks(owner).unwrap_or_default(),
    }
}

pub(super) fn refusal(path: &Path) -> Option<safety::Unsafe> {
    let home = bridge::account(effective_uid())
        .map(|(_, home)| home)
        .or_else(|_| std::env::var_os("HOME").map(Into::into).ok_or(()))
        .ok()?;
    safety::check(path, &home).err()
}

pub(super) fn apply(change: &Change) -> Result<Option<Issued>, Error> {
    let admin = |result: Result<(), bridge::Error>| result.map(|()| None).map_err(Error::Admin);
    match change {
        Change::Add(name) => {
            let (account, password) = client::add_person(name).map_err(Error::Admin)?;
            Ok(Some(Issued { account, password }))
        }
        Change::Renew(account) => {
            let password = client::new_password(account).map_err(Error::Admin)?;
            Ok(Some(Issued {
                account: account.clone(),
                password,
            }))
        }
        Change::Enable(account) => admin(client::enable_person(account)),
        Change::Forget(account) => admin(client::remove_person(account)),
        Change::Allow(account, device) => admin(client::allow_device(account, *device)),
        Change::Unpin(account, device) => admin(client::remove_device(account, *device)),
        Change::Ban(device) => admin(client::ban_device(*device)),
        Change::Unban(device) => admin(client::unban_device(*device)),
        Change::Trust(network, name) => admin(client::trust_network(network, name)),
        Change::Untrust(network) => admin(client::forget_network(network)),
    }
}
