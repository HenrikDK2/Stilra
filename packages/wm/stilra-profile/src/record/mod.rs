//! Own sampling, control readiness and export for a single recording (record.py).

mod perf;

use crate::diagnostics::{self, Stage};
use crate::gpu_state::{GpuState, INTERVAL_NS};
use crate::host::{self, TICKS, value_error};
use crate::json::{self, Dict, Style, Value};
use crate::proc::Sampler;
use crate::session::Session;
use perf::Perf;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::fd::AsFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;
use stilra_sys::event::{Poll, SignalEvent, SignalWatch, wait_readable};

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
        let _ = fs::remove_file(&self.0);
    }
}

fn sample(sampler: &mut Sampler<'_>, output: &mut File) -> io::Result<()> {
    let mut line = json::dumps(&sampler.sample()?, Style::Compact);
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
    let after = crate::proc::memory::checkpoint(replied_pid);
    Ok((replied_pid, crate::proc::memory::dump_pair(before, after)))
}

/// The sampling loop's state (`run()` arguments).
struct Recorder<'a, 'b> {
    sampler: &'a mut Sampler<'b>,
    output: &'a mut File,
    listener: &'a UnixListener,
    directory: &'a Path,
    deadline: Option<i64>,
    gpu: GpuState,
    gpu_output: File,
    signals: &'a mut SignalWatch,
}

impl Recorder<'_, '_> {
    /// Serve one control client; returns it when it asked to stop.
    fn serve(&self, mut client: UnixStream) -> Option<UnixStream> {
        let _ = client.set_read_timeout(Some(Duration::from_secs(1)));
        let _ = client.set_write_timeout(Some(Duration::from_secs(1)));
        let mut command = [0; 32];
        let length = client.read(&mut command).ok()?;

        if &command[..length] == b"stop" {
            return Some(client);
        }

        let mut reply = self.directory.as_os_str().as_encoded_bytes().to_vec();
        reply.push(b'\n');
        let _ = client.write_all(&reply);

        None
    }

    /// Sample until the deadline, a `stop` client or SIGINT/SIGTERM/SIGHUP.
    fn run(&mut self, ready: bool) -> io::Result<(Option<UnixStream>, Dict)> {
        let begin = monotonic();
        let cpu_begin = stilra_sys::scheduling::process_cpu_ns() as i64;
        sample(self.sampler, self.output)?;
        let mut next_sample = begin + SAMPLE_NS;
        let mut next_gpu = (!self.gpu.targets.is_empty()).then_some(begin);
        let poll = Poll::new()?;
        poll.watch(self.listener.as_fd(), LISTENER)?;
        poll.watch(self.signals.as_fd(), SIGNALS)?;

        if ready {
            println!("{}", self.directory.display());
            io::stdout().flush()?;
        }

        let mut stop_client = None;

        loop {
            let now = monotonic();

            if self.deadline.is_some_and(|deadline| now >= deadline) {
                break;
            }

            if now >= next_sample {
                sample(self.sampler, self.output)?;
                next_sample += ((now - next_sample) / SAMPLE_NS + 1) * SAMPLE_NS;
                continue;
            }

            if let Some(due) = next_gpu.filter(|due| now >= *due) {
                self.gpu.write(&mut self.gpu_output)?;
                next_gpu = Some(due + ((now - due) / INTERVAL_NS + 1) * INTERVAL_NS);
            }

            let wake = [Some(next_sample), next_gpu, self.deadline]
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
                    if let Ok((client, _)) = self.listener.accept()
                        && let Some(client) = self.serve(client)
                    {
                        stop_client = Some(client);
                        break;
                    }
                }
                None => {}
            }
        }

        sample(self.sampler, self.output)?;
        let elapsed = monotonic() - begin;
        let cpu_ns = stilra_sys::scheduling::process_cpu_ns() as i64 - cpu_begin;
        let mut metadata = Dict::new();
        metadata.insert("start_mono_ns", begin);
        metadata.insert("duration_ns", elapsed);
        metadata.insert("collector_cpu_ns", cpu_ns);
        metadata.insert(
            "collector_cpu_percent",
            (100 * cpu_ns) as f64 / elapsed as f64,
        );
        metadata.insert("sample_interval_ns", SAMPLE_NS);
        metadata.insert("clock_ticks", TICKS);

        Ok((stop_client, metadata))
    }
}

/// Options of one timed or on-demand capture.
pub struct Options<'a> {
    /// Seconds; `None` records until `stilra-profile stop`.
    pub duration: Option<f64>,
    /// Print the capture directory once the control socket accepts commands.
    pub ready: bool,
    pub perf: bool,
    pub workload: Option<&'a str>,
}

fn capture(session: &Session, options: &Options<'_>) -> io::Result<(PathBuf, Option<UnixStream>)> {
    let _lease = session.acquire()?;
    let listener = stilra_os::private_socket::bind_stream(&session.control)
        .map_err(|error| io::Error::new(error.kind(), host::errno_text(&error)))?;
    let _control = Unlink(session.control.clone());
    let directory = session.capture_path("")?;
    let samples = directory.join("samples.jsonl");
    let mut output = File::create(&samples).map_err(|error| host::os_error(error, &samples))?;
    let mut signals = SignalWatch::shutdown_only()?;

    let pid = match session.request("start", None) {
        Ok(pid) => pid,
        Err(error) => {
            drop(output);
            fs::remove_file(&samples)?;
            fs::remove_dir(&directory)?;
            return Err(error);
        }
    };

    let targets: Vec<i64> = std::iter::once(pid)
        .chain(session.components().into_keys())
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
                deadline: options
                    .duration
                    .map(|seconds| monotonic() + (seconds * 1e9) as i64),
                gpu: GpuState::new(pid),
                gpu_output,
                signals: &mut signals,
            }
            .run(options.ready)
        });
    let _finalization = diagnostics::stage(Stage::Finalization);
    diagnostics::during(Stage::PerfInterrupt, || stacks.interrupt());
    let endpoints = session.components();

    let (_, dump_memory) = diagnostics::during(Stage::CompositorDump, || {
        dump_memory(session, pid, &directory, "dump")
    })?;

    let (stop_client, mut metadata) = ran?;
    diagnostics::during(Stage::PerfClose, || stacks.close());
    drop(output);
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
    metadata.insert("mode", "timed");
    metadata.insert("deep_perf", options.perf);
    metadata.insert("dump_memory", dump_memory);
    metadata.insert("workload", options.workload);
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
    fs::write(
        directory.join("capture.json"),
        crate::report::pretty(&Value::Dict(metadata)),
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

    if let Some(mut client) = stop_client {
        let mut reply = directory.as_os_str().as_encoded_bytes().to_vec();
        reply.push(b'\n');
        let _ = client.write_all(&reply);
    }

    Ok(directory)
}
