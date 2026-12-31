//! The data assembly over the merged trace and the collector manifest write.

use super::{analyzers, markdown};
use crate::diagnostics::{self, Stage};
use crate::events::{Analyzer, Events};
use crate::files::{atomic, jsonl, pretty};
use crate::json::{self, Dict, Style, Value};
use crate::{
    addr2line, analysis, diag_stats, evidence, extras, gauges, glance, gpu_clients, idle_budget,
    idle_motion, memory, memory_components, memory_diagnostics, memory_tree, obj, repaint,
    resources, trace,
};

use std::io;
use std::path::Path;

/// What [`report`] gathered before the analyzers run.
pub(super) struct Parts {
    pub(super) capture: Value,
    pub(super) session: Value,
    pub(super) sources: Value,
    pub(super) span: Value,
    pub(super) merged: trace::Merged,
}

/// The data assembly in one place.
pub(super) fn build(
    directory: &Path,
    samples: &[Value],
    frames: &mut [Value],
    parts: Parts,
) -> io::Result<Value> {
    let _build = diagnostics::stage(Stage::ReportBuild);
    let Parts {
        capture,
        session,
        sources,
        span,
        merged,
    } = parts;
    let trace::Merged {
        work,
        dropped,
        overwritten,
        applied,
        events,
        ..
    } = merged;
    let seconds = capture["duration_ns"].f() / 1e9;
    let ticks = capture["clock_ticks"].clone();
    let repaint_events = events.get("repaint");
    repaint::evidence(repaint_events, frames);
    let mut session_data = obj! {
        "wayland_display" => &capture["wayland_display"],
        "os_release" => &capture["os_release"],
    };

    for (key, value) in capture["diagnostics"].entries().chain(session.entries()) {
        session_data.set(key.clone(), value.clone());
    }

    let mut data = Dict::new();
    data.insert("version", 1);
    data.insert("work_costs", work.summary());
    data.insert("session_span", span);
    data.insert("session", session_data.clone());
    data.insert("capture", capture.clone());
    data.insert("coverage", sources.clone());
    data.insert("dropped_events", dropped);
    data.insert("overwritten_events", overwritten);
    let (findings, surfaces) = analysis::summarize_frames(frames, &applied);
    data.insert("findings", findings);
    let partial = sources["frames"]["status"].s() == "partial";
    data.extend(resources::summarize_resources(
        samples, frames, &ticks, partial,
    ));
    let mut data = Value::Dict(data);
    let inputs = Inputs {
        directory,
        samples,
        capture: &capture,
        session: &session_data,
        events: &events,
        surfaces: &surfaces,
        seconds,
    };

    diagnostics::during(Stage::ReportSections, || {
        sections(&inputs, frames, &mut data)
    })?;

    run_analyzers(
        directory,
        &events.analyzer,
        &capture,
        &session_data,
        &sources,
        frames,
    )?;

    data.set("evidence", evidence::sidecars(directory, &capture));
    diagnostics::during(Stage::ReportPublish, || {
        finish(directory, &capture, &sources, &data)
    })?;
    Ok(data)
}

fn run_analyzers(
    directory: &Path,
    events: &Analyzer,
    capture: &Value,
    session: &Value,
    sources: &Value,
    frames: &[Value],
) -> io::Result<()> {
    let _scope = diagnostics::stage(Stage::ReportAnalyzers);
    for (_, analyze) in analyzers() {
        analyze(directory, events, capture, session, sources, frames)?;
    }
    Ok(())
}

/// What the late report sections read besides the frames.
struct Inputs<'a> {
    directory: &'a Path,
    samples: &'a [Value],
    capture: &'a Value,
    session: &'a Value,
    events: &'a Events,
    surfaces: &'a Value,
    seconds: f64,
}

