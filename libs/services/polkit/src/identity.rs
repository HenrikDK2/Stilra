use std::{collections::BTreeSet, fs};
use stilra_dbus::Value;

/// Account names passed to the helper and shown in the identity picker.
pub struct Account {
    pub uid: u32,
    pub login: String,
    pub display: String,
}

/// Expand local passwd identities, including primary and supplementary groups.
pub fn resolve(identities: &[Value]) -> Option<Vec<Account>> {
    let mut uids = BTreeSet::new();
    let mut gids = BTreeSet::new();

    for identity in identities {
        let Value::Struct(fields) = identity else {
            return None;
        };

        let [Value::String(kind), values] = fields.as_slice() else {
            return None;
        };

        let values = values.as_dict_sv().ok()?;

        match kind.as_str() {
            "unix-user" => {
                let Value::U32(uid) = values.get("uid")? else {
                    return None;
                };

                uids.insert(*uid);
            }
            "unix-group" => {
                let Value::U32(gid) = values.get("gid")? else {
                    return None;
                };

                gids.insert(*gid);
            }
            _ => {}
        }
    }

    let mut members = BTreeSet::new();

    if !gids.is_empty() {
        for line in fs::read_to_string("/etc/group").ok()?.lines() {
            let fields: Vec<_> = line.split(':').collect();

            if let [_, _, group, users] = fields.as_slice()
                && group
                    .parse::<u32>()
                    .ok()
                    .is_some_and(|id| gids.contains(&id))
            {
                members.extend(users.split(',').map(str::to_owned));
            }
        }
    }

    let passwd = fs::read_to_string("/etc/passwd").ok()?;
    let users = accounts(&passwd, &uids, &gids, &members);

    (!users.is_empty()).then_some(users)
}

/// Index of the account to preselect: the agent's own user, else root, else the first.
pub fn default_index(users: &[Account], uid: u32) -> usize {
    [uid, 0]
        .into_iter()
        .find_map(|id| users.iter().position(|account| account.uid == id))
        .unwrap_or(0)
}

/// Offered accounts in passwd order; display names shared by several accounts gain the login.
fn accounts(
    passwd: &str,
    uids: &BTreeSet<u32>,
    gids: &BTreeSet<u32>,
    members: &BTreeSet<String>,
) -> Vec<Account> {
    let mut users: Vec<_> = passwd
        .lines()
        .filter_map(|line| {
            let mut fields = line.split(':');
            let name = fields.next()?;
            fields.next()?;
            let uid: u32 = fields.next()?.parse().ok()?;
            let gid: u32 = fields.next()?.parse().ok()?;
            let display = fields.next()?.split(',').next()?.trim();
            (!name.is_empty()
                && (uids.contains(&uid) || gids.contains(&gid) || members.contains(name)))
            .then(|| Account {
                uid,
                login: name.to_owned(),
                display: if display.is_empty() { name } else { display }.to_owned(),
            })
        })
        .collect();
    let shown: Vec<_> = users
        .iter()
        .map(|account| account.display.clone())
        .collect();

    for account in &mut users {
        if shown
            .iter()
            .filter(|name| **name == account.display)
            .count()
            > 1
            && account.display != account.login
        {
            account.display = format!("{} ({})", account.display, account.login);
        }
    }

    users
}

#[cfg(test)]
mod tests;
