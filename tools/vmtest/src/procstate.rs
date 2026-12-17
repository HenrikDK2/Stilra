//! Bounded snapshots of the greeter window-manager processes and DRM connectors.

use crate::diagnostics::{MAX_CONNECTORS, MAX_PROCESSES, MAX_THREADS};
use crate::jsonout::Value;
use crate::proc::{error_class, strerror};
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub fn read_field(path: &Path, limit: usize) -> Value {
    let mut data = Vec::new();

    match File::open(path).and_then(|file| file.take(limit as u64 + 1).read_to_end(&mut data)) {
        Ok(_) => Value::obj([
            (
                "text",
                String::from_utf8_lossy(&data[..data.len().min(limit)])
                    .into_owned()
                    .into(),
            ),
            ("truncated", (data.len() > limit).into()),
        ]),
        Err(error) => Value::obj([("error", strerror(&error).into())]),
    }
}

fn text_of<'a>(value: &'a Value, key: &str) -> &'a str {
    match value.get(key) {
        Some(Value::Str(text)) => text,
        _ => "",
    }
}

fn greeter_uid() -> Result<u32, String> {
    let passwd =
        fs::read_to_string("/etc/passwd").map_err(|error| error_class(&error).to_string())?;

    passwd
        .lines()
        .map(|line| line.split(':').collect::<Vec<_>>())
        .find(|fields| fields.first() == Some(&"greeter"))
        .and_then(|fields| fields.get(2)?.parse().ok())
        .ok_or_else(|| "KeyError".to_string())
}

fn thread_record(thread: &Path) -> Value {
    let tid: i64 = thread
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);

    Value::obj([
        ("tid", tid.into()),
        ("comm", read_field(&thread.join("comm"), 128)),
        ("wchan", read_field(&thread.join("wchan"), 256)),
        ("syscall", read_field(&thread.join("syscall"), 2048)),
        ("stack", read_field(&thread.join("stack"), 8192)),
    ])
}

fn process_record(path: &Path, comm: Value) -> Value {
    let status = read_field(&path.join("status"), 4096);
    let mut fields = Vec::new();

    for line in text_of(&status, "text").lines() {
        if let Some((name, value)) = line.split_once(':')
            && ["State", "Threads", "VmRSS"].contains(&name)
        {
            fields.push((name.to_string(), Value::Str(value.trim().to_string())));
        }
    }

    let pid: i64 = path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    let mut record = Value::obj([
        ("pid", pid.into()),
        ("comm", comm),
        ("status", Value::Obj(fields)),
        ("threads", Value::Arr(vec![])),
    ]);

    match fs::read_dir(path.join("task")) {
        Ok(entries) => {
            let mut threads: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
            threads.sort_by_key(|thread| {
                thread
                    .file_name()
                    .and_then(|n| n.to_str())
                    .and_then(|n| n.parse::<u64>().ok())
            });
            record.set("threads_truncated", (threads.len() > MAX_THREADS).into());
            let kept = threads
                .iter()
                .take(MAX_THREADS)
                .map(|thread| thread_record(thread));
            record.set("threads", Value::Arr(kept.collect()));
        }
        Err(error) => record.set("error", strerror(&error).into()),
    }

    record
}

pub fn process_state(proc_root: &Path, uid: Option<u32>) -> Result<Value, String> {
    let uid = match uid {
        Some(uid) => uid,
        None => greeter_uid()?,
    };
    let entries = fs::read_dir(proc_root).map_err(|error| error_class(&error).to_string())?;
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort_unstable();
    let mut processes = Vec::new();

    for path in paths {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");

        if name.is_empty() || !name.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }

        if fs::metadata(&path).map(|meta| meta.uid()).ok() != Some(uid) {
            continue;
        }

        let comm = read_field(&path.join("comm"), 128);

        if !["stilra-wm", ".stilra-wm-wrap"].contains(&text_of(&comm, "text").trim()) {
            continue;
        }

        if processes.len() == MAX_PROCESSES {
            return Ok(Value::obj([
                ("processes", Value::Arr(processes)),
                ("truncated", true.into()),
            ]));
        }

        processes.push(process_record(&path, comm));
    }

    Ok(Value::obj([
        ("processes", Value::Arr(processes)),
        ("truncated", false.into()),
    ]))
}

pub fn drm_state(root: &Path) -> Result<Value, String> {
    let entries = fs::read_dir(root).map_err(|error| error_class(&error).to_string())?;
    let mut connectors: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.starts_with("card") && name.contains('-')
        })
        .collect();
    connectors.sort_unstable();
    let rows = connectors.iter().take(MAX_CONNECTORS).map(|path| {
        Value::obj([
            (
                "name",
                path.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .into(),
            ),
            ("status", read_field(&path.join("status"), 128)),
            ("enabled", read_field(&path.join("enabled"), 128)),
            ("modes", read_field(&path.join("modes"), 4096)),
        ])
    });

    Ok(Value::obj([
        ("connectors", Value::Arr(rows.collect())),
        ("truncated", (connectors.len() > MAX_CONNECTORS).into()),
    ]))
}
