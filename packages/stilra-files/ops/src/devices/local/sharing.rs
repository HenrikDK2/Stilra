//! Interactive sharing requests run on the Files worker, never as root.
use std::{fs, os::unix::fs::MetadataExt, path::Path, sync::Mutex};

use stilra_os_files::mountinfo;
use stilra_sys::peercred::effective_uid;

mod admin;
mod edit;
mod fixture;
pub(crate) mod folders;
mod model;
mod people;

use super::{CONFIG, EXPORTS, Options, Section, output, sections, usershare_defaults};
pub use model::{
    Access, Action, Change, Error, Issued, Origin, People, Share, Status, Usershare, address,
    valid_name,
};

pub use stilra_samba_admin_api::{
    Availability, Error as AdminError, Export, Network,
    attempt::{Attempt, Reason as Why},
    devices::{Device, Entry, Reason},
    known::{Known, label as device_label},
    pending::Permission,
    people::Person,
    people::display_name as valid_person,
    reach::{Kind as Reach, Reachable},
    runtime::Runtime,
    seen::Seen,
    trust::Trusted,
    valid_name as valid_admin_name,
};
pub use stilra_samba_client::safety::Unsafe;

/// The file to watch for changes to people, devices and networks, if any.
pub fn watched() -> Option<std::path::PathBuf> {
    fixture::home().is_none().then(people::watched)
}

/// People, devices and networks as the owner's view holds them now, without
/// asking Samba. A small local file; `None` when unreadable or under the test switch.
pub fn people_now() -> Option<People> {
    fixture::home().is_none().then(people::current).flatten()
}

/// The stand-in's export while a journey runs, instead of Samba's listing.
pub(super) fn test_shares() -> Option<Vec<super::LocalShare>> {
    fixture::home().map(|_| fixture::shares())
}

/// Cheap eligibility check for the menu. The worker verifies ownership and location again.
pub fn local(path: &Path, mounts: &[mountinfo::Mount], hidden: &[String]) -> bool {
    path.is_absolute()
        && path.parent().is_some()
        && !["/dev", "/proc", "/sys"]
            .iter()
            .any(|prefix| path.starts_with(prefix))
        && super::local(path, mounts, hidden)
}

fn folder<'a>(
    path: &'a Path,
    hidden: &[String],
    mounts: &[mountinfo::Mount],
) -> Result<&'a str, Error> {
    let value = path.to_str().ok_or(Error::InvalidFolder)?;
    if !local(path, mounts, hidden)
        || value.contains('%')
        || value.trim() != value
        || value.chars().any(char::is_control)
        || fs::canonicalize(path).as_deref().ok() != Some(path)
        || fs::read_dir(path).is_err()
        || !path.join(".").is_dir()
    {
        return Err(Error::InvalidFolder);
    }
    Ok(value)
}

// A folder can be exported under several names. Do not select one
// implicitly or present stopping one export as ending all access.
fn find<'a>(rows: &'a [Section<'_>], path: &str) -> Result<Option<&'a Section<'a>>, Error> {
    let mut matching = rows.iter().filter(|row| {
        Path::new(row.path) == Path::new(path) && !row.name.eq_ignore_ascii_case("global")
    });
    let row = matching.next();
    if matching.next().is_some() {
        return Err(Error::Changed);
    }
    Ok(row)
}

fn managed(row: &Section<'_>, origin: Origin) -> Usershare {
    let acl = row.acl.strip_suffix(',').unwrap_or(row.acl);
    let access = match (origin, row.guest, acl) {
        (Origin::Owned, "n", "S-1-1-0:R" | "Everyone:R") => Some(Access::ReadOnly),
        (Origin::Owned, "n", "S-1-1-0:F" | "Everyone:F") => Some(Access::ReadWrite),
        _ => None,
    };
    Usershare {
        name: row.name.to_owned(),
        origin,
        access,
        comment: row.comment.into(),
        acl: acl.into(),
        guest: row.guest.into(),
    }
}

fn users(command: &impl Fn(&str, &[&str]) -> Option<String>, all: bool) -> Result<String, Error> {
    let options = ["-s", CONFIG, "usershare", "info", "--long"];
    command("net", &options[..if all { 5 } else { 4 }]).ok_or(Error::Setup)
}

#[cfg(test)]
fn change(
    path: &str,
    action: &Action,
    command: &impl Fn(&str, &[&str]) -> Option<String>,
    recheck: impl Fn() -> Result<(), Error>,
) -> Result<Option<Usershare>, Error> {
    usershare(path, action, command, recheck, false)
}

