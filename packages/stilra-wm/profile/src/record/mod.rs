//! Own sampling, control readiness and export for a single recording.

#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

mod perf;
mod stop;

use crate::diagnostics::{self, Stage};
use crate::gpu_state::{GpuState, INTERVAL_NS};
use crate::host::{self, TICKS, value_error};
use crate::json::{self, Dict, Style, Value};
use crate::proc::{Sampler, cache::Sample};
use crate::session::Session;
use perf::Perf;
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::fd::AsFd;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::time::Duration;
use stilra_sys::event::{Poll, SignalEvent, SignalWatch, wait_readable};
use stop::Stop;

pub const SAMPLE_NS: i64 = 2_000_000_000;
const LISTENER: u64 = 0;
const SIGNALS: u64 = 1;

fn monotonic() -> i64 {
    stilra_sys::time::monotonic_ns() as i64
}

/// Removes a path when dropped (`stack.callback(path.unlink, missing_ok=True)`).
struct Unlink(PathBuf);

impl Drop for Unlink {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_file(&self.0)
            && error.kind() != io::ErrorKind::NotFound
        {
            eprintln!("collector socket cleanup failed: {error}");
        }
    }
}

fn sample(kind: Sample, sampler: &mut Sampler<'_>, output: &mut File) -> io::Result<()> {
    let mut line = json::dumps(&sampler.sample_at(kind)?, Style::Compact);
    line.push('\n');

    output.write_all(line.as_bytes())
}

/// Bracket only the synchronous WM dump, before component dumps and report processing.
pub(crate) fn dump_memory(
    session: &Session,
    pid: i64,
    directory: &Path,
    command: &str,
) -> io::Result<(i64, Value)> {
    let before = crate::proc::memory::checkpoint(pid);
    let replied_pid = session
        .request(&format!("{command} {}", directory.display()), None)
        .map_err(|error| {
            value_error(format!(
                "{error}; capture directory is {}",
                directory.display()
            ))
        })?;
    same_responder(pid, replied_pid)?;
    let after = crate::proc::memory::checkpoint(replied_pid);
    Ok((replied_pid, crate::proc::memory::dump_pair(before, after)))
}

fn same_responder(expected: i64, actual: i64) -> io::Result<()> {
    if expected != actual {
        return Err(io::Error::other(format!(
            "compositor changed from {expected} to {actual} during dump"
        )));
    }
    Ok(())
}
fn gpu_due(previous: Option<i64>, now: i64, present: bool) -> Option<i64> {
    present.then_some(previous.unwrap_or(now))
}
fn next_tick(due: i64, now: i64, interval: i64) -> i64 {
    due + ((now - due) / interval + 1) * interval
}

/// The sampling loop's state (`run()` arguments).
struct Recorder<'a, 'b> {
    sampler: &'a mut Sampler<'b>,
    output: &'a mut File,
    listener: &'a UnixListener,
    directory: &'a Path,
    gpu: GpuState,
    gpu_output: File,
    signals: &'a mut SignalWatch,
}

impl Recorder<'_, '_> {
    /// Sample until a `stop` client or SIGINT/SIGTERM/SIGHUP.
    fn run(&mut self) -> io::Result<(Option<Stop>, Dict)> {
        let begin = monotonic();
        let cpu_begin = stilra_sys::scheduling::process_cpu_ns() as i64;
        sample(Sample::Boundary, self.sampler, self.output)?;
        let mut next_sample = begin + SAMPLE_NS;
        let mut next_gpu = (!self.gpu.targets.is_empty()).then_some(begin);
        let poll = Poll::new()?;
        poll.watch(self.listener.as_fd(), LISTENER)?;
        poll.watch(self.signals.as_fd(), SIGNALS)?;

        println!("{}", self.directory.display());
        io::stdout().flush()?;

        let mut stop_client = None;

        loop {
            let mut now = monotonic();

            if now >= next_sample {
                sample(Sample::Interval, self.sampler, self.output)?;
                self.gpu = GpuState::new(self.sampler.wm_pid());
                next_gpu = gpu_due(next_gpu, now, !self.gpu.targets.is_empty());
                now = monotonic();
                next_sample = next_tick(next_sample, now, SAMPLE_NS);
            }

            if let Some(due) = next_gpu.filter(|due| now >= *due) {
                self.gpu.write(&mut self.gpu_output)?;
                now = monotonic();
                next_gpu = Some(next_tick(due, now, INTERVAL_NS));
            }

            let wake = [Some(next_sample), next_gpu]
                .into_iter()
                .flatten()
                .min()
                .unwrap_or(next_sample);
            // Round up to whole milliseconds so a sub-millisecond wait does not spin.
            let limit =
                Duration::from_nanos(((wake - now).max(0) as u64).div_ceil(1_000_000) * 1_000_000);

            if !wait_readable(poll.as_fd(), limit)? {
                continue;
            }

            match poll.try_wait()? {
                Some(SIGNALS) => {
                    if self.signals.read()? == Some(SignalEvent::Stop) {
                        break;
                    }
                }
                Some(_) => {
                    let (client, _) = self.listener.accept()?;
                    match stop::serve(client, self.directory) {
                        Ok(Some(client)) => {
                            stop_client = Some(client);
                            break;
                        }
                        Ok(None) => {}
                        Err(error) => eprintln!("profile control request failed: {error}"),
                    }
                }
                None => {}
            }
        }

        sample(Sample::Boundary, self.sampler, self.output)?;
        let elapsed = (monotonic() - begin).max(0);
        let cpu_ns = (stilra_sys::scheduling::process_cpu_ns() as i64 - cpu_begin).max(0);
        let mut metadata = Dict::new();
        metadata.insert("start_mono_ns", begin);
        metadata.insert("duration_ns", elapsed);
        metadata.insert("collector_cpu_ns", cpu_ns);
        metadata.insert("collector_cpu_percent", cpu_percent(cpu_ns, elapsed));
        metadata.insert("sample_interval_ns", SAMPLE_NS);
        metadata.insert("clock_ticks", TICKS);

        Ok((stop_client, metadata))
    }
}

