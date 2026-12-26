//! People, devices and networks around a share. Reads come from the
//! owner's own view file; every change goes through the helper.
use std::path::{Path, PathBuf};
use stilra_samba_admin_api::pending::Permission;
use stilra_samba_client::{self as bridge, client, safety, view};
use stilra_sys::peercred::effective_uid;

use super::{Change, Error, Issued, People};

/// Nothing readable means nobody yet: the helper rechecks every change.
pub(super) fn read() -> People {
    let mut people = current().unwrap_or_default();
    // While the guard is down nothing lists ZeroTier networks; ask the
    // helper's read-only `inspect`, which needs no administrator.
    if people.networks.is_none() {
        people.zerotier_seen = client::zerotier_seen().unwrap_or_default();
    }
    people
}

/// The owner's view as it is now, if it can be read.
pub(super) fn current() -> Option<People> {
    let view = client::view().ok()?;
    Some(People {
        people: view.people,
        pins: view.pins,
        waiting: view.waiting,
        banned: view.banned,
        trusted: view.private,
        devices: view.devices,
        networks: view.networks,
        zerotier_seen: Vec::new(),
        shared: view.shared,
        runtime: view.runtime,
        attempts: view.attempts,
    })
}

/// The owner's view file, rewritten whenever what they may read changes.
pub(super) fn watched() -> PathBuf {
    view::path(effective_uid())
}

pub(super) fn refusal(path: &Path) -> Option<safety::Unsafe> {
    let home = bridge::account(effective_uid())
        .map(|(_, home)| home)
        .or_else(|_| std::env::var_os("HOME").map(Into::into).ok_or(()))
        .ok()?;
    safety::check(path, &home).err()
}

/// `folder` is where a new person is invited until a share lists them.
pub(super) fn apply(change: &Change, folder: &Path) -> Result<Option<Issued>, Error> {
    let admin = |result: Result<(), bridge::Error>| result.map(|()| None).map_err(Error::Admin);
    match change {
        Change::Add(name) => {
            let (account, password) =
                client::add_person(name, folder, Permission::View).map_err(Error::Admin)?;
            Ok(Some(Issued { account, password }))
        }
        Change::Renew(account) => {
            let password = client::new_password(account).map_err(Error::Admin)?;
            Ok(Some(Issued {
                account: account.clone(),
                password,
            }))
        }
        Change::Permit(account, permission) => {
            admin(client::set_pending_permission(account, *permission))
        }
        Change::Enable(account) => admin(client::enable_person(account)),
        Change::Forget(account) => admin(client::remove_person(account)),
        Change::Allow(account, device) => admin(client::allow_device(account, *device)),
        Change::Unpin(account, device) => admin(client::remove_device(account, *device)),
        Change::Ban(device) => admin(client::ban_device(*device)),
        Change::Unban(device) => admin(client::unban_device(*device)),
        Change::Trust(network, name) => admin(client::trust_network(network, name)),
        Change::Untrust(network) => admin(client::forget_network(network)),
        Change::Retry => admin(client::retry_sharing()),
    }
}
