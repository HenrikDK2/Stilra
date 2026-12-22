//! Hidden-workspace resource lifecycle, retaining partial evidence on failure.

mod evidence;
mod input;
mod proof;
mod renderer;
#[cfg(test)]
mod tests;
mod workload;

use super::{Collector, Input, Options, Result, Session, memory, report, scene};
use evidence::Evidence;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub(super) fn run(options: &Options) -> Result<Duration> {
    let mut evidence = Evidence::new(options)?;
    let mut kept = None;
    let result = execute(options, &mut evidence, &mut kept);
    evidence.finish(result.as_ref().err().map(String::as_str))?;
    if let Some(kept) = kept.filter(|path: &PathBuf| path.is_dir()) {
        for name in ["hidden-workspace.json", "hidden-workspace.wm.log"] {
            if let Err(error) = fs::copy(options.out.join(name), kept.join(name)) {
                let error = format!("preserve {name}: {error}");
                evidence.finish(Some(&error))?;
                return combine(result, Err(error));
            }
        }
    }
    result
}

fn execute(
    options: &Options,
    evidence: &mut Evidence,
    kept: &mut Option<PathBuf>,
) -> Result<Duration> {
    if let Some(node) = &options.render_node {
        renderer::validate_node(node)?;
    }
    let mut session = start(options)?;
    let capture = renderer::Capture::start(&mut session, &options.out)?;
    let result = recorded(&mut session, options, evidence, &capture, kept);
    // Closing every owned group also closes every inherited log writer before joining.
    drop(session);
    let node = options.render_node.as_deref();
    let observed = match capture.finish() {
        Ok(text) => renderer::inspect(&text, node),
        Err(error) => {
            let prefix =
                fs::read_to_string(options.out.join("hidden-workspace.wm.log")).unwrap_or_default();
            renderer::inspect(&prefix, node).incomplete(error)
        }
    };
    evidence.renderer = observed.json;
    let verified = evidence
        .save()
        .and_then(|()| observed.error.map_or(Ok(()), Err));
    combine(result, verified)
}

fn start(options: &Options) -> Result<Session> {
    let spec = scene::spec()?;
    let config = format!("panel = off\noutput {{\n scale = {}\n}}\n", options.scale);
    let mut environment = vec![
        ("WM_TEST_STRESS", spec.as_str()),
        ("WM_TEST_ANIMATIONS", "on"),
        ("STILRA_LOG", "info"),
    ];
    if let Some(node) = &options.render_node {
        environment.push((
            "WM_VK_RENDER_NODE",
            node.to_str().ok_or("invalid render node")?,
        ));
    }
    let renderer = if options.render_node.is_some() {
        "vulkan"
    } else {
        "software"
    };
    Session::start(
        &options.bin,
        &["--size", &options.size, "--renderer", renderer],
        &environment,
        Some(&config),
    )
}

fn recorded(
    session: &mut Session,
    options: &Options,
    evidence: &mut Evidence,
    log: &renderer::Capture,
    kept: &mut Option<PathBuf>,
) -> Result<Duration> {
    let observed = log.selection(options.render_node.as_deref())?;
    evidence.renderer = observed.json;
    evidence.save()?;
    if let Some(error) = observed.error {
        return Err(error);
    }
    let scale = options.scale.parse().map_err(|e| format!("--scale: {e}"))?;
    let (mut input, replies) = input::start(session, &options.bin, &options.size, scale)?;
    let started = Collector::start_bounded(
        session,
        &[],
        options.perf,
        Some(options.bin.join("stilra-profile")),
        Duration::from_secs(60),
        &options.out,
    );
    let mut collector = match started {
        Ok(collector) => collector.without_archive(),
        Err(error) => return Err(retained(session, &error)),
    };
    input.memory = Some(memory::Context::new(
        session.wm_pid,
        &session.path,
        &collector.folder,
    ));
    *kept = collector
        .folder
        .file_name()
        .map(|name| options.out.join(name));
    println!(
        "bench-stress hidden-workspace: {} static SHM windows, {} at scale {}",
        options.mix.windows, options.size, options.scale
    );
    let start = Instant::now();
    let mut workload = workload::Workload::new(session, options, evidence, replies);
    let result = workload.run(&mut input).map(|()| start.elapsed());
    let stopped = collector.stop();
    // Preserve completed phase snapshots even when the workload or collector failed.
    let reported = report(&collector.folder, &options.out, &workload.phases, 0, 0);
    let preserved = reported.as_ref().err().map_or(Ok(()), |error| {
        collector
            .preserve_failure(error)
            .map_err(|error| retained(session, &error))
    });
    combine(combine(combine(result, stopped), reported), preserved)
}

fn retained(session: &mut Session, error: &str) -> String {
    format!(
        "{error}; original session files retained at {}",
        session.retain_files().display()
    )
}

fn combine<T>(result: Result<T>, finalization: Result<()>) -> Result<T> {
    match (result, finalization) {
        (result, Ok(())) => result,
        (Ok(_), Err(error)) => Err(error),
        (Err(first), Err(second)) => Err(format!("{first}; {second}")),
    }
}
