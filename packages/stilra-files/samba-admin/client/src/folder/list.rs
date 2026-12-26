//! The recorded folders, in a file beside shares.conf. An older helper
//! doesn't know them, so shares.conf keeps the format it reads. A folder is
//! recorded before its share is listed and dropped after, so a listed share
//! is only without one if an older helper made it.
use std::{io, path::Path};

use super::{Place, Record};
use crate::{Export, root_file};
use stilra_samba_admin_api::MAX_EXPORT_BYTES as LIMIT;

pub const FOLDERS: &str = "/var/lib/stilra-samba/folders";

/// The folder of one owner's share at one path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry {
    owner: String,
    place: Place,
    path: String,
}

/// One line per folder; the path comes last because it may hold spaces.
pub fn encode(entries: &[Entry]) -> String {
    let line = |e: &Entry| format!("{} {} {}\n", e.owner, e.place.text(), e.path);
    entries.iter().map(line).collect()
}

pub fn decode(bytes: &[u8]) -> Option<Vec<Entry>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let entries = text
        .lines()
        .map(|line| {
            let mut fields = line.splitn(4, ' ');
            let owner = fields.next()?.to_owned();
            let place = Place::parse(&format!("{} {}", fields.next()?, fields.next()?))?;
            let path = fields.next()?.to_owned();
            Some(Entry { owner, place, path })
        })
        .collect::<Option<Vec<_>>>()?;
    (encode(&entries) == text).then_some(entries)
}

/// A missing file is from before folders were recorded.
pub fn read() -> io::Result<Vec<Entry>> {
    match root_file(FOLDERS, LIMIT) {
        Ok(bytes) => decode(&bytes).ok_or_else(|| io::ErrorKind::InvalidData.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

/// Give each share the folder recorded for its owner and path.
pub fn join(exports: Vec<Export>, entries: &[Entry]) -> Vec<Record> {
    let place = |export: &Export| {
        entries
            .iter()
            .find(|e| e.owner == export.owner && Path::new(&e.path) == export.path)
            .map(|e| e.place)
    };
    exports
        .into_iter()
        .map(|export| Record {
            place: place(&export),
            export,
        })
        .collect()
}

/// The folders of `records` and nothing else.
pub fn of(records: &[Record]) -> Vec<Entry> {
    records
        .iter()
        .filter_map(|record| {
            Some(Entry {
                owner: record.export.owner.clone(),
                place: record.place?,
                path: record.export.path.to_str()?.into(),
            })
        })
        .collect()
}

/// The folders of `records` before those of shares that may still be listed.
pub fn with_older(records: &[Record], older: Vec<Entry>) -> Vec<Entry> {
    let mut entries = of(records);
    for entry in older {
        let known = |e: &Entry| (&e.owner, &e.path) == (&entry.owner, &entry.path);
        if !entries.iter().any(known) {
            entries.push(entry);
        }
    }
    entries
}
