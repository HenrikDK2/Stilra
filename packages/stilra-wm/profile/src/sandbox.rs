//! `stilra-profile sandbox`: capture a private session between socket readiness and teardown
//! (for bench and fixture drivers).
//!
//! The caller starts it once the compositor socket is up, with the sandbox environment
//! (`WAYLAND_DISPLAY`, `XDG_RUNTIME_DIR`, `WM_PROFILE`). It prints the capture directory, samples
//! until SIGTERM or SIGINT, then asks the compositor and components to dump their rings, writes
//! `capture.json` and runs the report. The caller signals it before compositor teardown and
//! waits for it to exit.

use crate::gpu_state::{GpuState, INTERVAL_NS};
use crate::host::{self, TICKS, value_error};
use crate::json::{self, Dict, Style, Value};
use crate::proc::Sampler;
use crate::record::{SAMPLE_NS, missing};
use crate::session::Session;
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::AsFd;
use std::path::PathBuf;
use std::time::Duration;
use stilra_sys::event::{SignalEvent, SignalWatch, wait_readable};

const USAGE: &str = "usage: stilra-profile sandbox [--pid PID] [--label LABEL]";

fn monotonic() -> i64 {
    stilra_sys::time::monotonic_ns() as i64
}

struct Arguments {
    pid: Option<i64>,
    label: Option<String>,
}

fn arguments(argv: &[String]) -> io::Result<Arguments> {
    let mut parsed = Arguments {
        pid: None,
        label: None,
    };

    let mut rest = argv.iter();

    while let Some(argument) = rest.next() {
        let (name, inline) = match argument.split_once('=') {
            Some((name, value)) => (name, Some(value.to_owned())),
            None => (argument.as_str(), None),
        };

        let mut value = || {
            inline
                .clone()
                .or_else(|| rest.next().cloned())
                .ok_or_else(|| value_error(USAGE))
        };

        match name {
            "--pid" => {
                let text = value()?;
                parsed.pid = Some(
                    text.parse()
                        .map_err(|_| value_error(format!("invalid pid: {text}")))?,
                );
            }
            "--label" => {
                let label = value()?;
                host::validate_name(&label, "label")?;
                parsed.label = Some(label);
            }
            _ => return Err(value_error(USAGE)),
        }
    }

    Ok(parsed)
}

fn sample(sampler: &mut Sampler<'_>, output: &mut File) -> io::Result<()> {
    let mut line = json::dumps(&sampler.sample()?, Style::Compact);
    line.push('\n');

    output.write_all(line.as_bytes())
}

/// Run `stilra-profile sandbox ARGS`; prints the capture directory first, returns it at the end.
pub fn run(argv: &[String]) -> io::Result<PathBuf> {
    let arguments = arguments(argv)?;
    let session = Session::new()?;
    let root = std::env::var_os("WM_PROFILE")
        .ok_or_else(|| value_error("WM_PROFILE must name the profile directory"))?;
    let pid = match arguments.pid {
        Some(pid) => pid,
        None => session.request("status", None)?,
    };

    let prefix = format!(
        "{}-",
        arguments.label.as_deref().unwrap_or(&session.display)
    );
    let directory = host::mkdtemp(&prefix, &PathBuf::from(root))?;
    let mut signals = SignalWatch::shutdown_only()?;
    let mut sampler = Sampler::new(&session, pid);
    let started = monotonic();
    let cpu_at_start = stilra_sys::scheduling::process_cpu_ns() as i64;
    let samples_path = directory.join("samples.jsonl");
    let gpu_path = directory.join("gpu-state.jsonl");
    let mut output =
        File::create(&samples_path).map_err(|error| host::os_error(error, &samples_path))?;
    let mut gpu_output =
        File::create(&gpu_path).map_err(|error| host::os_error(error, &gpu_path))?;
    let gpu = GpuState::new(pid);
    println!("{}", directory.display());
    io::stdout().flush()?;
    let (mut next_sample, mut next_gpu) = (started, started);

    loop {
        let now = monotonic();

        if now >= next_sample {
            sample(&mut sampler, &mut output)?;
            next_sample += ((now - next_sample) / SAMPLE_NS + 1) * SAMPLE_NS;
        }

        if !gpu.targets.is_empty() && now >= next_gpu {
            gpu.write(&mut gpu_output)?;
            next_gpu += ((now - next_gpu) / INTERVAL_NS + 1) * INTERVAL_NS;
        }

        let wake = if gpu.targets.is_empty() {
            next_sample
        } else {
            next_sample.min(next_gpu)
        };
        let limit = Duration::from_nanos(
            ((wake - monotonic()).max(0) as u64).div_ceil(1_000_000) * 1_000_000,
        );

        if wait_readable(signals.as_fd(), limit)? && signals.read()? == Some(SignalEvent::Stop) {
            break;
        }
    }

    sample(&mut sampler, &mut output)?;
    drop((output, gpu_output));
    let cpu_ns = stilra_sys::scheduling::process_cpu_ns() as i64 - cpu_at_start;
    let elapsed = monotonic() - started;
    let endpoints = session.components();
    let (_, dump_memory) = crate::record::dump_memory(&session, pid, &directory, "dump")?;
    let mut metadata = Dict::new();

    if let Value::Dict(identity) = host::identity()? {
        metadata.extend(identity);
    }

    metadata.insert("wm_pid", pid);
    metadata.insert("wayland_display", session.display.as_str());
    metadata.insert("os_release", host::os_release());
    metadata.insert("duration_ns", elapsed);
    metadata.insert("start_mono_ns", started);
    metadata.insert("mode", "sandbox");
    metadata.insert("deep_perf", false);
    metadata.insert("dump_memory", dump_memory);
    metadata.insert("collector_cpu_ns", cpu_ns);
    metadata.insert(
        "collector_cpu_percent",
        (100 * cpu_ns) as f64 / elapsed as f64,
    );
    metadata.insert("clock_ticks", TICKS);
    metadata.insert("sample_interval_ns", SAMPLE_NS);
    metadata.insert(
        "diagnostics",
        crate::metadata::build_metadata(&sampler.sampled_pids),
    );
    metadata.insert(
        "missing_component_dumps",
        missing(session.finish_components(&endpoints, &directory)),
    );
    crate::files::atomic(
        &directory,
        "capture.json",
        &crate::files::pretty(&Value::Dict(metadata)),
    )?;
    crate::report::report(&directory, Some(&session.runtime))?;
    drop(signals);

    Ok(directory)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn label_rejects_path_traversal() {
        for bad in ["", ".", "..", "../escape", "a/b", "ok..bad", "a\0b"] {
            assert!(
                arguments(&["--label".into(), bad.into()]).is_err(),
                "label {bad:?} must be rejected"
            );
        }

        let parsed = arguments(&["--label".into(), "bench-1".into()]).unwrap();
        assert_eq!(parsed.label.as_deref(), Some("bench-1"));
    }
}
