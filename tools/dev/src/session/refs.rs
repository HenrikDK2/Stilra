//! `session-cache references`: bounded `nix why-depends` fragments for the runtime closure.
//! Incomplete diagnostics are a warning, never a proof.

use super::cache::base_name;
use super::json_out::{num, obj, set, text};
use crate::common::Result;
use crate::common::json::Json;
use std::io::{self, Read};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const REFERENCE_BYTES: usize = 262_144;
const REFERENCE_SECONDS: f64 = 30.0;

type Fragment = io::Result<(bool, Vec<u8>)>;

fn read_until(stream: &mut UnixStream, buffer: &mut [u8], deadline: Instant) -> io::Result<usize> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(io::ErrorKind::TimedOut.into());
    }

    stream.set_read_timeout(Some(remaining))?;
    stream.read(buffer)
}

fn pump(
    mut stream: UnixStream,
    name: bool,
    sender: mpsc::SyncSender<Fragment>,
    deadline: Instant,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut buffer = [0; 8192];
        loop {
            let item = match read_until(&mut stream, &mut buffer, deadline) {
                Ok(0) => break,
                Ok(count) => Ok((name, buffer[..count].to_vec())),
                Err(error) => {
                    let _ = sender.send(Err(error));
                    break;
                }
            };

            if sender.send(item).is_err() {
                break;
            }
        }
    })
}

fn capture(command: &mut Command) -> io::Result<(Child, [UnixStream; 2])> {
    let (out, stdout) = UnixStream::pair()?;
    let (err, stderr) = UnixStream::pair()?;
    let child = command
        .process_group(0)
        .stdout(Stdio::from(OwnedFd::from(stdout)))
        .stderr(Stdio::from(OwnedFd::from(stderr)))
        .spawn()?;
    Ok((child, [out, err]))
}

fn exit_code(status: ExitStatus) -> Option<i32> {
    status
        .code()
        .or_else(|| status.signal().map(|signal| -signal))
}

fn wait_until(child: &mut Child, deadline: Instant) -> io::Result<Option<ExitStatus>> {
    loop {
        if let Some(done) = child.try_wait()? {
            return Ok(Some(done));
        }

        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok(None);
        }

        std::thread::sleep(remaining.min(Duration::from_millis(5)));
    }
}

fn stop_group(child: &mut Child) -> io::Result<()> {
    let stop = Command::new("kill")
        .args(["-KILL", "--", &format!("-{}", child.id())])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if stop.is_ok_and(|status| status.success()) {
        return Ok(());
    }
    child.kill()
}

fn reap(mut child: Child, deadline: Instant, error: &mut Option<String>) -> Option<i32> {
    match wait_until(&mut child, deadline) {
        Ok(Some(done)) => exit_code(done),
        Ok(None) => {
            // A process blocked in the kernel can outlive a delivered kill signal.
            // Keep reaping it without blocking the reference report.
            error.get_or_insert_with(|| format!("process {} is still being reaped", child.id()));
            std::thread::spawn(move || {
                if let Err(failure) = child.wait() {
                    eprintln!("reference process {}: {failure}", child.id());
                }
            });
            None
        }
        Err(failure) => {
            error.get_or_insert(failure.to_string());
            None
        }
    }
}

