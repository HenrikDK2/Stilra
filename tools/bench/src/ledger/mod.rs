//! `just ledger CAPTURE... OUT.md` and `just ledger-status OUT.md STATUS.md...`: the
//! optimize ledger, one row per measurable entry of every capture, no cutoff.

mod collect;
mod items;
mod owner;
mod render;
mod status;
#[cfg(test)]
mod tests;

use crate::common::json::Json;
use crate::common::{Result, finish};
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::process::ExitCode;
use stilra_score::Area;

/// One entry of one capture.
pub struct Row {
    pub kind: &'static str,
    pub area: &'static str,
    pub entry: String,
    pub file: String,
    pub process: String,
    pub cost: String,
    pub score: f64,
    pub weight: f64,
    /// The raw cost the score shares out (derived rows only).
    pub raw: f64,
    /// Overlapping view of another row's work: listed, never summed.
    pub agg: bool,
    pub owner_evidence: bool,
}

impl Row {
    pub fn new(
        kind: &'static str,
        area: &Area,
        entry: String,
        file: String,
        process: String,
        cost: String,
    ) -> Self {
        Self {
            kind,
            area: area.id,
            entry,
            file,
            process,
            cost,
            score: 0.0,
            weight: f64::from(area.weight),
            raw: 0.0,
            agg: false,
            owner_evidence: area.owner,
        }
    }
}

/// stilra-wm RSS in MiB from the `gauges.all.processes` rows of a `report.json` (the row of the
/// wm in any wrapped spelling, such as `.stilra-wm-wrap`), PSS when RSS is absent or zero.
pub fn wm_rss_mib(report: &Json) -> Option<f64> {
    let rows = report.get("gauges").get("all").get("processes");
    let wm = rows
        .items()
        .iter()
        .find(|row| row.get("name").as_str().is_some_and(stilra_score::is_wm))
        .unwrap_or_else(|| rows.get("wm"));
    let kib = ["rss_kib", "pss_kib"]
        .iter()
        .find_map(|key| wm.get(key).as_f64().filter(|kib| *kib > 0.0))?;
    Some(kib / 1024.0)
}

fn ledger(args: &[String]) -> Result<()> {
    let [captures @ .., out] = args else {
        return Err("usage: ledger CAPTURE_DIR_OR_ZIP... OUT.md".into());
    };
    if captures.is_empty() {
        return Err("usage: ledger CAPTURE_DIR_OR_ZIP... OUT.md".into());
    }
    let repo = owner::Repo::scan(crate::common::repo::root());
    let mut all = Vec::new();
    for path in captures {
        let capture = collect::open(path)?;
        let rss = wm_rss_mib(&capture.report);
        all.push((collect::rows(&capture, &repo), rss));
    }

    let target = std::path::Path::new(out);
    let staging = target.with_extension(format!("ledger.{}.partial", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staging)
        .map_err(|error| format!("{}: {error}", staging.display()))?;
    let result = file
        .write_all(render::ledger(&all).as_bytes())
        .and_then(|()| fs::rename(&staging, target));
    if result.is_err()
        && let Err(error) = fs::remove_file(&staging)
        && error.kind() != ErrorKind::NotFound
    {
        eprintln!("cleanup {}: {error}", staging.display());
    }
    result.map_err(|error| format!("{out}: {error}"))
}

pub fn run(args: &[String]) -> ExitCode {
    finish(ledger(args))
}

pub fn run_status(args: &[String]) -> ExitCode {
    finish(match args {
        [out, files @ ..] if !files.is_empty() => status::merge(out, files),
        _ => Err("usage: ledger-status OUT.md PACKAGE_STATUS.md...".into()),
    })
}
