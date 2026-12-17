//! `session-cache references`: bounded `nix why-depends` fragments for the runtime closure.
//! Incomplete diagnostics are a warning, never a proof.

use super::cache::base_name;
use super::json_out::{num, obj, set, text};
use crate::common::Result;
use crate::common::json::Json;
use std::io::Read;
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const REFERENCE_BYTES: usize = 262_144;
const REFERENCE_SECONDS: f64 = 30.0;

fn pump(mut stream: impl Read + Send + 'static, name: bool, sender: mpsc::Sender<(bool, Vec<u8>)>) {
    std::thread::spawn(move || {
        let mut buffer = vec![0u8; 65536];
        while let Ok(count) = stream.read(&mut buffer) {
            if count == 0 || sender.send((name, buffer[..count].to_vec())).is_err() {
                break;
            }
        }
    });
}

fn exit_code(child: &mut Child) -> Option<i32> {
    let status = child.wait().ok()?;
    status
        .code()
        .or_else(|| status.signal().map(|signal| -signal))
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
    let spawned = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    match spawned {
        Err(failure) => error = Some(failure.to_string()),
        Ok(mut child) => {
            let (sender, receiver) = mpsc::channel();
            pump(child.stdout.take().expect("piped"), false, sender.clone());
            pump(child.stderr.take().expect("piped"), true, sender);
            let mut timed_out = false;
            loop {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    timed_out = true;
                    break;
                }
                match receiver.recv_timeout(remaining) {
                    Ok((is_error, chunk)) => {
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
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
            if timed_out {
                status = "timeout";
            } else if !truncated {
                while matches!(child.try_wait(), Ok(None)) && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(5));
                }
                match child.try_wait() {
                    Ok(Some(done)) => status = if done.success() { "complete" } else { "failed" },
                    _ => status = "timeout",
                }
            }
            if matches!(child.try_wait(), Ok(None)) {
                let _ = child.kill();
            }
            code = exit_code(&mut child);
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
