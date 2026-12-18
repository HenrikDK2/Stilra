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
    Change, DIRECTORY, Error, Export, FILE, encode, exports, pending, runtime::Fault, target,
};

pub(super) fn lock() -> Result<File, Error> {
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
    file.try_lock().map_err(|_| Error::Changed)?;
    Ok(file)
}

fn proposed(
    mut rows: Vec<Export>,
    change: &Change,
    users: &[String],
) -> Result<Vec<Export>, Error> {
    let index = rows.iter().position(|row| row.path == change.path());
    if index.map(|i| &rows[i]) != change.before.as_ref() {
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
        if let Some(i) = index {
            rows[i] = new.clone()
        } else {
            rows.push(new.clone())
        }
    } else if let Some(i) = index {
        rows.remove(i);
    }
    encode(&rows).ok_or(Error::Conflict)?;
    Ok(rows)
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
    let inspect = || exports().map_err(|_| Error::Unavailable);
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
    let next = proposed(current.clone(), change, &people)?;
    let old = encode(&current).ok_or(Error::Changed)?;
    let new = encode(&next).ok_or(Error::Invalid)?;
    policy::validate(&current, &next)?;
    if change.after.is_some() {
        let (_, home) = stilra_samba_admin::account(uid).map_err(|_| Error::Denied)?;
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
    commit(
        Path::new(FILE),
        &old,
        &new,
        || {
            guard()?;
            if inspect()? != next {
                return Err(Error::Changed);
            }
            policy::validate(&next, &next)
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
        || crate::person::activate(uid, &next).map_err(|_| Fault::Activate),
        || crate::units::sync(shared),
        |fault| crate::reconcile::undo(&old, !current.is_empty(), fault),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use stilra_os::file_tree::Stage;

    fn request(old: &str, new: &str) -> Change {
        let person = |name: &str| if name.is_empty() { "" } else { "anna-k7f3" };
        let available = |name: &str| if name.is_empty() { "" } else { "private" };
        Change::parse(
            "alex",
            &[
                "/home/alex/docs",
                "1",
                "2",
                old,
                person(old),
                "",
                available(old),
                new,
                person(new),
                "",
                available(new),
            ]
            .map(str::to_owned),
        )
        .unwrap()
    }

    #[test]
    fn owner_changes_preserve_unrelated_exports_and_reject_stale_state() {
        let users = ["anna-k7f3".into()];
        let extra = Export {
            owner: "bob".into(),
            path: "/home/bob/Media".into(),
            name: "Other".into(),
            readers: vec![],
            writers: vec!["carl-2222".into()],
            available: stilra_samba_admin::Availability::All,
        };
        let original = vec![extra];
        let created = proposed(original.clone(), &request("", "First"), &users).unwrap();
        assert_eq!(
            proposed(created.clone(), &request("First", "OTHER"), &users),
            Err(Error::Conflict)
        );
        let renamed = proposed(created, &request("First", "Second"), &users).unwrap();
        assert_eq!(
            proposed(renamed.clone(), &request("First", ""), &users),
            Err(Error::Changed)
        );
        assert_eq!(
            proposed(renamed.clone(), &request("Second", "Third"), &[]),
            Err(Error::Invalid)
        );
        assert_eq!(
            proposed(renamed, &request("Second", ""), &users).unwrap(),
            original
        );
    }

    #[test]
    fn failed_validation_or_reload_restores_the_original_include() {
        let stage = Stage::with_prefix(Path::new("/tmp"), ".samba-state-").unwrap();
        let path = stage.path().join("shares.conf");
        for bad_config in [true, false] {
            fs::write(&path, "old").unwrap();
            let attempts = Cell::new(0);
            let result = commit(
                &path,
                "old",
                "next",
                || {
                    assert_eq!(fs::read_to_string(&path).unwrap(), "next");
                    if bad_config {
                        Err(Error::Changed)
                    } else {
                        Ok(())
                    }
                },
                || {
                    attempts.set(attempts.get() + 1);
                    if !bad_config && attempts.get() == 1 {
                        Err(Error::Failed)
                    } else {
                        Ok(())
                    }
                },
            );
            assert!(result.is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), "old");
            assert_eq!(attempts.get(), if bad_config { 1 } else { 2 });
        }
    }
}
