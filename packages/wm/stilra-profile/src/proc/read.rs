//! Best-effort readers of `/proc` and `/sys` files (proc.py helpers).

use crate::json::{Dict, Value};
use crate::obj;
use std::fs;
use std::path::{Path, PathBuf};

pub const PROC: &str = "/proc";
const POWERCAP: &str = "/sys/devices/virtual/powercap";

/// `path.read_text(errors="replace")`, empty on error.
pub fn read(path: &Path) -> String {
    fs::read(path).map_or_else(
        |_| String::new(),
        |bytes| String::from_utf8_lossy(&bytes).into_owned(),
    )
}

/// `list(path.iterdir())`, empty on error.
pub fn entries(path: &Path) -> Vec<PathBuf> {
    fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect()
}

pub fn name_of(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// Python `str.isdecimal()` on ASCII names.
pub fn decimal(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// The `/proc/PID/stat` counters (`counters()`), as an ordered dict.
pub fn counters(path: &Path) -> Option<Dict> {
    let stat = read(&path.join("stat"));
    let end = stat.rfind(')')?;
    let fields: Vec<&str> = stat
        .get(end + 2..)
        .unwrap_or("")
        .split_whitespace()
        .collect();

    if fields.len() < 22 {
        return None;
    }

    let open = stat.find('(')?;
    let int = |index: usize| fields[index].parse::<i64>().ok();
    let optional = |index: usize| {
        if fields.len() > index {
            int(index).map(Value::from)
        } else {
            Some(Value::Null)
        }
    };

    let mut dict = Dict::new();
    dict.insert("name", stat.get(open + 1..end).unwrap_or(""));
    dict.insert("parent_pid", int(1)?);
    dict.insert("minor_faults", int(7)?);
    dict.insert("major_faults", int(9)?);
    dict.insert("utime", int(11)?);
    dict.insert("stime", int(12)?);
    dict.insert("started", int(19)?);
    dict.insert("last_cpu", optional(36)?);
    dict.insert("scheduler_policy", optional(38)?);

    Some(dict)
}

/// `dict(line.split(":", 1) for line in ... if ":" in line)`: raw keys and values.
pub fn fields(path: &Path) -> Dict {
    let mut dict = Dict::new();

    for line in read(path).lines() {
        if let Some((key, value)) = line.split_once(':') {
            dict.insert(key, value);
        }
    }

    dict
}

/// `number(text)`: the leading decimal word as an int.
pub fn number(text: &str) -> Option<i64> {
    text.split_whitespace()
        .next()
        .filter(|word| decimal(word))
        .and_then(|word| word.parse().ok())
}

fn number_of(dict: &Dict, key: &str) -> Value {
    dict.get(key)
        .and_then(Value::as_str)
        .and_then(number)
        .into()
}

/// One thread's counters, or `None` when it exited (or was replaced) while being read.
fn thread(path: &Path) -> Option<Value> {
    let mut stat = counters(path)?;
    let schedule = read(&path.join("schedstat"));
    let schedule: Vec<&str> = schedule.split_whitespace().collect();
    let status = fields(&path.join("status"));
    let at = |index: usize| -> Value {
        schedule
            .get(index)
            .and_then(|word| word.parse::<i64>().ok())
            .into()
    };

    stat.insert("tid", name_of(path).parse::<i64>().ok());
    stat.insert("runqueue_ns", at(1));
    stat.insert("scheduled", at(2));
    stat.insert("voluntary", number_of(&status, "voluntary_ctxt_switches"));
    stat.insert(
        "involuntary",
        number_of(&status, "nonvoluntary_ctxt_switches"),
    );
    let latest = counters(path)?;

    (latest.get("started") == stat.get("started")).then_some(Value::Dict(stat))
}

/// DRM client engine time and memory from `fdinfo`, keyed `device/client/key`.
fn gpu(fd_paths: &[PathBuf], process: &Path) -> (Dict, Dict) {
    let mut engines = Dict::new();
    let mut memory = Dict::new();

    for path in fd_paths {
        let Ok(target) = fs::read_link(path) else {
            continue;
        };

        if !target.to_string_lossy().starts_with("/dev/dri/") {
            continue;
        }

        let fd = fields(
            &process
                .join("fdinfo")
                .join(path.file_name().unwrap_or_default()),
        );

        if !fd.contains_key("drm-client-id") {
            continue;
        }

        // A duplicated descriptor reports the same client counters.
        let text = |key: &str| {
            fd.get(key)
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
        };

        let device = text("drm-pdev")
            .or_else(|| text("drm-driver"))
            .map_or("None".to_owned(), str::to_owned);
        let client = fd
            .get("drm-client-id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();

        for (key, value) in fd.iter() {
            let parts: Vec<&str> = value.as_str().unwrap_or("").split_whitespace().collect();

            if parts.len() != 2 || !decimal(parts[0]) {
                continue;
            }

            let Ok(counter) = parts[0].parse::<i64>() else {
                continue;
            };

            let identity = format!("{device}/{client}/{key}");

            if key.starts_with("drm-engine-") && parts[1] == "ns" {
                engines.insert(identity.clone(), counter);
            }

            if ["drm-total-", "drm-memory-", "drm-resident-"]
                .iter()
                .any(|prefix| key.starts_with(prefix))
            {
                let multiplier = match parts[1] {
                    "B" => 1,
                    "KiB" => 1024,
                    "MiB" => 1024 * 1024,
                    _ => continue,
                };

                memory.insert(identity, counter * multiplier);
            }
        }
    }

    (engines, memory)
}

/// One process row of `samples.jsonl` (`details()`).
pub fn details(path: &Path, stat: &Dict) -> Value {
    let threads: Vec<Value> = entries(&path.join("task"))
        .iter()
        .filter_map(|entry| thread(entry))
        .collect();
    let memory = fields(&path.join("smaps_rollup"));
    let io = fields(&path.join("io"));
    let private: Vec<Value> = ["Private_Clean", "Private_Dirty"]
        .iter()
        .map(|key| number_of(&memory, key))
        .collect();
    let fd_paths = entries(&path.join("fd"));
    let (engines, gpu_memory) = gpu(&fd_paths, path);
    let mut rss = number_of(&memory, "Rss");

    if rss.is_null() {
        rss = number_of(&fields(&path.join("status")), "VmRSS");
    }

    let uss = if private.iter().any(Value::is_null) {
        Value::Null
    } else {
        private.iter().map(Value::i).sum::<i64>().into()
    };
    let mut row = stat.clone();
    row.insert("pid", name_of(path).parse::<i64>().ok());
    row.insert("threads", threads);
    let io_bytes = obj! {
        "read_bytes" => number_of(&io, "read_bytes"),
        "write_bytes" => number_of(&io, "write_bytes"),
    };

    row.insert("io_bytes", io_bytes);
    row.insert("pss_kib", number_of(&memory, "Pss"));
    row.insert("uss_kib", uss);
    row.insert("rss_kib", rss);
    let mut rollup = Dict::new();

    for key in ["Pss_Anon", "Pss_File", "Pss_Shmem", "Swap", "SwapPss"] {
        rollup.insert(key, number_of(&memory, key));
    }

    row.insert("memory_rollup_kib", rollup);
    row.insert(
        "memory_mappings",
        super::smaps::mappings(&path.join("smaps")),
    );
    row.insert(
        "fds",
        if fd_paths.is_empty() {
            Value::Null
        } else {
            fd_paths.len().into()
        },
    );
    row.insert("gpu_engine_ns", engines);
    row.insert("gpu_memory_bytes", gpu_memory);

    Value::Dict(row)
}

/// `POWERCAP.rglob("*:*")`: top-down, entries in directory order, symlinks not followed.
fn powercap_domains(directory: &Path, found: &mut Vec<PathBuf>) {
    for path in entries(directory) {
        if name_of(&path).contains(':') {
            found.push(path.clone());
        }

        if fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_dir()) {
            powercap_domains(&path, found);
        }
    }
}

fn energy() -> Dict {
    let mut found = Vec::new();
    powercap_domains(Path::new(POWERCAP), &mut found);
    let mut domains = Dict::new();

    for path in found {
        if let Some(value) = number(&read(&path.join("energy_uj"))) {
            domains.insert(
                name_of(&path),
                obj! {
                    "name" => read(&path.join("name")).trim(),
                    "energy_uj" => value,
                    "max_energy_range_uj" => number(&read(&path.join("max_energy_range_uj"))),
                },
            );
        }
    }

    domains
}

/// Pressure, CPU clocks, load and energy (`system()`).
pub fn system() -> Value {
    let mut pressure = Dict::new();

    for resource in ["cpu", "memory", "io"] {
        for line in read(&Path::new(PROC).join("pressure").join(resource)).lines() {
            let mut words = line.split_whitespace();
            let Some(kind) = words.next() else { continue };
            let mut stalls = Dict::new();

            for pair in words {
                let (key, value) = pair.split_once('=').unwrap_or((pair, ""));

                let parsed = if key == "total" {
                    value.parse::<i64>().map(Value::from).unwrap_or_default()
                } else {
                    value.parse::<f64>().map(Value::from).unwrap_or_default()
                };
                stalls.insert(key, parsed);
            }

            pressure.insert(format!("{resource}_{kind}"), stalls);
        }
    }

    let load = read(&Path::new(PROC).join("loadavg"));
    let load: Vec<Value> = load
        .split_whitespace()
        .take(3)
        .filter_map(|word| word.parse::<f64>().ok())
        .map(Value::from)
        .collect();
    let mut clocks = Dict::new();
    let cpufreq = Path::new("/sys/devices/system/cpu/cpufreq");

    for policy in entries(cpufreq) {
        let name = name_of(&policy);

        if name.starts_with("policy") {
            let path = policy.join("scaling_cur_freq");

            if let Some(frequency) = number(&read(&path)).filter(|frequency| *frequency != 0) {
                clocks.insert(name, frequency);
            }
        }
    }

    obj! {
        "psi" => pressure,
        "cpu_freq_khz" => clocks,
        "load" => load,
        "energy_domains" => energy(),
    }
}
