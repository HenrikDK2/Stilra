//! Canonical Samba include format. Reject any unknown or noncanonical text
//! before editing. A root-managed definition outside this file stays separate.
use std::{
    collections::BTreeSet,
    fmt::Write,
    path::{Path, PathBuf},
};

use super::{
    accounts::login,
    folder::{Place, Record},
    network::Availability,
    people::generated_account,
};

pub(crate) const LIMIT: u64 = 256 * 1024;
const PREFIX: &str = "# Stilra owner = ";
const AVAILABLE: &str = "# Stilra available = ";
/// Left out of entries from before folders were recorded.
const FOLDER: &str = "# Stilra folder = ";
/// Run as root before each share connection. It refuses unpinned devices and
/// networks this share is not available on. Samba strips quotes, `$`, `;` and
/// backquotes from substitutions, so the quoted arguments stay data.
pub const CHECK: &str = "\"/etc/stilra/share-guard\" check \"%U\" \"%I\" \"%S\"";
/// Never served, even inside a shared folder.
pub const VETO: &str =
    "/.ssh/.gnupg/.pki/keyrings/.password-store/.netrc/.git-credentials/.aws/.kube/";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Export {
    pub owner: String,
    pub name: String,
    pub path: PathBuf,
    /// Share-only accounts that can view. Never the owner.
    pub readers: Vec<String>,
    /// Share-only accounts that can edit.
    pub writers: Vec<String>,
    pub available: Availability,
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
    /// Maximum number of distinct readers and writers.
    pub const MAX_PEOPLE: usize = 32;

    pub fn valid(&self) -> bool {
        let mut users = BTreeSet::new();
        valid_name(&self.name)
            && safe_path(&self.path)
            && login(&self.owner)
            && self.readers.len() + self.writers.len() <= Self::MAX_PEOPLE
            && self
                .readers
                .iter()
                .chain(&self.writers)
                .all(|s| generated_account(s) && users.insert(s))
    }

    /// Everyone who may sign in, readers first.
    pub fn people(&self) -> Vec<String> {
        self.readers.iter().chain(&self.writers).cloned().collect()
    }

    fn append(&self, place: Option<Place>, out: &mut String) -> Option<()> {
        let people = self.people();
        // An empty `valid users` admits everyone, so a share without people is off.
        let available = if people.is_empty() { "no" } else { "yes" };
        let place = place.map_or_else(String::new, |p| format!("{FOLDER}{}\n", p.text()));
        writeln!(
            out,
            "{PREFIX}{owner}\n{AVAILABLE}{}\n{place}[{}]\npath = {}\navailable = {available}\n\
             force user = {owner}\nvalid users = {}\nread only = yes\nwrite list = {}",
            self.available,
            self.name,
            self.path.display(),
            people.join(" "),
            self.writers.join(" "),
            owner = self.owner,
        )
        .ok()?;
        writeln!(
            out,
            "guest ok = no\nbrowseable = no\nhide dot files = yes\nveto files = {VETO}\n\
             delete veto files = no\ncreate mask = 0600\nforce create mode = 0600\n\
             directory mask = 0700\nforce directory mode = 0700\nfollow symlinks = no\n\
             wide links = no\nroot preexec = {CHECK}\nroot preexec close = yes\n"
        )
        .ok()
    }
}

pub fn encode(records: &[Record]) -> Option<String> {
    let mut names = BTreeSet::new();
    let mut paths = BTreeSet::new();
    let mut text = String::new();
    for record in records {
        let share = &record.export;
        if !share.valid()
            || !names.insert(share.name.to_ascii_lowercase())
            || !paths.insert(&share.path)
        {
            return None;
        }
        share.append(record.place, &mut text)?;
        if text.len() as u64 > LIMIT {
            return None;
        }
    }
    Some(text)
}

fn field<'a>(lines: &mut std::str::Lines<'a>, prefix: &str) -> Option<&'a str> {
    lines.next()?.strip_prefix(prefix)
}

