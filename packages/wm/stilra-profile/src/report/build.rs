//! The report.py data assembly over the merged trace and the collector manifest write.

use super::{analyzers, atomic, jsonl, markdown, pretty};
use crate::diagnostics::{self, Stage};
use crate::events::{Analyzer, Applied, Events};
use crate::json::{self, Dict, Style, Value};
use crate::{
    analysis, attribution, commit_report, diag_stats, evidence, extras, frame_misses, glance,
    gpu_clients, idle_budget, idle_motion, input_split, memory, memory_components,
    memory_diagnostics, memory_tree, obj, pacing, perf, repaint, resources, trace,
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

/// The report.py data assembly in one place.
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
    let begin = capture["start_mono_ns"].i();
    let end = begin + capture["duration_ns"].i();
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

    let observed = sources["frames"]["status"].s() == "complete";
    let overwritten_wm = overwritten.get("wm.trace.json").map_or(0, Value::i);
    let mut data = Dict::new();
    data.insert("version", 1);
    data.insert("work_costs", work.summary());
    data.insert("session_span", span);
    data.insert("session", session_data.clone());
    data.insert("capture", capture.clone());
    data.insert("coverage", sources.clone());
    data.insert(
        "frame_outcome",
        if observed { "observed" } else { "inconclusive" },
    );
    data.insert(
        "comparison_outputs",
        analysis::frame_metrics(frames, begin, end),
    );
    data.insert("dropped_events", dropped);
    data.insert("overwritten_events", overwritten);
    data.insert(
        "cadence",
        repaint::cadence(
            repaint_events,
            frames,
            &capture,
            &session,
            samples,
            overwritten_wm,
        ),
    );
    data.insert("surface_paths", repaint::surface_paths(repaint_events));
    data.insert(
        "pacing",
        pacing::summarize(events.get("pointer-motion"), frames, &capture),
    );
    data.insert(
        "attribution",
        attribution::summarize_attribution(&events, frames),
    );
    // Guided scenario phases are dropped (S12E); the key stays for report.json readers.
    data.insert("phases", Value::List(Vec::new()));
    data.extend(analysis::summarize_frames(frames, &applied, seconds));
    data.extend(resources::summarize_resources(samples, frames, &ticks));
    data.insert("hot_functions", perf::hot_functions(directory));
    let mut data = Value::Dict(data);
    let inputs = Inputs {
        directory,
        samples,
        capture: &capture,
        session: &session_data,
        events: &events,
        applied: &applied,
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
    applied: &'a Applied,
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
        applied,
        seconds,
    } = *inputs;
    let gpu_state = directory.join("gpu-state.jsonl");

    let clocks = if gpu_state.exists() {
        jsonl(&gpu_state)?
    } else {
        Vec::new()
    };
    let gpu = gpu_clients::summarize(
        events.get("gpu_clients"),
        &data["surfaces"],
        frames,
        &clocks,
        seconds,
    );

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

    data.set("frame_misses", frame_misses::summary(frames));
    data.set("extras", extras::load(directory));
    data.set("idle_budget", idle_budget::summarize(directory, seconds));
    data.set("idle_motion", idle_motion::summarize(events));
    let presented = frames
        .iter()
        .filter(|frame| frame["presented_ns"].truthy())
        .count();
    let commit_rate =
        commit_report::summarize(events, &data["surfaces"], seconds, applied, presented);
    data.set("commit_rate", commit_rate);

    if let Some(dict) = data.as_dict_mut() {
        let rate = dict.get("commit_rate").cloned().unwrap_or_default();

        if let Some(extras_value) = dict.get_mut("extras") {
            extras::annotate_folds(extras_value, &rate);
        }
    }

    data.set(
        "input_split",
        input_split::summarize(directory, samples, capture),
    );
    let mut memory_data = memory::summarize(
        samples,
        events.get("memory"),
        &data["surfaces"],
        &data["idle"]["periods"],
    );
    memory_data.set("idle_budget", memory_tree::load(directory));
    memory_data.set("component_heaps", memory_components::load(directory));
    memory_data.set(
        "phase_diagnostics",
        memory_diagnostics::write(directory, samples, capture)?,
    );
    data.set("memory", memory_data);
    let context =
        diag_stats::Context::new(events.get("diagnosis"), capture, session, samples, frames);
    let mut diagnosis = glance::diagnose(directory, context, data);
    let routes =
        idle_budget::shm_routes::summarize(events.get("shm-route"), events.get("surface-commit"));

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
            .take(12)
            .map(|row| obj! { "kind" => "frame-finding", "args" => row })
            .collect();
        manifest.insert("records", records);
        let mut text = json::dumps(&Value::Dict(manifest), Style::Spaced);
        text.push('\n');
        atomic(directory, "collector.evidence.json", text.as_bytes())?;
    }

    atomic(directory, "report.md", markdown(data).as_bytes())?;

    atomic(directory, "report.json", &pretty(data))
}
