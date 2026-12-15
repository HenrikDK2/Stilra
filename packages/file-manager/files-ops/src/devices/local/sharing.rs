//! Interactive usershare changes run on the Files worker, never as root.
use std::{fs, os::unix::fs::MetadataExt, path::Path, sync::Mutex};

use stilra_os::mountinfo;
use stilra_sys::peercred::effective_uid;

use super::{CONFIG, EXPORTS, Options, Section, output, sections, usershare_defaults};
use crate::network::Location;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Action {
    Inspect,
    Create(String),
    Stop(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Status {
    pub host: String,
    pub current: Option<Share>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Share {
    pub name: String,
    pub owned: bool,
    pub authenticated_read_only: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Setup,
    InvalidFolder,
    InvalidName,
    Conflict,
    Changed,
    Failed,
}

impl Error {
    pub fn message(self) -> &'static str {
        match self {
            Self::Setup => "Enable Samba usershares and check your sharing permissions.",
            Self::InvalidFolder => "Choose a local folder you own.",
            Self::InvalidName => "Choose another name for this share.",
            Self::Conflict => "This share name is already in use.",
            Self::Changed => "Sharing changed. Check this folder again.",
            Self::Failed => "Samba couldn’t confirm the change. Check sharing again.",
        }
    }
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 80
        && name == name.trim()
        && !name.starts_with(['-', '.'])
        && !name.ends_with(['.', '$'])
        && !matches!(
            name.to_ascii_lowercase().as_str(),
            "homes" | "global" | "printers" | "ipc" | "admin"
        )
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || " ._-()".contains(c))
}

pub fn address(host: &str, name: &str) -> Option<String> {
    if host.is_empty() || host.contains('/') || name.is_empty() || name.contains('/') {
        return None;
    }
    let name = name
        .replace('%', "%25")
        .replace('#', "%23")
        .replace('?', "%3F");
    let location = Location::parse(&format!("smb://{host}/{name}")).ok()?;
    Some(location.uri().to_owned())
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

fn managed(row: &Section<'_>, owned: bool) -> Share {
    Share {
        name: row.name.to_owned(),
        owned: owned && valid_name(row.name),
        authenticated_read_only: owned
            && row.guest == "n"
            && matches!(row.acl.trim_end_matches(','), "S-1-1-0:R" | "Everyone:R"),
    }
}

fn users(command: &impl Fn(&str, &[&str]) -> Option<String>, all: bool) -> Result<String, Error> {
    let options = ["-s", CONFIG, "usershare", "info", "--long"];
    command("net", &options[..if all { 5 } else { 4 }]).ok_or(Error::Setup)
}

fn change(
    path: &str,
    action: &Action,
    command: &impl Fn(&str, &[&str]) -> Option<String>,
    recheck: impl FnOnce() -> Result<(), Error>,
) -> Result<Option<Share>, Error> {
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
        return Err(Error::Changed);
    }
    // The full listing detects collisions, including other accounts.
    let all = match users(command, true) {
        Ok(all) => all,
        Err(_) if fixed.is_some() => return Ok(fixed.map(|row| managed(row, false))),
        Err(error) => return Err(error),
    };
    let shared = sections(&all, &defaults);
    let current = find(&shared, path)?;
    if let Some(row) = fixed {
        if current.is_some() {
            return Err(Error::Changed);
        }
        return Ok(Some(managed(row, false)));
    }
    // Only the non-long form is authoritative for the caller's ownership.
    let own = users(command, false)?;
    let owned = sections(&own, &defaults);
    let mine = find(&owned, path)?;
    if let Some(row) = mine
        && (!current.is_some_and(|entry| {
            entry.name == row.name && entry.acl == row.acl && entry.guest == row.guest
        }) || static_rows
            .iter()
            .any(|entry| entry.name.to_lowercase() == row.name.to_lowercase()))
    {
        return Err(Error::Changed);
    }
    if let Action::Stop(name) = action {
        let row = mine.ok_or(Error::Changed)?;
        if row.name != name || !managed(row, true).owned {
            return Err(Error::Changed);
        }
        recheck()?;
        command("net", &["-s", CONFIG, "usershare", "delete", name]).ok_or(Error::Failed)?;
        let after = users(command, true).map_err(|_| Error::Failed)?;
        let remaining = sections(&after, &defaults);
        if remaining.iter().any(|row| row.name == name) || find(&remaining, path)?.is_some() {
            return Err(Error::Failed);
        }
        return Ok(None);
    }
    if let Some(row) = current {
        return match action {
            Action::Inspect => Ok(Some(managed(row, mine.is_some()))),
            _ => Err(Error::Changed),
        };
    }
    if !fs::metadata(path).is_ok_and(|meta| meta.uid() == effective_uid()) {
        return Err(Error::InvalidFolder);
    }
    usershare_defaults(&config, &static_rows).ok_or(Error::Setup)?;
    let directory = command(
        "testparm",
        &["-s", "--parameter-name=usershare path", CONFIG],
    )
    .ok_or(Error::Setup)?;
    if !Path::new(directory.trim()).is_absolute()
        || !Path::new(directory.trim()).is_dir()
        || command("test", &["-x", directory.trim()]).is_none()
        || command("test", &["-w", directory.trim()]).is_none()
    {
        return Err(Error::Setup);
    }

    let Action::Create(name) = action else {
        return Ok(None);
    };
    if !valid_name(name) {
        return Err(Error::InvalidName);
    }
    // net usershare add is an upsert, including names with different casing.
    let key = name.to_lowercase();
    if static_rows
        .iter()
        .chain(&owned)
        .chain(&shared)
        .any(|row| row.name.to_lowercase() == key)
    {
        return Err(Error::Conflict);
    }
    recheck()?;
    add(path, name, command).map(Some)
}

fn add(
    path: &str,
    name: &str,
    command: &impl Fn(&str, &[&str]) -> Option<String>,
) -> Result<Share, Error> {
    command(
        "net",
        &[
            "-s",
            CONFIG,
            "usershare",
            "add",
            name,
            path,
            "",
            "S-1-1-0:R",
            "guest_ok=n",
        ],
    )
    .ok_or(Error::Failed)?;
    let after = users(command, false).map_err(|_| Error::Failed)?;
    let fresh = sections(&after, &Options::default());
    let row = find(&fresh, path)?.ok_or(Error::Failed)?;
    let share = managed(row, true);
    if share.name != name || !share.authenticated_read_only {
        return Err(Error::Failed);
    }
    Ok(share)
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
    let original = target(path, hidden)?;
    if !Path::new(CONFIG).is_file() || effective_uid() == 0 {
        return Err(Error::Setup);
    }
    let result = change(
        path.to_str().ok_or(Error::InvalidFolder)?,
        action,
        &output,
        || {
            // Several Samba queries may have run since the initial path check.
            if target(path, hidden)? != original {
                return Err(Error::Changed);
            }
            Ok(())
        },
    );
    // Even a timeout can follow a completed update. Re-read on the next device refresh.
    if !matches!(action, Action::Inspect)
        && let Ok(mut cache) = EXPORTS.lock()
    {
        *cache = None;
    }
    Ok(Status {
        current: result?,
        host: fs::read_to_string("/proc/sys/kernel/hostname")
            .unwrap_or_default()
            .trim()
            .to_lowercase(),
    })
}

#[cfg(test)]
mod tests;
