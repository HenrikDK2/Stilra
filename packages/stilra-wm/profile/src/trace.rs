//! Combine Chrome Trace Event exports on CLOCK_MONOTONIC into `trace.json` and bucket the
//! compositor events the analyzers read.

use crate::events::{Applied, Events};
use crate::json::{self, Dict, Style, Value};
use crate::session_segments::Recording;
use crate::trace_counters::{counters, thread_counters};
use crate::{evidence, flows, gpu_clients, obj};
use std::collections::HashSet;
use std::fs;
use std::io::{self, BufWriter, Read, Write};
use std::path::Path;

mod buckets;
const GPU_LANE_TID: i64 = 2147483647;

/// What the merge learned besides the events: per-file loss and producers, applied commits.
#[derive(Default)]
pub struct Merged {
    pub work: crate::work::Costs,
    pub dropped: Dict,
    pub overwritten: Dict,
    pub applied: Applied,
    pub events: Events,
    pub producers: Dict,
}

/// An event's start in ns.
pub fn stamp(event: &Value) -> i64 {
    match event["ts"] {
        Value::Int(ns) => ns.saturating_mul(1000),
        _ => crate::py::round0(event["ts"].f() * 1000.0),
    }
}

struct Export<'a> {
    name: String,
    analyzer_kinds: &'a HashSet<&'a str>,
}

/// What [`merge`] reads besides the producer files.
pub struct Inputs<'a> {
    pub samples: &'a [Value],
    pub ticks: &'a Value,
    pub capture: &'a Value,
    pub analyzer_kinds: &'a HashSet<&'a str>,
}

/// Merge every `*.trace.json` of `directory`, the counters from `samples`, and the flow arrows
/// into `target`; return the buckets and loss accounting.
pub fn merge(
    directory: &Path,
    target: &mut fs::File,
    inputs: &Inputs<'_>,
    mut recording: Option<&mut Recording>,
) -> io::Result<Merged> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        if entry
            .file_name()
            .as_encoded_bytes()
            .ends_with(b".trace.json")
        {
            if !entry.file_type()?.is_file() || entry.file_name().to_str().is_none() {
                return Err(io::Error::other(
                    "expected regular trace file with UTF-8 name",
                ));
            }

            paths.push(entry.path());
        }
    }

    paths.sort_unstable();
    let mut stream = BufWriter::with_capacity(1 << 20, target);
    stream.write_all(br#"{"displayTimeUnit":"ns","traceEvents":["#)?;
    let mut first = true;
    let mut line = String::new();
    let mut write = |event: &Value| -> io::Result<()> {
        line.clear();

        if !first {
            line.push(',');
        }

        first = false;
        json::write_into(&mut line, event, Style::Compact);
        stream.write_all(line.as_bytes())
    };

    let mut merged = Merged::default();

    for path in &paths {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned();
        let mut bytes = Vec::new();
        stilra_sys::fs::open_regular(path)?.read_to_end(&mut bytes)?;
        let (data, ranges) = json::parse_split(&bytes, "traceEvents")?;
        let source = Source {
            name: &name,
            data: &data,
            bytes: &bytes,
            ranges: ranges.ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{name} missing traceEvents array"),
                )
            })?,
        };

        export(
            &mut merged,
            source,
            inputs,
            recording.as_deref_mut(),
            &mut write,
        )?;
    }

    for event in flows::commit_flows(&merged.events) {
        write(&event)?;
    }

    counters(inputs.samples, inputs.ticks, &mut write)?;
    thread_counters(inputs.samples, &mut write)?;
    stream.write_all(b"]}")?;
    stream
        .into_inner()
        .map_err(io::IntoInnerError::into_error)?
        .sync_data()?;

    Ok(merged)
}

/// One producer file: its name, its document without `traceEvents`, and the located
/// `traceEvents` elements, parsed on demand.
struct Source<'a> {
    name: &'a str,
    data: &'a Value,
    bytes: &'a [u8],
    ranges: Vec<std::ops::Range<usize>>,
}