/// Run with a time and output budget; the record says how it ended.
pub fn reference_output(
    program: &str,
    args: &[&str],
    timeout: f64,
    maximum: usize,
) -> Vec<(String, Json)> {
    let deadline = Instant::now() + Duration::from_secs_f64(timeout);
    let mut streams = [Vec::new(), Vec::new()];
    let mut status = "incomplete";
    let mut truncated = false;
    let mut total = 0usize;
    let mut code = None;
    let mut error = None;
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null());
    match capture(&mut command) {
        Err(failure) => error = Some(failure.to_string()),
        Ok((mut child, [out, err])) => {
            drop(command);
            let (sender, receiver) = mpsc::sync_channel(2);
            let readers = [
                pump(out, false, sender.clone(), deadline),
                pump(err, true, sender, deadline),
            ];
            let mut timed_out = false;
            loop {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    timed_out = true;
                    break;
                }
                match receiver.recv_timeout(remaining) {
                    Ok(Ok((is_error, chunk))) => {
                        let kept = chunk.len().min(maximum - total);
                        streams[usize::from(is_error)].extend_from_slice(&chunk[..kept]);
                        total += kept;
                        if kept != chunk.len() {
                            status = "output-truncated";
                            truncated = true;
                            break;
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        timed_out = true;
                        break;
                    }
                    Ok(Err(failure)) => {
                        if matches!(
                            failure.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                        ) {
                            timed_out = true;
                        } else {
                            error = Some(failure.to_string());
                        }

                        break;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }

            drop(receiver);
            if timed_out {
                status = "timeout";
            } else if !truncated && error.is_none() {
                match wait_until(&mut child, deadline) {
                    Ok(Some(done)) => status = if done.success() { "complete" } else { "failed" },
                    Ok(None) => status = "timeout",
                    Err(failure) => error = Some(failure.to_string()),
                }
            }

            if !matches!(status, "complete" | "failed")
                && let Err(failure) = stop_group(&mut child)
            {
                error.get_or_insert(failure.to_string());
            }

            for reader in readers {
                if reader.join().is_err() {
                    status = "incomplete";
                    error.get_or_insert("reference reader panicked".into());
                }
            }

            code = reap(child, deadline, &mut error);
        }
    }
    let mut record = vec![
        ("status".to_string(), text(status)),
        ("output_truncated".to_string(), Json::Bool(truncated)),
    ];
    if let Some(code) = code {
        record.push(("exit_code".into(), num(f64::from(code))));
    }
    if let Some(error) = error {
        record.push(("error".into(), text(&error)));
    }
    for (name, data) in ["stdout", "stderr"].iter().zip(&streams) {
        record.push(((*name).into(), text(&String::from_utf8_lossy(data))));
    }
    record.push(("output_bytes".into(), num(total as f64)));
    record
}

fn field(record: &[(String, Json)], key: &str) -> Json {
    record
        .iter()
        .find(|(k, _)| k == key)
        .map_or(Json::Null, |(_, v)| v.clone())
}

pub fn references(report: &mut Json) -> Result<()> {
    let Json::Obj(closure) = report.get("driver_closure") else {
        return Err("session-cache.json has no driver_closure".into());
    };
    let driver = report
        .get("driver_output")
        .as_str()
        .ok_or("session-cache.json has no driver_output")?
        .to_string();
    let mut targets: Vec<String> = closure
        .iter()
        .map(|(path, _)| base_name(path))
        .filter(|name| {
            name.split_once('-')
                .map_or(*name, |(_, rest)| rest)
                .starts_with("rust-minimal-")
        })
        .map(|name| format!("/nix/store/{name}"))
        .collect();
    targets.sort_unstable();
    let started = Instant::now();
    let mut records = Vec::new();
    let mut remaining_bytes = REFERENCE_BYTES;
    for target in &targets {
        let remaining = REFERENCE_SECONDS - started.elapsed().as_secs_f64();
        let mut record = vec![
            ("target".to_string(), text(target)),
            ("status".to_string(), text("budget-exhausted")),
        ];
        if remaining > 0.0 && remaining_bytes > 0 {
            let args = [
                "why-depends",
                "--offline",
                "--all",
                "--precise",
                &driver,
                target,
            ];
            let outcome = reference_output("nix", &args, remaining, remaining_bytes);
            remaining_bytes -= field(&outcome, "output_bytes").as_f64().unwrap_or(0.0) as usize;
            for (key, value) in outcome {
                match record.iter_mut().find(|(k, _)| *k == key) {
                    Some(slot) => slot.1 = value,
                    None => record.push((key, value)),
                }
            }
        }
        records.push(Json::Obj(record));
    }
    let complete = !records.is_empty()
        && records
            .iter()
            .all(|row| row.get("status").as_str() == Some("complete"));
    set(
        report,
        "runtime_reference_diagnostics",
        obj(vec![
            ("budget_seconds", num(REFERENCE_SECONDS)),
            ("output_limit_bytes", num(REFERENCE_BYTES as f64)),
            (
                "output_bytes",
                num((REFERENCE_BYTES - remaining_bytes) as f64),
            ),
            ("seconds", num(started.elapsed().as_secs_f64())),
            ("records", Json::Arr(records)),
            ("complete", Json::Bool(complete)),
        ]),
    );
    if !complete {
        println!("::warning::Session runtime-reference diagnostics are incomplete");
    }
    Ok(())
}
