//! System, process and thread counters from `samples.jsonl` as Chrome counter events.

use crate::json::{Dict, Value};
use crate::{num, obj, resources};
use std::io;

pub(crate) fn counter(name: String, ns: &Value, pid: &Value, args: Dict) -> Value {
    let args: Dict = args
        .into_iter()
        .filter(|(_, value)| !value.is_null())
        .collect();

    obj! {
        "name" => name,
        "cat" => "system",
        "ph" => "C",
        "pid" => pid,
        "tid" => 0,
        "ts" => num::div(ns, &Value::Int(1000)),
        "args" => args,
    }
}

pub(crate) fn counters(
    samples: &[Value],
    ticks: &Value,
    out: &mut impl FnMut(&Value) -> io::Result<()>,
) -> io::Result<()> {
    for sample in samples {
        let stamp = &sample["mono_ns"];
        let system = &sample["system"];

        for (resource, fields) in system["psi"].entries() {
            out(&counter(
                format!("PSI {resource}"),
                stamp,
                &Value::Int(0),
                fields.as_dict().cloned().unwrap_or_default(),
            ))?;
        }

        if system["cpu_freq_khz"].truthy() {
            let fields = system["cpu_freq_khz"]
                .as_dict()
                .cloned()
                .unwrap_or_default();
            out(&counter(
                "CPU frequency (kHz)".into(),
                stamp,
                &Value::Int(0),
                fields,
            ))?;
        }

        if system["load"].truthy() {
            let load = ["1min", "5min", "15min"]
                .iter()
                .zip(system["load"].items())
                .map(|(name, value)| ((*name).to_owned(), value.clone()))
                .collect();
            out(&counter("System load".into(), stamp, &Value::Int(0), load))?;
        }

        for process in sample["processes"].items() {
            let mut memory: Dict = ["pss_kib", "uss_kib", "rss_kib", "fds"]
                .iter()
                .map(|key| ((*key).to_owned(), process[*key].clone()))
                .collect();
            memory.insert("gpu_memory_bytes", resources::gpu_memory(process));
            out(&counter(
                "Process resources".into(),
                stamp,
                &process["pid"],
                memory,
            ))?;

            if let Some(rollup) = process["memory_rollup_kib"]
                .as_dict()
                .filter(|rollup| !rollup.is_empty())
            {
                out(&counter(
                    "Memory rollup (KiB)".into(),
                    stamp,
                    &process["pid"],
                    rollup.clone(),
                ))?;
            }
        }
    }

    for interval in resources::intervals(samples, ticks) {
        let end = Value::Int(interval.end);

        for (process, row) in interval.rows {
            let cpu = &row["cpu_seconds"];

            let percent = if cpu.is_null() {
                Value::Null
            } else {
                num::div(&num::mul(&Value::Int(100), cpu), &row["seconds"])
            };
            let stats = [
                ("cpu_percent", percent),
                ("gpu_ns", row["gpu_ns"].clone()),
                ("runqueue_ns", row["runqueue_ns"].clone()),
                ("voluntary_switches", row["voluntary"].clone()),
            ];
            let stats = stats
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value))
                .collect();
            out(&counter(
                "Process activity".into(),
                &end,
                &process["pid"],
                stats,
            ))?;
        }
    }

    Ok(())
}

fn thread_key(process: &Value, row: &Value) -> (i64, i64, i64, i64) {
    (
        process["pid"].i(),
        process["started"].i(),
        row["tid"].i(),
        row["started"].i(),
    )
}

pub(crate) fn thread_counters(
    samples: &[Value],
    out: &mut impl FnMut(&Value) -> io::Result<()>,
) -> io::Result<()> {
    for pair in samples.windows(2) {
        let previous: std::collections::HashMap<_, &Value> = pair[0]["processes"]
            .items()
            .iter()
            .flat_map(|process| {
                process["threads"]
                    .items()
                    .iter()
                    .map(move |row| (thread_key(process, row), row))
            })
            .collect();

        for process in pair[1]["processes"].items() {
            for row in process["threads"].items() {
                let Some(old) = previous.get(&thread_key(process, row)) else {
                    continue;
                };

                let stats = ["runqueue_ns", "voluntary", "involuntary"]
                    .iter()
                    .map(|key| ((*key).to_owned(), resources::delta(&old[*key], &row[*key])))
                    .collect();
                let name = format!(
                    "{} ({}) scheduler",
                    crate::py::str_of(&row["name"]),
                    crate::py::str_of(&row["tid"])
                );
                let mut activity = counter(name, &pair[1]["mono_ns"], &process["pid"], stats);
                activity.set("tid", row["tid"].clone());
                out(&activity)?;
            }
        }
    }

    Ok(())
}
