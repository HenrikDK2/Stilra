//! Wall durations live beside the ZIP, so archive/cleanup never rewrite archived evidence.

use super::paths::Paths;
use crate::common::json::Json;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::time::Instant;

pub(super) fn record(
    paths: &Paths,
    phase: &str,
    run: Option<usize>,
    started: Instant,
    success: bool,
) {
    let seconds = started.elapsed().as_secs_f64();
    let fields = [
        ("schema_version", Json::Num(1.0)),
        ("clock", Json::Str("monotonic-duration".into())),
        (
            "manifest",
            Json::Str(format!(
                "{}/manifest.json",
                paths
                    .directory
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
            )),
        ),
        ("phase", Json::Str(phase.into())),
        (
            "run_index",
            run.map_or(Json::Null, |index| Json::Num(index as f64)),
        ),
        ("seconds", Json::Num(seconds)),
        ("success", Json::Bool(success)),
    ];
    let json = Json::Obj(
        fields
            .into_iter()
            .map(|(key, value)| (key.into(), value))
            .collect(),
    );
    let written = (|| -> io::Result<()> {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(paths.directory.with_extension("timings.jsonl"))?;
        writeln!(file, "{}", json.write())
    })();
    if let Err(error) = written {
        eprintln!("stress: cannot record {phase} timing: {error}");
    }
    println!(
        "stress: {phase} run={} {seconds:.3}s success={success}",
        run.map_or_else(|| "-".into(), |index| index.to_string())
    );
}
