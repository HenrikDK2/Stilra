//! Canonical Samba include format. Reject any unknown or noncanonical text
//! before editing. A root-managed definition outside this file stays separate.
use std::{
    collections::BTreeSet,
    fmt::Write,
    path::{Path, PathBuf},
};

use super::accounts::login;

pub(crate) const LIMIT: u64 = 256 * 1024;
const PREFIX: &str = "# Stilra owner = ";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Export {
    pub owner: String,
    pub name: String,
    pub path: PathBuf,
    pub readers: Vec<String>,
    pub writers: Vec<String>,
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 80
        && !name.starts_with(['.', '-', ' '])
        && !name.ends_with(['.', ' '])
        && !matches!(
            name.to_ascii_lowercase().as_str(),
            "homes" | "printers" | "global" | "ipc" | "admin" | "stilra-managed-exports"
        )
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" ._-()".contains(&b))
}

pub(crate) fn safe_path(path: &Path) -> bool {
    let Some(s) = path.to_str() else {
        return false;
    };
    s.len() <= 1024
        && path.starts_with("/home")
        && path.components().count() >= 4
        && s[1..].split('/').all(|part| {
            !matches!(part, "" | "." | "..")
                && part == part.trim()
                && !part.contains(['%', '[', ']', '=', '\\', ';', '#', '"', '\''])
                && !part.chars().any(char::is_control)
        })
}

impl Export {
    /// Maximum number of distinct readers and writers, including the owner.
    pub const MAX_PEOPLE: usize = 32;

    pub fn valid(&self) -> bool {
        let mut users = BTreeSet::new();
        valid_name(&self.name)
            && safe_path(&self.path)
            && self.readers.len() + self.writers.len() <= Self::MAX_PEOPLE
            && self
                .readers
                .iter()
                .chain(&self.writers)
                .all(|s| login(s) && users.insert(s))
            && users.contains(&self.owner)
    }

    fn append(&self, out: &mut String) -> Option<()> {
        writeln!(
            out,
            "{PREFIX}{}\n[{}]\npath = {}",
            self.owner,
            self.name,
            self.path.display()
        )
        .ok()?;
        let writers = self.writers.join(" ");
        let users = self
            .readers
            .iter()
            .chain(&self.writers)
            .cloned()
            .collect::<Vec<_>>()
            .join(" ");
        writeln!(
            out,
            "valid users = {users}\nread only = yes\nwrite list = {writers}"
        )
        .ok()?;
        out.push_str("guest ok = no\ncreate mask = 0600\nforce create mode = 0600\ndirectory mask = 0700\nforce directory mode = 0700\nfollow symlinks = no\nwide links = no\n\n");
        Some(())
    }
}

pub fn encode(exports: &[Export]) -> Option<String> {
    let mut names = BTreeSet::new();
    let mut paths = BTreeSet::new();
    let mut text = String::new();
    for share in exports {
        if !share.valid()
            || !names.insert(share.name.to_ascii_lowercase())
            || !paths.insert(&share.path)
        {
            return None;
        }
        share.append(&mut text)?;
        if text.len() as u64 > LIMIT {
            return None;
        }
    }
    Some(text)
}

pub fn decode(bytes: &[u8]) -> Option<Vec<Export>> {
    if bytes.len() as u64 > LIMIT {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let mut exports = Vec::new();
    for section in text.split_terminator("\n\n") {
        let mut lines = section.lines();
        let owner = lines.next()?.strip_prefix(PREFIX)?.to_owned();
        let name = lines
            .next()?
            .strip_prefix('[')?
            .strip_suffix(']')?
            .to_owned();
        let path = PathBuf::from(lines.next()?.strip_prefix("path = ")?);
        let mut readers: Vec<_> = lines
            .next()?
            .strip_prefix("valid users = ")?
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        lines.next()?;
        let writers: Vec<_> = lines
            .next()?
            .strip_prefix("write list = ")?
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        if !readers.ends_with(&writers) {
            return None;
        }
        readers.truncate(readers.len() - writers.len());
        exports.push(Export {
            owner,
            name,
            path,
            readers,
            writers,
        });
    }
    (encode(&exports)? == text).then_some(exports)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row() -> Export {
        Export {
            owner: "alex".into(),
            name: "Projects".into(),
            path: "/home/alex/Shared files".into(),
            readers: vec!["alex".into()],
            writers: vec!["bob".into()],
        }
    }
    #[test]
    fn only_round_trippable_restricted_exports_are_managed() {
        assert_eq!(decode(b""), Some(Vec::new()));
        let mut first = row();
        let text = encode(&[first.clone()]).unwrap();
        assert_eq!(decode(text.as_bytes()), Some(vec![first.clone()]));
        assert!(decode(text.replace("0700", "0777").as_bytes()).is_none());
        assert!(decode(text.replace("guest ok = no", "guest ok = yes").as_bytes()).is_none());
        assert!(encode(&[first.clone(), first.clone()]).is_none());
        first.writers.clear();
        assert_eq!(
            decode(encode(&[first.clone()]).unwrap().as_bytes()),
            Some(vec![first])
        );
    }
    #[test]
    fn people_limit_counts_readers_and_writers_together() {
        let mut item = row();
        item.readers
            .extend((2..Export::MAX_PEOPLE).map(|id| format!("user{id}")));
        assert!(item.valid());
        item.writers.push("other".into());
        assert!(!item.valid());
    }

    #[test]
    fn names_paths_and_accounts_are_data_only() {
        for name in [
            "global",
            "stilra-managed-exports",
            "%U",
            "one\n[other]",
            "admin$",
            "foo\\bar",
            " hidden",
        ] {
            assert!(!valid_name(name));
        }
        let mut item = row();
        for path in [
            "/home/alex",
            "/home/alex/./x",
            "/home/alex/../other",
            "/home/alex//x",
            "/home/alex/x\ninclude = bad",
            "/home/alex/%U",
            "/home/alex/x\\",
        ] {
            item.path = path.into();
            assert!(!item.valid());
        }
        for account in [
            "+staff", "@sudo", "*", "bob alex", "bob,alex", "alex", "root\n",
        ] {
            let mut item = row();
            item.writers = vec![account.into()];
            assert!(!item.valid());
        }
    }
}
