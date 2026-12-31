//! Preserve an owned usershare's audience and verify its replacement before
//! withdrawing the old name. Samba has no atomic rename operation.
use std::io::Read;

use super::*;

pub(super) fn same_name(first: &str, second: &str) -> bool {
    first.to_lowercase() == second.to_lowercase()
}

/// `same_name` against a name already lowered once outside the loop.
fn same_lowered(first: &str, lowered: &str) -> bool {
    first.to_lowercase() == lowered
}

pub(super) fn collision(rows: &[Section<'_>], name: &str) -> bool {
    if rows.is_empty() {
        return false;
    }
    let name = name.to_lowercase();
    rows.iter().any(|row| same_lowered(row.name, &name))
}

// Only pass through concrete SID rules. Never expand an unfamiliar ACL to
// Everyone, or resolve account names again when renaming a share.
pub(super) fn supported(acl: &str) -> bool {
    acl.split(',').all(|rule| {
        let Some((sid, "R" | "F" | "D")) = rule.split_once(':') else {
            return false;
        };
        let Some(numbers) = sid.strip_prefix("S-1-") else {
            return false;
        };
        numbers.contains('-')
            && numbers
                .split('-')
                .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

// net usershare info trims whitespace from comments. Read the original
// comment from the matching, owned Samba v2 record without following links.
fn comment(dir: &Path, path: &str, share: &Usershare) -> Result<String, Error> {
    const LIMIT: u64 = 64 * 1024;
    let source = stilra_sys::fs::open_regular(&dir.join(share.name.to_lowercase()))
        .map_err(|_| Error::Unsupported)?;
    if source.metadata().map_err(|_| Error::Changed)?.uid() != effective_uid() {
        return Err(Error::Changed);
    }
    let mut record = String::new();
    if source
        .take(LIMIT)
        .read_to_string(&mut record)
        .map_err(|_| Error::Unsupported)? as u64
        >= LIMIT
    {
        return Err(Error::Unsupported);
    }
    let mut lines = record.lines();
    if lines.next() != Some("#VERSION 2") {
        return Err(Error::Unsupported);
    }
    let mut field = |key| {
        lines
            .next()
            .and_then(|line| line.strip_prefix(key))
            .ok_or(Error::Unsupported)
    };
    if field("path=")? != path {
        return Err(Error::Changed);
    }
    let value = field("comment=")?;
    if value.trim() != share.comment
        || field("usershare_acl=")? != share.acl
        || field("guest_ok=")? != "n"
        || field("sharename=")? != share.name
        || lines.next().is_some()
    {
        return Err(Error::Changed);
    }
    Ok(value.to_owned())
}

fn add(
    path: &str,
    share: &Usershare,
    comment: &str,
    command: &impl Fn(&str, &[&str]) -> Option<String>,
) -> Result<(), Error> {
    command(
        "net",
        &[
            "-s",
            CONFIG,
            "usershare",
            "add",
            "--",
            &share.name,
            path,
            comment,
            &share.acl,
            "guest_ok=n",
        ],
    )
    .ok_or(Error::Failed)?;
    Ok(())
}

pub(super) fn stop(
    path: &str,
    name: &str,
    command: &impl Fn(&str, &[&str]) -> Option<String>,
) -> Result<(), Error> {
    delete(name, command)?;
    let after = users(command, true).map_err(|_| Error::Failed)?;
    let remaining = sections(&after, &Options::default());
    if collision(&remaining, name) || find(&remaining, path)?.is_some() {
        return Err(Error::Failed);
    }
    Ok(())
}

fn delete(name: &str, command: &impl Fn(&str, &[&str]) -> Option<String>) -> Result<(), Error> {
    command("net", &["-s", CONFIG, "usershare", "delete", "--", name]).ok_or(Error::Failed)?;
    Ok(())
}

fn matches_exports(rows: &[Section<'_>], path: &str, expected: &[&Usershare]) -> bool {
    let count = rows
        .iter()
        .filter(|row| Path::new(row.path) == Path::new(path))
        .count();
    count == expected.len()
        && expected.iter().all(|share| {
            let name = share.name.to_lowercase();
            let mut found = rows.iter().filter(|row| same_lowered(row.name, &name));
            found
                .next()
                .is_some_and(|row| row.path == path && &managed(row, Origin::Owned) == *share)
                && found.next().is_none()
        })
}

fn verify(
    path: &str,
    expected: &[&Usershare],
    command: &impl Fn(&str, &[&str]) -> Option<String>,
) -> Result<(), Error> {
    for all in [true, false] {
        let listing = users(command, all).map_err(|_| Error::Failed)?;
        if !matches_exports(&sections(&listing, &Options::default()), path, expected) {
            return Err(Error::Failed);
        }
    }
    Ok(())
}

pub(super) fn publish(
    path: &str,
    dir: &Path,
    action: &Action,
    command: &impl Fn(&str, &[&str]) -> Option<String>,
    recheck: impl Fn() -> Result<(), Error>,
) -> Result<Usershare, Error> {
    let (replacement, text, withdraw) = match action {
        Action::Create(name, access) => {
            (Usershare::owned(name.clone(), *access), String::new(), None)
        }
        Action::Edit {
            original,
            name,
            access,
        } => {
            if !original.can_edit() || access.is_some() && original.access.is_none() {
                return Err(Error::Unsupported);
            }
            let text = comment(dir, path, original)?;
            let mut next = original.clone();
            next.name.clone_from(name);
            if let Some(mode) = access {
                next.access = Some(*mode);
                next.acl = mode.acl().into();
            }
            if &next == original {
                return Ok(next);
            }
            let withdraw = (!same_name(name, &original.name)).then_some(original);
            (next, text, withdraw)
        }
        _ => return Err(Error::Changed),
    };
    recheck()?;
    add(path, &replacement, &text, command)?;
    if let Some(previous) = withdraw {
        // If a concurrent change or a failed readback prevents verification,
        // leave both names intact. An automatic rollback could remove someone
        // else's updated definition.
        verify(path, &[previous, &replacement], command).map_err(|_| Error::Partial)?;
        let config = command("testparm", &["-s", CONFIG]).ok_or(Error::Partial)?;
        let rows = sections(&config, &Options::default());
        if !collision(&rows, "global")
            || collision(&rows, &previous.name)
            || collision(&rows, &replacement.name)
            || comment(dir, path, previous).as_deref() != Ok(text.as_str())
            || comment(dir, path, &replacement).as_deref() != Ok(text.as_str())
        {
            return Err(Error::Partial);
        }
        recheck().map_err(|_| Error::Partial)?;
        delete(&previous.name, command).map_err(|_| Error::Partial)?;
        verify(path, &[&replacement], command).map_err(|_| Error::Partial)?;
    } else {
        verify(path, &[&replacement], command)?;
    }
    Ok(replacement)
}