fn usershare(
    path: &str,
    action: &Action,
    command: &impl Fn(&str, &[&str]) -> Option<String>,
    recheck: impl Fn() -> Result<(), Error>,
    administrative: bool,
) -> Result<Option<Usershare>, Error> {
    let config = command("testparm", &["-s", CONFIG]).ok_or(Error::Setup)?;
    let defaults = Options::default();
    let static_rows = sections(&config, &defaults);
    if !static_rows
        .iter()
        .any(|row| row.name.eq_ignore_ascii_case("global"))
    {
        return Err(Error::Setup);
    }
    let fixed = find(&static_rows, path)?;
    if fixed.is_some() && !matches!(action, Action::Inspect) {
        return Err(Error::Managed);
    }
    if administrative
        && matches!(action, Action::Inspect)
        && command(
            "testparm",
            &["-s", "--parameter-name=usershare max shares", CONFIG],
        )
        .is_some_and(|max| max.trim() == "0")
    {
        return Ok(fixed.map(|row| managed(row, Origin::Configured)));
    }
    // The full listing detects collisions, including other accounts.
    let all = match users(command, true) {
        Ok(all) => all,
        Err(_) if fixed.is_some() => return Ok(fixed.map(|row| managed(row, Origin::Configured))),
        Err(error) => return Err(error),
    };
    let shared = sections(&all, &defaults);
    let current = find(&shared, path)?;
    if let Some(row) = fixed {
        if current.is_some() {
            return Err(Error::Changed);
        }
        return Ok(Some(managed(row, Origin::Configured)));
    }
    // Only the non-long form is authoritative for the caller's ownership.
    let own = users(command, false)?;
    let owned = sections(&own, &defaults);
    let mine = find(&owned, path)?;
    if let Some(row) = mine
        && (!current
            .is_some_and(|entry| managed(entry, Origin::Owned) == managed(row, Origin::Owned))
            || edit::collision(&static_rows, row.name)
            || shared
                .iter()
                .filter(|entry| edit::same_name(entry.name, row.name))
                .count()
                != 1)
    {
        return Err(Error::Changed);
    }
    if let Some(row) = current {
        let origin = if mine.is_some() {
            Origin::Owned
        } else {
            Origin::OtherUser
        };
        let share = managed(row, origin);
        match action {
            Action::Inspect => return Ok(Some(share)),
            _ if !share.can_stop() => return Err(Error::Managed),
            Action::Stop(name) if share.name == *name => {
                recheck()?;
                edit::stop(path, name, command)?;
                return Ok(None);
            }
            Action::Edit { original, .. } if original == &share => {}
            _ => return Err(Error::Changed),
        }
    } else if matches!(action, Action::Stop(_) | Action::Edit { .. }) {
        return Err(Error::Changed);
    }
    if administrative && matches!(action, Action::Inspect) {
        return Ok(None);
    }
    let directory = publication_directory(path, &config, &static_rows, command)?;
    let dir = Path::new(directory.trim());
    let name = match action {
        Action::Create(name, _) | Action::Edit { name, .. } => name,
        _ => return Ok(None),
    };
    if !valid_name(name) {
        return Err(Error::InvalidName);
    }
    // Samba upserts names case-insensitively. Only an edit may replace its
    // own verified usershare, including when changing just the spelling.
    if !mine.is_some_and(|row| edit::same_name(row.name, name))
        && (edit::collision(&static_rows, name)
            || edit::collision(&owned, name)
            || edit::collision(&shared, name)
            || !dir
                .join(name.to_lowercase())
                .symlink_metadata()
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound))
    {
        return Err(Error::Conflict);
    }
    edit::publish(path, dir, action, command, recheck).map(Some)
}

fn publication_directory(
    path: &str,
    config: &str,
    static_rows: &[Section<'_>],
    command: &impl Fn(&str, &[&str]) -> Option<String>,
) -> Result<String, Error> {
    if !fs::metadata(path).is_ok_and(|meta| meta.uid() == effective_uid()) {
        return Err(Error::InvalidFolder);
    }
    usershare_defaults(config, static_rows).ok_or(Error::Setup)?;
    let directory = command(
        "testparm",
        &["-s", "--parameter-name=usershare path", CONFIG],
    )
    .ok_or(Error::Setup)?;
    let dir = Path::new(directory.trim());
    if !dir.is_absolute()
        || !dir.is_dir()
        || command("test", &["-x", directory.trim()]).is_none()
        || command("test", &["-w", directory.trim()]).is_none()
    {
        return Err(Error::Setup);
    }
    Ok(directory)
}

fn target(path: &Path, hidden: &[String]) -> Result<(u64, u64, u32), Error> {
    let source = fs::read("/proc/self/mountinfo").map_err(|_| Error::InvalidFolder)?;
    let mounts: Vec<_> = mountinfo::parse(&source).collect();
    folder(path, hidden, &mounts)?;
    let meta = fs::symlink_metadata(path).map_err(|_| Error::InvalidFolder)?;
    if !meta.is_dir() {
        return Err(Error::InvalidFolder);
    }
    Ok((meta.dev(), meta.ino(), meta.uid()))
}

pub(crate) fn perform(path: &Path, action: &Action, hidden: &[String]) -> Result<Status, Error> {
    static SERIAL: Mutex<()> = Mutex::new(());
    let _guard = SERIAL.lock().map_err(|_| Error::Failed)?;
    if let Some(home) = fixture::home() {
        return fixture::perform(path, &home, action);
    }
    let original = target(path, hidden)?;
    // A folder that replaced a shared one must not show up as shared.
    folders::prune_missing();
    if !Path::new(CONFIG).is_file() || effective_uid() == 0 {
        return Err(Error::Setup);
    }
    let result = admin::status(path, action, || {
        // Several Samba queries may have run since the initial path check.
        if target(path, hidden)? != original {
            return Err(Error::Changed);
        }
        Ok(())
    });
    // Even a timeout can follow a completed update. Re-read on the next device refresh.
    if !matches!(action, Action::Inspect) {
        refresh_listing();
    }
    result
}

/// Ask Samba again at the next device refresh.
fn refresh_listing() {
    if let Ok(mut cache) = EXPORTS.lock() {
        *cache = None;
    }
}

#[cfg(test)]
mod lifecycle;
#[cfg(test)]
mod tests;
