//! Combine Chrome Trace Event exports on CLOCK_MONOTONIC into `trace.json` and bucket the
//! compositor events the analyzers read.

use crate::events::{Applied, Events};
use crate::json::{self, Dict, Style, Value};
use crate::session_segments::Recording;
use crate::trace_counters::{counters, thread_counters};
use crate::{diag_stats, evidence, flows, gpu_clients, obj, repaint};
use std::collections::HashSet;
use std::fs;
use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::rc::Rc;

/// Compositor event names with their own bucket.
const NAMED: [&str; 13] = [
    "key-dispatch",
    "key-delivery-surface",
    "client-commit",
    "surface-commit",
    "event-handler",
    "capture-frame",
    "profile-marker",
    "pointer-motion",
    "motion-cpu",
    "compose-damage",
    "cursor-path",
    "cursor-refused",
    "shm-route",
];
const FLOW: [&str; 3] = ["surface-applied", "surface-superseded", "output-frame"];
const GPU_LANE_TID: i64 = 2147483647;

fn repaint_event(name: &str) -> bool {
    repaint::WORK.iter().any(|(work, _)| *work == name)
        || matches!(name, "repaint-wait" | "surface-applied" | "surface-buffer")
}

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

/// Python `round(event["ts"] * 1000)`.
pub fn stamp(event: &Value) -> i64 {
    crate::py::round0(event["ts"].f() * 1000.0)
}

fn first_ns(events: &[Value]) -> Option<i64> {
    events
        .iter()
        .filter(|event| event.has("ts"))
        .map(stamp)
        .min()
}

struct Export<'a> {
    name: String,
    analyzer_kinds: &'a HashSet<&'a str>,
}

impl Export<'_> {
    /// File `event` into its buckets; moves it into the last one (clones only for extra buckets).
    fn bucket(&self, merged: &mut Merged, event: Value) {
        let name = event["name"].s().to_owned();
        let compositor = self.name == "wm.trace.json";
        merged.work.observe(compositor, &name, &event);
        let analyzer = compositor && self.analyzer_kinds.contains(name.as_str());
        let mut targets: Vec<&str> = Vec::new();

        if event["ph"].s() == "C" && name.starts_with("memory:") {
            targets.push("memory");
        }

        if compositor {
            if diag_stats::is_kind(&name) && event["ph"].s() != "M" {
                targets.push("diagnosis");
            }

            if repaint_event(&name) {
                targets.push("repaint");
            }

            if NAMED.contains(&name.as_str()) {
                targets.push(&name);
            }

            if FLOW.contains(&name.as_str()) {
                targets.push("flow");
            }

            if name == "surface-applied" {
                let args = &event["args"];

                if let (Value::Int(surface), Value::Int(commit)) = (&args["arg0"], &args["arg1"]) {
                    merged.applied.add(*surface, *commit);
                }
            }

            if gpu_clients::observed(&event) {
                targets.push("gpu_clients");
            }
        }

        if targets.is_empty() && !analyzer {
            return;
        }

        // One shared event per trace record, like the Python dict in several buckets.
        let event = Rc::new(event);

        if analyzer {
            merged.events.analyzer.push(&name, Rc::clone(&event));
        }

        for target in targets {
            merged.events.push(target, Rc::clone(&event));
        }
    }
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
    target: &Path,
    inputs: &Inputs<'_>,
    mut recording: Option<&mut Recording>,
) -> io::Result<Merged> {
    let mut paths: Vec<_> = fs::read_dir(directory)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".trace.json"))
        })
        .collect();
    paths.sort();
    let mut stream = BufWriter::with_capacity(1 << 20, fs::File::create(target)?);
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
        let bytes = fs::read(path)?;
        let (data, ranges) = json::parse_split(&bytes, "traceEvents")?;
        let source = Source {
            name: &name,
            data: &data,
            bytes: &bytes,
            ranges: ranges.unwrap_or_default(),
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
    drop(write);
    stream.write_all(b"]}")?;
    stream
        .into_inner()
        .map_err(io::IntoInnerError::into_error)?
        .sync_data()
        .ok();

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

fn export(
    merged: &mut Merged,
    source: Source<'_>,
    inputs: &Inputs<'_>,
    recording: Option<&mut Recording>,
    write: &mut impl FnMut(&Value) -> io::Result<()>,
) -> io::Result<()> {
    let (name, data, capture) = (source.name, source.data, inputs.capture);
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

            if let Some(stamp) = first_ns(&all) {
                recording.count_trace(&all);
                history = recording.events(pid.i(), stamp);
            }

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

#[test]
fn distinguishes_draws_from_visits_and_preserves_legacy_unknowns() {
    let kinds = HashSet::new();
    let exporter = Export {
        name: "wm.trace.json".into(),
        analyzer_kinds: &kinds,
    };
    let mut merged = Merged::default();
    for (pixels, flags, shader) in [(0, 0, 0), (0, 0, 1), (64, 3, 2), (64, 1, 2)] {
        exporter.bucket(
            &mut merged,
            obj! {
                "name" => "surface-scene", "ph" => "X", "dur" => 1,
                "args" => obj! {"arg0" => 1, "arg1" => pixels, "arg2" => flags, "arg3" => shader}
            },
        );
    }
    let report = merged.work.summary();
    let rows = report["scene"].items();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows.iter().map(|r| r["total"].i()).sum::<i64>(), 128);
    assert!(rows.iter().any(|r| r["path"].s() == "BLIT declared opaque"));
    assert!(rows.iter().any(|r| r["path"].s() == "BLIT unknown alpha"));
    assert!(report["capture"].is_null());
}
