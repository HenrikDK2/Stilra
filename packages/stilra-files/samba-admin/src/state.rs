//! Serialize changes in the root-owned state directory. Validate the installed
//! result against Samba before requesting a reload. Restore on failure.
use crate::policy;
use std::{
    fs::{self, File, OpenOptions},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};
use stilra_os::AtomicWrite;
use stilra_samba_admin::{
    Change, DIRECTORY, Error, Export, FILE, encode,
    folder::{Place, Record},
    pending, records,
    runtime::Fault,
    target,
};

pub(super) fn lock() -> Result<File, Error> {
    let file = lock_file()?;
    file.try_lock().map_err(|_| Error::Changed)?;
    Ok(file)
}

/// Taking access away waits for a change in progress instead of failing.
pub(super) fn wait_for_lock() -> Result<File, Error> {
    let file = lock_file()?;
    file.lock().map_err(|_| Error::Unavailable)?;
    Ok(file)
}

fn lock_file() -> Result<File, Error> {
    let directory = Path::new(DIRECTORY);
    for path in directory.ancestors() {
        let meta = fs::symlink_metadata(path).map_err(|_| Error::Unavailable)?;
        if !meta.is_dir() || meta.uid() != 0 || meta.mode() & 0o022 != 0 {
            return Err(Error::Unavailable);
        }
    }
    let path = directory.join("lock");
    let file = match OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            stilra_sys::fs::open_regular(&path).map_err(|_| Error::Unavailable)?
        }
        Err(_) => return Err(Error::Unavailable),
    };
    let metadata = file.metadata().map_err(|_| Error::Unavailable)?;
    if metadata.uid() != 0 || metadata.mode() & 0o077 != 0 || metadata.nlink() != 1 {
        return Err(Error::Unavailable);
    }
    Ok(file)
}

fn proposed(
    mut rows: Vec<Record>,
    change: &Change,
    users: &[String],
    place: Option<Place>,
) -> Result<Vec<Record>, Error> {
    let index = rows.iter().position(|row| row.export.path == change.path());
    if index.map(|i| &rows[i].export) != change.before.as_ref() {
        return Err(Error::Changed);
    }
    if let Some(new) = &change.after {
        if !new
            .readers
            .iter()
            .chain(&new.writers)
            // perf-ok: small bounded `users`; linear scan beats building an index
            .all(|name| users.contains(name))
        {
            return Err(Error::Invalid);
        }
        // Another folder at this path never takes over the old one's people.
        if let Some(old) = index.and_then(|i| rows[i].place)
            && place.is_none_or(|now| !old.folder.same(now.folder))
        {
            return Err(Error::Changed);
        }
        let row = Record {
            export: new.clone(),
            place,
        };
        if let Some(i) = index {
            rows[i] = row
        } else {
            rows.push(row)
        }
    } else if let Some(i) = index {
        rows.remove(i);
    }
    encode(&rows).ok_or(Error::Conflict)?;
    Ok(rows)
}

fn plain(records: &[Record]) -> Vec<Export> {
    records.iter().map(|r| r.export.clone()).collect()
}

pub(super) fn replace(path: &Path, text: &str) -> Result<(), Error> {
    AtomicWrite::new(path)
        .mode(0o644)
        .write(text.as_bytes())
        .map_err(|_| Error::Failed)?;
    File::open(path.parent().ok_or(Error::Invalid)?)
        .and_then(|dir| dir.sync_all())
        .map_err(|_| Error::Failed)
}

fn commit(
    path: &Path,
    old: &str,
    new: &str,
    verify: impl FnOnce() -> Result<(), Error>,
    reload: impl Fn() -> Result<(), Error>,
) -> Result<(), Error> {
    if let Err(error) = replace(path, new)
        .and_then(|()| verify())
        .and_then(|()| reload())
    {
        replace(path, old)?;
        reload()?;
        return Err(error);
    }
    Ok(())
}

pub(super) fn apply(uid: u32, change: &Change) -> Result<(), Error> {
    let inspect = || records().map_err(|_| Error::Unavailable);
    let current = inspect()?;
    let invited: Vec<_> = stilra_samba_admin::people()
        .map_err(|_| Error::Unavailable)?
        .into_iter()
        .filter(|person| person.owner == uid)
        .collect();
    // Clients place pending people the same way before they compare.
    let mut after = change.after.clone();
    if let Some(after) = &mut after {
        pending::place(after, &invited);
    }
    let change = &Change {
        before: change.before.clone(),
        after,
        identity: change.identity,
    };
    let people: Vec<_> = invited.into_iter().map(|person| person.account).collect();
    let (_, home) = stilra_samba_admin::account(uid).map_err(|_| Error::Denied)?;
    let place = match change.after {
        Some(_) => Some(Place::read(uid, change.path(), &home).map_err(|_| Error::Changed)?),
        None => None,
    };
    let next = proposed(current.clone(), change, &people, place)?;
    let old = encode(&current).ok_or(Error::Changed)?;
    let new = encode(&next).ok_or(Error::Invalid)?;
    let (before, after) = (plain(&current), plain(&next));
    policy::validate(&before, &after)?;
    if change.after.is_some() {
        stilra_samba_admin::safety::check(change.path(), &home).map_err(|_| Error::Unsafe)?;
    }
    let guard = || {
        crate::check_installation()?;
        if target(uid, change.path()).ok() != Some(change.identity) {
            return Err(Error::Changed);
        }
        Ok(())
    };
    guard()?;
    if inspect()? != current {
        return Err(Error::Changed);
    }
    crate::sessions::announce(&crate::sessions::narrowed(&before, &after))?;
    commit(
        Path::new(FILE),
        &old,
        &new,
        || {
            guard()?;
            if inspect()? != next {
                return Err(Error::Changed);
            }
            policy::validate(&after, &after)
        },
        || {
            if crate::units::smbd_running()? {
                policy::reload()
            } else {
                Ok(())
            }
        },
    )?;
    let shared = !next.is_empty();
    crate::reconcile::finish(
        || {
            crate::sessions::end().map_err(|_| Fault::Units)?;
            crate::person::activate(uid, &after).map_err(|_| Fault::Activate)
        },
        || crate::units::sync(shared),
        |fault| crate::reconcile::undo(&old, !current.is_empty(), fault),
    )
}

#[cfg(test)]
mod tests;