fn cpu_percent(cpu_ns: i64, elapsed: i64) -> f64 {
    if elapsed <= 0 {
        return 0.0;
    }
    let pct = (100.0 * cpu_ns.max(0) as f64) / elapsed as f64;
    if pct.is_finite() { pct } else { 0.0 }
}

/// Options of one capture, which records until `stilra-profile stop`.
pub struct Options<'a> {
    pub perf: bool,
    pub workload: Option<&'a str>,
}

fn capture(session: &Session, options: &Options<'_>) -> io::Result<(PathBuf, Option<Stop>)> {
    let _lease = session.acquire()?;
    let listener = stilra_os::private_socket::bind_stream(&session.control)
        .map_err(|error| io::Error::new(error.kind(), host::errno_text(&error)))?;
    let _control = Unlink(session.control.clone());
    let directory = session.capture_path("")?;
    let samples = directory.join("samples.jsonl");
    let mut output = File::create(&samples).map_err(|error| host::os_error(error, &samples))?;
    let mut signals = SignalWatch::shutdown_only()?;

    let cutoff = monotonic();
    let (pid, ownership) = match session.exchange("timed-start", None) {
        Ok(pid) => pid,
        Err(error) => {
            drop(output);
            fs::remove_file(&samples)?;
            fs::remove_dir(&directory)?;
            return Err(error);
        }
    };

    let mut endpoints = session.components();
    let targets: Vec<i64> = std::iter::once(pid)
        .chain(endpoints.keys().copied())
        .collect();
    let mut stacks = Perf::new(&directory, &targets, options.perf, &|command| {
        signals.restore_in_child(command)
    });
    let mut probe = Sampler::new(session, pid);
    let gpu_path = directory.join("gpu-state.jsonl");
    let ran = File::create(&gpu_path)
        .map_err(|error| host::os_error(error, &gpu_path))
        .and_then(|gpu_output| {
            Recorder {
                sampler: &mut probe,
                output: &mut output,
                listener: &listener,
                directory: &directory,
                gpu: GpuState::new(pid),
                gpu_output,
                signals: &mut signals,
            }
            .run()
        });
    let _finalization = diagnostics::stage(Stage::Finalization);
    diagnostics::during(Stage::PerfInterrupt, || stacks.interrupt());
    // Include late arrivals without forgetting components that exited during recording.
    endpoints.extend(session.components());
    let dump = diagnostics::during(Stage::CompositorDump, || {
        let command = if ownership == "active" {
            format!("rolling {cutoff}")
        } else {
            "dump".to_owned()
        };
        dump_memory(session, pid, &directory, &command)
    });
    let stopped = if ownership == "active" {
        Ok(())
    } else {
        session
            .request(&format!("timed-stop {pid} {ownership}"), None)
            .and_then(|actual| same_responder(pid, actual))
    };

    if let Err(error) = &stopped {
        eprintln!("failed to stop timed recording: {error}");
    }

    let (_, dump_memory) = dump?;
    stopped?;
    let (mut stop_client, mut metadata) = ran?;
    diagnostics::during(Stage::PerfClose, || stacks.close());
    drop(output);
    insert_host(&mut metadata, session, pid)?;
    metadata.insert("mode", "timed");

    metadata.insert("deep_perf", options.perf);
    metadata.insert("dump_memory", dump_memory);
    metadata.insert(
        "diagnostics",
        crate::metadata::build_metadata(&probe.sampled_pids),
    );
    metadata.insert(
        "missing_component_dumps",
        missing(diagnostics::during(Stage::ComponentDumps, || {
            session.finish_components(&endpoints, &directory)
        })),
    );
    // The stop client may still be typing; `start --workload` wins over what it sends.
    let described = stop_client.as_mut().and_then(Stop::workload);
    metadata.insert(
        "workload",
        options.workload.map(str::to_owned).or(described),
    );
    crate::files::atomic(
        &directory,
        "capture.json",
        &crate::files::pretty(&Value::Dict(metadata)),
    )?;
    diagnostics::during(Stage::Report, || {
        crate::report::report(&directory, Some(&session.runtime))
    })?;
    drop(signals);

    Ok((directory, stop_client))
}

/// `{str(pid): error}` in PID order.
pub fn missing(errors: std::collections::BTreeMap<i64, String>) -> Value {
    let mut dict = Dict::new();

    for (pid, error) in errors {
        dict.insert(pid.to_string(), error);
    }

    Value::Dict(dict)
}

/// Record the selected desktop session and return the finished profile path.
pub fn record(session: &Session, options: &Options<'_>) -> io::Result<PathBuf> {
    let (directory, stop_client) = capture(session, options)?;

    if let Some(stop) = stop_client {
        stop.reply(&directory);
    }

    Ok(directory)
}

#[cfg(test)]
mod tests;

pub(super) fn insert_host(metadata: &mut Dict, session: &Session, pid: i64) -> io::Result<()> {
    let identity = host::identity()?;
    metadata.extend(
        identity
            .as_dict()
            .into_iter()
            .flat_map(Dict::iter)
            .map(|(key, value)| (key.clone(), value.clone())),
    );
    metadata.insert("wm_pid", pid);
    metadata.insert("wayland_display", session.display.as_str());
    metadata.insert("os_release", host::os_release());
    Ok(())
}