impl Source<'_> {
    fn all(&self) -> Result<Vec<Value>, json::ParseError> {
        self.ranges
            .iter()
            .map(|range| json::parse_range(self.bytes, range.clone()))
            .collect()
    }
}

fn producer(merged: &mut Merged, name: &str, data: &Value) -> Value {
    let provenance = data["profile"]
        .as_dict()
        .cloned()
        .map_or_else(|| Value::Dict(Dict::new()), Value::Dict);
    merged.producers.insert(
        name,
        obj! {
            "pid" => &data["processId"],
            "process_start_ticks" => &data["processStartTicks"],
            "profile" => &provenance,
        },
    );
    merged.dropped.insert(name, data["droppedEvents"].clone());

    if data.has("overwrittenEvents") {
        merged
            .overwritten
            .insert(name, data["overwrittenEvents"].clone());
    }

    provenance
}
fn export(
    merged: &mut Merged,
    source: Source<'_>,
    inputs: &Inputs<'_>,
    recording: Option<&mut Recording>,
    write: &mut impl FnMut(&Value) -> io::Result<()>,
) -> io::Result<()> {
    let (name, data, capture) = (source.name, source.data, inputs.capture);
    let provenance = producer(merged, name, data);
    if evidence::clock_mismatch(capture, &provenance) {
        return Ok(());
    }

    let compositor = name == "wm.trace.json";
    let exporter = Export {
        name: name.to_owned(),
        analyzer_kinds: inputs.analyzer_kinds,
    };

    let mut gpu_lane: Option<Value> = None;
    let mut history: Box<dyn Iterator<Item = Value> + '_> = Box::new(std::iter::empty());
    let mut parsed: Option<Vec<Value>> = None;

    if let (true, Some(recording)) = (compositor, recording) {
        let pid = &data["processId"];

        if let Some(first) = recording.first_ns() {
            let begin = &provenance["start_ns"];

            let start = if begin.truthy() {
                begin.i().min(first)
            } else {
                first
            };
            let mut profile = provenance.clone();
            profile.set("start_ns", start);

            if let Some(row) = merged.producers.get_mut(name) {
                row.set("profile", profile);
            }
        }

        if !pid.is_null() && recording.is_some() {
            let all = source.all()?;

            recording.count_trace(&all, provenance["end_ns"].as_i64());
            history = Box::new(recording.events(pid.i()));

            parsed = Some(all);
        }
    }

    let events: Box<dyn Iterator<Item = Result<Value, json::ParseError>> + '_> = match parsed {
        Some(all) => Box::new(all.into_iter().map(Ok)),
        None => Box::new(
            source
                .ranges
                .into_iter()
                .map(|range| json::parse_range(source.bytes, range)),
        ),
    };

    for event in history.map(Ok).chain(events) {
        let event = event?;

        if let Some(record) = crate::services::component_record(data, name, &event) {
            merged
                .events
                .analyzer
                .services
                .push((name.to_owned(), record));
        }

        if !(compositor && gpu_clients::gpu_pass(&event)) {
            write(&event)?;
            exporter.bucket(merged, event);
            continue;
        }

        let mut lane = event.clone();
        exporter.bucket(merged, event);
        let event = &mut lane;

        {
            let pid = match &gpu_lane {
                Some(pid) => pid.clone(),
                None => {
                    let pid = event["pid"].clone();
                    write(&obj! {
                        "pid" => &pid,
                        "tid" => GPU_LANE_TID,
                        "name" => "thread_name",
                        "ph" => "M",
                        "args" => obj! { "name" => "Vulkan GPU" },
                    })?;
                    gpu_lane = Some(pid.clone());
                    pid
                }
            };

            event.set("pid", pid);
            event.set("tid", GPU_LANE_TID);
            event.set("cat", "Vulkan");
        }

        write(event)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests;
