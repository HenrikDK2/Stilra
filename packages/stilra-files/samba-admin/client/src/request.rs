//! Fixed argument grammar for compare-and-replace of one folder. The trusted
//! caller identity comes from polkit. No paths to configuration files cross it.
use std::path::{Path, PathBuf};

use super::{Availability, Error, Export, owner, target};

pub struct Change {
    pub before: Option<Export>,
    pub after: Option<Export>,
    pub identity: (u64, u64),
}

impl Change {
    pub(super) fn new(before: Option<Export>, after: Option<Export>) -> Result<Self, Error> {
        let uid = stilra_sys::peercred::effective_uid();
        let login = owner().map_err(|_| Error::Denied)?;
        let change = Self::checked(&login, before, after)?;
        let identity = target(uid, change.path()).map_err(|_| Error::Changed)?;
        Ok(Self { identity, ..change })
    }

    fn checked(login: &str, before: Option<Export>, after: Option<Export>) -> Result<Self, Error> {
        let row = before.as_ref().or(after.as_ref()).ok_or(Error::Invalid)?;
        for entry in before.iter().chain(after.iter()) {
            if !entry.valid()
                || entry.path.as_os_str() != row.path.as_os_str()
                || entry.owner != login
            {
                return Err(Error::Invalid);
            }
        }

        Ok(Self {
            before,
            after,
            identity: (0, 0),
        })
    }

    pub fn path(&self) -> &Path {
        &self
            .before
            .as_ref()
            .or(self.after.as_ref())
            .expect("validated export")
            .path
    }

    pub(super) fn arguments(&self) -> Result<Vec<String>, Error> {
        let mut list = vec![
            "change".into(),
            self.path().to_str().ok_or(Error::Invalid)?.into(),
            self.identity.0.to_string(),
            self.identity.1.to_string(),
        ];
        for item in [&self.before, &self.after] {
            if let Some(row) = item {
                list.extend([
                    row.name.clone(),
                    row.readers.join(","),
                    row.writers.join(","),
                    row.available.to_string(),
                ]);
            } else {
                list.extend([String::new(), String::new(), String::new(), String::new()]);
            }
        }
        Ok(list)
    }

    pub fn parse(login: &str, args: &[String]) -> Result<Self, Error> {
        let [
            path,
            device,
            inode,
            prior,
            prior_read,
            prior_write,
            prior_available,
            new_name,
            readers,
            writers,
            available,
        ] = args
        else {
            return Err(Error::Invalid);
        };
        let identity = (
            device.parse().map_err(|_| Error::Invalid)?,
            inode.parse().map_err(|_| Error::Invalid)?,
        );
        let group = |names: &str| names.split_terminator(',').map(str::to_owned).collect();
        let item = |name: &str, readers: &str, writers: &str, available: &str| {
            if name.is_empty() && readers.is_empty() && writers.is_empty() && available.is_empty() {
                return Ok(None);
            }

            Ok(Some(Export {
                owner: login.into(),
                name: name.into(),
                path: PathBuf::from(path),
                readers: group(readers),
                writers: group(writers),
                available: Availability::parse(available).ok_or(Error::Invalid)?,
            }))
        };
        let row = Self::checked(
            login,
            item(prior, prior_read, prior_write, prior_available)?,
            item(new_name, readers, writers, available)?,
        )?;
        let change = Self { identity, ..row };
        if change.arguments()?[1..] != *args {
            return Err(Error::Invalid);
        }
        Ok(change)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_typed_updates_never_accept_raw_config_or_another_owner() {
        let arguments = [
            "//home/alex/work",
            "13",
            "31",
            "",
            "",
            "",
            "",
            "Project",
            "anna-k7f3",
            "bob-x2q9",
            "private",
        ]
        .map(str::to_owned);
        assert!(Change::parse("alex", &arguments).is_err());
        let mut valid = arguments;
        valid[0] = "/home/alex/work".into();
        let change = Change::parse("alex", &valid).unwrap();
        assert_eq!(change.identity, (13, 31));
        assert!(Change::parse("alex", &valid[..10]).is_err());
        for (index, text) in [
            (7, "draft\ninclude = /tmp/new"),
            (8, "anna-k7f3,"),
            (9, "+group"),
            (9, "alex"),
            (10, "everywhere"),
            (10, ""),
            (0, "/home/alex/../public"),
        ] {
            let mut bad = valid.clone();
            bad[index] = text.into();
            assert!(Change::parse("alex", &bad).is_err());
        }
    }
}