fn names(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

pub fn decode(bytes: &[u8]) -> Option<Vec<Record>> {
    if bytes.len() as u64 > LIMIT {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let mut records = Vec::new();
    for section in text.split_terminator("\n\n") {
        let mut lines = section.lines();
        let owner = field(&mut lines, PREFIX)?.to_owned();
        let available = Availability::parse(field(&mut lines, AVAILABLE)?)?;
        let mut line = lines.next()?;
        let place = match line.strip_prefix(FOLDER) {
            Some(text) => {
                line = lines.next()?;
                Some(Place::parse(text)?)
            }
            None => None,
        };
        let name = line.strip_prefix('[')?.strip_suffix(']')?.to_owned();
        let path = PathBuf::from(field(&mut lines, "path = ")?);
        lines.nth(1)?;
        let mut readers = names(field(&mut lines, "valid users = ")?);
        lines.next()?;
        let writers = names(field(&mut lines, "write list = ")?);
        if !readers.ends_with(&writers) {
            return None;
        }
        readers.truncate(readers.len() - writers.len());
        let export = Export {
            owner,
            name,
            path,
            readers,
            writers,
            available,
        };
        records.push(Record { export, place });
    }
    (encode(&records)? == text).then_some(records)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The file of shares from before folders were recorded.
    fn encode(exports: &[Export]) -> Option<String> {
        let plain = |export: &Export| Record {
            export: export.clone(),
            place: None,
        };
        super::encode(&exports.iter().map(plain).collect::<Vec<_>>())
    }

    fn decode(bytes: &[u8]) -> Option<Vec<Export>> {
        Some(
            super::decode(bytes)?
                .into_iter()
                .map(|r| r.export)
                .collect(),
        )
    }

    #[test]
    fn the_folder_is_recorded_and_older_entries_still_decode() {
        let old = Record {
            export: row(),
            place: None,
        };
        let new = Record {
            place: Place::parse("31@1700000000.7 2"),
            export: Export {
                name: "Second".into(),
                path: "/home/alex/Second".into(),
                ..row()
            },
        };
        let text = super::encode(&[old.clone(), new.clone()]).unwrap();
        assert_eq!(text.matches(FOLDER).count(), 1);
        assert_eq!(super::decode(text.as_bytes()), Some(vec![old, new]));
        for bad in ["31@1700000000.07 2", "31", "x 2", "31 2 3"] {
            let text = text.replace("31@1700000000.7 2", bad);
            assert!(super::decode(text.as_bytes()).is_none(), "{bad}");
        }
    }

    fn row() -> Export {
        Export {
            owner: "alex".into(),
            name: "Projects".into(),
            path: "/home/alex/Shared files".into(),
            readers: vec!["anna-k7f3".into()],
            writers: vec!["bob-x2q9".into()],
            available: Availability::Private,
        }
    }
    #[test]
    fn only_round_trippable_restricted_exports_are_managed() {
        assert_eq!(decode(b""), Some(Vec::new()));
        let mut first = row();
        let text = encode(&[first.clone()]).unwrap();
        assert!(text.contains("force user = alex\nvalid users = anna-k7f3 bob-x2q9\n"));
        assert!(text.contains("available = yes\n"));
        assert_eq!(decode(text.as_bytes()), Some(vec![first.clone()]));
        for (from, to) in [
            ("0700", "0777"),
            ("guest ok = no", "guest ok = yes"),
            ("force user = alex", "force user = root"),
            ("follow symlinks = no", "follow symlinks = yes"),
            ("root preexec close = yes", "root preexec close = no"),
            ("available = private", "available = everywhere"),
        ] {
            assert!(decode(text.replace(from, to).as_bytes()).is_none(), "{to}");
        }
        assert!(encode(&[first.clone(), first.clone()]).is_none());
        first.writers.clear();
        first.available = Availability::All;
        assert_eq!(
            decode(encode(&[first.clone()]).unwrap().as_bytes()),
            Some(vec![first.clone()])
        );
        first.readers.clear();
        let empty = encode(&[first.clone()]).unwrap();
        assert!(empty.contains("available = no\n"));
        assert_eq!(decode(empty.as_bytes()), Some(vec![first]));
    }
    #[test]
    fn people_limit_counts_readers_and_writers_together() {
        let mut item = row();
        item.readers.extend(
            (2..Export::MAX_PEOPLE)
                .map(|id| crate::people::account_name("p", &[id as u8, 0, 0, 0])),
        );
        assert!(item.valid());
        item.writers.push("other-2222".into());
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
            "+staff",
            "@sudo",
            "*",
            "bob alex",
            "bob,alex",
            "anna-k7f3",
            "alex",
            "root\n",
        ] {
            let mut item = row();
            item.writers = vec![account.into()];
            assert!(!item.valid());
        }
    }
}
