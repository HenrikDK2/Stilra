//! Procfs counters of process groups and counter windows (port of bench_proc.py).

use crate::common::Result;
use crate::common::json::Json;
use crate::stage::resources::fields;
use crate::stage::trace::clock_ns;
use std::fs;
use std::path::Path;

// Fields after the closing ")" of /proc/<pid>/stat.
const UTIME_INDEX: usize = 11;
const STIME_INDEX: usize = 12;
const KEYS: [&str; 7] = [
    "cpu_ticks",
    "rss_kib",
    "pss_kib",
    "voluntary",
    "involuntary",
    "read_bytes",
    "write_bytes",
];
/// Endpoint values, not deltas.
const SNAPSHOT_KEYS: [&str; 2] = ["rss_kib", "pss_kib"];

/// Counters of one process or group; `None` when the kernel does not report them.
pub type Counters = [Option<i64>; 7];

fn io_error(path: &Path, error: impl std::fmt::Display) -> String {
    format!("{}: {error}", path.display())
}

/// CPU ticks, memory, context switches and I/O counters of one process.
pub fn sample(pid: u32) -> Result<Counters> {
    let proc = Path::new("/proc").join(pid.to_string());
    let text = fs::read_to_string(proc.join("stat")).map_err(|e| io_error(&proc, e))?;
    let stat: Vec<&str> = text
        .rsplit_once(')')
        .map_or("", |(_, tail)| tail)
        .split_whitespace()
        .collect();
    let ticks = |index: usize| stat.get(index).and_then(|v| v.parse::<i64>().ok());
    let memory = fields(&proc.join("smaps_rollup"))?;
    let io = fields(&proc.join("io")).ok();
    let (mut voluntary, mut involuntary) = (0, 0);

    for task in fs::read_dir(proc.join("task"))
        .map_err(|e| io_error(&proc, e))?
        .flatten()
    {
        // The thread exited between listing and reading.
        let Ok(status) = fields(&task.path().join("status")) else {
            continue;
        };

        voluntary += status.get("voluntary_ctxt_switches").copied().unwrap_or(0);
        involuntary += status
            .get("nonvoluntary_ctxt_switches")
            .copied()
            .unwrap_or(0);
    }

    let from_io = |key: &str| io.as_ref().and_then(|map| map.get(key).copied());

    Ok([
        ticks(UTIME_INDEX)
            .zip(ticks(STIME_INDEX))
            .map(|(user, system)| user + system),
        memory.get("Rss").copied(),
        memory.get("Pss").copied(),
        Some(voluntary),
        Some(involuntary),
        from_io("read_bytes"),
        from_io("write_bytes"),
    ])
}

/// Every transitive child pid of `pid`.
pub fn descendants(pid: u32) -> Result<Vec<u32>> {
    let mut found = Vec::new();
    let tasks = fs::read_dir(format!("/proc/{pid}/task")).map_err(|e| e.to_string())?;

    for task in tasks.flatten() {
        // The thread exited between listing and reading.
        let Ok(text) = fs::read_to_string(task.path().join("children")) else {
            continue;
        };

        for child in text
            .split_whitespace()
            .filter_map(|word| word.parse::<u32>().ok())
        {
            found.push(child);
            found.extend(descendants(child).unwrap_or_default());
        }
    }

    Ok(found)
}

/// Sum each counter over process rows; `None` when any process lacks it.
pub fn sum_counters(rows: &[Counters]) -> Counters {
    std::array::from_fn(|key| rows.iter().map(|row| row[key]).sum::<Option<i64>>())
}

pub type Groups = Vec<(String, Vec<u32>)>;

fn snapshot(groups: &Groups) -> Result<Vec<Counters>> {
    groups
        .iter()
        .map(|(_, pids)| {
            Ok(sum_counters(
                &pids
                    .iter()
                    .map(|pid| sample(*pid))
                    .collect::<Result<Vec<_>>>()?,
            ))
        })
        .collect()
}

fn counters_json(row: &Counters) -> Json {
    let value = |item: &Option<i64>| item.map_or(Json::Null, |v| Json::Num(v as f64));

    Json::Obj(
        KEYS.iter()
            .zip(row)
            .map(|(key, item)| ((*key).to_owned(), value(item)))
            .collect(),
    )
}

/// Counter deltas over `wait()`; memory fields are the end-of-window values.
pub fn window(groups: &Groups, wait: impl FnOnce() -> Result<()>) -> Result<Json> {
    let before = snapshot(groups)?;
    let start = clock_ns()?;

    wait()?;
    let after = snapshot(groups)?;
    let mut rows = Vec::new();

    for ((name, _), (end, begin)) in groups.iter().zip(after.iter().zip(&before)) {
        let delta: Counters = std::array::from_fn(|key| {
            if SNAPSHOT_KEYS.contains(&KEYS[key]) {
                return end[key];
            }

            end[key].zip(begin[key]).map(|(late, early)| late - early)
        });

        rows.push((name.clone(), counters_json(&delta)));
    }

    Ok(Json::Obj(vec![
        (
            "elapsed_ns".to_owned(),
            Json::Num((clock_ns()? - start) as f64),
        ),
        ("groups".to_owned(), Json::Obj(rows)),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_need_every_process() {
        let full = [Some(1); 7];
        let mut partial = [Some(2); 7];
        partial[5] = None;
        let total = sum_counters(&[full, partial]);

        assert_eq!(total[0], Some(3));
        assert_eq!(total[5], None);
    }

    #[test]
    fn own_process_and_children_are_sampled() {
        let own = sample(std::process::id()).unwrap();

        assert!(own[2].unwrap() > 0);
        assert!(descendants(std::process::id()).is_ok());
    }

    #[test]
    fn window_reports_deltas_and_endpoints() {
        let groups: Groups = vec![("self".into(), vec![std::process::id()])];
        let json = window(&groups, || Ok(())).unwrap();
        let row = json.get("groups").get("self");

        assert!(json.get("elapsed_ns").as_f64().unwrap() >= 0.0);
        assert!(row.get("pss_kib").as_f64().unwrap() > 0.0);
        assert!(row.get("cpu_ticks").as_f64().is_some());
    }
}
