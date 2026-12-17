//! Atomic completion records for cloud Nix preparation.

use crate::common::Result;
use crate::common::json::Json;
use crate::nix_prep_state::{Fault, io_error, required_store_path};
use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

const COMPLETION_VERSION: f64 = 2.0;

/// Paths of a complete record for `key`; `None` for anything stale, partial or malformed.
pub fn read_completion(stamp: &Path, key: &str) -> Option<Vec<String>> {
    let record = Json::parse(&fs::read_to_string(stamp).ok()?).ok()?;

    if !matches!(record, Json::Obj(_))
        || record.get("version").as_f64() != Some(COMPLETION_VERSION)
        || record.get("key").as_str() != Some(key)
    {
        return None;
    }

    let Json::Arr(items) = record.get("paths") else {
        return None;
    };
    let mut paths = Vec::new();

    for item in items {
        paths.push(required_store_path(item.as_str()?).ok()?);
    }

    let ordered: BTreeSet<&String> = paths.iter().collect();

    (ordered.len() == paths.len() && paths.is_sorted()).then_some(paths)
}

fn publish(temporary: &Path, stamp: &Path, text: &str, fault: Fault) -> Result<()> {
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(temporary)
        .map_err(|error| io_error(temporary, &error))?;
    output
        .write_all(text.as_bytes())
        .map_err(|error| io_error(temporary, &error))?;

    if fault == Fault::Replace {
        return Err("fixture publication failure".into());
    }

    fs::rename(temporary, stamp).map_err(|error| io_error(stamp, &error))
}

/// Atomically replace the stamp; a failure leaves the previous record and no temporary file.
pub fn write_completion(
    stamp: &Path,
    key: &str,
    paths: &BTreeSet<String>,
    fault: Fault,
) -> Result<()> {
    let record = Json::Obj(vec![
        ("key".into(), Json::Str(key.into())),
        (
            "paths".into(),
            Json::Arr(paths.iter().map(|p| Json::Str(p.clone())).collect()),
        ),
        ("version".into(), Json::Num(COMPLETION_VERSION)),
    ]);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.subsec_nanos());
    let name = format!(".cloud-nix-prep.{}-{nanos}.new", std::process::id());
    let directory = stamp.parent().unwrap_or(Path::new("."));
    let temporary = directory.join(name);
    let result = publish(&temporary, stamp, &(record.write() + "\n"), fault);

    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }

    result
}