/// GPU clients, frame misses, extras, idle, commit rate, input split, memory and diagnosis.
fn sections(inputs: &Inputs, frames: &[Value], data: &mut Value) -> io::Result<()> {
    let Inputs {
        directory,
        samples,
        capture,
        session,
        events,
        surfaces,
        seconds,
    } = *inputs;
    let gpu_state = directory.join("gpu-state.jsonl");

    let clocks = if gpu_state.exists() {
        jsonl(&gpu_state)?
    } else {
        Vec::new()
    };
    let gpu = gpu_clients::summarize(events.get("gpu_clients"), surfaces, frames, &clocks);

    if let Some(dict) = data.as_dict_mut() {
        dict.extend(gpu);
    }

    let clock_findings = gpu_clients::clock_findings(&data["gpu_clocks"], &clocks);

    if let Some(findings) = data
        .as_dict_mut()
        .and_then(|dict| dict.get_mut("findings"))
        .and_then(Value::as_list_mut)
    {
        findings.extend(clock_findings);
    }

    data.set("extras", extras::load(directory));
    // One lookup of all names: each run of addr2line takes seconds.
    let mut requests = addr2line::Requests::default();
    let dumps = idle_budget::Dumps::load(directory, &mut requests);
    let snapshot = memory_tree::Snapshot::load(directory, &mut requests);
    let components = memory_components::load(directory, &mut requests);
    let answers = requests.answer();
    data.set(
        "idle_budget",
        dumps.map_or(Value::Null, |dumps| dumps.summarize(seconds, &answers)),
    );
    data.set("idle_motion", idle_motion::summarize(events, capture));
    data.set(
        "gauges",
        gauges::summarize(
            samples,
            &capture["clock_ticks"],
            frames,
            &data["idle"],
            &data["idle_budget"],
        ),
    );
    let mut memory_data = memory::summarize(
        samples,
        events.get("memory"),
        surfaces,
        &data["idle"]["periods"],
    );
    memory_data.set(
        "idle_budget",
        snapshot.map_or(Value::Null, |snapshot| snapshot.tree(&answers)),
    );
    memory_data.set(
        "component_heaps",
        memory_components::summarize(components, &answers),
    );
    memory_data.set(
        "phase_diagnostics",
        memory_diagnostics::write(directory, samples, capture)?,
    );
    add_phase_vram(data, &memory_data);
    data.set("memory", memory_data);
    let context =
        diag_stats::Context::new(events.get("diagnosis"), capture, session, samples, frames);
    let mut diagnosis = glance::diagnose(directory, context, data);
    let routes = idle_budget::shm_routes::summarize(
        events.get("shm-route"),
        events.get("surface-commit"),
        data["work_costs"]["commit_copies"].items(),
    );

    if let Some(findings) = diagnosis
        .as_dict_mut()
        .and_then(|dict| dict.get_mut("findings"))
    {
        idle_budget::attribute_findings(findings, &data["idle_budget"], &routes);
    }

    data.set("shm_routes", routes);

    data.set("diagnosis", diagnosis);

    Ok(())
}

fn finish(directory: &Path, capture: &Value, sources: &Value, data: &Value) -> io::Result<()> {
    if capture["boot_id"].truthy() {
        let mut manifest = Dict::new();

        for key in ["schema_version", "capture_id", "boot_id", "clock_domain"] {
            manifest.insert(key, capture[key].clone());
        }

        manifest.insert("source", "collector");
        manifest.insert("coverage", sources.clone());
        let records: Vec<Value> = data["findings"]
            .items()
            .iter()
            .map(|row| obj! { "kind" => "frame-finding", "args" => row })
            .collect();
        manifest.insert("records", records);
        let mut text = json::dumps(&Value::Dict(manifest), Style::Spaced);
        text.push('\n');
        atomic(directory, "collector.evidence.json", text.as_bytes())?;
    }

    atomic(directory, "report.md", markdown(data).as_bytes())?;

    if capture["workload"].truthy() {
        let text = format!("workload: {}\n", crate::py::str_of(&capture["workload"]));
        atomic(directory, "report.txt", text.as_bytes())?;
    }

    let names = [directory.display().to_string()];
    atomic(
        directory,
        "scores.json",
        crate::scores::table(&[data], &names).as_bytes(),
    )?;

    atomic(directory, "report.json", &pretty(data))
}

fn add_phase_vram(data: &mut Value, memory_data: &Value) {
    let phases: Vec<_> = memory_data["phase_diagnostics"]["phases"]["rows"]
        .items()
        .iter()
        .filter(|row| row["status"].s() == "observed")
        .map(|row| row["sampled_vram"].clone())
        .collect();
    if !phases.is_empty()
        && let Some(vram) = data
            .as_dict_mut()
            .and_then(|d| d.get_mut("extras"))
            .and_then(Value::as_dict_mut)
            .and_then(|d| d.get_mut("profiler"))
            .and_then(Value::as_dict_mut)
            .and_then(|d| d.get_mut("vram"))
        && vram.as_dict().is_some()
    {
        vram.set("phases", phases);
    }
}
