use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};
use stilra_samba_client as bridge;
use stilra_sys::peercred::effective_uid;

use super::{Action, Error, Export, Origin, Share, Status, Usershare, output, people, usershare};

// Other accounts need search access to every directory. This is only a
// definite barrier, never a positive assertion about access or Samba login.
fn blocked_at(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .find(|dir| {
            fs::metadata(dir)
                .is_ok_and(|meta| meta.uid() == effective_uid() && meta.mode() & 0o011 == 0)
        })
        .map(Path::to_owned)
}

fn classify(
    path: &Path,
    owner: &str,
    found: Option<Usershare>,
    exports: Vec<Export>,
) -> Result<Option<Share>, Error> {
    // A configured share becomes editable only when the live listing and
    // administrator-owned storage agree on the same export.
    if let Some(row) = exports.into_iter().find(|row| row.path == path) {
        let current = found.as_ref().ok_or(Error::Changed)?;
        if current.origin != Origin::Configured || current.name != row.name {
            return Err(Error::Changed);
        }
        if row.owner == owner {
            return Ok(Some(Share::Managed(row)));
        }
    }
    Ok(found.map(|row| match row.origin {
        Origin::Configured => Share::Configured(row.name),
        _ => Share::Usershare(row),
    }))
}

pub(super) fn status(
    path: &Path,
    action: &Action,
    recheck: impl Fn() -> Result<(), Error>,
) -> Result<Status, Error> {
    let enabled = bridge::enabled();
    let managed = enabled && bridge::eligible(path);
    let mut eligible = managed || (!enabled && bridge::eligible_path(path));
    let (owner, accounts) = if managed {
        (
            bridge::owner().map_err(|_| Error::Setup)?,
            bridge::accounts().map_err(|_| Error::Setup)?,
        )
    } else {
        (String::new(), Vec::new())
    };
    let issued = match action {
        Action::People(_) if !managed => return Err(Error::Managed),
        Action::People(change) => {
            recheck()?;
            people::apply(change, path)?
        }
        _ => None,
    };
    let action = match action {
        Action::People(_) => &Action::Inspect,
        other => other,
    };
    let current = if let Action::Apply { before, after } = action {
        if !managed
            || (before.is_none() && after.is_none())
            || before
                .iter()
                .chain(after)
                .any(|row| row.path != path || row.owner != owner)
        {
            return Err(Error::Managed);
        }
        recheck()?;
        bridge::apply(before.as_deref(), after.as_deref()).map_err(Error::Admin)?;
        after.as_deref().cloned().map(Share::Managed)
    } else {
        let found = usershare(
            path.to_str().ok_or(Error::InvalidFolder)?,
            action,
            &output,
            recheck,
            managed,
        )?;
        let exports = if managed {
            bridge::exports().map_err(|_| Error::Failed)?
        } else {
            Vec::new()
        };
        if exports
            .iter()
            .any(|row| row.path == path && row.owner != owner)
        {
            eligible = false;
        }
        classify(path, &owner, found, exports)?
    };
    Ok(Status {
        current,
        managed,
        eligible,
        owner,
        accounts,
        blocked_at: blocked_at(path),
        refusal: people::refusal(path),
        people: if managed {
            people::read()
        } else {
            Default::default()
        },
        issued,
        host: fs::read_to_string("/proc/sys/kernel/hostname")
            .unwrap_or_default()
            .trim()
            .to_lowercase(),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::super::{Access, usershare};
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use stilra_os_files::file_tree::Stage;

    #[test]
    fn disabled_usershares_do_not_hide_administrative_shares() {
        let path = Path::new("/home/alice/Photos");
        let run = |cmd: &str, args: &[&str]| {
            assert_eq!(cmd, "testparm");
            Some(if args.len() == 2 {
                "[global]\n[Pictures]\npath = /home/alice/Photos\n".into()
            } else {
                assert_eq!(args[1], "--parameter-name=usershare max shares");
                "0\n".into()
            })
        };
        let inspect =
            |dir: &str| usershare(dir, &Action::Inspect, &run, || unreachable!(), true).unwrap();
        assert_eq!(inspect("/home/alice/New"), None);
        let found = inspect(path.to_str().unwrap());
        let row = Export {
            name: "Pictures".into(),
            path: path.into(),
            owner: "alice".into(),
            readers: vec!["alice".into()],
            writers: vec![],
            available: Default::default(),
        };
        let configured = Ok(Some(Share::Configured("Pictures".into())));
        assert_eq!(classify(path, "alice", found.clone(), vec![]), configured);
        assert_eq!(
            classify(path, "bob", found.clone(), vec![row.clone()]),
            configured
        );
        assert_eq!(
            classify(path, "alice", None, vec![row.clone()]),
            Err(Error::Changed)
        );
        let other = Usershare::owned("Pictures".into(), Access::ReadOnly);
        assert_eq!(
            classify(path, "alice", Some(other), vec![row.clone()]),
            Err(Error::Changed)
        );
        assert_eq!(
            classify(path, "alice", found, vec![row.clone()]),
            Ok(Some(Share::Managed(row)))
        );
    }

    #[test]
    fn reports_owner_only_folder_or_parent() {
        let stage = Stage::with_prefix(Path::new("/tmp"), ".share-test-").unwrap();
        let parent = stage.path();
        let path = parent.join("Pictures");
        fs::create_dir(&path).unwrap();
        let mode =
            |dir: &Path, mode| fs::set_permissions(dir, fs::Permissions::from_mode(mode)).unwrap();
        mode(parent, 0o700);
        mode(&path, 0o700);
        assert_eq!(blocked_at(&path).as_deref(), Some(path.as_path()));
        mode(&path, 0o750);
        assert_eq!(blocked_at(&path).as_deref(), Some(parent));
        mode(parent, 0o701);
        assert_eq!(blocked_at(&path), None);
    }
}
